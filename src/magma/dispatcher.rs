// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::sync::Arc;

use log::warn;

use crate::magma::device_state::HostBuffer;
use crate::magma::device_state::MagmaDeviceState;
use crate::magma::image::create_image_buffer;
use crate::magma::image::decode_create_buffer_extensions;
use crate::magma::submit::handle_queue_submit;
use crate::rutabaga_utils::RutabagaError;
use crate::rutabaga_utils::RutabagaResult;
use magma_gpu::magma::encoder::Encoder;
use magma_gpu::magma::protocol::AddressSpaceGetPropertiesResp;
use magma_gpu::magma::protocol::AddressSpaceMapBufferResp;
use magma_gpu::magma::protocol::AddressSpaceUnmapBufferResp;
use magma_gpu::magma::protocol::BufferGetPropertiesResp;
use magma_gpu::magma::protocol::DeviceCreateAddressSpaceResp;
use magma_gpu::magma::protocol::DeviceCreateBufferResp;
use magma_gpu::magma::protocol::DeviceCreateQueueResp;
use magma_gpu::magma::protocol::DeviceCreateSemaphoreResp;
use magma_gpu::magma::protocol::DeviceGetMemoryBudgetResp;
use magma_gpu::magma::protocol::MagmaAddressSpaceProperties;
use magma_gpu::magma::protocol::MagmaBufferProperties;
use magma_gpu::magma::protocol::MagmaCommandHeader;
use magma_gpu::magma::protocol::MagmaHeapBudget;
use magma_gpu::magma::protocol::MagmaProtocol;
use magma_gpu::magma::protocol::MagmaStatus;
use magma_gpu::magma::protocol::MagmaStructureTypeHeader;
use magma_gpu::magma::protocol::MagmaTaggedStructure;
use magma_gpu::magma::protocol::MagmaVirtioSeqnoInfo;
use magma_gpu::magma::protocol::PhysicalDeviceCreateDeviceResp;
use magma_gpu::magma::protocol::QueueCheckStatusResp;
use magma_gpu::magma::protocol::QueueSubmitResp;
use magma_gpu::magma::protocol::SemaphoreResetResp;
use magma_gpu::magma::protocol::SemaphoreSignalResp;
use magma_gpu::magma::protocol::SemaphoreTimelineSignalResp;
use magma_gpu::magma::protocol::MAGMA_OPCODE_RESP_ADDRESS_SPACE_GET_PROPERTIES;
use magma_gpu::magma::protocol::MAGMA_OPCODE_RESP_ADDRESS_SPACE_MAP_BUFFER;
use magma_gpu::magma::protocol::MAGMA_OPCODE_RESP_ADDRESS_SPACE_UNMAP_BUFFER;
use magma_gpu::magma::protocol::MAGMA_OPCODE_RESP_BUFFER_GET_PROPERTIES;
use magma_gpu::magma::protocol::MAGMA_OPCODE_RESP_DEVICE_CREATE_ADDRESS_SPACE;
use magma_gpu::magma::protocol::MAGMA_OPCODE_RESP_DEVICE_CREATE_BUFFER;
use magma_gpu::magma::protocol::MAGMA_OPCODE_RESP_DEVICE_CREATE_QUEUE;
use magma_gpu::magma::protocol::MAGMA_OPCODE_RESP_DEVICE_CREATE_SEMAPHORE;
use magma_gpu::magma::protocol::MAGMA_OPCODE_RESP_DEVICE_GET_MEMORY_BUDGET;
use magma_gpu::magma::protocol::MAGMA_OPCODE_RESP_PHYSICAL_DEVICE_CREATE_DEVICE;
use magma_gpu::magma::protocol::MAGMA_OPCODE_RESP_QUEUE_CHECK_STATUS;
use magma_gpu::magma::protocol::MAGMA_OPCODE_RESP_QUEUE_SUBMIT;
use magma_gpu::magma::protocol::MAGMA_OPCODE_RESP_SEMAPHORE_RESET;
use magma_gpu::magma::protocol::MAGMA_OPCODE_RESP_SEMAPHORE_SIGNAL;
use magma_gpu::magma::protocol::MAGMA_OPCODE_RESP_SEMAPHORE_TIMELINE_SIGNAL;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_VIRTIO_SEQNO_INFO;
use magma_gpu::magma::ring::RingSeqno;
use magma_gpu::util::Reader;

fn encode_reply(resp: &MagmaProtocol) -> RutabagaResult<Option<Vec<u8>>> {
    let mut buf = Vec::with_capacity(resp.header().size as usize);
    let mut encoder = Encoder::new(&mut buf);
    encoder
        .encode_msg(resp)
        .map_err(|_| RutabagaError::InvalidCommandBuffer)?;
    Ok(Some(buf))
}

pub enum DispatchOutcome {
    /// Cross-ring dependency is unmet; caller should park without executing or advancing seqno.
    Blocked(RingSeqno),
    /// Command finished executing; optionally produced encoded reply bytes for the reply buffer.
    Completed(Option<Vec<u8>>),
}

pub struct MagmaDispatcher {
    state: Arc<MagmaDeviceState>,
    default_queue_id: u32,
}

impl MagmaDispatcher {
    pub fn new(state: Arc<MagmaDeviceState>, default_queue_id: u32) -> Self {
        Self {
            state,
            default_queue_id,
        }
    }

    pub fn dispatch(
        &self,
        msg: MagmaProtocol,
        reader: &mut Reader,
    ) -> RutabagaResult<DispatchOutcome> {
        let mut cmd_next = msg.header().p_next;
        while cmd_next != 0 {
            let hdr = reader
                .peek_obj::<MagmaStructureTypeHeader>()
                .map_err(|_| RutabagaError::InvalidCommandBuffer)?;
            match hdr.stype {
                MAGMA_STRUCTURE_TYPE_VIRTIO_SEQNO_INFO => {
                    let ext: MagmaVirtioSeqnoInfo = reader
                        .read_try_obj()
                        .map_err(|_| RutabagaError::InvalidCommandBuffer)?;
                    cmd_next = ext.header.p_next;
                    let dep = RingSeqno::new(ext.ring_idx, ext.wait_seqno);
                    if dep.ring_idx != self.default_queue_id
                        && !self.state.is_ring_seqno_completed(dep)
                    {
                        return Ok(DispatchOutcome::Blocked(dep));
                    }
                }
                _ => return Err(RutabagaError::InvalidCommandBuffer),
            }
        }
        let wants_reply = msg.wants_reply();
        if (wants_reply && !msg.supports_reply()) || (msg.requires_reply() && !wants_reply) {
            return Err(RutabagaError::InvalidCommandBuffer);
        }
        let reply = self.dispatch_command(msg, reader, wants_reply)?;
        Ok(DispatchOutcome::Completed(reply))
    }

    fn dispatch_command(
        &self,
        msg: MagmaProtocol,
        reader: &mut Reader,
        wants_reply: bool,
    ) -> RutabagaResult<Option<Vec<u8>>> {
        match msg {
            MagmaProtocol::PhysicalDeviceCreateDevice(cmd) => {
                let status = match self
                    .state
                    .physical_devices
                    .get(cmd.physical_device as usize)
                {
                    Some(pdev) => match pdev.create_device() {
                        Ok(dev) => {
                            self.state.set_device(dev);
                            MagmaStatus::Success
                        }
                        Err(err) => err.into(),
                    },
                    None => MagmaStatus::InvalidArgs,
                };
                if wants_reply {
                    encode_reply(&MagmaProtocol::PhysicalDeviceCreateDeviceResp(
                        PhysicalDeviceCreateDeviceResp {
                            header: MagmaCommandHeader::new(
                                MAGMA_OPCODE_RESP_PHYSICAL_DEVICE_CREATE_DEVICE,
                                std::mem::size_of::<PhysicalDeviceCreateDeviceResp>() as u32,
                            ),
                            status,
                            _padding: 0,
                        },
                    ))
                } else {
                    Ok(None)
                }
            }
            MagmaProtocol::DeviceGetMemoryBudget(cmd) => {
                let (status, budget) = match self.state.get_device() {
                    Some(dev) => match dev.get_memory_budget(cmd.heap_idx) {
                        Ok(budget) => (MagmaStatus::Success, budget),
                        Err(err) => (err.into(), MagmaHeapBudget::default()),
                    },
                    None => (MagmaStatus::InvalidArgs, MagmaHeapBudget::default()),
                };
                encode_reply(&MagmaProtocol::DeviceGetMemoryBudgetResp(
                    DeviceGetMemoryBudgetResp {
                        header: MagmaCommandHeader::new(
                            MAGMA_OPCODE_RESP_DEVICE_GET_MEMORY_BUDGET,
                            std::mem::size_of::<DeviceGetMemoryBudgetResp>() as u32,
                        ),
                        status,
                        _pad0: 0,
                        budget,
                    },
                ))
            }
            MagmaProtocol::DeviceCreateAddressSpace(cmd) => {
                let status = match self.state.get_device() {
                    Some(dev) => match dev.create_address_space() {
                        Ok(addr_space) => {
                            self.state
                                .address_spaces
                                .insert(cmd.address_space, addr_space);
                            MagmaStatus::Success
                        }
                        Err(err) => err.into(),
                    },
                    None => MagmaStatus::InvalidArgs,
                };
                if wants_reply {
                    encode_reply(&MagmaProtocol::DeviceCreateAddressSpaceResp(
                        DeviceCreateAddressSpaceResp {
                            header: MagmaCommandHeader::new(
                                MAGMA_OPCODE_RESP_DEVICE_CREATE_ADDRESS_SPACE,
                                std::mem::size_of::<DeviceCreateAddressSpaceResp>() as u32,
                            ),
                            status,
                            _padding: 0,
                        },
                    ))
                } else {
                    Ok(None)
                }
            }
            MagmaProtocol::AddressSpaceGetProperties(cmd) => {
                let (status, properties) = match self.state.address_spaces.get(&cmd.address_space) {
                    Some(addr_space) => match addr_space.get_properties() {
                        Ok(props) => (MagmaStatus::Success, props),
                        Err(err) => (err.into(), MagmaAddressSpaceProperties::default()),
                    },
                    None => (
                        MagmaStatus::InvalidArgs,
                        MagmaAddressSpaceProperties::default(),
                    ),
                };
                encode_reply(&MagmaProtocol::AddressSpaceGetPropertiesResp(
                    AddressSpaceGetPropertiesResp {
                        header: MagmaCommandHeader::new(
                            MAGMA_OPCODE_RESP_ADDRESS_SPACE_GET_PROPERTIES,
                            std::mem::size_of::<AddressSpaceGetPropertiesResp>() as u32,
                        ),
                        status,
                        _pad0: 0,
                        properties,
                    },
                ))
            }
            MagmaProtocol::AddressSpaceMapBuffer(cmd) => {
                let status = match (
                    self.state.address_spaces.get(&cmd.address_space),
                    self.state.buffers.get(&cmd.buffer),
                ) {
                    (Some(addr_space), Some(entry)) => match addr_space.map_buffer_gpu(
                        &entry.buffer,
                        cmd.buffer_offset,
                        cmd.gpu_va,
                        cmd.size,
                        cmd.flags,
                    ) {
                        Ok(()) => MagmaStatus::Success,
                        Err(err) => err.into(),
                    },
                    _ => MagmaStatus::InvalidArgs,
                };
                if wants_reply {
                    encode_reply(&MagmaProtocol::AddressSpaceMapBufferResp(
                        AddressSpaceMapBufferResp {
                            header: MagmaCommandHeader::new(
                                MAGMA_OPCODE_RESP_ADDRESS_SPACE_MAP_BUFFER,
                                std::mem::size_of::<AddressSpaceMapBufferResp>() as u32,
                            ),
                            status,
                            _padding: 0,
                        },
                    ))
                } else if status == MagmaStatus::Success {
                    Ok(None)
                } else {
                    Err(RutabagaError::InvalidResourceId)
                }
            }
            MagmaProtocol::AddressSpaceUnmapBuffer(cmd) => {
                let status = match self.state.address_spaces.get(&cmd.address_space) {
                    Some(addr_space) => match addr_space.unmap_buffer_gpu(cmd.gpu_va, cmd.size) {
                        Ok(()) => MagmaStatus::Success,
                        Err(err) => err.into(),
                    },
                    None => MagmaStatus::InvalidArgs,
                };
                if wants_reply {
                    encode_reply(&MagmaProtocol::AddressSpaceUnmapBufferResp(
                        AddressSpaceUnmapBufferResp {
                            header: MagmaCommandHeader::new(
                                MAGMA_OPCODE_RESP_ADDRESS_SPACE_UNMAP_BUFFER,
                                std::mem::size_of::<AddressSpaceUnmapBufferResp>() as u32,
                            ),
                            status,
                            _padding: 0,
                        },
                    ))
                } else if status == MagmaStatus::Success {
                    Ok(None)
                } else {
                    Err(RutabagaError::InvalidResourceId)
                }
            }
            MagmaProtocol::DeviceCreateQueue(cmd) => {
                let status = match (
                    self.state.get_device(),
                    self.state.address_spaces.get(&cmd.address_space),
                ) {
                    (Some(dev), Some(addr_space)) => {
                        match dev.create_queue(&addr_space, &cmd.info) {
                            Ok(queue) => {
                                self.state.queues.insert(cmd.queue, queue);
                                MagmaStatus::Success
                            }
                            Err(err) => err.into(),
                        }
                    }
                    _ => MagmaStatus::InvalidArgs,
                };
                if wants_reply {
                    encode_reply(&MagmaProtocol::DeviceCreateQueueResp(
                        DeviceCreateQueueResp {
                            header: MagmaCommandHeader::new(
                                MAGMA_OPCODE_RESP_DEVICE_CREATE_QUEUE,
                                std::mem::size_of::<DeviceCreateQueueResp>() as u32,
                            ),
                            status,
                            _padding: 0,
                        },
                    ))
                } else {
                    Ok(None)
                }
            }
            MagmaProtocol::QueueCheckStatus(cmd) => {
                let status = match self.state.queues.get(&cmd.queue) {
                    Some(queue) => match queue.check_status() {
                        Ok(()) => MagmaStatus::Success,
                        Err(err) => err.into(),
                    },
                    None => MagmaStatus::InvalidArgs,
                };
                encode_reply(&MagmaProtocol::QueueCheckStatusResp(QueueCheckStatusResp {
                    header: MagmaCommandHeader::new(
                        MAGMA_OPCODE_RESP_QUEUE_CHECK_STATUS,
                        std::mem::size_of::<QueueCheckStatusResp>() as u32,
                    ),
                    status,
                    _padding: 0,
                }))
            }
            MagmaProtocol::DeviceCreateBuffer(cmd) => {
                let image = decode_create_buffer_extensions(reader, cmd.info.header.p_next)?;
                let res = if let Some(image) = image {
                    create_image_buffer(&self.state, &cmd, image)
                } else {
                    let mut info = cmd.info;
                    info.header.p_next = 0;
                    match self.state.get_device() {
                        Some(dev) => dev
                            .create_buffer(&info)
                            .map(HostBuffer::new)
                            .map_err(MagmaStatus::from),
                        None => Err(MagmaStatus::InvalidArgs),
                    }
                };
                let status = match res {
                    Ok(buffer) => {
                        self.state.buffers.insert(cmd.buffer_out, buffer);
                        MagmaStatus::Success
                    }
                    Err(status) => status,
                };
                if wants_reply {
                    encode_reply(&MagmaProtocol::DeviceCreateBufferResp(
                        DeviceCreateBufferResp {
                            header: MagmaCommandHeader::new(
                                MAGMA_OPCODE_RESP_DEVICE_CREATE_BUFFER,
                                std::mem::size_of::<DeviceCreateBufferResp>() as u32,
                            ),
                            status,
                            _padding: 0,
                        },
                    ))
                } else {
                    Ok(None)
                }
            }
            MagmaProtocol::BufferGetProperties(cmd) => {
                let (status, mut properties, mut image_props) =
                    match self.state.buffers.get(&cmd.buffer) {
                        Some(entry) => match entry.buffer.get_properties() {
                            Ok((props, native_image_props)) => {
                                let image_props = entry
                                    .gralloc
                                    .as_ref()
                                    .map(|g| g.image_properties)
                                    .or(native_image_props);
                                (MagmaStatus::Success, props, image_props)
                            }
                            Err(err) => (err.into(), MagmaBufferProperties::default(), None),
                        },
                        None => (
                            MagmaStatus::InvalidArgs,
                            MagmaBufferProperties::default(),
                            None,
                        ),
                    };
                if let Some(ref mut image_props) = image_props {
                    // SAFETY: `image_props` stays alive on the stack until `encode_reply` completes.
                    unsafe {
                        properties.push_next(image_props);
                    }
                }
                let res = encode_reply(&MagmaProtocol::BufferGetPropertiesResp(
                    BufferGetPropertiesResp {
                        header: MagmaCommandHeader::new(
                            MAGMA_OPCODE_RESP_BUFFER_GET_PROPERTIES,
                            std::mem::size_of::<BufferGetPropertiesResp>() as u32,
                        ),
                        status,
                        _pad0: 0,
                        properties,
                    },
                ));
                let _ = &image_props;
                res
            }
            MagmaProtocol::AddressSpaceRelease(cmd) => {
                self.state.address_spaces.remove(&cmd.address_space);
                Ok(None)
            }
            MagmaProtocol::BufferRelease(cmd) => {
                self.state.buffers.remove(&cmd.buffer);
                Ok(None)
            }
            MagmaProtocol::QueueRelease(cmd) => {
                self.state.queues.remove(&cmd.queue);
                Ok(None)
            }
            MagmaProtocol::QueueSubmit(cmd) => {
                let res = handle_queue_submit(&self.state, self.default_queue_id, cmd, reader);
                if wants_reply {
                    let status = match res {
                        Ok(()) => MagmaStatus::Success,
                        Err(_) => MagmaStatus::InternalError,
                    };
                    encode_reply(&MagmaProtocol::QueueSubmitResp(QueueSubmitResp {
                        header: MagmaCommandHeader::new(
                            MAGMA_OPCODE_RESP_QUEUE_SUBMIT,
                            std::mem::size_of::<QueueSubmitResp>() as u32,
                        ),
                        status,
                        _padding: 0,
                    }))
                } else {
                    res?;
                    Ok(None)
                }
            }
            MagmaProtocol::DeviceCreateSemaphore(cmd) => {
                let status = match self.state.get_device() {
                    Some(dev) => match dev.create_semaphore(&cmd.info) {
                        Ok(semaphore) => {
                            self.state.semaphores.insert(cmd.semaphore, semaphore);
                            MagmaStatus::Success
                        }
                        Err(err) => err.into(),
                    },
                    None => MagmaStatus::InvalidArgs,
                };
                if wants_reply {
                    encode_reply(&MagmaProtocol::DeviceCreateSemaphoreResp(
                        DeviceCreateSemaphoreResp {
                            header: MagmaCommandHeader::new(
                                MAGMA_OPCODE_RESP_DEVICE_CREATE_SEMAPHORE,
                                std::mem::size_of::<DeviceCreateSemaphoreResp>() as u32,
                            ),
                            status,
                            _padding: 0,
                        },
                    ))
                } else {
                    Ok(None)
                }
            }
            MagmaProtocol::SemaphoreSignal(cmd) => {
                let status = match self.state.semaphores.get(&cmd.semaphore) {
                    Some(semaphore) => match semaphore.signal() {
                        Ok(()) => MagmaStatus::Success,
                        Err(err) => err.into(),
                    },
                    None => MagmaStatus::InvalidArgs,
                };
                if wants_reply {
                    encode_reply(&MagmaProtocol::SemaphoreSignalResp(SemaphoreSignalResp {
                        header: MagmaCommandHeader::new(
                            MAGMA_OPCODE_RESP_SEMAPHORE_SIGNAL,
                            std::mem::size_of::<SemaphoreSignalResp>() as u32,
                        ),
                        status,
                        _padding: 0,
                    }))
                } else if status == MagmaStatus::Success {
                    Ok(None)
                } else {
                    Err(RutabagaError::InvalidResourceId)
                }
            }
            MagmaProtocol::SemaphoreReset(cmd) => {
                let status = match self.state.semaphores.get(&cmd.semaphore) {
                    Some(semaphore) => match semaphore.reset() {
                        Ok(()) => MagmaStatus::Success,
                        Err(err) => err.into(),
                    },
                    None => MagmaStatus::InvalidArgs,
                };
                if wants_reply {
                    encode_reply(&MagmaProtocol::SemaphoreResetResp(SemaphoreResetResp {
                        header: MagmaCommandHeader::new(
                            MAGMA_OPCODE_RESP_SEMAPHORE_RESET,
                            std::mem::size_of::<SemaphoreResetResp>() as u32,
                        ),
                        status,
                        _padding: 0,
                    }))
                } else if status == MagmaStatus::Success {
                    Ok(None)
                } else {
                    Err(RutabagaError::InvalidResourceId)
                }
            }
            MagmaProtocol::SemaphoreTimelineSignal(cmd) => {
                let status = match self.state.semaphores.get(&cmd.semaphore) {
                    Some(semaphore) => match semaphore.timeline_signal(cmd.point) {
                        Ok(()) => MagmaStatus::Success,
                        Err(err) => err.into(),
                    },
                    None => MagmaStatus::InvalidArgs,
                };
                if wants_reply {
                    encode_reply(&MagmaProtocol::SemaphoreTimelineSignalResp(
                        SemaphoreTimelineSignalResp {
                            header: MagmaCommandHeader::new(
                                MAGMA_OPCODE_RESP_SEMAPHORE_TIMELINE_SIGNAL,
                                std::mem::size_of::<SemaphoreTimelineSignalResp>() as u32,
                            ),
                            status,
                            _padding: 0,
                        },
                    ))
                } else if status == MagmaStatus::Success {
                    Ok(None)
                } else {
                    Err(RutabagaError::InvalidResourceId)
                }
            }
            MagmaProtocol::SemaphoreRelease(cmd) => {
                self.state.semaphores.remove(&cmd.semaphore);
                Ok(None)
            }
            other => {
                warn!("Ignoring unhandled Magma opcode {}", other.header().opcode);
                Ok(None)
            }
        }
    }
}

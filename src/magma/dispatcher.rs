// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::sync::Arc;

use log::warn;

use crate::magma::device_state::MagmaDeviceState;
use crate::rutabaga_gralloc::DrmFormat;
use crate::rutabaga_gralloc::ImageAllocationInfo;
use crate::rutabaga_gralloc::RutabagaGrallocFlags;
use crate::rutabaga_utils::RutabagaError;
use crate::rutabaga_utils::RutabagaResult;
use crate::rutabaga_utils::RUTABAGA_MAP_CACHE_CACHED;
use crate::rutabaga_utils::RUTABAGA_MAP_CACHE_MASK;
use crate::rutabaga_utils::RUTABAGA_MAP_CACHE_UNCACHED;
use crate::rutabaga_utils::RUTABAGA_MAP_CACHE_WC;
use magma_gpu::magma::decoder::decode_extensible_struct;
use magma_gpu::magma::encoder::Encoder;
use magma_gpu::magma::protocol::AddressSpaceGetPropertiesResp;
use magma_gpu::magma::protocol::AddressSpaceMapBufferResp;
use magma_gpu::magma::protocol::AddressSpaceUnmapBufferResp;
use magma_gpu::magma::protocol::DeviceCreateAddressSpaceResp;
use magma_gpu::magma::protocol::DeviceCreateBuffer;
use magma_gpu::magma::protocol::DeviceCreateBufferResp;
use magma_gpu::magma::protocol::DeviceCreateQueueResp;
use magma_gpu::magma::protocol::DeviceCreateSemaphoreResp;
use magma_gpu::magma::protocol::DeviceGetMemoryBudgetResp;
use magma_gpu::magma::protocol::MagmaAddressSpaceProperties;
use magma_gpu::magma::protocol::MagmaBufferFlag;
use magma_gpu::magma::protocol::MagmaCacheMode;
use magma_gpu::magma::protocol::MagmaCommandHeader;
use magma_gpu::magma::protocol::MagmaCreateBufferInfo;
use magma_gpu::magma::protocol::MagmaDedicatedCreateInfo;
use magma_gpu::magma::protocol::MagmaDedicatedLayoutInfo;
use magma_gpu::magma::protocol::MagmaDedicatedUsageFlags;
use magma_gpu::magma::protocol::MagmaExtensibleCommand;
use magma_gpu::magma::protocol::MagmaExtensibleStruct;
use magma_gpu::magma::protocol::MagmaHeapBudget;
use magma_gpu::magma::protocol::MagmaProtocol;
use magma_gpu::magma::protocol::MagmaStatus;
use magma_gpu::magma::protocol::MagmaStructureTypeHeader;
use magma_gpu::magma::protocol::MagmaSubmitAddressSpaceInfo;
use magma_gpu::magma::protocol::MagmaSubmitUnmapBufferInfo;
use magma_gpu::magma::protocol::MagmaVirtioSeqnoInfo;
use magma_gpu::magma::protocol::MagmaWireSubmitBufferInfo;
use magma_gpu::magma::protocol::MagmaWireSubmitMapBufferInfo;
use magma_gpu::magma::protocol::PhysicalDeviceCreateDeviceResp;
use magma_gpu::magma::protocol::QueueCheckStatusResp;
use magma_gpu::magma::protocol::QueueSubmit;
use magma_gpu::magma::protocol::QueueSubmitResp;
use magma_gpu::magma::protocol::SemaphoreResetResp;
use magma_gpu::magma::protocol::SemaphoreSignalResp;
use magma_gpu::magma::protocol::SemaphoreTimelineSignalResp;
use magma_gpu::magma::protocol::MAGMA_OPCODE_RESP_ADDRESS_SPACE_GET_PROPERTIES;
use magma_gpu::magma::protocol::MAGMA_OPCODE_RESP_ADDRESS_SPACE_MAP_BUFFER;
use magma_gpu::magma::protocol::MAGMA_OPCODE_RESP_ADDRESS_SPACE_UNMAP_BUFFER;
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
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_CREATE_BUFFER_INFO;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_DEDICATED_LAYOUT_INFO;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_SUBMIT_ADDRESS_SPACE_INFO;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_SUBMIT_BUFFER_INFO;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_SUBMIT_MAP_BUFFER_INFO;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_SUBMIT_SYNC_INFO;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_SUBMIT_UNMAP_BUFFER_INFO;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_VIRTIO_SEQNO_INFO;
use magma_gpu::magma::ring::RingSeqno;
use magma_gpu::magma::Buffer;
use magma_gpu::magma::MagmaImportBufferInfo;
use magma_gpu::magma::MagmaSubmitBufferInfo;
use magma_gpu::magma::MagmaSubmitInfo;
use magma_gpu::magma::MagmaSubmitMapBufferInfo;
use magma_gpu::magma::MagmaSubmitSyncInfo;
use magma_gpu::util::Error as MagmaGpuError;
use magma_gpu::util::Reader;

enum WireSubmitExt {
    AddressSpace(MagmaSubmitAddressSpaceInfo),
    Buffer(MagmaWireSubmitBufferInfo),
    MapBuffer(MagmaWireSubmitMapBufferInfo),
    UnmapBuffer(MagmaSubmitUnmapBufferInfo),
}

enum HostSubmitExt {
    AddressSpace(MagmaSubmitAddressSpaceInfo),
    Buffer(MagmaSubmitBufferInfo),
    MapBuffer(MagmaSubmitMapBufferInfo),
    UnmapBuffer(MagmaSubmitUnmapBufferInfo),
}

impl HostSubmitExt {
    fn header_ptr(&self) -> u64 {
        match self {
            HostSubmitExt::AddressSpace(info) => &info.header as *const _ as u64,
            HostSubmitExt::Buffer(info) => &info.header as *const _ as u64,
            HostSubmitExt::MapBuffer(info) => &info.header as *const _ as u64,
            HostSubmitExt::UnmapBuffer(info) => &info.header as *const _ as u64,
        }
    }

    fn set_p_next(&mut self, p_next: u64) {
        match self {
            HostSubmitExt::AddressSpace(info) => info.header.p_next = p_next,
            HostSubmitExt::Buffer(info) => info.header.p_next = p_next,
            HostSubmitExt::MapBuffer(info) => info.header.p_next = p_next,
            HostSubmitExt::UnmapBuffer(info) => info.header.p_next = p_next,
        }
    }
}

fn decode_submit_extensions(
    reader: &mut Reader,
    mut next_ptr: u64,
) -> RutabagaResult<Vec<WireSubmitExt>> {
    let mut wire_exts = Vec::new();
    while next_ptr != 0 {
        let hdr = reader
            .peek_obj::<MagmaStructureTypeHeader>()
            .map_err(|_| RutabagaError::InvalidCommandBuffer)?;
        match hdr.stype {
            MAGMA_STRUCTURE_TYPE_SUBMIT_ADDRESS_SPACE_INFO => {
                let mut ext: MagmaSubmitAddressSpaceInfo = reader
                    .read_try_obj()
                    .map_err(|_| RutabagaError::InvalidCommandBuffer)?;
                next_ptr = ext.header.p_next;
                ext.header.p_next = 0;
                wire_exts.push(WireSubmitExt::AddressSpace(ext));
            }
            MAGMA_STRUCTURE_TYPE_SUBMIT_BUFFER_INFO => {
                let ext: MagmaWireSubmitBufferInfo = reader
                    .read_try_obj()
                    .map_err(|_| RutabagaError::InvalidCommandBuffer)?;
                next_ptr = ext.header.p_next;
                wire_exts.push(WireSubmitExt::Buffer(ext));
            }
            MAGMA_STRUCTURE_TYPE_SUBMIT_MAP_BUFFER_INFO => {
                let ext: MagmaWireSubmitMapBufferInfo = reader
                    .read_try_obj()
                    .map_err(|_| RutabagaError::InvalidCommandBuffer)?;
                next_ptr = ext.header.p_next;
                wire_exts.push(WireSubmitExt::MapBuffer(ext));
            }
            MAGMA_STRUCTURE_TYPE_SUBMIT_UNMAP_BUFFER_INFO => {
                let mut ext: MagmaSubmitUnmapBufferInfo = reader
                    .read_try_obj()
                    .map_err(|_| RutabagaError::InvalidCommandBuffer)?;
                next_ptr = ext.header.p_next;
                ext.header.p_next = 0;
                wire_exts.push(WireSubmitExt::UnmapBuffer(ext));
            }
            _ => return Err(RutabagaError::InvalidCommandBuffer),
        }
    }
    Ok(wire_exts)
}

fn decode_create_buffer_extensions(
    reader: &mut Reader,
    mut next_ptr: u64,
) -> RutabagaResult<Option<MagmaDedicatedCreateInfo>> {
    let mut dedicated = None;
    while next_ptr != 0 {
        let ext = decode_extensible_struct(reader).ok_or(RutabagaError::InvalidCommandBuffer)?;
        match ext {
            MagmaExtensibleStruct::DedicatedCreateInfo(mut info) => {
                next_ptr = info.header.p_next;
                info.header.p_next = 0;
                if dedicated.is_some() {
                    return Err(RutabagaError::InvalidCommandBuffer);
                }
                dedicated = Some(info);
            }
            _ => return Err(RutabagaError::InvalidCommandBuffer),
        }
    }
    Ok(dedicated)
}

fn dedicated_usage_to_gralloc_flags(usage: MagmaDedicatedUsageFlags) -> RutabagaGrallocFlags {
    RutabagaGrallocFlags::empty()
        .use_scanout(usage.contains(MagmaDedicatedUsageFlags::Scanout))
        .use_rendering(usage.contains(MagmaDedicatedUsageFlags::Render))
        .use_texturing(usage.contains(MagmaDedicatedUsageFlags::Sampled))
        .use_linear(usage.contains(MagmaDedicatedUsageFlags::Linear))
        .use_sw_read(usage.contains(MagmaDedicatedUsageFlags::CpuRead))
        .use_sw_write(usage.contains(MagmaDedicatedUsageFlags::CpuWrite))
        .use_protected(usage.contains(MagmaDedicatedUsageFlags::Protected))
}

fn gralloc_error_to_magma_status(err: RutabagaError) -> MagmaStatus {
    match err {
        RutabagaError::InvalidGrallocDimensions
        | RutabagaError::InvalidGrallocDrmFormat
        | RutabagaError::InvalidGrallocNumberOfPlanes => MagmaStatus::InvalidArgs,
        RutabagaError::InvalidGrallocBackend
        | RutabagaError::InvalidGrallocGpuType
        | RutabagaError::MagmaGpuError(MagmaGpuError::Unsupported) => MagmaStatus::Unimplemented,
        _ => MagmaStatus::InternalError,
    }
}

pub enum DispatchReply {
    Message(MagmaProtocol),
    Encoded(Vec<u8>),
}

pub enum DispatchOutcome {
    /// Cross-ring dependency is unmet; caller should park without executing or advancing seqno.
    Blocked(RingSeqno),
    /// Command finished executing; optionally produced a response for the reply buffer.
    Completed(Option<DispatchReply>),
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
    ) -> RutabagaResult<Option<DispatchReply>> {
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
                    Ok(Some(DispatchReply::Message(
                        MagmaProtocol::PhysicalDeviceCreateDeviceResp(
                            PhysicalDeviceCreateDeviceResp {
                                header: MagmaCommandHeader::new(
                                    MAGMA_OPCODE_RESP_PHYSICAL_DEVICE_CREATE_DEVICE,
                                    std::mem::size_of::<PhysicalDeviceCreateDeviceResp>() as u32,
                                ),
                                status,
                                _padding: 0,
                            },
                        ),
                    )))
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
                Ok(Some(DispatchReply::Message(
                    MagmaProtocol::DeviceGetMemoryBudgetResp(DeviceGetMemoryBudgetResp {
                        header: MagmaCommandHeader::new(
                            MAGMA_OPCODE_RESP_DEVICE_GET_MEMORY_BUDGET,
                            std::mem::size_of::<DeviceGetMemoryBudgetResp>() as u32,
                        ),
                        status,
                        _pad0: 0,
                        budget,
                    }),
                )))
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
                    Ok(Some(DispatchReply::Message(
                        MagmaProtocol::DeviceCreateAddressSpaceResp(DeviceCreateAddressSpaceResp {
                            header: MagmaCommandHeader::new(
                                MAGMA_OPCODE_RESP_DEVICE_CREATE_ADDRESS_SPACE,
                                std::mem::size_of::<DeviceCreateAddressSpaceResp>() as u32,
                            ),
                            status,
                            _padding: 0,
                        }),
                    )))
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
                Ok(Some(DispatchReply::Message(
                    MagmaProtocol::AddressSpaceGetPropertiesResp(AddressSpaceGetPropertiesResp {
                        header: MagmaCommandHeader::new(
                            MAGMA_OPCODE_RESP_ADDRESS_SPACE_GET_PROPERTIES,
                            std::mem::size_of::<AddressSpaceGetPropertiesResp>() as u32,
                        ),
                        status,
                        _pad0: 0,
                        properties,
                    }),
                )))
            }
            MagmaProtocol::AddressSpaceMapBuffer(cmd) => {
                let status = match (
                    self.state.address_spaces.get(&cmd.address_space),
                    self.state.buffers.get(&cmd.buffer),
                ) {
                    (Some(addr_space), Some(buffer)) => match addr_space.map_buffer_gpu(
                        &buffer,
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
                    Ok(Some(DispatchReply::Message(
                        MagmaProtocol::AddressSpaceMapBufferResp(AddressSpaceMapBufferResp {
                            header: MagmaCommandHeader::new(
                                MAGMA_OPCODE_RESP_ADDRESS_SPACE_MAP_BUFFER,
                                std::mem::size_of::<AddressSpaceMapBufferResp>() as u32,
                            ),
                            status,
                            _padding: 0,
                        }),
                    )))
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
                    Ok(Some(DispatchReply::Message(
                        MagmaProtocol::AddressSpaceUnmapBufferResp(AddressSpaceUnmapBufferResp {
                            header: MagmaCommandHeader::new(
                                MAGMA_OPCODE_RESP_ADDRESS_SPACE_UNMAP_BUFFER,
                                std::mem::size_of::<AddressSpaceUnmapBufferResp>() as u32,
                            ),
                            status,
                            _padding: 0,
                        }),
                    )))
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
                    Ok(Some(DispatchReply::Message(
                        MagmaProtocol::DeviceCreateQueueResp(DeviceCreateQueueResp {
                            header: MagmaCommandHeader::new(
                                MAGMA_OPCODE_RESP_DEVICE_CREATE_QUEUE,
                                std::mem::size_of::<DeviceCreateQueueResp>() as u32,
                            ),
                            status,
                            _padding: 0,
                        }),
                    )))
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
                Ok(Some(DispatchReply::Message(
                    MagmaProtocol::QueueCheckStatusResp(QueueCheckStatusResp {
                        header: MagmaCommandHeader::new(
                            MAGMA_OPCODE_RESP_QUEUE_CHECK_STATUS,
                            std::mem::size_of::<QueueCheckStatusResp>() as u32,
                        ),
                        status,
                        _padding: 0,
                    }),
                )))
            }
            MagmaProtocol::DeviceCreateBuffer(cmd) => {
                let dedicated = decode_create_buffer_extensions(reader, cmd.info.header.p_next)?;
                if let Some(dedicated) = dedicated {
                    let reply = self.handle_device_create_dedicated_buffer(&cmd, dedicated)?;
                    return Ok(wants_reply.then_some(reply));
                }
                let mut info = cmd.info;
                info.header.p_next = 0;
                let status = match self.state.get_device() {
                    Some(dev) => match dev.create_buffer(&info) {
                        Ok(buffer) => {
                            self.state.buffers.insert(cmd.buffer_out, buffer);
                            MagmaStatus::Success
                        }
                        Err(err) => err.into(),
                    },
                    None => MagmaStatus::InvalidArgs,
                };
                if wants_reply {
                    Ok(Some(DispatchReply::Message(
                        MagmaProtocol::DeviceCreateBufferResp(DeviceCreateBufferResp {
                            header: MagmaCommandHeader::new(
                                MAGMA_OPCODE_RESP_DEVICE_CREATE_BUFFER,
                                std::mem::size_of::<DeviceCreateBufferResp>() as u32,
                            ),
                            status,
                            _padding: 0,
                        }),
                    )))
                } else {
                    Ok(None)
                }
            }
            MagmaProtocol::AddressSpaceRelease(cmd) => {
                self.state.address_spaces.remove(&cmd.address_space);
                Ok(None)
            }
            MagmaProtocol::BufferRelease(cmd) => {
                self.state.buffers.remove(&cmd.buffer);
                self.state.external_handles.remove(&cmd.buffer);
                Ok(None)
            }
            MagmaProtocol::QueueRelease(cmd) => {
                self.state.queues.remove(&cmd.queue);
                Ok(None)
            }
            MagmaProtocol::QueueSubmit(cmd) => {
                let res = self.handle_queue_submit(cmd, reader);
                if wants_reply {
                    let status = match res {
                        Ok(()) => MagmaStatus::Success,
                        Err(_) => MagmaStatus::InternalError,
                    };
                    Ok(Some(DispatchReply::Message(MagmaProtocol::QueueSubmitResp(
                        QueueSubmitResp {
                            header: MagmaCommandHeader::new(
                                MAGMA_OPCODE_RESP_QUEUE_SUBMIT,
                                std::mem::size_of::<QueueSubmitResp>() as u32,
                            ),
                            status,
                            _padding: 0,
                        },
                    ))))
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
                    Ok(Some(DispatchReply::Message(
                        MagmaProtocol::DeviceCreateSemaphoreResp(DeviceCreateSemaphoreResp {
                            header: MagmaCommandHeader::new(
                                MAGMA_OPCODE_RESP_DEVICE_CREATE_SEMAPHORE,
                                std::mem::size_of::<DeviceCreateSemaphoreResp>() as u32,
                            ),
                            status,
                            _padding: 0,
                        }),
                    )))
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
                    Ok(Some(DispatchReply::Message(
                        MagmaProtocol::SemaphoreSignalResp(SemaphoreSignalResp {
                            header: MagmaCommandHeader::new(
                                MAGMA_OPCODE_RESP_SEMAPHORE_SIGNAL,
                                std::mem::size_of::<SemaphoreSignalResp>() as u32,
                            ),
                            status,
                            _padding: 0,
                        }),
                    )))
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
                    Ok(Some(DispatchReply::Message(
                        MagmaProtocol::SemaphoreResetResp(SemaphoreResetResp {
                            header: MagmaCommandHeader::new(
                                MAGMA_OPCODE_RESP_SEMAPHORE_RESET,
                                std::mem::size_of::<SemaphoreResetResp>() as u32,
                            ),
                            status,
                            _padding: 0,
                        }),
                    )))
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
                    Ok(Some(DispatchReply::Message(
                        MagmaProtocol::SemaphoreTimelineSignalResp(SemaphoreTimelineSignalResp {
                            header: MagmaCommandHeader::new(
                                MAGMA_OPCODE_RESP_SEMAPHORE_TIMELINE_SIGNAL,
                                std::mem::size_of::<SemaphoreTimelineSignalResp>() as u32,
                            ),
                            status,
                            _padding: 0,
                        }),
                    )))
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

    fn handle_device_create_dedicated_buffer(
        &self,
        cmd: &DeviceCreateBuffer,
        dedicated: MagmaDedicatedCreateInfo,
    ) -> RutabagaResult<DispatchReply> {
        let error_reply = |status: MagmaStatus| {
            Ok(DispatchReply::Message(
                MagmaProtocol::DeviceCreateBufferResp(DeviceCreateBufferResp {
                    header: MagmaCommandHeader::new(
                        MAGMA_OPCODE_RESP_DEVICE_CREATE_BUFFER,
                        std::mem::size_of::<DeviceCreateBufferResp>() as u32,
                    ),
                    status,
                    _padding: 0,
                }),
            ))
        };

        if dedicated.width == 0
            || dedicated.height == 0
            || dedicated.layers == 0
            || dedicated.drm_format == 0
            || (dedicated.usage.bits() & !MagmaDedicatedUsageFlags::all().bits()) != 0
        {
            return error_reply(MagmaStatus::InvalidArgs);
        }
        if dedicated.layers > 1 {
            return error_reply(MagmaStatus::Unimplemented);
        }

        let Some(dev) = self.state.get_device() else {
            return error_reply(MagmaStatus::InvalidArgs);
        };
        let Some(gralloc) = self.state.gralloc.as_ref() else {
            return error_reply(MagmaStatus::Unimplemented);
        };

        let alloc_info = ImageAllocationInfo {
            width: dedicated.width,
            height: dedicated.height,
            drm_format: DrmFormat(dedicated.drm_format),
            flags: dedicated_usage_to_gralloc_flags(dedicated.usage),
        };

        let (reqs, rutabaga_handle) = match gralloc.lock().unwrap().allocate_image(alloc_info) {
            Ok(allocated) => allocated,
            Err(err) => return error_reply(gralloc_error_to_magma_status(err)),
        };

        let dmabuf_handle = match rutabaga_handle.try_clone_magma_handle() {
            Ok(handle) => handle,
            Err(err) => return error_reply(gralloc_error_to_magma_status(err)),
        };

        let cpu_accessible = !dedicated
            .usage
            .contains(MagmaDedicatedUsageFlags::Protected)
            && dedicated.usage.intersects(
                MagmaDedicatedUsageFlags::CpuRead
                    | MagmaDedicatedUsageFlags::CpuWrite
                    | MagmaDedicatedUsageFlags::Linear,
            );
        let cache_mode = if cpu_accessible {
            match reqs.map_info & RUTABAGA_MAP_CACHE_MASK {
                RUTABAGA_MAP_CACHE_CACHED => {
                    if dev.supports_cache_mode(MagmaCacheMode::WriteBackCoherent) {
                        MagmaCacheMode::WriteBackCoherent
                    } else if dev.supports_cache_mode(MagmaCacheMode::WriteBack) {
                        MagmaCacheMode::WriteBack
                    } else {
                        MagmaCacheMode::empty()
                    }
                }
                RUTABAGA_MAP_CACHE_WC => {
                    if dev.supports_cache_mode(MagmaCacheMode::WriteCombining) {
                        MagmaCacheMode::WriteCombining
                    } else {
                        MagmaCacheMode::empty()
                    }
                }
                RUTABAGA_MAP_CACHE_UNCACHED => {
                    if dev.supports_cache_mode(MagmaCacheMode::Uncached) {
                        MagmaCacheMode::Uncached
                    } else {
                        MagmaCacheMode::empty()
                    }
                }
                _ => MagmaCacheMode::empty(),
            }
        } else {
            MagmaCacheMode::empty()
        };

        let mut flags = MagmaBufferFlag::External;
        if dedicated
            .usage
            .contains(MagmaDedicatedUsageFlags::Protected)
            || cmd.info.flags.contains(MagmaBufferFlag::Protected)
        {
            flags |= MagmaBufferFlag::Protected;
        }

        let import_create_info = MagmaCreateBufferInfo {
            header: MagmaStructureTypeHeader {
                stype: MAGMA_STRUCTURE_TYPE_CREATE_BUFFER_INFO,
                size: std::mem::size_of::<MagmaCreateBufferInfo>() as u32,
                p_next: 0,
            },
            size: reqs.size,
            alignment: cmd.info.alignment,
            heap_mask: 0,
            cache_mode,
            flags,
            vendor_flags: cmd.info.vendor_flags,
            _padding: 0,
        };

        let buffer = match dev.import(MagmaImportBufferInfo {
            handle: dmabuf_handle,
            create_info: import_create_info,
        }) {
            Ok(buffer) => buffer,
            Err(err) => return error_reply(err.into()),
        };

        self.state.buffers.insert(cmd.buffer_out, buffer);
        self.state
            .external_handles
            .insert(cmd.buffer_out, rutabaga_handle);

        let num_planes = reqs
            .strides
            .iter()
            .take_while(|&&stride| stride != 0)
            .count()
            .max(1) as u32;

        let mut resp = DeviceCreateBufferResp {
            header: MagmaCommandHeader::new(
                MAGMA_OPCODE_RESP_DEVICE_CREATE_BUFFER,
                std::mem::size_of::<DeviceCreateBufferResp>() as u32,
            ),
            status: MagmaStatus::Success,
            _padding: 0,
        };
        let mut layout = MagmaDedicatedLayoutInfo {
            header: MagmaStructureTypeHeader {
                stype: MAGMA_STRUCTURE_TYPE_DEDICATED_LAYOUT_INFO,
                size: std::mem::size_of::<MagmaDedicatedLayoutInfo>() as u32,
                p_next: 0,
            },
            size: reqs.size,
            modifier: reqs.modifier,
            num_planes,
            cache_mode,
            strides: reqs.strides,
            offsets: reqs.offsets,
        };
        // SAFETY: `layout` remains alive and unmoved until `encode_resp_device_create_buffer` completes.
        unsafe {
            resp.push_next(&mut layout);
        }

        let mut reply_buf = Vec::with_capacity(
            std::mem::size_of::<DeviceCreateBufferResp>()
                + std::mem::size_of::<MagmaDedicatedLayoutInfo>(),
        );
        let mut encoder = Encoder::new(&mut reply_buf);
        encoder
            .encode_resp_device_create_buffer(&resp)
            .map_err(|_| RutabagaError::InvalidCommandBuffer)?;
        let _ = &layout;

        Ok(DispatchReply::Encoded(reply_buf))
    }

    fn handle_queue_submit(&self, cmd: QueueSubmit, reader: &mut Reader) -> RutabagaResult<()> {
        let wire_exts = decode_submit_extensions(reader, cmd.submit_info.header.p_next)?;

        let queue_id = if cmd.queue != 0 {
            cmd.queue
        } else {
            self.default_queue_id
        };
        let queue = self
            .state
            .queues
            .get(&queue_id)
            .ok_or(RutabagaError::InvalidResourceId)?;

        let mut host_exts = Vec::with_capacity(wire_exts.len());
        let mut kept_buffers: Vec<Arc<Buffer>> = Vec::new();

        for wire_ext in wire_exts {
            match wire_ext {
                WireSubmitExt::AddressSpace(ext) => {
                    host_exts.push(HostSubmitExt::AddressSpace(ext));
                }
                WireSubmitExt::Buffer(ext) => {
                    let buffer = self
                        .state
                        .buffers
                        .get(&ext.command_buffer)
                        .ok_or(RutabagaError::InvalidResourceId)?;
                    let command_buffer = Arc::as_ptr(&buffer) as *mut Buffer;
                    kept_buffers.push(buffer);
                    host_exts.push(HostSubmitExt::Buffer(MagmaSubmitBufferInfo {
                        header: MagmaStructureTypeHeader {
                            stype: ext.header.stype,
                            size: std::mem::size_of::<MagmaSubmitBufferInfo>() as u32,
                            p_next: 0,
                        },
                        command_buffer,
                        start_offset: ext.start_offset,
                        length: ext.length,
                    }));
                }
                WireSubmitExt::MapBuffer(ext) => {
                    let buffer = self
                        .state
                        .buffers
                        .get(&ext.buffer)
                        .ok_or(RutabagaError::InvalidResourceId)?;
                    let buffer_ptr = Arc::as_ptr(&buffer) as *mut Buffer;
                    kept_buffers.push(buffer);
                    host_exts.push(HostSubmitExt::MapBuffer(MagmaSubmitMapBufferInfo {
                        header: MagmaStructureTypeHeader {
                            stype: ext.header.stype,
                            size: std::mem::size_of::<MagmaSubmitMapBufferInfo>() as u32,
                            p_next: 0,
                        },
                        buffer: buffer_ptr,
                        buffer_offset: ext.buffer_offset,
                        gpu_va: ext.gpu_va,
                        size: ext.size,
                        flags: ext.flags,
                    }));
                }
                WireSubmitExt::UnmapBuffer(ext) => {
                    host_exts.push(HostSubmitExt::UnmapBuffer(ext));
                }
            }
        }

        for i in (0..host_exts.len()).rev() {
            let next = if i + 1 < host_exts.len() {
                host_exts[i + 1].header_ptr()
            } else {
                0
            };
            host_exts[i].set_p_next(next);
        }

        let mut submit_info = MagmaSubmitInfo {
            header: MagmaStructureTypeHeader {
                stype: cmd.submit_info.header.stype,
                size: std::mem::size_of::<MagmaSubmitInfo>() as u32,
                p_next: host_exts.first().map_or(0, |ext| ext.header_ptr()),
            },
            flags: cmd.submit_info.flags,
            sync_info: Default::default(),
        };

        let wire_sync = &cmd.submit_info.sync_info;
        if wire_sync.header.stype == MAGMA_STRUCTURE_TYPE_SUBMIT_SYNC_INFO {
            let wait_semaphores = self
                .state
                .semaphores
                .get_many(&wire_sync.wait_semaphores)
                .into_iter()
                .map(|opt| opt.map(|sem| sem.as_ref().clone()))
                .collect();
            let signal_semaphores = self
                .state
                .semaphores
                .get_many(&wire_sync.signal_semaphores)
                .into_iter()
                .map(|opt| opt.map(|sem| sem.as_ref().clone()))
                .collect();
            let host_sync_info = MagmaSubmitSyncInfo {
                header: MagmaStructureTypeHeader {
                    stype: wire_sync.header.stype,
                    size: std::mem::size_of::<MagmaSubmitSyncInfo>() as u32,
                    p_next: 0,
                },
                num_wait_semaphores: wire_sync.num_wait_semaphores,
                num_signal_semaphores: wire_sync.num_signal_semaphores,
                wait_semaphores,
                signal_semaphores,
                wait_points: wire_sync.wait_points.clone(),
                signal_points: wire_sync.signal_points.clone(),
            };
            submit_info.set_sync_info(host_sync_info);
        }

        queue
            .submit_command(&submit_info)
            .map_err(|_| RutabagaError::InvalidCommandBuffer)?;
        let _ = (&host_exts, &kept_buffers);

        Ok(())
    }
}

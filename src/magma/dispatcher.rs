// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::sync::Arc;

use crate::magma::device_state::MagmaDeviceState;
use crate::rutabaga_utils::RutabagaError;
use crate::rutabaga_utils::RutabagaResult;
use magma_gpu::magma::protocol::MagmaProtocol;
use magma_gpu::magma::protocol::MagmaStructureTypeHeader;
use magma_gpu::magma::protocol::MagmaSubmitAddressSpaceInfo;
use magma_gpu::magma::protocol::MagmaSubmitUnmapBufferInfo;
use magma_gpu::magma::protocol::MagmaVirtioSeqnoInfo;
use magma_gpu::magma::protocol::MagmaWireSubmitBufferInfo;
use magma_gpu::magma::protocol::MagmaWireSubmitMapBufferInfo;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_SUBMIT_ADDRESS_SPACE_INFO;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_SUBMIT_BUFFER_INFO;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_SUBMIT_MAP_BUFFER_INFO;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_SUBMIT_SYNC_INFO;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_SUBMIT_UNMAP_BUFFER_INFO;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_VIRTIO_SEQNO_INFO;
use magma_gpu::magma::ring::RingSeqno;
use magma_gpu::magma::Buffer;
use magma_gpu::magma::MagmaSubmitBufferInfo;
use magma_gpu::magma::MagmaSubmitInfo;
use magma_gpu::magma::MagmaSubmitMapBufferInfo;
use magma_gpu::magma::MagmaSubmitSyncInfo;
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

    /// Returns `Ok(Some(dep))` if a cross-ring dependency is unmet, leaving the command
    /// unexecuted so the caller can park without blocking a worker.
    pub fn dispatch(
        &self,
        msg: MagmaProtocol,
        reader: &mut Reader,
    ) -> RutabagaResult<Option<RingSeqno>> {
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
                        return Ok(Some(dep));
                    }
                }
                _ => return Err(RutabagaError::InvalidCommandBuffer),
            }
        }
        self.dispatch_command(msg, reader)?;
        Ok(None)
    }

    fn dispatch_command(&self, msg: MagmaProtocol, reader: &mut Reader) -> RutabagaResult<()> {
        match msg {
            MagmaProtocol::PhysicalDeviceCreateDevice(cmd) => {
                let pdev_idx = cmd.physical_device as usize;

                if pdev_idx >= self.state.physical_devices.len() {
                    return Err(RutabagaError::InvalidResourceId);
                }
                let pdev = &self.state.physical_devices[pdev_idx];
                let dev = pdev
                    .create_device()
                    .map_err(|_| RutabagaError::InvalidResourceId)?;
                self.state.set_device(dev);
                Ok(())
            }
            MagmaProtocol::DeviceCreateAddressSpace(cmd) => {
                let dev = self
                    .state
                    .get_device()
                    .ok_or(RutabagaError::InvalidResourceId)?;
                let addr_space = dev
                    .create_address_space()
                    .map_err(|_| RutabagaError::InvalidResourceId)?;
                self.state
                    .address_spaces
                    .insert(cmd.address_space, addr_space);
                Ok(())
            }
            MagmaProtocol::AddressSpaceMapBuffer(cmd) => {
                let addr_space = self
                    .state
                    .address_spaces
                    .get(&cmd.address_space)
                    .ok_or(RutabagaError::InvalidResourceId)?;
                let buffer = self
                    .state
                    .buffers
                    .get(&cmd.buffer)
                    .ok_or(RutabagaError::InvalidResourceId)?;
                addr_space
                    .map_buffer_gpu(&buffer, cmd.buffer_offset, cmd.gpu_va, cmd.size, cmd.flags)
                    .map_err(|_| RutabagaError::InvalidResourceId)?;
                Ok(())
            }
            MagmaProtocol::AddressSpaceUnmapBuffer(cmd) => {
                let addr_space = self
                    .state
                    .address_spaces
                    .get(&cmd.address_space)
                    .ok_or(RutabagaError::InvalidResourceId)?;
                addr_space
                    .unmap_buffer_gpu(cmd.gpu_va, cmd.size)
                    .map_err(|_| RutabagaError::InvalidResourceId)?;
                Ok(())
            }
            MagmaProtocol::DeviceCreateQueue(cmd) => {
                let dev = self
                    .state
                    .get_device()
                    .ok_or(RutabagaError::InvalidResourceId)?;
                let addr_space = self
                    .state
                    .address_spaces
                    .get(&cmd.address_space)
                    .ok_or(RutabagaError::InvalidResourceId)?;
                let queue = dev
                    .create_queue(&addr_space, &cmd.info)
                    .map_err(|_| RutabagaError::InvalidResourceId)?;
                self.state.queues.insert(cmd.queue, queue);
                Ok(())
            }
            MagmaProtocol::DeviceCreateBuffer(cmd) => {
                let dev = self
                    .state
                    .get_device()
                    .ok_or(RutabagaError::InvalidResourceId)?;
                let info = cmd.info;
                let buffer = dev
                    .create_buffer(&info)
                    .map_err(|_| RutabagaError::InvalidResourceId)?;
                self.state.buffers.insert(cmd.buffer_out, buffer);
                Ok(())
            }
            MagmaProtocol::BufferRelease(cmd) => {
                self.state.buffers.remove(&cmd.buffer);
                Ok(())
            }
            MagmaProtocol::QueueSubmit(cmd) => {
                let mut next_ptr = cmd.submit_info.header.p_next;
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
            MagmaProtocol::DeviceCreateSemaphore(cmd) => {
                let dev = self
                    .state
                    .get_device()
                    .ok_or(RutabagaError::InvalidResourceId)?;
                let info = cmd.info;
                let semaphore = dev
                    .create_semaphore(&info)
                    .map_err(|_| RutabagaError::InvalidResourceId)?;
                self.state.semaphores.insert(cmd.semaphore, semaphore);
                Ok(())
            }

            MagmaProtocol::SemaphoreSignal(cmd) => {
                let semaphore = self
                    .state
                    .semaphores
                    .get(&cmd.semaphore)
                    .ok_or(RutabagaError::InvalidResourceId)?;
                semaphore
                    .signal()
                    .map_err(|_| RutabagaError::InvalidResourceId)?;
                Ok(())
            }
            MagmaProtocol::SemaphoreReset(cmd) => {
                let semaphore = self
                    .state
                    .semaphores
                    .get(&cmd.semaphore)
                    .ok_or(RutabagaError::InvalidResourceId)?;
                semaphore
                    .reset()
                    .map_err(|_| RutabagaError::InvalidResourceId)?;
                Ok(())
            }
            MagmaProtocol::SemaphoreTimelineSignal(cmd) => {
                let semaphore = self
                    .state
                    .semaphores
                    .get(&cmd.semaphore)
                    .ok_or(RutabagaError::InvalidResourceId)?;
                semaphore
                    .timeline_signal(cmd.point)
                    .map_err(|_| RutabagaError::InvalidResourceId)?;
                Ok(())
            }
            MagmaProtocol::SemaphoreRelease(cmd) => {
                self.state.semaphores.remove(&cmd.semaphore);
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

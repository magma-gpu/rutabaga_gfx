// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::sync::Arc;

use crate::magma::device_state::HostBuffer;
use crate::magma::device_state::MagmaDeviceState;
use crate::rutabaga_utils::RutabagaError;
use crate::rutabaga_utils::RutabagaResult;
use magma_gpu::magma::protocol::MagmaStructureTypeHeader;
use magma_gpu::magma::protocol::MagmaSubmitAddressSpaceInfo;
use magma_gpu::magma::protocol::MagmaSubmitUnmapBufferInfo;
use magma_gpu::magma::protocol::MagmaWireSubmitBufferInfo;
use magma_gpu::magma::protocol::MagmaWireSubmitMapBufferInfo;
use magma_gpu::magma::protocol::QueueSubmit;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_SUBMIT_ADDRESS_SPACE_INFO;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_SUBMIT_BUFFER_INFO;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_SUBMIT_MAP_BUFFER_INFO;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_SUBMIT_SYNC_INFO;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_SUBMIT_UNMAP_BUFFER_INFO;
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

pub fn handle_queue_submit(
    state: &MagmaDeviceState,
    default_queue_id: u32,
    cmd: QueueSubmit,
    reader: &mut Reader,
) -> RutabagaResult<()> {
    let wire_exts = decode_submit_extensions(reader, cmd.submit_info.header.p_next)?;

    let queue_id = if cmd.queue != 0 {
        cmd.queue
    } else {
        default_queue_id
    };
    let queue = state
        .queues
        .get(&queue_id)
        .ok_or(RutabagaError::InvalidResourceId)?;

    let mut host_exts = Vec::with_capacity(wire_exts.len());
    let mut kept_buffers: Vec<Arc<HostBuffer>> = Vec::new();

    for wire_ext in wire_exts {
        match wire_ext {
            WireSubmitExt::AddressSpace(ext) => {
                host_exts.push(HostSubmitExt::AddressSpace(ext));
            }
            WireSubmitExt::Buffer(ext) => {
                let entry = state
                    .buffers
                    .get(&ext.command_buffer)
                    .ok_or(RutabagaError::InvalidResourceId)?;
                let command_buffer = &entry.buffer as *const Buffer as *mut Buffer;
                kept_buffers.push(entry);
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
                let entry = state
                    .buffers
                    .get(&ext.buffer)
                    .ok_or(RutabagaError::InvalidResourceId)?;
                let buffer_ptr = &entry.buffer as *const Buffer as *mut Buffer;
                kept_buffers.push(entry);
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
        let wait_semaphores = state
            .semaphores
            .get_many(&wire_sync.wait_semaphores)
            .into_iter()
            .map(|opt| opt.map(|sem| sem.as_ref().clone()))
            .collect();
        let signal_semaphores = state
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

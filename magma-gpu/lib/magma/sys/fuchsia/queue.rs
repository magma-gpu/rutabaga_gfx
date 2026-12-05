// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::Mutex;

use crate::magma::defines::MagmaCreateQueueInfo;
use crate::magma::defines::MagmaQueuePriority;
use crate::magma::defines::MagmaSubmitInfo;
use crate::magma::defines::MagmaSubmitPayload;
use crate::magma::defines::MAGMA_TIMEOUT_INFINITE;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::sys::fuchsia::fidl::magma_fidl_primary_create_context2;
use crate::magma::sys::fuchsia::fidl::magma_fidl_primary_destroy_context;
use crate::magma::sys::fuchsia::fidl::magma_fidl_primary_execute_command;
use crate::magma::sys::fuchsia::fidl::zx_object_wait_one;
use crate::magma::sys::fuchsia::fidl::zx_signals_t;
use crate::magma::sys::fuchsia::fidl::MagmaFidlBufferRange;
use crate::magma::sys::fuchsia::fidl::MagmaFidlCommandBuffer;
use crate::magma::sys::fuchsia::fidl::PrimaryConnection;
use crate::magma::sys::fuchsia::fidl::MAGMA_FIDL_PRIORITY_HIGH;
use crate::magma::sys::fuchsia::fidl::MAGMA_FIDL_PRIORITY_LOW;
use crate::magma::sys::fuchsia::fidl::MAGMA_FIDL_PRIORITY_MEDIUM;
use crate::magma::sys::fuchsia::fidl::MAGMA_FIDL_PRIORITY_REALTIME;
use crate::magma::sys::fuchsia::fidl::ZX_CHANNEL_PEER_CLOSED;
use crate::magma::sys::fuchsia::fidl::ZX_OK;
use crate::magma::sys::fuchsia::memory::lookup_mapped_va;
use crate::magma::sys::fuchsia::memory::MappedRange;
use crate::magma::traits::BackendQueue;
use crate::magma::traits::GenericQueue;

pub struct FuchsiaQueue {
    connection: Arc<PrimaryConnection>,
    mappings: Arc<Mutex<BTreeMap<u64, MappedRange>>>,
    context_id: u32,
}

impl FuchsiaQueue {
    pub fn new(
        connection: Arc<PrimaryConnection>,
        mappings: Arc<Mutex<BTreeMap<u64, MappedRange>>>,
        context_id: u32,
        info: &MagmaCreateQueueInfo,
    ) -> Result<Self> {
        let fidl_priority = match info.priority {
            MagmaQueuePriority::Low => MAGMA_FIDL_PRIORITY_LOW,
            MagmaQueuePriority::Medium => MAGMA_FIDL_PRIORITY_MEDIUM,
            MagmaQueuePriority::High => MAGMA_FIDL_PRIORITY_HIGH,
            MagmaQueuePriority::Realtime => MAGMA_FIDL_PRIORITY_REALTIME,
        };
        connection.with_flow_control(0, |ch| unsafe {
            magma_fidl_primary_create_context2(ch, context_id, fidl_priority)
        })?;
        Ok(Self {
            connection,
            mappings,
            context_id,
        })
    }
}

impl Drop for FuchsiaQueue {
    fn drop(&mut self) {
        let _ = self.connection.with_flow_control(0, |ch| unsafe {
            magma_fidl_primary_destroy_context(ch, self.context_id)
        });
    }
}

impl GenericQueue for FuchsiaQueue {
    fn submit_command(&self, submit_info: &MagmaSubmitInfo) -> Result<()> {
        let mut wait_ids: Vec<u64> = Vec::new();
        for sem in submit_info.sync_info.wait_semaphores() {
            if let Some(id) = sem.object_id() {
                wait_ids.push(id);
            }
        }

        let mut signal_ids: Vec<u64> = Vec::new();
        for sem in submit_info.sync_info.signal_semaphores() {
            if let Some(id) = sem.object_id() {
                signal_ids.push(id);
            }
        }

        let mut resources: Vec<MagmaFidlBufferRange> = Vec::new();
        let mut command_buffers: Vec<MagmaFidlCommandBuffer> = Vec::new();

        for payload in submit_info.payloads() {
            match payload {
                MagmaSubmitPayload::MapBuffer(_) | MagmaSubmitPayload::UnmapBuffer(_) => {
                    return Err(Error::Unimplemented);
                }
                MagmaSubmitPayload::AddressSpace(as_info) => {
                    let mapped = lookup_mapped_va(&self.mappings, as_info.command_va)
                        .ok_or(Error::InvalidArgs)?;
                    let start_offset = as_info.command_va - mapped.gpu_va;
                    let resource_index = resources.len() as u32;
                    resources.push(MagmaFidlBufferRange {
                        buffer_id: mapped.buffer_id,
                        offset: mapped.buffer_offset,
                        size: mapped.size,
                    });
                    command_buffers.push(MagmaFidlCommandBuffer {
                        resource_index,
                        _pad: 0,
                        start_offset,
                    });
                }
                MagmaSubmitPayload::Buffer(buf_info) => {
                    let buffer_id = unsafe { buf_info.command_buffer.as_ref() }
                        .and_then(|b| b.inner().object_id())
                        .ok_or(Error::InvalidArgs)?;
                    let resource_index = resources.len() as u32;
                    resources.push(MagmaFidlBufferRange {
                        buffer_id,
                        offset: 0,
                        size: buf_info.start_offset.saturating_add(buf_info.length),
                    });
                    command_buffers.push(MagmaFidlCommandBuffer {
                        resource_index,
                        _pad: 0,
                        start_offset: buf_info.start_offset,
                    });
                }
                MagmaSubmitPayload::Resources(_) => {}
            }
        }

        if command_buffers.is_empty() {
            for sem in submit_info.sync_info.wait_semaphores() {
                sem.wait(MAGMA_TIMEOUT_INFINITE)?;
                let _ = sem.reset();
            }
            for sem in submit_info.sync_info.signal_semaphores() {
                sem.signal()?;
            }
            return Ok(());
        }

        self.connection.with_flow_control(0, |ch| unsafe {
            magma_fidl_primary_execute_command(
                ch,
                self.context_id,
                resources.as_ptr(),
                resources.len() as u32,
                command_buffers.as_ptr(),
                command_buffers.len() as u32,
                wait_ids.as_ptr(),
                wait_ids.len() as u32,
                signal_ids.as_ptr(),
                signal_ids.len() as u32,
                0,
            )
        })
    }

    fn check_status(&self) -> Result<()> {
        let mut observed: zx_signals_t = 0;
        let status = unsafe {
            zx_object_wait_one(
                self.connection.primary_raw(),
                ZX_CHANNEL_PEER_CLOSED,
                0,
                &mut observed,
            )
        };
        if status == ZX_OK && (observed & ZX_CHANNEL_PEER_CLOSED) != 0 {
            return Err(Error::ContextKilled);
        }
        Ok(())
    }
}

impl BackendQueue for FuchsiaQueue {}

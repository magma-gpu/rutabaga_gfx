// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::magma::defines::MagmaSubmitInfo;
use crate::magma::defines::MagmaSubmitPayload;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::sys::linux::kgsl::ioctl;
use crate::magma::traits::BackendAddressSpace;
use crate::magma::traits::BackendPhysicalDevice;
use crate::magma::traits::BackendQueue;
use crate::magma::traits::GenericQueue;

pub struct KgslQueue {
    physical_device: Arc<dyn BackendPhysicalDevice>,
    address_space: Arc<dyn BackendAddressSpace>,
    context_id: AtomicU32,
}

impl KgslQueue {
    pub fn new(
        physical_device: Arc<dyn BackendPhysicalDevice>,
        address_space: Arc<dyn BackendAddressSpace>,
    ) -> Result<KgslQueue> {
        let context_id = ioctl::drawctxt_create(physical_device.as_fd().unwrap())?;
        Ok(KgslQueue {
            physical_device,
            address_space,
            context_id: AtomicU32::new(context_id),
        })
    }

    fn process_map_payloads(&self, submit_info: &MagmaSubmitInfo) -> Result<(bool, bool)> {
        let mut has_exec = false;
        let mut had_map_op = false;
        for payload in submit_info.payloads() {
            match payload {
                MagmaSubmitPayload::AddressSpace(_) | MagmaSubmitPayload::Buffer(_) => {
                    has_exec = true;
                }
                MagmaSubmitPayload::MapBuffer(map_info) => {
                    had_map_op = true;
                    let buffer = map_info.buffer().ok_or(Error::InvalidArgs)?;
                    self.address_space.map_buffer_gpu(
                        buffer.inner(),
                        map_info.buffer_offset,
                        map_info.gpu_va,
                        map_info.size,
                        map_info.flags,
                    )?;
                }
                MagmaSubmitPayload::UnmapBuffer(unmap_info) => {
                    had_map_op = true;
                    self.address_space
                        .unmap_buffer_gpu(unmap_info.gpu_va, unmap_info.size)?;
                }
                _ => return Err(Error::Unimplemented),
            }
        }
        Ok((has_exec, had_map_op))
    }
}

impl Drop for KgslQueue {
    fn drop(&mut self) {
        ioctl::drawctxt_destroy(
            self.physical_device.as_fd().unwrap(),
            self.context_id.load(Ordering::Acquire),
        );
    }
}

impl GenericQueue for KgslQueue {
    fn submit_command(&self, submit_info: &MagmaSubmitInfo) -> Result<()> {
        let (has_exec, had_map_op) = self.process_map_payloads(submit_info)?;
        let has_sync = submit_info.sync_info.num_wait_semaphores > 0
            || submit_info.sync_info.num_signal_semaphores > 0;
        if !has_exec && had_map_op && !has_sync {
            return Ok(());
        }
        ioctl::gpu_command_submit(
            self.physical_device.as_fd().unwrap(),
            &self.context_id,
            submit_info,
        )
    }
}

impl BackendQueue for KgslQueue {}

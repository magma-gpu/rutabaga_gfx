// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::sync::Arc;

use log::error;

use crate::log_status;

use crate::magma::defines::MagmaCreateQueueInfo;
use crate::magma::defines::MagmaQueueFlags;
use crate::magma::defines::MagmaSubmitInfo;
use crate::magma::error::Result;
use crate::magma::sys::linux::bindings::panthor_bindings::drm_panthor_gpu_info;
use crate::magma::sys::linux::panthor::ioctl;
use crate::magma::traits::BackendPhysicalDevice;
use crate::magma::traits::BackendQueue;
use crate::magma::traits::GenericQueue;

pub struct PanthorQueue {
    physical_device: Arc<dyn BackendPhysicalDevice>,
    group_handle: u32,
    vm_id: u32,
    is_bind_queue: bool,
}

impl PanthorQueue {
    pub fn new(
        physical_device: Arc<dyn BackendPhysicalDevice>,
        gpu_info: &drm_panthor_gpu_info,
        vm_id: u32,
        info: &MagmaCreateQueueInfo,
    ) -> Result<PanthorQueue> {
        let is_bind_queue =
            (info.flags & MagmaQueueFlags::SparseBinding.bits()) != 0 || info.queue_family_idx == 1;

        if is_bind_queue {
            return Ok(PanthorQueue {
                physical_device,
                group_handle: 0,
                vm_id,
                is_bind_queue: true,
            });
        }

        let group_handle =
            ioctl::group_create(physical_device.as_fd().unwrap(), gpu_info, vm_id, info)?;

        Ok(PanthorQueue {
            physical_device,
            group_handle,
            vm_id,
            is_bind_queue: false,
        })
    }
}

impl Drop for PanthorQueue {
    fn drop(&mut self) {
        if !self.is_bind_queue && self.group_handle != 0 {
            let result =
                ioctl::group_destroy(self.physical_device.as_fd().unwrap(), self.group_handle);
            log_status!(result);
        }
    }
}

impl GenericQueue for PanthorQueue {
    fn submit_command(&self, submit_info: &MagmaSubmitInfo) -> Result<()> {
        ioctl::queue_submit(
            self.physical_device.as_fd().unwrap(),
            self.is_bind_queue,
            self.vm_id,
            self.group_handle,
            submit_info,
        )
    }

    fn check_status(&self) -> Result<()> {
        let fd = self.physical_device.as_fd().unwrap();
        ioctl::check_queue_status(fd, self.is_bind_queue, self.vm_id, self.group_handle)
    }
}

impl BackendQueue for PanthorQueue {}

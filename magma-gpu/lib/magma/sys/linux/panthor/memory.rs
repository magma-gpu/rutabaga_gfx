// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::sync::Arc;

use log::error;

use crate::log_status;
use crate::util::Handle as MagmaGpuHandle;
use crate::util::MappedRegion;

use crate::magma::defines::resolve_buffer_heaps;
use crate::magma::defines::MagmaCreateBufferInfo;
use crate::magma::defines::MagmaHeap;
use crate::magma::defines::MagmaMappedMemoryRange;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::protocol::MagmaGpuMapFlags;
use crate::magma::sys::linux::panthor::ioctl;
use crate::magma::traits::BackendAddressSpace;
use crate::magma::traits::BackendBuffer;
use crate::magma::traits::BackendPhysicalDevice;
use crate::magma::traits::GenericAddressSpace;
use crate::magma::traits::GenericBuffer;

pub struct PanthorAddressSpace {
    physical_device: Arc<dyn BackendPhysicalDevice>,
    vm_id: u32,
}

pub struct PanthorBuffer {
    physical_device: Arc<dyn BackendPhysicalDevice>,
    gem_handle: u32,
    size: usize,
    map_info: Option<u32>,
}

impl PanthorAddressSpace {
    pub fn new(physical_device: Arc<dyn BackendPhysicalDevice>) -> Result<PanthorAddressSpace> {
        let vm_id = ioctl::vm_create(physical_device.as_fd().unwrap())?;
        Ok(PanthorAddressSpace {
            physical_device,
            vm_id,
        })
    }
}

impl Drop for PanthorAddressSpace {
    fn drop(&mut self) {
        let result = ioctl::vm_destroy(self.physical_device.as_fd().unwrap(), self.vm_id);
        log_status!(result);
    }
}

impl GenericAddressSpace for PanthorAddressSpace {
    fn as_vm_id(&self) -> Option<u32> {
        Some(self.vm_id)
    }

    fn map_buffer_gpu(
        &self,
        buffer: &Arc<dyn BackendBuffer>,
        buffer_offset: u64,
        gpu_va: u64,
        size: u64,
        flags: MagmaGpuMapFlags,
    ) -> Result<()> {
        let fd = self.physical_device.as_fd().unwrap();
        let gem_handle = buffer.as_gem_handle().ok_or(Error::InvalidArgs)?;
        ioctl::vm_map_sync(
            fd,
            self.vm_id,
            gem_handle,
            buffer_offset,
            gpu_va,
            size,
            flags,
        )
    }

    fn unmap_buffer_gpu(&self, gpu_va: u64, size: u64) -> Result<()> {
        let fd = self.physical_device.as_fd().unwrap();
        ioctl::vm_unmap_sync(fd, self.vm_id, gpu_va, size)
    }
}

impl BackendAddressSpace for PanthorAddressSpace {}

impl PanthorBuffer {
    pub fn new(
        physical_device: Arc<dyn BackendPhysicalDevice>,
        create_info: &MagmaCreateBufferInfo,
        mem_heaps: &[MagmaHeap],
    ) -> Result<PanthorBuffer> {
        let _resolved_heaps = resolve_buffer_heaps(mem_heaps, create_info)?;
        let (gem_handle, size) = ioctl::bo_create(
            physical_device.as_fd().unwrap(),
            create_info.size,
            create_info.cache_mode.is_cached(),
        )?;

        Ok(PanthorBuffer {
            physical_device,
            gem_handle,
            size,
            map_info: create_info.cache_mode.map_info(),
        })
    }

    pub fn from_existing(
        physical_device: Arc<dyn BackendPhysicalDevice>,
        gem_handle: u32,
        size: usize,
        map_info: Option<u32>,
    ) -> Result<PanthorBuffer> {
        Ok(PanthorBuffer {
            physical_device,
            gem_handle,
            size,
            map_info,
        })
    }
}

impl Drop for PanthorBuffer {
    fn drop(&mut self) {
        self.physical_device.close(self.gem_handle);
    }
}

impl GenericBuffer for PanthorBuffer {
    fn map(self: Arc<PanthorBuffer>) -> Result<Arc<dyn MappedRegion>> {
        let offset = ioctl::bo_mmap_offset(self.physical_device.as_fd().unwrap(), self.gem_handle)?;
        let mapping = self.physical_device.cpu_map(offset, self.size)?;
        Ok(Arc::new(mapping))
    }

    fn export(&self) -> Result<MagmaGpuHandle> {
        self.physical_device.export(self.gem_handle)
    }

    fn invalidate(&self, _sync_flags: u64, ranges: &[MagmaMappedMemoryRange]) -> Result<()> {
        ioctl::bo_invalidate(
            self.physical_device.as_fd().unwrap(),
            self.gem_handle,
            self.size as u64,
            ranges,
        )
    }

    fn flush(&self, _sync_flags: u64, ranges: &[MagmaMappedMemoryRange]) -> Result<()> {
        ioctl::bo_flush(
            self.physical_device.as_fd().unwrap(),
            self.gem_handle,
            self.size as u64,
            ranges,
        )
    }

    fn as_gem_handle(&self) -> Option<u32> {
        Some(self.gem_handle)
    }

    fn get_map_info(&self) -> Option<u32> {
        self.map_info
    }
}

impl BackendBuffer for PanthorBuffer {}

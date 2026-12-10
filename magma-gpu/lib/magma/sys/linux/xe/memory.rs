// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::sync::Arc;

use crate::log_status;
use crate::util::Handle as MagmaGpuHandle;
use crate::util::MappedRegion;
use log::error;

use crate::magma::defines::MagmaBufferFlag;
use crate::magma::defines::MagmaCreateBufferInfo;
use crate::magma::defines::MagmaHeap;
use crate::magma::defines::MagmaMappedMemoryRange;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::protocol::MagmaGpuMapFlags;
use crate::magma::sys::linux::bindings::xe_bindings::drm_xe_vm_bind_op;
use crate::magma::sys::linux::bindings::xe_bindings::DRM_XE_GEM_CPU_CACHING_WB;
use crate::magma::sys::linux::bindings::xe_bindings::DRM_XE_GEM_CPU_CACHING_WC;
use crate::magma::sys::linux::bindings::xe_bindings::DRM_XE_GEM_CREATE_FLAG_NEEDS_VISIBLE_VRAM;
use crate::magma::sys::linux::bindings::xe_bindings::DRM_XE_GEM_CREATE_FLAG_SCANOUT;
use crate::magma::sys::linux::bindings::xe_bindings::DRM_XE_VM_BIND_OP_MAP;
use crate::magma::sys::linux::bindings::xe_bindings::DRM_XE_VM_BIND_OP_UNMAP;
use crate::magma::sys::linux::bindings::xe_bindings::DRM_XE_VM_CREATE_FLAG_SCRATCH_PAGE;
use crate::magma::sys::linux::xe::ioctl::determine_pat_index;
use crate::magma::sys::linux::xe::ioctl::xe_gem_create;
use crate::magma::sys::linux::xe::ioctl::xe_gem_mmap_offset;
use crate::magma::sys::linux::xe::ioctl::xe_vm_bind;
use crate::magma::sys::linux::xe::ioctl::xe_vm_create;
use crate::magma::sys::linux::xe::ioctl::xe_vm_destroy;
use crate::magma::traits::BackendAddressSpace;
use crate::magma::traits::BackendBuffer;
use crate::magma::traits::BackendPhysicalDevice;
use crate::magma::traits::GenericAddressSpace;
use crate::magma::traits::GenericBuffer;

pub struct XeAddressSpace {
    physical_device: Arc<dyn BackendPhysicalDevice>,
    vm_id: u32,
}

pub struct XeBuffer {
    physical_device: Arc<dyn BackendPhysicalDevice>,
    gem_handle: u32,
    size: usize,
    map_info: Option<u32>,
    pat_index: u16,
}

impl XeAddressSpace {
    pub fn new(
        physical_device: Arc<dyn BackendPhysicalDevice>,
        _priority: i32,
    ) -> Result<XeAddressSpace> {
        let fd = physical_device.as_fd().unwrap();
        let vm_id = xe_vm_create(fd, DRM_XE_VM_CREATE_FLAG_SCRATCH_PAGE)?;

        Ok(XeAddressSpace {
            physical_device,
            vm_id,
        })
    }
}

impl Drop for XeAddressSpace {
    fn drop(&mut self) {
        let result = xe_vm_destroy(self.physical_device.as_fd().unwrap(), self.vm_id);
        log_status!(result);
    }
}

impl GenericAddressSpace for XeAddressSpace {
    fn as_vm_id(&self) -> Option<u32> {
        Some(self.vm_id)
    }

    fn map_buffer_gpu(
        &self,
        buffer: &Arc<dyn BackendBuffer>,
        buffer_offset: u64,
        gpu_va: u64,
        size: u64,
        _flags: MagmaGpuMapFlags,
    ) -> Result<()> {
        let fd = self.physical_device.as_fd().unwrap();
        let gem_handle = buffer.as_gem_handle().ok_or(Error::InvalidArgs)?;
        let mut bind_op = drm_xe_vm_bind_op {
            op: DRM_XE_VM_BIND_OP_MAP,
            flags: 0,
            addr: gpu_va,
            range: size,
            obj: gem_handle,
            pat_index: buffer.pat_index(),
            ..Default::default()
        };
        bind_op.__bindgen_anon_1.obj_offset = buffer_offset;
        xe_vm_bind(fd, self.vm_id, 0, &[bind_op], &[])
    }

    fn unmap_buffer_gpu(&self, gpu_va: u64, size: u64) -> Result<()> {
        let fd = self.physical_device.as_fd().unwrap();
        let bind_op = drm_xe_vm_bind_op {
            op: DRM_XE_VM_BIND_OP_UNMAP,
            flags: 0,
            addr: gpu_va,
            range: size,
            obj: 0,
            ..Default::default()
        };
        xe_vm_bind(fd, self.vm_id, 0, &[bind_op], &[])
    }
}

impl BackendAddressSpace for XeAddressSpace {}

#[derive(Clone, Copy, Debug)]
pub struct XeMemConfig {
    pub ip_ver_major: u16,
    pub ip_ver_minor: u16,
    pub has_vram: bool,
    pub sysmem_instance: u16,
    pub vram_instance: u16,
}

impl XeBuffer {
    pub fn new(
        physical_device: Arc<dyn BackendPhysicalDevice>,
        config: &XeMemConfig,
        create_info: &MagmaCreateBufferInfo,
        mem_heaps: &[MagmaHeap],
    ) -> Result<XeBuffer> {
        let fd = physical_device.as_fd().unwrap();

        let is_scanout = create_info.flags.contains(MagmaBufferFlag::Scanout);
        let is_cached = create_info.cache_mode.is_cached();
        if is_scanout && is_cached {
            return Err(Error::InvalidArgs);
        }

        let mut flags: u32 = 0;
        if is_scanout {
            flags |= DRM_XE_GEM_CREATE_FLAG_SCANOUT;
        }

        let pat_index = determine_pat_index(
            config.ip_ver_major,
            config.ip_ver_minor,
            is_cached,
            is_scanout,
        );
        let cpu_caching = if is_cached {
            DRM_XE_GEM_CPU_CACHING_WB as u16
        } else {
            DRM_XE_GEM_CPU_CACHING_WC as u16
        };
        let map_info = create_info.cache_mode.map_info();

        let mut placement: u32 = 0;
        let mut needs_visible_vram = false;
        for (i, heap) in mem_heaps.iter().enumerate() {
            if (create_info.heap_mask & (1u32 << i)) == 0 {
                continue;
            }
            if !config.has_vram {
                placement |= 1 << config.sysmem_instance;
            } else if heap.is_device_local() {
                placement |= 1 << config.vram_instance;
                if create_info.cache_mode.is_cpu_accessible() {
                    needs_visible_vram = true;
                }
            } else {
                placement |= 1 << config.sysmem_instance;
            }
        }
        if needs_visible_vram {
            flags |= DRM_XE_GEM_CREATE_FLAG_NEEDS_VISIBLE_VRAM;
        }

        let gem_handle = xe_gem_create(
            fd,
            create_info.size,
            flags,
            cpu_caching,
            placement,
            create_info.flags.contains(MagmaBufferFlag::Protected),
        )?;

        Ok(XeBuffer {
            physical_device,
            gem_handle,
            size: create_info.size.try_into()?,
            map_info,
            pat_index,
        })
    }

    pub fn from_existing(
        physical_device: Arc<dyn BackendPhysicalDevice>,
        config: &XeMemConfig,
        gem_handle: u32,
        size: usize,
        map_info: Option<u32>,
        is_cached: bool,
    ) -> Result<XeBuffer> {
        let pat_index =
            determine_pat_index(config.ip_ver_major, config.ip_ver_minor, is_cached, false);
        Ok(XeBuffer {
            physical_device,
            gem_handle,
            size,
            map_info,
            pat_index,
        })
    }
}

impl GenericBuffer for XeBuffer {
    fn map(self: Arc<XeBuffer>) -> Result<Arc<dyn MappedRegion>> {
        let fd = self.physical_device.as_fd().unwrap();
        let offset = xe_gem_mmap_offset(fd, self.gem_handle)?;
        let mapping = self.physical_device.cpu_map(offset, self.size)?;
        Ok(Arc::new(mapping))
    }

    fn export(&self) -> Result<MagmaGpuHandle> {
        self.physical_device.export(self.gem_handle)
    }

    fn invalidate(&self, _sync_flags: u64, _ranges: &[MagmaMappedMemoryRange]) -> Result<()> {
        Err(Error::Unimplemented)
    }

    fn flush(&self, _sync_flags: u64, _ranges: &[MagmaMappedMemoryRange]) -> Result<()> {
        Err(Error::Unimplemented)
    }

    fn as_gem_handle(&self) -> Option<u32> {
        Some(self.gem_handle)
    }

    fn pat_index(&self) -> u16 {
        self.pat_index
    }

    fn get_map_info(&self) -> Option<u32> {
        self.map_info
    }
}

impl Drop for XeBuffer {
    fn drop(&mut self) {
        self.physical_device.close(self.gem_handle)
    }
}

impl BackendBuffer for XeBuffer {}

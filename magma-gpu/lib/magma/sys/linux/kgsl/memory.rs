// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::os::fd::AsFd;
use std::sync::Arc;

use crate::magma::defines::resolve_buffer_heaps;
use crate::magma::defines::MagmaCreateBufferInfo;
use crate::magma::defines::MagmaHeap;
use crate::magma::defines::MagmaMappedMemoryRange;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::protocol::MagmaGpuMapFlags;
use crate::magma::sys::linux::kgsl::ioctl;
use crate::magma::traits::BackendAddressSpace;
use crate::magma::traits::BackendBuffer;
use crate::magma::traits::BackendPhysicalDevice;
use crate::magma::traits::GenericAddressSpace;
use crate::magma::traits::GenericBuffer;
use crate::util::Handle as MagmaGpuHandle;
use crate::util::MappedRegion;
use crate::util::MemoryMapping;
use crate::util::OwnedDescriptor;
use crate::util::MAGMA_GPU_HANDLE_TYPE_MEM_DMABUF;
use crate::util::MAGMA_MAP_ACCESS_RW;
use crate::util::MAGMA_MAP_CACHE_CACHED;

pub struct KgslAddressSpace {
    physical_device: Arc<dyn BackendPhysicalDevice>,
    vbo_id: u32,
    vbo_base: u64,
    vbo_size: u64,
}

pub struct KgslBuffer {
    physical_device: Arc<dyn BackendPhysicalDevice>,
    id: u32,
    #[allow(dead_code)]
    gpuaddr: u64,
    size: usize,
    map_info: Option<u32>,
    dmabuf_fd: Option<OwnedDescriptor>,
}

impl KgslAddressSpace {
    pub fn new(physical_device: Arc<dyn BackendPhysicalDevice>) -> Result<KgslAddressSpace> {
        let fd = physical_device.as_fd().unwrap();
        let (vbo_id, vbo_base, vbo_size) = ioctl::vbo_alloc(fd);

        Ok(KgslAddressSpace {
            physical_device,
            vbo_id,
            vbo_base,
            vbo_size,
        })
    }

    pub fn compute_target_offset(&self, gpu_va: u64) -> u64 {
        if gpu_va >= self.vbo_base {
            gpu_va - self.vbo_base
        } else {
            gpu_va
        }
    }
}

impl Drop for KgslAddressSpace {
    fn drop(&mut self) {
        if self.vbo_id != 0 {
            self.physical_device.close(self.vbo_id);
        }
    }
}

impl GenericAddressSpace for KgslAddressSpace {
    fn as_vm_id(&self) -> Option<u32> {
        if self.vbo_id != 0 {
            Some(self.vbo_id)
        } else {
            None
        }
    }

    fn map_buffer_gpu(
        &self,
        buffer: &Arc<dyn BackendBuffer>,
        buffer_offset: u64,
        gpu_va: u64,
        size: u64,
        _flags: MagmaGpuMapFlags,
    ) -> Result<()> {
        let child_id = buffer.id().ok_or(Error::Unimplemented)?;

        if self.vbo_id == 0 {
            return Ok(());
        }

        let target_offset = self.compute_target_offset(gpu_va);
        if target_offset
            .checked_add(size)
            .is_none_or(|end| end > self.vbo_size)
        {
            return Err(Error::Unimplemented);
        }

        ioctl::gpumem_bind_range(
            self.physical_device.as_fd().unwrap(),
            self.vbo_id,
            child_id,
            buffer_offset,
            target_offset,
            size,
        )
    }

    fn unmap_buffer_gpu(&self, gpu_va: u64, size: u64) -> Result<()> {
        if self.vbo_id == 0 {
            return Ok(());
        }

        let target_offset = self.compute_target_offset(gpu_va);
        ioctl::gpumem_unbind_range(
            self.physical_device.as_fd().unwrap(),
            self.vbo_id,
            target_offset,
            size,
        )
    }
}

impl BackendAddressSpace for KgslAddressSpace {}

impl KgslBuffer {
    pub fn new(
        physical_device: Arc<dyn BackendPhysicalDevice>,
        create_info: &MagmaCreateBufferInfo,
        mem_heaps: &[MagmaHeap],
    ) -> Result<KgslBuffer> {
        let _resolved_heaps = resolve_buffer_heaps(mem_heaps, create_info)?;
        let fd = physical_device.as_fd().unwrap();

        if let Ok(dmabuf_fd) = ioctl::dma_heap_alloc(create_info.size) {
            let import_handle = MagmaGpuHandle {
                os_handle: dmabuf_fd.try_clone()?,
                handle_type: MAGMA_GPU_HANDLE_TYPE_MEM_DMABUF,
            };
            let id = ioctl::gpuobj_import_dmabuf(fd, &import_handle, true)?;
            let gpuaddr = ioctl::gpuobj_info_gpuaddr(fd, id);
            let map_info = if create_info.cache_mode.is_cpu_accessible() {
                Some(MAGMA_MAP_CACHE_CACHED | MAGMA_MAP_ACCESS_RW)
            } else {
                None
            };
            return Ok(KgslBuffer {
                physical_device,
                id,
                gpuaddr,
                size: create_info.size.try_into()?,
                map_info,
                dmabuf_fd: Some(dmabuf_fd),
            });
        }

        let (id, gpuaddr) =
            ioctl::gpumem_alloc_id(fd, create_info.size, create_info.cache_mode.is_cached())?;

        Ok(KgslBuffer {
            physical_device,
            id,
            gpuaddr,
            size: create_info.size.try_into()?,
            map_info: create_info.cache_mode.map_info(),
            dmabuf_fd: None,
        })
    }

    pub fn from_existing(
        physical_device: Arc<dyn BackendPhysicalDevice>,
        id: u32,
        size: usize,
        map_info: Option<u32>,
        dmabuf_fd: Option<OwnedDescriptor>,
    ) -> Result<KgslBuffer> {
        let gpuaddr = ioctl::gpuobj_info_gpuaddr(physical_device.as_fd().unwrap(), id);
        let map_info = if dmabuf_fd.is_some() {
            map_info.map(|_| MAGMA_MAP_CACHE_CACHED | MAGMA_MAP_ACCESS_RW)
        } else {
            map_info
        };

        Ok(KgslBuffer {
            physical_device,
            id,
            gpuaddr,
            size,
            map_info,
            dmabuf_fd,
        })
    }
}

impl GenericBuffer for KgslBuffer {
    fn map(self: Arc<KgslBuffer>) -> Result<Arc<dyn MappedRegion>> {
        if let Some(ref dmabuf_fd) = self.dmabuf_fd {
            let mapping = MemoryMapping::from_offset(dmabuf_fd, 0, self.size)?;
            return Ok(Arc::new(mapping));
        }
        let offset = (self.id as u64) << 12;
        let mapping = self.physical_device.cpu_map(offset, self.size)?;
        Ok(Arc::new(mapping))
    }

    fn export(&self) -> Result<MagmaGpuHandle> {
        if let Some(ref dmabuf_fd) = self.dmabuf_fd {
            return Ok(MagmaGpuHandle {
                os_handle: dmabuf_fd.try_clone()?,
                handle_type: MAGMA_GPU_HANDLE_TYPE_MEM_DMABUF,
            });
        }
        self.physical_device.export(self.id)
    }

    fn invalidate(&self, _sync_flags: u64, _ranges: &[MagmaMappedMemoryRange]) -> Result<()> {
        if let Some(ref dmabuf_fd) = self.dmabuf_fd {
            ioctl::dmabuf_invalidate(dmabuf_fd.as_fd());
        }
        Ok(())
    }

    fn flush(&self, _sync_flags: u64, _ranges: &[MagmaMappedMemoryRange]) -> Result<()> {
        if let Some(ref dmabuf_fd) = self.dmabuf_fd {
            ioctl::dmabuf_flush(dmabuf_fd.as_fd());
        }
        Ok(())
    }

    fn id(&self) -> Option<u32> {
        Some(self.id)
    }

    fn get_map_info(&self) -> Option<u32> {
        self.map_info
    }
}

impl Drop for KgslBuffer {
    fn drop(&mut self) {
        self.physical_device.close(self.id);
    }
}

impl BackendBuffer for KgslBuffer {}

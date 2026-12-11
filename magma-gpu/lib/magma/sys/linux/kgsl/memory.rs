// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::os::fd::AsFd;
use std::sync::Arc;

use crate::magma::defines::MagmaAddressSpaceProperties;
use crate::magma::defines::MagmaCacheMode;
use crate::magma::defines::MagmaCreateBufferInfo;
use crate::magma::defines::MagmaMappedMemoryRange;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::protocol::MagmaGpuMapFlags;
use crate::magma::sys::linux::dma_heap;
use crate::magma::sys::linux::dma_heap::DmaHeap;
use crate::magma::sys::linux::kgsl::ioctl;
use crate::magma::traits::BackendAddressSpace;
use crate::magma::traits::BackendBuffer;
use crate::magma::traits::BackendPhysicalDevice;
use crate::magma::traits::GenericAddressSpace;
use crate::magma::traits::GenericBuffer;
use crate::util::page_size;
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
    size: usize,
    map_info: Option<u32>,
    dmabuf_fd: Option<OwnedDescriptor>,
}

fn compute_vbo_offset(vbo_base: u64, vbo_size: u64, gpu_va: u64, size: u64) -> Result<u64> {
    let target_offset = gpu_va.checked_sub(vbo_base).ok_or(Error::InvalidArgs)?;
    let end = target_offset.checked_add(size).ok_or(Error::InvalidArgs)?;
    if end > vbo_size {
        return Err(Error::InvalidArgs);
    }
    Ok(target_offset)
}

impl KgslAddressSpace {
    pub fn new(
        physical_device: Arc<dyn BackendPhysicalDevice>,
        vbo_size: u64,
    ) -> Result<KgslAddressSpace> {
        let fd = physical_device.as_fd().unwrap();
        let (vbo_id, vbo_base, vbo_size) = ioctl::vbo_alloc(fd, vbo_size)?;

        Ok(KgslAddressSpace {
            physical_device,
            vbo_id,
            vbo_base,
            vbo_size,
        })
    }
}

impl Drop for KgslAddressSpace {
    fn drop(&mut self) {
        self.physical_device.close(self.vbo_id);
    }
}

impl GenericAddressSpace for KgslAddressSpace {
    fn as_vm_id(&self) -> Option<u32> {
        Some(self.vbo_id)
    }

    fn get_properties(&self) -> Result<Option<MagmaAddressSpaceProperties>> {
        Ok(Some(MagmaAddressSpaceProperties::new(
            self.vbo_base,
            self.vbo_size,
            page_size()?,
        )))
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
        let target_offset = compute_vbo_offset(self.vbo_base, self.vbo_size, gpu_va, size)?;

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
        let target_offset = compute_vbo_offset(self.vbo_base, self.vbo_size, gpu_va, size)?;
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
        dma_heap: Option<&DmaHeap>,
        has_iocoherent: bool,
        create_info: &MagmaCreateBufferInfo,
    ) -> Result<KgslBuffer> {
        let fd = physical_device.as_fd().unwrap();

        if let Some(dma_heap) = dma_heap {
            let dmabuf_fd = dma_heap.alloc(create_info.size)?;
            let import_handle = MagmaGpuHandle {
                os_handle: dmabuf_fd.try_clone()?,
                handle_type: MAGMA_GPU_HANDLE_TYPE_MEM_DMABUF,
            };
            let import_cache = if has_iocoherent {
                MagmaCacheMode::WriteBackCoherent
            } else {
                MagmaCacheMode::WriteBack
            };
            let id = ioctl::gpuobj_import_dmabuf(fd, &import_handle, import_cache, has_iocoherent)?;
            let map_info = if create_info.cache_mode.is_cpu_accessible() {
                Some(MAGMA_MAP_CACHE_CACHED | MAGMA_MAP_ACCESS_RW)
            } else {
                None
            };
            return Ok(KgslBuffer {
                physical_device,
                id,
                size: create_info.size.try_into()?,
                map_info,
                dmabuf_fd: Some(dmabuf_fd),
            });
        }

        let (id, _gpuaddr) =
            ioctl::gpumem_alloc_id(fd, create_info.size, create_info.cache_mode, has_iocoherent)?;

        Ok(KgslBuffer {
            physical_device,
            id,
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
        Ok(KgslBuffer {
            physical_device,
            id,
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
            dma_heap::dmabuf_invalidate(dmabuf_fd.as_fd());
        }
        Ok(())
    }

    fn flush(&self, _sync_flags: u64, _ranges: &[MagmaMappedMemoryRange]) -> Result<()> {
        if let Some(ref dmabuf_fd) = self.dmabuf_fd {
            dma_heap::dmabuf_flush(dmabuf_fd.as_fd());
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

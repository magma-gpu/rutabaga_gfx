// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::Mutex;

use crate::util::Handle as MagmaGpuHandle;
use crate::util::MappedRegion;

use crate::magma::defines::MagmaAddressSpaceProperties;
use crate::magma::defines::MagmaBufferProperties;
use crate::magma::defines::MagmaImageProperties;
use crate::magma::defines::MagmaMappedMemoryRange;
use crate::magma::defines::MagmaMapping;
use crate::magma::defines::MagmaPhysicalDeviceFlags;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::protocol::MagmaGpuMapFlags;
use crate::magma::traits::BackendAddressSpace;
use crate::magma::traits::BackendBuffer;

#[derive(Clone)]
pub struct AddressSpace {
    address_space: Arc<dyn BackendAddressSpace>,
    flags: MagmaPhysicalDeviceFlags,
}

#[derive(Clone)]
pub struct Buffer {
    buffer: Arc<dyn BackendBuffer>,
    default_properties: MagmaBufferProperties,
    mapping: Arc<Mutex<Option<Arc<dyn MappedRegion>>>>,
}

impl AddressSpace {
    pub fn new(
        address_space: Arc<dyn BackendAddressSpace>,
        flags: MagmaPhysicalDeviceFlags,
    ) -> AddressSpace {
        AddressSpace {
            address_space,
            flags,
        }
    }

    pub fn inner(&self) -> &Arc<dyn BackendAddressSpace> {
        &self.address_space
    }

    pub fn get_properties(&self) -> Result<MagmaAddressSpaceProperties> {
        if !self
            .flags
            .contains(MagmaPhysicalDeviceFlags::DynamicAddressSpace)
        {
            return Err(Error::Unimplemented);
        }
        self.address_space.get_properties()
    }

    pub fn map_buffer_gpu(
        &self,
        buffer: &Buffer,
        buffer_offset: u64,
        gpu_va: u64,
        size: u64,
        flags: MagmaGpuMapFlags,
    ) -> Result<()> {
        self.address_space
            .map_buffer_gpu(buffer.inner(), buffer_offset, gpu_va, size, flags)
    }

    pub fn unmap_buffer_gpu(&self, gpu_va: u64, size: u64) -> Result<()> {
        self.address_space.unmap_buffer_gpu(gpu_va, size)
    }
}

impl Buffer {
    pub fn new(
        buffer: Arc<dyn BackendBuffer>,
        default_properties: MagmaBufferProperties,
    ) -> Buffer {
        Buffer {
            buffer,
            default_properties,
            mapping: Arc::new(Mutex::new(None)),
        }
    }

    pub fn inner(&self) -> &Arc<dyn BackendBuffer> {
        &self.buffer
    }

    pub fn get_map_info(&self) -> Option<u32> {
        self.buffer.get_map_info()
    }

    pub fn get_properties(&self) -> Result<(MagmaBufferProperties, Option<MagmaImageProperties>)> {
        match self.buffer.get_properties()? {
            Some(props) => Ok(props),
            None => Ok((self.default_properties, None)),
        }
    }

    /// Simple whole-buffer CPU mapping convenience (needed for backends like
    /// WDDM that cannot map via an exported OS handle, and to avoid dma-buf
    /// export overhead on Linux DRM). Advanced mappings (placed, partial,
    /// custom alignment/VMAR) should use `export()` + native OS mapping.
    ///
    /// Note: not refcounted; callers must manage nested map/unmap pairing.
    pub fn map_cpu(&self) -> Result<MagmaMapping> {
        let mut mapping = self.mapping.lock().map_err(|_| Error::InternalError)?;
        if mapping.is_none() {
            let region = self.buffer.clone().map()?;
            *mapping = Some(region);
        }
        let region = mapping.as_ref().ok_or(Error::InternalError)?;
        Ok(MagmaMapping {
            ptr: region.as_ptr() as *mut c_void,
            size: region.size() as u64,
        })
    }

    pub fn unmap_cpu(&self) -> Result<()> {
        let mut mapping = self.mapping.lock().map_err(|_| Error::InternalError)?;
        *mapping = None;
        Ok(())
    }

    pub fn map(&self) -> Result<Arc<dyn MappedRegion>> {
        self.buffer.clone().map()
    }

    pub fn export(&self) -> Result<MagmaGpuHandle> {
        self.buffer.export()
    }

    pub fn invalidate(&self, sync_flags: u64, ranges: &[MagmaMappedMemoryRange]) -> Result<()> {
        self.buffer.invalidate(sync_flags, ranges)
    }

    pub fn flush(&self, sync_flags: u64, ranges: &[MagmaMappedMemoryRange]) -> Result<()> {
        self.buffer.flush(sync_flags, ranges)
    }
}

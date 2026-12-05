// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::os::raw::c_void;
use std::sync::Arc;

use crate::util::Handle as MagmaGpuHandle;
use crate::util::MappedRegion;
use crate::util::RawMapping;

use crate::magma::defines::resolve_buffer_heaps;
use crate::magma::defines::MagmaCreateBufferInfo;
use crate::magma::defines::MagmaHeap;
use crate::magma::defines::MagmaMappedMemoryRange;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::protocol::MagmaGpuMapFlags;
use crate::magma::sys::windows::wddm::d3dkmt;
use crate::magma::sys::windows::wddm::d3dkmt::D3dkmtHandle;
use crate::magma::traits::BackendAddressSpace;
use crate::magma::traits::BackendBuffer;
use crate::magma::traits::BackendDevice;
use crate::magma::traits::GenericAddressSpace;
use crate::magma::traits::GenericBuffer;

pub struct WddmAddressSpace {
    _device: Arc<dyn BackendDevice>,
}

pub struct WddmBuffer {
    handle: D3dkmtHandle,
    device: Arc<dyn BackendDevice>,
    size: u64,
    map_info: Option<u32>,
}

struct WddmMapping {
    _buffer: Arc<dyn BackendBuffer>,
    pdata: *mut c_void,
    size: usize,
}

impl WddmAddressSpace {
    pub fn new(device: Arc<dyn BackendDevice>) -> WddmAddressSpace {
        WddmAddressSpace { _device: device }
    }
}

impl GenericAddressSpace for WddmAddressSpace {
    fn map_buffer_gpu(
        &self,
        _buffer: &Arc<dyn BackendBuffer>,
        _buffer_offset: u64,
        _gpu_va: u64,
        _size: u64,
        _flags: MagmaGpuMapFlags,
    ) -> Result<()> {
        // TODO: Wire D3DKMTMapGpuVirtualAddress.
        Ok(())
    }

    fn unmap_buffer_gpu(&self, _gpu_va: u64, _size: u64) -> Result<()> {
        // TODO: Wire D3DKMTFreeGpuVirtualAddress.
        Ok(())
    }
}
impl BackendAddressSpace for WddmAddressSpace {}

impl WddmBuffer {
    pub fn new(
        device: Arc<dyn BackendDevice>,
        create_info: &MagmaCreateBufferInfo,
        mem_heaps: &[MagmaHeap],
    ) -> Result<WddmBuffer> {
        let resolved_heaps = resolve_buffer_heaps(mem_heaps, create_info)?;
        let vendor_private_data = device.vendor_private_data().unwrap();
        let handle = d3dkmt::create_allocation(
            device.as_wddm_handle(),
            vendor_private_data,
            create_info,
            resolved_heaps,
            mem_heaps,
        )?;
        let map_info = create_info.cache_mode.map_info();

        Ok(WddmBuffer {
            handle,
            device,
            size: create_info.size,
            map_info,
        })
    }

    pub fn from_existing(
        device: Arc<dyn BackendDevice>,
        handle: D3dkmtHandle,
        size: u64,
        map_info: Option<u32>,
    ) -> Result<WddmBuffer> {
        Ok(WddmBuffer {
            handle,
            device,
            size,
            map_info,
        })
    }
}

impl GenericBuffer for WddmBuffer {
    fn map(self: Arc<WddmBuffer>) -> Result<Arc<dyn MappedRegion>> {
        let pdata = d3dkmt::lock_allocation(self.device.as_wddm_handle(), self.handle)?;

        Ok(Arc::new(WddmMapping {
            _buffer: self.clone(),
            pdata,
            size: self.size.try_into()?,
        }))
    }

    fn export(&self) -> Result<MagmaGpuHandle> {
        Err(Error::Unimplemented)
    }

    fn invalidate(&self, sync_flags: u64, ranges: &[MagmaMappedMemoryRange]) -> Result<()> {
        d3dkmt::invalidate_cache(
            self.device.as_wddm_handle(),
            self.handle,
            self.size,
            sync_flags,
            ranges,
        )
    }

    fn flush(&self, _sync_flags: u64, _ranges: &[MagmaMappedMemoryRange]) -> Result<()> {
        Ok(())
    }

    fn get_map_info(&self) -> Option<u32> {
        self.map_info
    }
}

impl Drop for WddmBuffer {
    fn drop(&mut self) {
        d3dkmt::destroy_allocation(self.device.as_wddm_handle(), self.handle);
    }
}

impl BackendBuffer for WddmBuffer {}

unsafe impl Send for WddmMapping {}
unsafe impl Sync for WddmMapping {}

unsafe impl MappedRegion for WddmMapping {
    fn as_ptr(&self) -> *mut u8 {
        self.pdata as *mut u8
    }

    fn size(&self) -> usize {
        self.size
    }

    fn as_raw_mapping(&self) -> RawMapping {
        RawMapping {
            ptr: self.pdata as u64,
            size: self.size as u64,
        }
    }
}

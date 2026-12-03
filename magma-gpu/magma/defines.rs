// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::null_mut;
use std::sync::Arc;

use crate::util::Handle as MagmaGpuHandle;
use crate::util::MAGMA_MAP_ACCESS_RW;
use crate::util::MAGMA_MAP_CACHE_CACHED;
use crate::util::MAGMA_MAP_CACHE_UNCACHED;
use crate::util::MAGMA_MAP_CACHE_WC;
use zerocopy::FromBytes;
use zerocopy::IntoBytes;

use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::memory::Buffer;
pub use crate::magma::protocol::*;
use crate::magma::semaphore::Semaphore;
use crate::magma::traits::BackendSemaphore;

pub const MAGMA_BUS_TYPE_UNKNOWN: u32 = 0;
pub const MAGMA_BUS_TYPE_PCI: u32 = 1;
pub const MAGMA_BUS_TYPE_PLATFORM: u32 = 2;

// Same as PCI id
pub const MAGMA_VENDOR_ID_INTEL: u16 = 0x8086;
pub const MAGMA_VENDOR_ID_AMD: u16 = 0x1002;
pub const MAGMA_VENDOR_ID_MALI: u16 = 0x13B5;
pub const MAGMA_VENDOR_ID_QCOM: u16 = 0x5413;
pub const MAGMA_VENDOR_ID_VIRTGPU: u16 = 0x1AF4;

impl MagmaHeap {
    pub fn is_device_local(&self) -> bool {
        self.heap_flags.contains(MagmaHeapFlag::DeviceLocalBit)
    }

    pub fn is_cpu_visible(&self) -> bool {
        self.heap_flags.contains(MagmaHeapFlag::CpuVisibleBit)
    }
}

impl MagmaCacheMode {
    pub fn is_cpu_accessible(self) -> bool {
        !self.is_empty()
    }

    pub fn is_cached(self) -> bool {
        self.intersects(MagmaCacheMode::WriteBack | MagmaCacheMode::WriteBackCoherent)
    }

    pub fn is_coherent(self) -> bool {
        self.intersects(
            MagmaCacheMode::WriteCombining
                | MagmaCacheMode::WriteBackCoherent
                | MagmaCacheMode::Uncached,
        )
    }

    pub fn map_info(self) -> Option<u32> {
        if self.is_empty() {
            return None;
        }
        let cache = if self.is_cached() {
            MAGMA_MAP_CACHE_CACHED
        } else if self.contains(MagmaCacheMode::WriteCombining) {
            MAGMA_MAP_CACHE_WC
        } else {
            MAGMA_MAP_CACHE_UNCACHED
        };
        Some(cache | MAGMA_MAP_ACCESS_RW)
    }
}

/// Validates `info.cache_mode`, `info.flags`, and `info.heap_mask` against the
/// physical device's advertised `heaps`, returning the resolved non-zero heap
/// bitmask to allocate from.
pub fn resolve_buffer_heaps(heaps: &[MagmaHeap], info: &MagmaCreateBufferInfo) -> Result<u32> {
    let raw_cache = info.cache_mode.bits();
    if (raw_cache & !MagmaCacheMode::all().bits()) != 0 || raw_cache.count_ones() > 1 {
        return Err(Error::InvalidArgs);
    }
    if (info.flags.bits() & !MagmaBufferFlag::all().bits()) != 0 {
        return Err(Error::InvalidArgs);
    }
    if raw_cache != 0
        && info
            .flags
            .intersects(MagmaBufferFlag::Protected | MagmaBufferFlag::LazilyAllocated)
    {
        return Err(Error::InvalidArgs);
    }

    let heap_compatible = |heap: &MagmaHeap| -> bool {
        if !heap.supported_flags.contains(info.flags) {
            return false;
        }
        if raw_cache != 0
            && (!heap.is_cpu_visible() || !heap.supported_cache_modes.contains(info.cache_mode))
        {
            return false;
        }
        true
    };

    if info.heap_mask != 0 {
        for bit in 0..32u32 {
            if (info.heap_mask & (1u32 << bit)) != 0 {
                let heap = heaps.get(bit as usize).ok_or(Error::InvalidArgs)?;
                if !heap_compatible(heap) {
                    return Err(Error::InvalidArgs);
                }
            }
        }
        return Ok(info.heap_mask);
    }

    if let Some(idx) = heaps
        .iter()
        .position(|h| h.is_device_local() && heap_compatible(h))
    {
        return Ok(1u32 << idx);
    }
    if let Some(idx) = heaps.iter().position(heap_compatible) {
        return Ok(1u32 << idx);
    }
    Err(Error::InvalidArgs)
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MagmaMapping {
    pub ptr: *mut c_void,
    pub size: u64,
}

unsafe impl Send for MagmaMapping {}
unsafe impl Sync for MagmaMapping {}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MagmaHandle {
    pub os_handle: i64,
    pub handle_type: u32,
}

pub const MAGMA_STRUCTURE_TYPE_VENDOR_QUERY: u32 = 0x00000015;
pub const MAGMA_STRUCTURE_TYPE_IMPORT_HANDLE_INFO: u32 = 0x00000016;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct MagmaImportHandleInfo {
    pub header: MagmaStructureTypeHeader,
    pub handle: MagmaHandle,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MagmaVendorQuery {
    pub header: MagmaStructureTypeHeader,
    pub query_id: u64,
    pub result: u64,
    pub buffer_size: u64,
    pub buffer: *mut c_void,
}

unsafe impl Send for MagmaVendorQuery {}
unsafe impl Sync for MagmaVendorQuery {}

// Acceptable buffer vendor flags if the vendor is AMD:
//  - MAGMA_BUFFER_FLAG_AMD_FLAG_OA: Ordered append, used by 3D/Compute engines
//  - MAGMA_BUFFER_FLAG_AMD_FLAG_GDS: Global on-chip data storage. Used to share
//                                    data across shader threads
pub const MAGMA_BUFFER_FLAG_AMD_OA: u32 = 0x000000001;
pub const MAGMA_BUFFER_FLAG_AMD_GDS: u32 = 0x000000002;

pub const MAGMA_SYNC_WHOLE_RANGE: u64 = 1 << 0;
pub const MAGMA_SYNC_RANGES: u64 = 1 << 1;
pub const MAGMA_SYNC_INVALIDATE_READ: u64 = 1 << 2;
pub const MAGMA_SYNC_INVALIDATE_WRITE: u64 = 1 << 3;

pub type MagmaSyncType = MagmaSemaphoreType;
pub const MAGMA_SEMAPHORE_TYPE_BINARY: u32 = MagmaSemaphoreType::Binary as u32;
pub const MAGMA_SEMAPHORE_TYPE_TIMELINE: u32 = MagmaSemaphoreType::Timeline as u32;

impl From<u32> for MagmaSyncType {
    fn from(val: u32) -> MagmaSyncType {
        match val {
            1 => MagmaSyncType::Timeline,
            _ => MagmaSyncType::Binary,
        }
    }
}

#[repr(C)]
#[derive(Clone, Default, Debug, IntoBytes, FromBytes)]
pub struct MagmaMappedMemoryRange {
    pub offset: u64,
    pub size: u64,
}

pub struct MagmaImportBufferInfo {
    pub handle: MagmaGpuHandle,
    pub create_info: MagmaCreateBufferInfo,
}

#[derive(Clone, Default)]
pub struct MagmaSubmitSyncInfo {
    pub header: MagmaStructureTypeHeader,
    pub num_wait_semaphores: u32,
    pub num_signal_semaphores: u32,
    pub wait_semaphores: Vec<Option<Semaphore>>,
    pub signal_semaphores: Vec<Option<Semaphore>>,
    pub wait_points: Vec<u64>,
    pub signal_points: Vec<u64>,
}

impl MagmaSubmitSyncInfo {
    pub fn from_semaphores(
        wait_semaphores: &[Semaphore],
        signal_semaphores: &[Semaphore],
    ) -> MagmaSubmitSyncInfo {
        let num_wait = wait_semaphores.len();
        let num_signal = signal_semaphores.len();
        let wait = wait_semaphores.iter().cloned().map(Some).collect();
        let signal = signal_semaphores.iter().cloned().map(Some).collect();
        MagmaSubmitSyncInfo {
            header: MagmaStructureTypeHeader {
                stype: MagmaStructureType::SubmitSyncInfo as u32,
                size: size_of::<MagmaSubmitSyncInfo>() as u32,
                p_next: 0,
            },
            num_wait_semaphores: num_wait as u32,
            num_signal_semaphores: num_signal as u32,
            wait_semaphores: wait,
            signal_semaphores: signal,
            wait_points: vec![0; num_wait],
            signal_points: vec![0; num_signal],
        }
    }

    pub fn wait_semaphores(&self) -> impl Iterator<Item = &Arc<dyn BackendSemaphore>> {
        self.wait_semaphores
            .iter()
            .take(self.num_wait_semaphores as usize)
            .filter_map(|opt| opt.as_ref().map(|obj| obj.semaphore()))
    }

    pub fn wait_semaphores_with_points(
        &self,
    ) -> impl Iterator<Item = (&Arc<dyn BackendSemaphore>, u64)> {
        self.wait_semaphores
            .iter()
            .zip(self.wait_points.iter().copied().chain(std::iter::repeat(0)))
            .take(self.num_wait_semaphores as usize)
            .filter_map(|(opt, point)| opt.as_ref().map(|obj| (obj.semaphore(), point)))
    }

    pub fn signal_semaphores(&self) -> impl Iterator<Item = &Arc<dyn BackendSemaphore>> {
        self.signal_semaphores
            .iter()
            .take(self.num_signal_semaphores as usize)
            .filter_map(|opt| opt.as_ref().map(|obj| obj.semaphore()))
    }

    pub fn signal_semaphores_with_points(
        &self,
    ) -> impl Iterator<Item = (&Arc<dyn BackendSemaphore>, u64)> {
        self.signal_semaphores
            .iter()
            .zip(
                self.signal_points
                    .iter()
                    .copied()
                    .chain(std::iter::repeat(0)),
            )
            .take(self.num_signal_semaphores as usize)
            .filter_map(|(opt, point)| opt.as_ref().map(|obj| (obj.semaphore(), point)))
    }
}

#[derive(Clone, Default)]
pub struct MagmaSubmitInfo {
    pub header: MagmaStructureTypeHeader,
    pub flags: u32,
    pub sync_info: MagmaSubmitSyncInfo,
}

impl MagmaSubmitInfo {
    pub fn new_with_address_space(
        flags: u32,
        sync_info: MagmaSubmitSyncInfo,
        as_info: &MagmaSubmitAddressSpaceInfo,
    ) -> MagmaSubmitInfo {
        MagmaSubmitInfo {
            header: MagmaStructureTypeHeader {
                stype: MagmaStructureType::SubmitInfo as u32,
                size: size_of::<MagmaSubmitInfo>() as u32,
                p_next: as_info as *const _ as u64,
            },
            flags,
            sync_info,
        }
    }

    pub fn new_with_buffer(
        flags: u32,
        sync_info: MagmaSubmitSyncInfo,
        buf_info: &MagmaSubmitBufferInfo,
    ) -> MagmaSubmitInfo {
        MagmaSubmitInfo {
            header: MagmaStructureTypeHeader {
                stype: MagmaStructureType::SubmitInfo as u32,
                size: size_of::<MagmaSubmitInfo>() as u32,
                p_next: buf_info as *const _ as u64,
            },
            flags,
            sync_info,
        }
    }

    pub fn new_with_map_buffer(
        flags: u32,
        sync_info: MagmaSubmitSyncInfo,
        map_info: &MagmaSubmitMapBufferInfo,
    ) -> MagmaSubmitInfo {
        MagmaSubmitInfo {
            header: MagmaStructureTypeHeader {
                stype: MagmaStructureType::SubmitInfo as u32,
                size: size_of::<MagmaSubmitInfo>() as u32,
                p_next: map_info as *const _ as u64,
            },
            flags,
            sync_info,
        }
    }

    pub fn new_with_unmap_buffer(
        flags: u32,
        sync_info: MagmaSubmitSyncInfo,
        unmap_info: &MagmaSubmitUnmapBufferInfo,
    ) -> MagmaSubmitInfo {
        MagmaSubmitInfo {
            header: MagmaStructureTypeHeader {
                stype: MagmaStructureType::SubmitInfo as u32,
                size: size_of::<MagmaSubmitInfo>() as u32,
                p_next: unmap_info as *const _ as u64,
            },
            flags,
            sync_info,
        }
    }

    pub fn new_with_resources(
        flags: u32,
        sync_info: MagmaSubmitSyncInfo,
        resources_info: &MagmaSubmitResourcesInfo,
    ) -> MagmaSubmitInfo {
        MagmaSubmitInfo {
            header: MagmaStructureTypeHeader {
                stype: MagmaStructureType::SubmitInfo as u32,
                size: size_of::<MagmaSubmitInfo>() as u32,
                p_next: resources_info as *const _ as u64,
            },
            flags,
            sync_info,
        }
    }

    pub fn sync_info(&self) -> Option<&MagmaSubmitSyncInfo> {
        if self.sync_info.header.stype == MagmaStructureType::SubmitSyncInfo as u32 {
            Some(&self.sync_info)
        } else {
            None
        }
    }

    pub fn set_sync_info(&mut self, sync_info: MagmaSubmitSyncInfo) {
        self.sync_info = sync_info;
    }

    pub fn payloads(&self) -> MagmaSubmitPayloadIter<'_> {
        MagmaSubmitPayloadIter {
            curr: self.header.p_next as usize,
            _marker: std::marker::PhantomData,
        }
    }

    pub fn address_space_info(&self) -> Option<&MagmaSubmitAddressSpaceInfo> {
        self.payloads().find_map(|p| match p {
            MagmaSubmitPayload::AddressSpace(info) => Some(info),
            _ => None,
        })
    }

    pub fn buffer_info(&self) -> Option<&MagmaSubmitBufferInfo> {
        self.payloads().find_map(|p| match p {
            MagmaSubmitPayload::Buffer(info) => Some(info),
            _ => None,
        })
    }

    pub fn map_buffer_info(&self) -> Option<&MagmaSubmitMapBufferInfo> {
        self.payloads().find_map(|p| match p {
            MagmaSubmitPayload::MapBuffer(info) => Some(info),
            _ => None,
        })
    }

    pub fn unmap_buffer_info(&self) -> Option<&MagmaSubmitUnmapBufferInfo> {
        self.payloads().find_map(|p| match p {
            MagmaSubmitPayload::UnmapBuffer(info) => Some(info),
            _ => None,
        })
    }

    pub fn resources_info(&self) -> Option<&MagmaSubmitResourcesInfo> {
        self.payloads().find_map(|p| match p {
            MagmaSubmitPayload::Resources(info) => Some(info),
            _ => None,
        })
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MagmaSubmitBufferInfo {
    pub header: MagmaStructureTypeHeader,
    pub command_buffer: *mut Buffer,
    pub start_offset: u64,
    pub length: u64,
}

impl Default for MagmaSubmitBufferInfo {
    fn default() -> Self {
        Self {
            header: MagmaStructureTypeHeader::default(),
            command_buffer: null_mut(),
            start_offset: 0,
            length: 0,
        }
    }
}

impl MagmaSubmitBufferInfo {
    pub fn buffer(&self) -> Option<&Buffer> {
        unsafe { self.command_buffer.as_ref() }
    }

    pub fn command_buffer_handle(&self) -> Option<u32> {
        self.buffer().and_then(|b| b.inner().id())
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MagmaSubmitMapBufferInfo {
    pub header: MagmaStructureTypeHeader,
    pub buffer: *mut Buffer,
    pub buffer_offset: u64,
    pub gpu_va: u64,
    pub size: u64,
    pub flags: MagmaGpuMapFlags,
}

impl Default for MagmaSubmitMapBufferInfo {
    fn default() -> Self {
        Self {
            header: MagmaStructureTypeHeader::default(),
            buffer: null_mut(),
            buffer_offset: 0,
            gpu_va: 0,
            size: 0,
            flags: MagmaGpuMapFlags::default(),
        }
    }
}

impl MagmaSubmitMapBufferInfo {
    pub fn buffer(&self) -> Option<&Buffer> {
        unsafe { self.buffer.as_ref() }
    }

    pub fn buffer_handle(&self) -> Option<u32> {
        self.buffer().and_then(|b| b.inner().id())
    }

    pub fn buffer_pat_index(&self) -> u16 {
        self.buffer().map_or(0, |b| b.inner().pat_index())
    }
}

#[repr(C)]
#[derive(Clone, Default, Debug)]
pub struct MagmaSubmitResourcesInfo {
    pub header: MagmaStructureTypeHeader,
    pub num_resources: u32,
    pub buffers: Vec<*mut Buffer>,
}

impl MagmaSubmitResourcesInfo {
    pub fn buffers(&self) -> impl Iterator<Item = Option<&Buffer>> {
        self.buffers
            .iter()
            .take(self.num_resources as usize)
            .map(|&ptr| unsafe { ptr.as_ref() })
    }
}

#[derive(Clone, Copy, Debug)]
pub enum MagmaSubmitPayload<'a> {
    AddressSpace(&'a MagmaSubmitAddressSpaceInfo),
    Buffer(&'a MagmaSubmitBufferInfo),
    MapBuffer(&'a MagmaSubmitMapBufferInfo),
    UnmapBuffer(&'a MagmaSubmitUnmapBufferInfo),
    Resources(&'a MagmaSubmitResourcesInfo),
}

#[derive(Clone, Copy, Debug)]
pub struct MagmaSubmitPayloadIter<'a> {
    curr: usize,
    _marker: std::marker::PhantomData<&'a ()>,
}

impl<'a> Iterator for MagmaSubmitPayloadIter<'a> {
    type Item = MagmaSubmitPayload<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        while self.curr != 0 {
            let ptr = self.curr;
            let header = unsafe { &*(ptr as *const MagmaStructureTypeHeader) };
            self.curr = header.p_next as usize;
            match header.stype {
                MAGMA_STRUCTURE_TYPE_SUBMIT_ADDRESS_SPACE_INFO => {
                    return Some(MagmaSubmitPayload::AddressSpace(unsafe {
                        &*(ptr as *const MagmaSubmitAddressSpaceInfo)
                    }));
                }
                MAGMA_STRUCTURE_TYPE_SUBMIT_BUFFER_INFO => {
                    return Some(MagmaSubmitPayload::Buffer(unsafe {
                        &*(ptr as *const MagmaSubmitBufferInfo)
                    }));
                }
                MAGMA_STRUCTURE_TYPE_SUBMIT_MAP_BUFFER_INFO => {
                    return Some(MagmaSubmitPayload::MapBuffer(unsafe {
                        &*(ptr as *const MagmaSubmitMapBufferInfo)
                    }));
                }
                MAGMA_STRUCTURE_TYPE_SUBMIT_UNMAP_BUFFER_INFO => {
                    return Some(MagmaSubmitPayload::UnmapBuffer(unsafe {
                        &*(ptr as *const MagmaSubmitUnmapBufferInfo)
                    }));
                }
                MAGMA_STRUCTURE_TYPE_SUBMIT_RESOURCES_INFO => {
                    return Some(MagmaSubmitPayload::Resources(unsafe {
                        &*(ptr as *const MagmaSubmitResourcesInfo)
                    }));
                }
                _ => continue,
            }
        }
        None
    }
}

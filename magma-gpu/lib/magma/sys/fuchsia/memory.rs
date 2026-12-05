// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::collections::BTreeMap;
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::Mutex;

use crate::magma::defines::resolve_buffer_heaps;
use crate::magma::defines::MagmaBufferFlag;
use crate::magma::defines::MagmaCacheMode;
use crate::magma::defines::MagmaCreateBufferInfo;
use crate::magma::defines::MagmaHeap;
use crate::magma::defines::MagmaMappedMemoryRange;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::protocol::MagmaGpuMapFlags;
use crate::magma::protocol::MagmaHandleType;
use crate::magma::sys::fuchsia::fidl::magma_fidl_primary_import_object;
use crate::magma::sys::fuchsia::fidl::magma_fidl_primary_map_buffer;
use crate::magma::sys::fuchsia::fidl::magma_fidl_primary_release_object;
use crate::magma::sys::fuchsia::fidl::magma_fidl_primary_unmap_buffer;
use crate::magma::sys::fuchsia::fidl::zx_handle_duplicate;
use crate::magma::sys::fuchsia::fidl::zx_handle_t;
use crate::magma::sys::fuchsia::fidl::zx_status_to_result;
use crate::magma::sys::fuchsia::fidl::zx_vmar_map;
use crate::magma::sys::fuchsia::fidl::zx_vmar_root_self;
use crate::magma::sys::fuchsia::fidl::zx_vmar_unmap;
use crate::magma::sys::fuchsia::fidl::zx_vmo_create;
use crate::magma::sys::fuchsia::fidl::zx_vmo_get_size;
use crate::magma::sys::fuchsia::fidl::zx_vmo_op_range;
use crate::magma::sys::fuchsia::fidl::zx_vmo_set_cache_policy;
use crate::magma::sys::fuchsia::fidl::PrimaryConnection;
use crate::magma::sys::fuchsia::fidl::ZxHandle;
use crate::magma::sys::fuchsia::fidl::MAGMA_FIDL_MAP_FLAG_EXECUTE;
use crate::magma::sys::fuchsia::fidl::MAGMA_FIDL_MAP_FLAG_GROWABLE;
use crate::magma::sys::fuchsia::fidl::MAGMA_FIDL_MAP_FLAG_READ;
use crate::magma::sys::fuchsia::fidl::MAGMA_FIDL_MAP_FLAG_WRITE;
use crate::magma::sys::fuchsia::fidl::MAGMA_FIDL_OBJECT_TYPE_BUFFER;
use crate::magma::sys::fuchsia::fidl::ZX_CACHE_POLICY_WRITE_COMBINING;
use crate::magma::sys::fuchsia::fidl::ZX_HANDLE_INVALID;
use crate::magma::sys::fuchsia::fidl::ZX_RIGHT_SAME_RIGHTS;
use crate::magma::sys::fuchsia::fidl::ZX_VMO_OP_CACHE_CLEAN;
use crate::magma::sys::fuchsia::fidl::ZX_VMO_OP_CACHE_INVALIDATE;
use crate::magma::sys::fuchsia::fidl::ZX_VM_PERM_READ;
use crate::magma::sys::fuchsia::fidl::ZX_VM_PERM_WRITE;
use crate::magma::traits::BackendAddressSpace;
use crate::magma::traits::BackendBuffer;
use crate::magma::traits::GenericAddressSpace;
use crate::magma::traits::GenericBuffer;
use crate::util::FromRawDescriptor;
use crate::util::Handle as MagmaGpuHandle;
use crate::util::MappedRegion;
use crate::util::OwnedDescriptor;
use crate::util::RawDescriptor;
use crate::util::RawMapping;

#[derive(Debug, Clone, Copy)]
pub struct MappedRange {
    pub buffer_id: u64,
    pub gpu_va: u64,
    pub buffer_offset: u64,
    pub size: u64,
}

pub fn lookup_mapped_va(
    mappings: &Mutex<BTreeMap<u64, MappedRange>>,
    va: u64,
) -> Option<MappedRange> {
    let guard = mappings.lock().ok()?;
    let (_, range) = guard.range(..=va).next_back()?;
    if va < range.gpu_va.saturating_add(range.size) {
        Some(*range)
    } else {
        None
    }
}

pub struct FuchsiaAddressSpace {
    connection: Arc<PrimaryConnection>,
    mappings: Arc<Mutex<BTreeMap<u64, MappedRange>>>,
    supports_unmap_buffer: bool,
}

impl FuchsiaAddressSpace {
    pub fn new(
        connection: Arc<PrimaryConnection>,
        mappings: Arc<Mutex<BTreeMap<u64, MappedRange>>>,
        supports_unmap_buffer: bool,
    ) -> Self {
        Self {
            connection,
            mappings,
            supports_unmap_buffer,
        }
    }
}

impl GenericAddressSpace for FuchsiaAddressSpace {
    fn map_buffer_gpu(
        &self,
        buffer: &Arc<dyn BackendBuffer>,
        buffer_offset: u64,
        gpu_va: u64,
        size: u64,
        flags: MagmaGpuMapFlags,
    ) -> Result<()> {
        let buffer_id = buffer.object_id().ok_or(Error::InvalidArgs)?;
        let mut fidl_flags = 0u64;
        if flags.contains(MagmaGpuMapFlags::Read) {
            fidl_flags |= MAGMA_FIDL_MAP_FLAG_READ;
        }
        if flags.contains(MagmaGpuMapFlags::Write) {
            fidl_flags |= MAGMA_FIDL_MAP_FLAG_WRITE;
        }
        if flags.contains(MagmaGpuMapFlags::Execute) {
            fidl_flags |= MAGMA_FIDL_MAP_FLAG_EXECUTE;
        }
        if flags.contains(MagmaGpuMapFlags::GrowUp) || flags.contains(MagmaGpuMapFlags::GrowDown) {
            fidl_flags |= MAGMA_FIDL_MAP_FLAG_GROWABLE;
        }
        if fidl_flags == 0 {
            fidl_flags =
                MAGMA_FIDL_MAP_FLAG_READ | MAGMA_FIDL_MAP_FLAG_WRITE | MAGMA_FIDL_MAP_FLAG_EXECUTE;
        }

        self.connection.with_flow_control(0, |ch| unsafe {
            magma_fidl_primary_map_buffer(ch, gpu_va, buffer_id, buffer_offset, size, fidl_flags)
        })?;

        let mut mappings = self.mappings.lock().map_err(|_| Error::InternalError)?;
        mappings.insert(
            gpu_va,
            MappedRange {
                buffer_id,
                gpu_va,
                buffer_offset,
                size,
            },
        );
        Ok(())
    }

    fn unmap_buffer_gpu(&self, gpu_va: u64, _size: u64) -> Result<()> {
        let mapped = {
            let mut mappings = self.mappings.lock().map_err(|_| Error::InternalError)?;
            mappings.remove(&gpu_va)
        };

        let Some(mapped) = mapped else {
            return Ok(());
        };

        // msd-intel-gen does not implement MsdUnmapBuffer (returns
        // MAGMA_STATUS_UNIMPLEMENTED and closes the Primary channel); GPU
        // mappings are torn down when the buffer is released via ReleaseObject.
        if !self.supports_unmap_buffer {
            return Ok(());
        }

        self.connection.with_flow_control(0, |ch| unsafe {
            magma_fidl_primary_unmap_buffer(ch, gpu_va, mapped.buffer_id)
        })
    }
}

impl BackendAddressSpace for FuchsiaAddressSpace {}

struct FuchsiaMappedRegion {
    addr: usize,
    size: usize,
}

unsafe impl Send for FuchsiaMappedRegion {}
unsafe impl Sync for FuchsiaMappedRegion {}

unsafe impl MappedRegion for FuchsiaMappedRegion {
    fn as_ptr(&self) -> *mut u8 {
        self.addr as *mut u8
    }

    fn size(&self) -> usize {
        self.size
    }

    fn as_raw_mapping(&self) -> RawMapping {
        RawMapping {
            ptr: self.addr as u64,
            size: self.size as u64,
        }
    }
}

impl Drop for FuchsiaMappedRegion {
    fn drop(&mut self) {
        if self.addr != 0 && self.size != 0 {
            unsafe {
                zx_vmar_unmap(zx_vmar_root_self(), self.addr, self.size);
            }
        }
    }
}

pub struct FuchsiaBuffer {
    connection: Arc<PrimaryConnection>,
    vmo: ZxHandle,
    object_id: u64,
    size: usize,
    map_info: Option<u32>,
}

impl FuchsiaBuffer {
    pub fn new(
        connection: Arc<PrimaryConnection>,
        create_info: &MagmaCreateBufferInfo,
        mem_heaps: &[MagmaHeap],
    ) -> Result<Self> {
        let _resolved_heaps = resolve_buffer_heaps(mem_heaps, create_info)?;
        let is_scanout = create_info.flags.contains(MagmaBufferFlag::Scanout);
        if is_scanout && create_info.cache_mode.is_cached() {
            return Err(Error::InvalidArgs);
        }

        let mut vmo_raw: zx_handle_t = ZX_HANDLE_INVALID;
        let status = unsafe { zx_vmo_create(create_info.size, 0, &mut vmo_raw) };
        zx_status_to_result(status)?;
        let vmo = ZxHandle::new(vmo_raw);

        if create_info.cache_mode == MagmaCacheMode::WriteCombining
            || create_info.cache_mode == MagmaCacheMode::Uncached
            || is_scanout
        {
            let status =
                unsafe { zx_vmo_set_cache_policy(vmo.raw(), ZX_CACHE_POLICY_WRITE_COMBINING) };
            zx_status_to_result(status)?;
        }

        Self::from_vmo(connection, vmo, create_info.cache_mode.map_info())
    }

    pub fn from_vmo(
        connection: Arc<PrimaryConnection>,
        vmo: ZxHandle,
        map_info: Option<u32>,
    ) -> Result<Self> {
        let mut actual_size: u64 = 0;
        let status = unsafe { zx_vmo_get_size(vmo.raw(), &mut actual_size) };
        zx_status_to_result(status)?;

        let object_id = connection.alloc_object_id();

        let mut dup_raw: zx_handle_t = ZX_HANDLE_INVALID;
        let status = unsafe { zx_handle_duplicate(vmo.raw(), ZX_RIGHT_SAME_RIGHTS, &mut dup_raw) };
        zx_status_to_result(status)?;
        let dup = ZxHandle::new(dup_raw);

        connection.with_flow_control(actual_size, |ch| unsafe {
            magma_fidl_primary_import_object(
                ch,
                dup.release(),
                MAGMA_FIDL_OBJECT_TYPE_BUFFER,
                object_id,
                0,
            )
        })?;

        Ok(Self {
            connection,
            vmo,
            object_id,
            size: actual_size.try_into()?,
            map_info,
        })
    }

    fn cache_op(&self, op: u32, ranges: &[MagmaMappedMemoryRange]) -> Result<()> {
        if ranges.is_empty() {
            let status =
                unsafe { zx_vmo_op_range(self.vmo.raw(), op, 0, self.size as u64, null_mut(), 0) };
            return zx_status_to_result(status);
        }
        for range in ranges {
            let status = unsafe {
                zx_vmo_op_range(self.vmo.raw(), op, range.offset, range.size, null_mut(), 0)
            };
            zx_status_to_result(status)?;
        }
        Ok(())
    }
}

impl Drop for FuchsiaBuffer {
    fn drop(&mut self) {
        let _ = self.connection.with_flow_control(0, |ch| unsafe {
            magma_fidl_primary_release_object(ch, self.object_id, MAGMA_FIDL_OBJECT_TYPE_BUFFER)
        });
    }
}

impl GenericBuffer for FuchsiaBuffer {
    fn map(self: Arc<Self>) -> Result<Arc<dyn MappedRegion>> {
        let mut addr: usize = 0;
        let status = unsafe {
            zx_vmar_map(
                zx_vmar_root_self(),
                ZX_VM_PERM_READ | ZX_VM_PERM_WRITE,
                0,
                self.vmo.raw(),
                0,
                self.size,
                &mut addr,
            )
        };
        zx_status_to_result(status)?;
        Ok(Arc::new(FuchsiaMappedRegion {
            addr,
            size: self.size,
        }))
    }

    fn export(&self) -> Result<MagmaGpuHandle> {
        let mut dup_raw: zx_handle_t = ZX_HANDLE_INVALID;
        let status =
            unsafe { zx_handle_duplicate(self.vmo.raw(), ZX_RIGHT_SAME_RIGHTS, &mut dup_raw) };
        zx_status_to_result(status)?;
        let os_handle = unsafe { OwnedDescriptor::from_raw_descriptor(dup_raw as RawDescriptor) };
        Ok(MagmaGpuHandle {
            os_handle,
            handle_type: MagmaHandleType::MemZircon.bits(),
        })
    }

    fn invalidate(&self, _sync_flags: u64, ranges: &[MagmaMappedMemoryRange]) -> Result<()> {
        self.cache_op(ZX_VMO_OP_CACHE_INVALIDATE, ranges)
    }

    fn flush(&self, _sync_flags: u64, ranges: &[MagmaMappedMemoryRange]) -> Result<()> {
        self.cache_op(ZX_VMO_OP_CACHE_CLEAN, ranges)
    }

    fn get_map_info(&self) -> Option<u32> {
        self.map_info
    }

    fn object_id(&self) -> Option<u64> {
        Some(self.object_id)
    }
}

impl BackendBuffer for FuchsiaBuffer {}

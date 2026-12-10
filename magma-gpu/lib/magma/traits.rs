// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::any::Any;
use std::sync::Arc;
use std::time::Instant;

use crate::util::page_size;
use crate::util::Handle as MagmaGpuHandle;
use crate::util::MappedRegion;

use crate::magma::defines::MagmaAddressSpaceProperties;
use crate::magma::defines::MagmaBufferProperties;
use crate::magma::defines::MagmaCreateBufferInfo;
use crate::magma::defines::MagmaCreateQueueInfo;
use crate::magma::defines::MagmaCreateSemaphoreInfo;
use crate::magma::defines::MagmaHeap;
use crate::magma::defines::MagmaHeapBudget;
use crate::magma::defines::MagmaImageProperties;
use crate::magma::defines::MagmaImportBufferInfo;
use crate::magma::defines::MagmaMappedMemoryRange;
use crate::magma::defines::MagmaPhysicalDeviceInfo;
use crate::magma::defines::MagmaQueueFamilyProperties;
use crate::magma::defines::MagmaSubmitInfo;
use crate::magma::defines::MagmaSyncCapability;
use crate::magma::defines::MagmaSyncProperties;
use crate::magma::defines::MagmaSyncType;
use crate::magma::defines::MagmaTimestampProperties;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::protocol::MagmaGpuMapFlags;
use crate::magma::protocol::MagmaSemaphoreUseFlags;
use crate::magma::protocol::MagmaSemaphoreWaitFlags;
use crate::magma::protocol::MAGMA_TIMEOUT_INFINITE;
use crate::magma::ring::RingDeps;
use crate::magma::ring::RingSeqno;
use crate::magma::sys::platform::PlatformDevice;
use crate::magma::sys::platform::PlatformPhysicalDevice;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MagmaVendorQueryValue {
    Simple(u64),
    Buffer(Vec<u8>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MagmaVendorQueryResult {
    Simple(u64),
    Buffer(usize),
    /// Caller provided a buffer smaller than the payload; `buffer.len()` prefix
    /// bytes were copied and `required` is the full byte length.
    Incomplete {
        required: usize,
    },
}

pub fn write_vendor_query_bytes(bytes: &[u8], buffer: Option<&mut [u8]>) -> MagmaVendorQueryResult {
    let Some(buf) = buffer else {
        return MagmaVendorQueryResult::Buffer(bytes.len());
    };
    if buf.len() < bytes.len() {
        buf.copy_from_slice(&bytes[..buf.len()]);
        return MagmaVendorQueryResult::Incomplete {
            required: bytes.len(),
        };
    }
    buf[..bytes.len()].copy_from_slice(bytes);
    MagmaVendorQueryResult::Buffer(bytes.len())
}

pub trait GenericPhysicalDevice {
    fn create_device(
        self: Arc<Self>,
        device_info: &MagmaPhysicalDeviceInfo,
    ) -> Result<Arc<dyn BackendDevice>>;

    fn get_device_info(&self, _info: &mut MagmaPhysicalDeviceInfo) -> Result<()> {
        Ok(())
    }

    fn get_memory_heaps(&self) -> Result<Vec<MagmaHeap>>;

    fn get_queue_family_properties(&self) -> Result<Vec<MagmaQueueFamilyProperties>>;

    fn get_address_space_properties(&self) -> Result<MagmaAddressSpaceProperties> {
        Ok(MagmaAddressSpaceProperties::new(
            0,
            1u64 << 48,
            page_size().unwrap_or(4096),
        ))
    }

    fn get_timestamp_properties(&self) -> Result<MagmaTimestampProperties> {
        Ok(MagmaTimestampProperties::new(0))
    }

    fn get_sync_properties(&self) -> Result<MagmaSyncProperties> {
        Ok(MagmaSyncProperties::new(
            (MagmaSyncCapability::Binary
                | MagmaSyncCapability::Timeline
                | MagmaSyncCapability::CpuWait
                | MagmaSyncCapability::CpuSignal
                | MagmaSyncCapability::ExportSyncFile
                | MagmaSyncCapability::ImportSyncFile
                | MagmaSyncCapability::WaitAny)
                .bits(),
            u64::MAX,
        ))
    }

    fn query_vendor(
        &self,
        _query_id: u64,
        _buffer: Option<&mut [u8]>,
    ) -> Result<MagmaVendorQueryResult> {
        Err(Error::Unimplemented)
    }

    /// Exports static vendor queries supported by this physical device so
    /// transports such as Virtio-GPU / Kumquat can serialize them generically
    /// into the startup capset.
    fn export_vendor_queries(&self) -> Vec<(u64, MagmaVendorQueryValue)> {
        Vec::new()
    }
}

pub trait GenericDevice {
    fn get_memory_budget(&self, heap_idx: u32) -> Result<MagmaHeapBudget>;

    fn create_address_space(self: Arc<Self>) -> Result<Arc<dyn BackendAddressSpace>>;

    fn create_queue(
        self: Arc<Self>,
        address_space: &Arc<dyn BackendAddressSpace>,
        info: &MagmaCreateQueueInfo,
    ) -> Result<Arc<dyn BackendQueue>>;

    fn create_buffer(
        self: Arc<Self>,
        create_info: &MagmaCreateBufferInfo,
    ) -> Result<Arc<dyn BackendBuffer>>;

    fn import(self: Arc<Self>, _info: MagmaImportBufferInfo) -> Result<Arc<dyn BackendBuffer>>;

    fn create_semaphore(
        self: Arc<Self>,
        _info: &MagmaCreateSemaphoreInfo,
    ) -> Result<Arc<dyn BackendSemaphore>> {
        Err(Error::Unimplemented)
    }

    fn import_semaphore(
        self: Arc<Self>,
        _handle: MagmaGpuHandle,
    ) -> Result<Arc<dyn BackendSemaphore>> {
        Err(Error::Unimplemented)
    }
}

pub trait GenericBuffer {
    fn map(self: Arc<Self>) -> Result<Arc<dyn MappedRegion>>;

    fn export(&self) -> Result<MagmaGpuHandle>;

    fn invalidate(&self, sync_flags: u64, ranges: &[MagmaMappedMemoryRange]) -> Result<()>;

    fn flush(&self, sync_flags: u64, ranges: &[MagmaMappedMemoryRange]) -> Result<()>;

    fn get_map_info(&self) -> Option<u32>;

    fn get_properties(
        &self,
    ) -> Result<Option<(MagmaBufferProperties, Option<MagmaImageProperties>)>> {
        Ok(None)
    }

    fn as_gem_handle(&self) -> Option<u32> {
        None
    }

    fn id(&self) -> Option<u32> {
        self.as_gem_handle()
    }

    fn object_id(&self) -> Option<u64> {
        self.id().map(|id| id as u64)
    }

    fn pat_index(&self) -> u16 {
        0
    }

    fn record_submission(&self, _sync: RingSeqno) {}
}

pub trait GenericSemaphore {
    fn get_type(&self) -> MagmaSyncType {
        MagmaSyncType::Binary
    }

    fn is_timeline(&self) -> bool {
        self.get_type() == MagmaSyncType::Timeline
    }

    /// Wait until signaled or `rel_timeout_ns` elapses
    /// (relative ns; 0 = poll, `MAGMA_TIMEOUT_INFINITE` = infinite).
    fn wait(&self, _rel_timeout_ns: u64) -> Result<()> {
        Err(Error::Unimplemented)
    }

    fn signal(&self) -> Result<()> {
        Err(Error::Unimplemented)
    }

    fn reset(&self) -> Result<()> {
        Ok(())
    }

    /// Wait until `point` is reached or `rel_timeout_ns` elapses
    /// (relative ns; 0 = poll, `MAGMA_TIMEOUT_INFINITE` = infinite).
    fn timeline_wait(&self, _point: u64, _rel_timeout_ns: u64, _flags: u32) -> Result<()> {
        Err(Error::Unimplemented)
    }

    /// Wait for multiple semaphores until all (default) or any (`WaitAny`) are
    /// signaled, or until `rel_timeout_ns` elapses. Dispatched on `semaphores[0]`.
    fn wait_many(
        &self,
        semaphores: &[&Arc<dyn BackendSemaphore>],
        points: Option<&[u64]>,
        flags: u32,
        rel_timeout_ns: u64,
    ) -> Result<()> {
        if semaphores.is_empty() {
            return Ok(());
        }
        let wait_any = (flags & MagmaSemaphoreWaitFlags::WaitAny.bits()) != 0;
        if wait_any {
            return Err(Error::Unimplemented);
        }
        let wait_pending = (flags & MagmaSemaphoreWaitFlags::WaitPending.bits()) != 0;
        let single_flags = flags & !MagmaSemaphoreWaitFlags::WaitAny.bits();
        let start =
            (rel_timeout_ns != 0 && rel_timeout_ns != MAGMA_TIMEOUT_INFINITE).then(Instant::now);
        for (i, sem) in semaphores.iter().enumerate() {
            let remaining = match start {
                Some(t) => {
                    let elapsed = t.elapsed().as_nanos().min(u64::MAX as u128) as u64;
                    rel_timeout_ns.saturating_sub(elapsed)
                }
                None => rel_timeout_ns,
            };
            if sem.is_timeline() {
                let point = points.and_then(|pts| pts.get(i).copied()).unwrap_or(0);
                if point == 0 {
                    continue;
                }
                sem.timeline_wait(point, remaining, single_flags)?;
            } else if wait_pending {
                sem.timeline_wait(0, remaining, single_flags)?;
            } else {
                sem.wait(remaining)?;
            }
        }
        Ok(())
    }

    fn as_any(&self) -> Option<&dyn Any> {
        None
    }

    fn timeline_signal(&self, _point: u64) -> Result<()> {
        Err(Error::Unimplemented)
    }

    fn timeline_query(&self) -> Result<u64> {
        Err(Error::Unimplemented)
    }

    fn export_fence(&self) -> Result<MagmaGpuHandle> {
        Err(Error::Unimplemented)
    }

    fn import(&self, _handle: MagmaGpuHandle) -> Result<()> {
        Err(Error::Unimplemented)
    }

    fn as_raw_handle(&self) -> Option<u32> {
        None
    }

    fn object_id(&self) -> Option<u64> {
        None
    }

    fn use_flags(&self) -> MagmaSemaphoreUseFlags {
        MagmaSemaphoreUseFlags::empty()
    }

    fn install_fence_fd(&self, _fd: i32, _point: u64) -> Result<()> {
        Ok(())
    }

    fn export_wait_fence_fd(&self, _point: u64) -> Option<i32> {
        #[cfg(all(unix, not(target_os = "fuchsia")))]
        {
            self.as_raw_handle().and_then(|h| {
                let raw = h as i32;
                if raw >= 0 {
                    // SAFETY: duplicating a valid raw file descriptor.
                    let dup_fd = unsafe { libc::dup(raw) };
                    if dup_fd >= 0 {
                        Some(dup_fd)
                    } else {
                        None
                    }
                } else {
                    None
                }
            })
        }
        #[cfg(not(all(unix, not(target_os = "fuchsia"))))]
        {
            None
        }
    }
}

pub trait GenericAddressSpace {
    fn as_vm_id(&self) -> Option<u32> {
        None
    }

    fn get_properties(&self) -> Result<MagmaAddressSpaceProperties> {
        Err(Error::Unimplemented)
    }

    fn map_buffer_gpu(
        &self,
        _buffer: &Arc<dyn BackendBuffer>,
        _buffer_offset: u64,
        _gpu_va: u64,
        _size: u64,
        _flags: MagmaGpuMapFlags,
    ) -> Result<()> {
        Err(Error::Unimplemented)
    }

    fn unmap_buffer_gpu(&self, _gpu_va: u64, _size: u64) -> Result<()> {
        Err(Error::Unimplemented)
    }
}

pub trait GenericQueue {
    fn submit_command(&self, _submit_info: &MagmaSubmitInfo) -> Result<()> {
        Err(Error::Unimplemented)
    }

    fn check_status(&self) -> Result<()> {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VirtioSemaphoreOp {
    Wait(RingSeqno),
    Signal { sync: RingSeqno, point: u64 },
}

pub trait VirtioSemaphore {
    fn host_object_id(&self) -> u32;
    fn guest_syncobj_handle(&self) -> u32;
    fn has_imported_fence(&self) -> bool;
    fn last_ring_idx(&self) -> u32 {
        0
    }
    fn append_signal_ring_deps(&self, _deps: &mut RingDeps) {}
    fn record_submission(&self, _op: VirtioSemaphoreOp) {}
}

pub trait AsVirtioSemaphore {
    fn as_virtio_semaphore(&self) -> Option<&dyn VirtioSemaphore> {
        None
    }
}

pub trait BackendPhysicalDevice:
    PlatformPhysicalDevice + GenericPhysicalDevice + Send + Sync
{
}
pub trait BackendDevice: GenericDevice + PlatformDevice + Send + Sync {}
pub trait BackendAddressSpace: GenericAddressSpace + Send + Sync {}
pub trait BackendQueue: GenericQueue + Send + Sync {}
pub trait BackendBuffer: GenericBuffer + Send + Sync {}
pub trait BackendSemaphore: GenericSemaphore + AsVirtioSemaphore + Send + Sync {}

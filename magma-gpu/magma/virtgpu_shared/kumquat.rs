// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;

use crate::util::Handle as MagmaGpuHandle;
use crate::util::MappedRegion;
use crate::util::RawMapping;
use crate::util::WaitContext;
use crate::util::WaitTimeout;
use crate::util::MAGMA_GPU_HANDLE_TYPE_SIGNAL_EVENT_FD;
use crate::util::MAGMA_GPU_HANDLE_TYPE_SIGNAL_SYNC_FD;
use crate::virtgpu_kumquat::defines::VirtGpuResourceCreateBlob;
use crate::virtgpu_kumquat::defines::VIRTGPU_BLOB_FLAG_USE_MAPPABLE;
use crate::virtgpu_kumquat::defines::VIRTGPU_BLOB_FLAG_USE_SHAREABLE;
use crate::virtgpu_kumquat::defines::VIRTGPU_BLOB_MEM_HOST3D;
use crate::virtgpu_kumquat::defines::VIRTGPU_KUMQUAT_EXECBUF_FENCE_FD_OUT;
use crate::virtgpu_kumquat::defines::VIRTGPU_KUMQUAT_EXECBUF_RING_IDX;
use crate::virtgpu_kumquat::defines::VIRTGPU_KUMQUAT_EXECBUF_SHAREABLE_OUT;
use crate::virtgpu_kumquat::SyncObjWaitTarget;
use crate::virtgpu_kumquat::VirtGpuKumquat;

use crate::magma::device::PhysicalDevice;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::protocol::MagmaHandleType;
use crate::magma::protocol::MagmaVirtCapabilities;
use crate::magma::protocol::MAGMA_TIMEOUT_INFINITE;
use crate::magma::sys::platform::PlatformPhysicalDevice;
use crate::magma::traits::AsVirtGpu;
use crate::magma::traits::BackendPhysicalDevice;
use crate::magma::virtgpu_shared::decode_capabilities;
use crate::magma::virtgpu_shared::DecodedPhysicalDevice;
use crate::magma::virtgpu_shared::VirtGpuFeature;
use crate::magma::virtgpu_shared::VirtGpuFeatures;
use crate::magma::virtgpu_shared::VirtioGpuPhysicalTransport;
use crate::magma::virtgpu_shared::VirtioGpuTransport;

pub const VIRTGPU_KUMQUAT_CAPSET_MAGMA: u32 = 7;
const KUMQUAT_GPU_SOCKET_PATH: &str = "/tmp/kumquat-gpu-0";

pub struct KumquatVirtioGpuPhysicalDevice {
    socket_path: String,
    initial_virtgpu: Mutex<Option<VirtGpuKumquat>>,
    caps: MagmaVirtCapabilities,
    device: DecodedPhysicalDevice,
    pdev_idx: u32,
}

impl PlatformPhysicalDevice for KumquatVirtioGpuPhysicalDevice {}
impl AsVirtGpu for KumquatVirtioGpuPhysicalDevice {}
impl BackendPhysicalDevice for KumquatVirtioGpuPhysicalDevice {}

impl VirtioGpuPhysicalTransport for KumquatVirtioGpuPhysicalDevice {
    type Transport = KumquatVirtioGpu;

    fn device(&self) -> &DecodedPhysicalDevice {
        &self.device
    }

    fn open_transport(&self) -> Result<Arc<KumquatVirtioGpu>> {
        let virtgpu = match self
            .initial_virtgpu
            .lock()
            .map_err(|_| Error::InternalError)?
            .take()
        {
            Some(v) => v,
            None => VirtGpuKumquat::new(&self.socket_path)?,
        };
        Ok(Arc::new(KumquatVirtioGpu {
            virtgpu: Mutex::new(virtgpu),
            caps: self.caps,
            device: self.device.clone(),
            pdev_idx: self.pdev_idx,
            next_object_id: AtomicU32::new(1),
        }))
    }
}

pub struct KumquatVirtioGpu {
    virtgpu: Mutex<VirtGpuKumquat>,
    pub caps: MagmaVirtCapabilities,
    pub device: DecodedPhysicalDevice,
    pub pdev_idx: u32,
    pub next_object_id: AtomicU32,
}

struct KumquatMappedRegion {
    raw: RawMapping,
    physical_device: Arc<KumquatVirtioGpu>,
    bo_handle: u32,
}

impl Drop for KumquatMappedRegion {
    fn drop(&mut self) {
        if let Ok(mut virtgpu) = self.physical_device.virtgpu.lock() {
            let _ = virtgpu.unmap(self.bo_handle);
        }
    }
}

unsafe impl Send for KumquatMappedRegion {}
unsafe impl Sync for KumquatMappedRegion {}

unsafe impl MappedRegion for KumquatMappedRegion {
    fn as_ptr(&self) -> *mut u8 {
        self.raw.ptr as *mut u8
    }

    fn size(&self) -> usize {
        self.raw.size as usize
    }

    fn as_raw_mapping(&self) -> RawMapping {
        self.raw
    }
}

impl VirtioGpuTransport for KumquatVirtioGpu {
    fn caps(&self) -> &MagmaVirtCapabilities {
        &self.caps
    }

    fn device(&self) -> &DecodedPhysicalDevice {
        &self.device
    }

    fn pdev_idx(&self) -> u32 {
        self.pdev_idx
    }

    fn next_object_id(&self) -> u32 {
        self.next_object_id.fetch_add(1, Ordering::Relaxed)
    }

    fn init_context(&self) -> Result<()> {
        let mut virtgpu = self.virtgpu.lock().map_err(|_| Error::InternalError)?;
        let _ctx_id = virtgpu.context_create(VIRTGPU_KUMQUAT_CAPSET_MAGMA as u64, "magma")?;
        Ok(())
    }

    fn create_blob(&self, blob_id: u64, size: usize) -> Result<(u32, u32)> {
        let mut create_blob = VirtGpuResourceCreateBlob {
            blob_mem: VIRTGPU_BLOB_MEM_HOST3D,
            blob_flags: VIRTGPU_BLOB_FLAG_USE_MAPPABLE | VIRTGPU_BLOB_FLAG_USE_SHAREABLE,
            bo_handle: 0,
            res_handle: 0,
            size: size as u64,
            pad: 0,
            cmd_size: 0,
            cmd: 0,
            blob_id,
        };
        let mut virtgpu = self.virtgpu.lock().map_err(|_| Error::InternalError)?;
        virtgpu.resource_create_blob(&mut create_blob, &[])?;
        Ok((create_blob.bo_handle, create_blob.res_handle))
    }

    fn map_blob(
        self: &Arc<KumquatVirtioGpu>,
        bo_handle: u32,
        _size: usize,
    ) -> Result<Arc<dyn MappedRegion>> {
        let mut virtgpu = self.virtgpu.lock().map_err(|_| Error::InternalError)?;
        let raw_mapping = virtgpu.map(bo_handle)?;
        Ok(Arc::new(KumquatMappedRegion {
            raw: raw_mapping,
            physical_device: self.clone(),
            bo_handle,
        }))
    }

    fn export_blob(&self, bo_handle: u32) -> Result<MagmaGpuHandle> {
        let mut virtgpu = self.virtgpu.lock().map_err(|_| Error::InternalError)?;
        Ok(virtgpu.resource_export(bo_handle, 0)?)
    }

    fn close_blob(&self, bo_handle: u32) {
        if let Ok(mut virtgpu) = self.virtgpu.lock() {
            let _ = virtgpu.resource_unref(bo_handle);
        }
    }

    fn wait_blob(&self, bo_handle: u32) -> Result<()> {
        let mut virtgpu = self.virtgpu.lock().map_err(|_| Error::InternalError)?;
        Ok(virtgpu.wait(bo_handle)?)
    }

    fn submit_cmd(
        &self,
        cmd: &[u8],
        ring_idx: u32,
        bo_handles: &[u32],
        syncobjs: &[u32],
    ) -> Result<()> {
        let mut flags = VIRTGPU_KUMQUAT_EXECBUF_RING_IDX;
        if !syncobjs.is_empty() {
            flags |= VIRTGPU_KUMQUAT_EXECBUF_FENCE_FD_OUT | VIRTGPU_KUMQUAT_EXECBUF_SHAREABLE_OUT;
        }
        let mut virtgpu = self.virtgpu.lock().map_err(|_| Error::InternalError)?;
        let fence_opt = virtgpu.submit_command_handle(flags, bo_handles, cmd, ring_idx, &[])?;
        if let Some((&last, rest)) = syncobjs.split_last() {
            let fence = fence_opt.ok_or(Error::InternalError)?;
            for &handle in rest {
                virtgpu.syncobj_import(handle, fence.try_clone()?)?;
            }
            virtgpu.syncobj_import(last, fence)?;
        }
        Ok(())
    }

    fn syncobj_create(&self, initial_signaled: bool) -> Result<u32> {
        let mut virtgpu = self.virtgpu.lock().map_err(|_| Error::InternalError)?;
        let handle = virtgpu.syncobj_create()?;
        if initial_signaled {
            virtgpu.syncobj_signal(handle)?;
        }
        Ok(handle)
    }

    fn syncobj_destroy(&self, sync_handle: u32) {
        if let Ok(mut virtgpu) = self.virtgpu.lock() {
            let _ = virtgpu.syncobj_destroy(sync_handle);
        }
    }

    fn syncobj_wait(&self, sync_handle: u32, rel_timeout_ns: u64) -> Result<()> {
        self.syncobj_wait_many(&[sync_handle], true, rel_timeout_ns)
            .map(|_| ())
    }

    fn syncobj_wait_many(
        &self,
        sync_handles: &[u32],
        wait_any: bool,
        rel_timeout_ns: u64,
    ) -> Result<Vec<usize>> {
        if sync_handles.is_empty() {
            return Ok(Vec::new());
        }

        // Snapshot cloned fence descriptors under the lock, then drop the lock
        // before blocking in WaitContext so other threads can submit or signal.
        let targets = {
            let virtgpu = self.virtgpu.lock().map_err(|_| Error::InternalError)?;
            virtgpu.syncobj_prepare_wait(sync_handles)?
        };

        let mut already_signaled = Vec::new();
        let mut fences: Vec<Option<MagmaGpuHandle>> =
            (0..sync_handles.len()).map(|_| None).collect();
        let mut pending_count = 0usize;
        let mut has_unsignaled = false;

        for (idx, target) in targets.into_iter().enumerate() {
            match target {
                SyncObjWaitTarget::Signaled => already_signaled.push(idx),
                SyncObjWaitTarget::Fence(handle) => {
                    if handle.handle_type != MAGMA_GPU_HANDLE_TYPE_SIGNAL_SYNC_FD
                        && handle.handle_type != MAGMA_GPU_HANDLE_TYPE_SIGNAL_EVENT_FD
                    {
                        return Err(Error::InvalidArgs);
                    }
                    fences[idx] = Some(handle);
                    pending_count += 1;
                }
                SyncObjWaitTarget::Unsignaled => has_unsignaled = true,
            }
        }

        if wait_any {
            if !already_signaled.is_empty() {
                return Ok(already_signaled);
            }
            if pending_count == 0 {
                return Err(Error::TimedOut);
            }
        } else {
            if has_unsignaled {
                return Err(Error::TimedOut);
            }
            if pending_count == 0 {
                return Ok((0..sync_handles.len()).collect());
            }
        }

        let wait_ctx = WaitContext::new()?;
        for (idx, slot) in fences.iter().enumerate() {
            if let Some(ref handle) = slot {
                wait_ctx.add(idx as u64, &handle.os_handle)?;
            }
        }

        let start =
            (rel_timeout_ns != 0 && rel_timeout_ns != MAGMA_TIMEOUT_INFINITE).then(Instant::now);

        loop {
            let timeout = if rel_timeout_ns == 0 {
                WaitTimeout::Finite(Duration::ZERO)
            } else if rel_timeout_ns == MAGMA_TIMEOUT_INFINITE {
                WaitTimeout::NoTimeout
            } else {
                let elapsed = start.unwrap().elapsed().as_nanos().min(u64::MAX as u128) as u64;
                WaitTimeout::Finite(Duration::from_nanos(rel_timeout_ns.saturating_sub(elapsed)))
            };

            let events = wait_ctx.wait(timeout)?;
            let mut ready = Vec::new();
            for ev in events {
                if !ev.readable {
                    continue;
                }
                let idx = ev.connection_id as usize;
                if let Some(handle) = fences.get_mut(idx).and_then(|s| s.take()) {
                    let _ = wait_ctx.delete(&handle.os_handle);
                    pending_count -= 1;
                    ready.push(idx);
                }
            }

            if ready.is_empty() {
                return Err(Error::TimedOut);
            }

            if let Ok(mut virtgpu) = self.virtgpu.lock() {
                for &idx in &ready {
                    virtgpu.syncobj_mark_signaled(sync_handles[idx]);
                }
            }

            if wait_any {
                return Ok(ready);
            }
            if pending_count == 0 {
                return Ok((0..sync_handles.len()).collect());
            }
        }
    }

    fn syncobj_signal(&self, sync_handle: u32) -> Result<()> {
        let mut virtgpu = self.virtgpu.lock().map_err(|_| Error::InternalError)?;
        Ok(virtgpu.syncobj_signal(sync_handle)?)
    }

    fn syncobj_reset(&self, sync_handle: u32) -> Result<()> {
        let mut virtgpu = self.virtgpu.lock().map_err(|_| Error::InternalError)?;
        Ok(virtgpu.syncobj_reset(sync_handle)?)
    }

    fn syncobj_export(&self, sync_handle: u32, is_cpu_signaled: bool) -> Result<MagmaGpuHandle> {
        if is_cpu_signaled {
            let (signaler, waiter) = crate::util::create_event_pair()?;
            signaler.signal()?;
            let handle: MagmaGpuHandle = waiter.into();
            let mut virtgpu = self.virtgpu.lock().map_err(|_| Error::InternalError)?;
            virtgpu.syncobj_import(sync_handle, handle.try_clone()?)?;
            return Ok(handle);
        }
        let mut virtgpu = self.virtgpu.lock().map_err(|_| Error::InternalError)?;
        Ok(virtgpu.syncobj_export(sync_handle)?)
    }

    fn syncobj_import(&self, sync_handle: u32, handle: MagmaGpuHandle) -> Result<()> {
        if handle.handle_type != MagmaHandleType::SignalSyncFd.bits()
            && handle.handle_type != MagmaHandleType::SignalEventFd.bits()
        {
            return Err(Error::InvalidArgs);
        }
        let mut virtgpu = self.virtgpu.lock().map_err(|_| Error::InternalError)?;
        Ok(virtgpu.syncobj_import(sync_handle, handle)?)
    }
}

pub fn enumerate_devices() -> Result<Vec<PhysicalDevice>> {
    let first_virtgpu = VirtGpuKumquat::new(KUMQUAT_GPU_SOCKET_PATH)?;

    let features = VirtGpuFeatures::new(|param| {
        let _ = first_virtgpu.get_param(param);
    });

    if !features.support(VirtGpuFeature::ResourceBlob)
        || !features.support(VirtGpuFeature::ContextInit)
        || !features.support_capset(VIRTGPU_KUMQUAT_CAPSET_MAGMA)
    {
        return Err(Error::Unimplemented);
    }

    let capset_size = first_virtgpu.get_capset_size(VIRTGPU_KUMQUAT_CAPSET_MAGMA)?;
    let mut caps_bytes = vec![0u8; capset_size];
    first_virtgpu.get_caps(VIRTGPU_KUMQUAT_CAPSET_MAGMA, &mut caps_bytes)?;
    let decoded = decode_capabilities(&caps_bytes)?;

    let mut devices: Vec<PhysicalDevice> = Vec::new();
    let mut first_virtgpu_opt = Some(first_virtgpu);

    for (idx, dev) in decoded.devices.into_iter().enumerate() {
        let info = dev.info;
        let kumquat = Arc::new(KumquatVirtioGpuPhysicalDevice {
            socket_path: KUMQUAT_GPU_SOCKET_PATH.to_string(),
            initial_virtgpu: Mutex::new(first_virtgpu_opt.take()),
            caps: decoded.caps,
            device: dev,
            pdev_idx: idx as u32,
        });
        devices.push(PhysicalDevice::new(kumquat, info));
    }

    Ok(devices)
}

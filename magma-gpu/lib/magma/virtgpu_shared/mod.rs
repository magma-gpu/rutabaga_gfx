// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

#![allow(dead_code)]

mod device;
pub mod kumquat;
mod memory;
mod queue;
mod semaphore;

pub use device::VirtioGpu;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use crate::util::Handle as MagmaGpuHandle;
use crate::util::MappedRegion;
use crate::util::Reader;
use crate::virtgpu_kumquat::defines::VirtGpuParam;
use crate::virtgpu_kumquat::defines::VIRTGPU_KUMQUAT_PARAM_3D_FEATURES;
use crate::virtgpu_kumquat::defines::VIRTGPU_KUMQUAT_PARAM_CAPSET_QUERY_FIX;
use crate::virtgpu_kumquat::defines::VIRTGPU_KUMQUAT_PARAM_CONTEXT_INIT;
use crate::virtgpu_kumquat::defines::VIRTGPU_KUMQUAT_PARAM_CREATE_GUEST_HANDLE;
use crate::virtgpu_kumquat::defines::VIRTGPU_KUMQUAT_PARAM_CROSS_DEVICE;
use crate::virtgpu_kumquat::defines::VIRTGPU_KUMQUAT_PARAM_EXPLICIT_DEBUG_NAME;
use crate::virtgpu_kumquat::defines::VIRTGPU_KUMQUAT_PARAM_FENCE_PASSING;
use crate::virtgpu_kumquat::defines::VIRTGPU_KUMQUAT_PARAM_HOST_VISIBLE;
use crate::virtgpu_kumquat::defines::VIRTGPU_KUMQUAT_PARAM_RESOURCE_BLOB;
use crate::virtgpu_kumquat::defines::VIRTGPU_KUMQUAT_PARAM_SUPPORTED_CAPSET_IDS;

use crate::magma::decoder::decode_extensible_struct;
use crate::magma::defines::MagmaAddressSpaceProperties;
use crate::magma::defines::MagmaHeap;
use crate::magma::defines::MagmaPhysicalDeviceInfo;
use crate::magma::defines::MagmaQueueFamilyProperties;
use crate::magma::defines::MagmaSyncCapability;
use crate::magma::defines::MagmaSyncProperties;
use crate::magma::defines::MagmaTimestampProperties;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::protocol::MagmaExtensibleStruct;
use crate::magma::protocol::MagmaVirtCapabilities;
use crate::magma::protocol::MAGMA_TIMEOUT_INFINITE;
use crate::magma::traits::write_vendor_query_bytes;
use crate::magma::traits::BackendBuffer;
use crate::magma::traits::BackendDevice;
use crate::magma::traits::GenericPhysicalDevice;
use crate::magma::traits::MagmaVendorQueryResult;
use crate::magma::traits::MagmaVendorQueryValue;

#[repr(usize)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum VirtGpuFeature {
    GpuRendering = 0,
    CapsetQueryFix = 1,
    ResourceBlob = 2,
    HostVisible = 3,
    CrossDevice = 4,
    ContextInit = 5,
    SupportedCapsetIds = 6,
    ExplicitDebugName = 7,
    FencePassing = 8,
    CreateGuestHandle = 9,
}

pub struct VirtGpuFeatures {
    params: [VirtGpuParam; 10],
}

#[derive(Default, Clone, Debug)]
pub struct DecodedCapabilities {
    pub caps: MagmaVirtCapabilities,
    pub devices: Vec<DecodedPhysicalDevice>,
}

#[derive(Default, Clone, Debug)]
pub struct DecodedPhysicalDevice {
    pub info: MagmaPhysicalDeviceInfo,
    pub memory_heaps: Vec<MagmaHeap>,
    pub address_space_properties: Option<MagmaAddressSpaceProperties>,
    pub timestamp_properties: Option<MagmaTimestampProperties>,
    pub sync_properties: Option<MagmaSyncProperties>,
    pub vendor_queries: BTreeMap<u64, MagmaVendorQueryValue>,
}

pub trait VirtioGpuTransport: Send + Sync + 'static {
    fn caps(&self) -> &MagmaVirtCapabilities;
    fn device(&self) -> &DecodedPhysicalDevice;
    fn pdev_idx(&self) -> u32;
    fn next_object_id(&self) -> u32;
    fn init_context(&self) -> Result<()>;
    fn create_blob(&self, blob_id: u64, size: usize) -> Result<(u32, u32)>;
    fn import_blob(&self, _handle: MagmaGpuHandle) -> Result<(u32, u32, usize)> {
        Err(Error::Unimplemented)
    }
    fn register_buffer(&self, _buffer: &Arc<dyn BackendBuffer>) {}
    fn find_buffer(&self, _bo_handle: u32) -> Option<Arc<dyn BackendBuffer>> {
        None
    }
    fn map_blob(self: &Arc<Self>, bo_handle: u32, size: usize) -> Result<Arc<dyn MappedRegion>>;
    fn export_blob(&self, bo_handle: u32) -> Result<MagmaGpuHandle>;
    fn close_blob(&self, bo_handle: u32);
    fn wait_blob(&self, bo_handle: u32) -> Result<()>;
    fn submit_cmd(
        &self,
        cmd: &[u8],
        ring_idx: u32,
        bo_handles: &[u32],
        syncobjs: &[u32],
    ) -> Result<()>;
    fn syncobj_create(&self, initial_signaled: bool) -> Result<u32>;
    fn syncobj_destroy(&self, sync_handle: u32);
    fn syncobj_wait(&self, sync_handle: u32, rel_timeout_ns: u64) -> Result<()>;
    fn syncobj_wait_many(
        &self,
        sync_handles: &[u32],
        wait_any: bool,
        rel_timeout_ns: u64,
    ) -> Result<Vec<usize>> {
        if sync_handles.is_empty() {
            return Ok(Vec::new());
        }
        if wait_any {
            return Err(Error::Unimplemented);
        }
        let start =
            (rel_timeout_ns != 0 && rel_timeout_ns != MAGMA_TIMEOUT_INFINITE).then(Instant::now);
        for &sync_handle in sync_handles {
            let remaining = match start {
                Some(t) => {
                    let elapsed = t.elapsed().as_nanos().min(u64::MAX as u128) as u64;
                    rel_timeout_ns.saturating_sub(elapsed)
                }
                None => rel_timeout_ns,
            };
            self.syncobj_wait(sync_handle, remaining)?;
        }
        Ok((0..sync_handles.len()).collect())
    }
    fn syncobj_signal(&self, sync_handle: u32) -> Result<()>;
    fn syncobj_reset(&self, _sync_handle: u32) -> Result<()> {
        Ok(())
    }
    fn syncobj_export(&self, sync_handle: u32, is_cpu_signaled: bool) -> Result<MagmaGpuHandle>;
    fn syncobj_import(&self, sync_handle: u32, handle: MagmaGpuHandle) -> Result<()>;
}

impl VirtGpuFeatures {
    pub fn new<F>(mut query: F) -> VirtGpuFeatures
    where
        F: FnMut(&mut VirtGpuParam),
    {
        let mut params = [
            VirtGpuParam::new(VIRTGPU_KUMQUAT_PARAM_3D_FEATURES),
            VirtGpuParam::new(VIRTGPU_KUMQUAT_PARAM_CAPSET_QUERY_FIX),
            VirtGpuParam::new(VIRTGPU_KUMQUAT_PARAM_RESOURCE_BLOB),
            VirtGpuParam::new(VIRTGPU_KUMQUAT_PARAM_HOST_VISIBLE),
            VirtGpuParam::new(VIRTGPU_KUMQUAT_PARAM_CROSS_DEVICE),
            VirtGpuParam::new(VIRTGPU_KUMQUAT_PARAM_CONTEXT_INIT),
            VirtGpuParam::new(VIRTGPU_KUMQUAT_PARAM_SUPPORTED_CAPSET_IDS),
            VirtGpuParam::new(VIRTGPU_KUMQUAT_PARAM_EXPLICIT_DEBUG_NAME),
            VirtGpuParam::new(VIRTGPU_KUMQUAT_PARAM_FENCE_PASSING),
            VirtGpuParam::new(VIRTGPU_KUMQUAT_PARAM_CREATE_GUEST_HANDLE),
        ];
        for param in params.iter_mut() {
            query(param);
        }
        VirtGpuFeatures { params }
    }

    pub fn support(&self, feature: VirtGpuFeature) -> bool {
        self.params[feature as usize].value != 0
    }

    pub fn support_capset(&self, capset_id: u32) -> bool {
        (self.params[VirtGpuFeature::SupportedCapsetIds as usize].value & (1 << capset_id)) != 0
    }
}

impl std::ops::Index<VirtGpuFeature> for VirtGpuFeatures {
    type Output = u64;

    fn index(&self, feature: VirtGpuFeature) -> &u64 {
        &self.params[feature as usize].value
    }
}

pub fn validate_ring_buffer_len(len: u64) -> Result<usize> {
    const MIN_RING_BUFFER_LEN: u64 = 4096;
    const MAX_RING_BUFFER_LEN: u64 = 256 * 1024 * 1024; // 256 MB

    if !(MIN_RING_BUFFER_LEN..=MAX_RING_BUFFER_LEN).contains(&len) || (len & 4095) != 0 {
        return Err(Error::InvalidArgs);
    }

    Ok(len as usize)
}

pub fn decode_capabilities(buf: &[u8]) -> Result<DecodedCapabilities> {
    let mut reader = Reader::new(buf);
    let mut decoded = DecodedCapabilities::default();
    let mut current_device: Option<DecodedPhysicalDevice> = None;

    while let Some(ext) = decode_extensible_struct(&mut reader) {
        match ext {
            MagmaExtensibleStruct::VirtCapabilities(caps) => {
                validate_ring_buffer_len(caps.ring_buffer_len)?;
                decoded.caps = caps;
            }
            MagmaExtensibleStruct::PhysicalDeviceInfo(info) => {
                if let Some(dev) = current_device.take() {
                    decoded.devices.push(dev);
                }
                current_device = Some(DecodedPhysicalDevice {
                    info,
                    ..Default::default()
                });
            }
            MagmaExtensibleStruct::PhysicalDeviceMemoryHeap(mh) => {
                if let Some(ref mut dev) = current_device {
                    dev.memory_heaps.push(MagmaHeap {
                        heap_size: mh.heap_size,
                        heap_flags: mh.heap_flags,
                        supported_cache_modes: mh.supported_cache_modes,
                        supported_flags: mh.supported_flags,
                        _padding: 0,
                    });
                }
            }
            MagmaExtensibleStruct::AddressSpaceProperties(asp) => {
                if let Some(ref mut dev) = current_device {
                    dev.address_space_properties = Some(asp);
                }
            }
            MagmaExtensibleStruct::TimestampProperties(tsp) => {
                if let Some(ref mut dev) = current_device {
                    dev.timestamp_properties = Some(tsp);
                }
            }
            MagmaExtensibleStruct::SyncProperties(sp) => {
                if let Some(ref mut dev) = current_device {
                    dev.sync_properties = Some(sp);
                }
            }
            MagmaExtensibleStruct::VirtVendorQuery(vq) => {
                if let Some(ref mut dev) = current_device {
                    let val = if vq.is_buffer != 0 {
                        MagmaVendorQueryValue::Buffer(vq.data)
                    } else {
                        MagmaVendorQueryValue::Simple(vq.result)
                    };
                    dev.vendor_queries.insert(vq.query_id, val);
                }
            }
            _ => {}
        }
    }

    if let Some(dev) = current_device {
        decoded.devices.push(dev);
    }

    validate_ring_buffer_len(decoded.caps.ring_buffer_len)?;
    if decoded.devices.len() != decoded.caps.num_physical_devices as usize {
        return Err(Error::InvalidArgs);
    }

    Ok(decoded)
}

pub trait VirtioGpuPhysicalTransport: Send + Sync + 'static {
    type Transport: VirtioGpuTransport;
    fn device(&self) -> &DecodedPhysicalDevice;
    fn open_transport(&self) -> Result<Arc<Self::Transport>>;
}

impl<P: VirtioGpuPhysicalTransport> GenericPhysicalDevice for P {
    fn create_device(
        self: Arc<P>,
        _info: &MagmaPhysicalDeviceInfo,
    ) -> Result<Arc<dyn BackendDevice>> {
        let transport = self.open_transport()?;
        Ok(Arc::new(VirtioGpu::new(transport)?))
    }

    fn get_device_info(&self, info: &mut MagmaPhysicalDeviceInfo) -> Result<()> {
        *info = self.device().info;
        Ok(())
    }

    fn get_memory_heaps(&self) -> Result<Vec<MagmaHeap>> {
        Ok(self.device().memory_heaps.clone())
    }

    fn get_queue_family_properties(&self) -> Result<Vec<MagmaQueueFamilyProperties>> {
        let info = &self.device().info;
        let count = info.queue_family_count as usize;
        Ok(info.queue_families[..count.min(info.queue_families.len())].to_vec())
    }

    fn get_address_space_properties(&self) -> Result<MagmaAddressSpaceProperties> {
        Ok(self
            .device()
            .address_space_properties
            .unwrap_or_else(|| MagmaAddressSpaceProperties::new(0, 1u64 << 48, 4096)))
    }

    fn get_timestamp_properties(&self) -> Result<MagmaTimestampProperties> {
        Ok(self
            .device()
            .timestamp_properties
            .unwrap_or_else(|| MagmaTimestampProperties::new(0)))
    }

    fn get_sync_properties(&self) -> Result<MagmaSyncProperties> {
        Ok(self.device().sync_properties.unwrap_or_else(|| {
            MagmaSyncProperties::new(
                (MagmaSyncCapability::Binary
                    | MagmaSyncCapability::Timeline
                    | MagmaSyncCapability::CpuWait
                    | MagmaSyncCapability::CpuSignal
                    | MagmaSyncCapability::ExportSyncFile
                    | MagmaSyncCapability::ImportSyncFile
                    | MagmaSyncCapability::WaitAny)
                    .bits(),
                u64::MAX,
            )
        }))
    }

    fn query_vendor(
        &self,
        query_id: u64,
        buffer: Option<&mut [u8]>,
    ) -> Result<MagmaVendorQueryResult> {
        match self.device().vendor_queries.get(&query_id) {
            Some(MagmaVendorQueryValue::Simple(val)) => Ok(MagmaVendorQueryResult::Simple(*val)),
            Some(MagmaVendorQueryValue::Buffer(bytes)) => {
                Ok(write_vendor_query_bytes(bytes, buffer))
            }
            None => Err(Error::Unimplemented),
        }
    }

    fn export_vendor_queries(&self) -> Vec<(u64, MagmaVendorQueryValue)> {
        self.device()
            .vendor_queries
            .iter()
            .map(|(&k, v)| (k, v.clone()))
            .collect()
    }
}

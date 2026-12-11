// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::sync::Arc;
use std::sync::Mutex;

use magma_gpu::magma::encoder::Encoder;
use magma_gpu::magma::enumerate_devices;
use magma_gpu::magma::protocol::*;
use magma_gpu::magma::MagmaPhysicalDeviceFlags;
use magma_gpu::magma::MagmaVendorQueryValue;
use magma_gpu::magma::PhysicalDevice;
use magma_gpu::util::page_size;
use magma_gpu::util::round_up_to_page_size;
use magma_gpu::util::Error as MagmaGpuError;

use crate::magma::context::MagmaVirtioGpuContext;
use crate::magma::sync_thread::MagmaVirtioGpuSyncThread;
use crate::magma::thread::MagmaVirtioGpuThreadPool;
use crate::rutabaga_core::RutabagaComponent;
use crate::rutabaga_core::RutabagaContext;
use crate::rutabaga_gralloc::RutabagaGralloc;
#[cfg(target_os = "android")]
use crate::rutabaga_gralloc::RutabagaGrallocBackendFlags;
use crate::rutabaga_utils::RutabagaFenceHandler;
use crate::rutabaga_utils::RutabagaResult;

pub struct MagmaVirtioGpu {
    caps_bytes: Vec<u8>,
    physical_devices: Vec<PhysicalDevice>,
    gralloc: Option<Arc<Mutex<RutabagaGralloc>>>,
    _fence_handler: RutabagaFenceHandler,
    pool: Arc<MagmaVirtioGpuThreadPool>,
    sync_thread: Arc<MagmaVirtioGpuSyncThread>,
}

fn encode_capabilities(
    caps: &MagmaVirtCapabilities,
    devices: &[PhysicalDevice],
    supports_dedicated_image_alloc: bool,
) -> Result<Vec<u8>, MagmaGpuError> {
    let mut encoder = Encoder::new(Vec::new());
    let mut caps = *caps;
    caps.header.stype = MAGMA_STRUCTURE_TYPE_VIRT_CAPABILITIES;
    caps.header.size = std::mem::size_of::<MagmaVirtCapabilities>() as u32;
    encoder.encode_virt_capabilities(&caps)?;
    for dev in devices {
        let mut info = *dev.info();
        info.header.stype = MAGMA_STRUCTURE_TYPE_PHYSICAL_DEVICE_INFO;
        info.header.size = std::mem::size_of::<MagmaPhysicalDeviceInfo>() as u32;
        if supports_dedicated_image_alloc {
            info.flags |= MagmaPhysicalDeviceFlags::DedicatedImageAlloc.bits();
        }
        encoder.encode_physical_device_info(&info)?;
        if let Ok(mem_heaps) = dev.get_memory_heaps() {
            for mh in &mem_heaps {
                let ext_mh = MagmaPhysicalDeviceMemoryHeap {
                    header: MagmaStructureTypeHeader {
                        stype: MAGMA_STRUCTURE_TYPE_PHYSICAL_DEVICE_MEMORY_HEAP,
                        size: std::mem::size_of::<MagmaPhysicalDeviceMemoryHeap>() as u32,
                        p_next: 0,
                    },
                    heap_size: mh.heap_size,
                    heap_flags: mh.heap_flags,
                    supported_cache_modes: mh.supported_cache_modes,
                    supported_flags: mh.supported_flags,
                    _padding: 0,
                };
                encoder.encode_physical_device_memory_heap(&ext_mh)?;
            }
        }
        if let Ok(as_props) = dev.get_address_space_properties() {
            encoder.encode_address_space_properties(&as_props)?;
        }
        if let Ok(ts_props) = dev.get_timestamp_properties() {
            encoder.encode_timestamp_properties(&ts_props)?;
        }
        if let Ok(sync_props) = dev.get_sync_properties() {
            encoder.encode_sync_properties(&sync_props)?;
        }
        for (query_id, val) in dev.export_vendor_queries() {
            let entry = match val {
                MagmaVendorQueryValue::Simple(result) => MagmaVirtVendorQuery {
                    header: MagmaStructureTypeHeader {
                        stype: MAGMA_STRUCTURE_TYPE_VIRT_VENDOR_QUERY,
                        size: std::mem::size_of::<MagmaVirtVendorQueryHeader>() as u32,
                        p_next: 0,
                    },
                    query_id,
                    result,
                    is_buffer: 0,
                    data_size: 0,
                    data: Vec::new(),
                },
                MagmaVendorQueryValue::Buffer(data) => MagmaVirtVendorQuery {
                    header: MagmaStructureTypeHeader {
                        stype: MAGMA_STRUCTURE_TYPE_VIRT_VENDOR_QUERY,
                        size: (std::mem::size_of::<MagmaVirtVendorQueryHeader>() + data.len())
                            as u32,
                        p_next: 0,
                    },
                    query_id,
                    result: 0,
                    is_buffer: 1,
                    data_size: data.len() as u32,
                    data,
                },
            };
            encoder.encode_virt_vendor_query(&entry)?;
        }
    }
    Ok(encoder.into_inner())
}

// Fits 4KiB reply plus multiple 8KiB payloads.
pub const RING_BUFFER_SIZE: u64 = 32768;

pub fn ring_buffer_len() -> u64 {
    round_up_to_page_size(RING_BUFFER_SIZE).unwrap_or(RING_BUFFER_SIZE)
}

impl MagmaVirtioGpu {
    /// Initializes the magma component.
    pub fn init(fence_handler: RutabagaFenceHandler) -> RutabagaResult<Box<dyn RutabagaComponent>> {
        let physical_devices = enumerate_devices(None).map_err(|_| MagmaGpuError::Unsupported)?;
        #[cfg(target_os = "android")]
        let gralloc = match RutabagaGralloc::new(RutabagaGrallocBackendFlags::new()) {
            Ok(gralloc) => Some(Arc::new(Mutex::new(gralloc))),
            Err(err) => {
                log::warn!("failed to initialize RutabagaGralloc for Magma: {err:?}");
                None
            }
        };
        #[cfg(not(target_os = "android"))]
        let gralloc: Option<Arc<Mutex<RutabagaGralloc>>> = None;

        let supports_dedicated_image_alloc = gralloc
            .as_ref()
            .is_some_and(|g| g.lock().unwrap().supports_external_gpu_memory());
        let host_page_size = page_size().unwrap_or(4096) as u32;
        let caps = MagmaVirtCapabilities {
            capset_version: 1,
            num_physical_devices: physical_devices.len() as u32,
            host_page_size,
            ring_buffer_len: ring_buffer_len(),
            ..Default::default()
        };

        let caps_bytes =
            encode_capabilities(&caps, &physical_devices, supports_dedicated_image_alloc)?;

        let pool = MagmaVirtioGpuThreadPool::new();
        let sync_thread = Arc::new(MagmaVirtioGpuSyncThread::new(fence_handler.clone())?);

        Ok(Box::new(MagmaVirtioGpu {
            caps_bytes,
            physical_devices,
            gralloc,
            _fence_handler: fence_handler,
            pool,
            sync_thread,
        }))
    }
}

impl RutabagaComponent for MagmaVirtioGpu {
    fn get_capset_info(&self, _capset_id: u32) -> (u32, u32) {
        (1u32, self.caps_bytes.len() as u32)
    }

    fn get_capset(&self, _capset_id: u32, _version: u32) -> Vec<u8> {
        self.caps_bytes.clone()
    }

    fn create_context(
        &self,
        _ctx_id: u32,
        _context_init: u32,
        context_name: Option<&str>,
        fence_handler: RutabagaFenceHandler,
    ) -> RutabagaResult<Box<dyn RutabagaContext>> {
        Ok(Box::new(MagmaVirtioGpuContext::new(
            context_name,
            fence_handler,
            self.physical_devices.clone(),
            self.gralloc.clone(),
            self.pool.clone(),
            self.sync_thread.clone(),
        )))
    }
}

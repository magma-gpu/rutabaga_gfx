// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::ptr::null_mut;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::sync::Mutex;

use log::debug;
use log::error;
use zerocopy::IntoBytes;
use zerocopy::TryFromBytes;

use crate::magma::defines::resolve_buffer_heaps;
use crate::magma::defines::MagmaAddressSpaceProperties;
use crate::magma::defines::MagmaBufferFlag;
use crate::magma::defines::MagmaCacheMode;
use crate::magma::defines::MagmaCreateBufferInfo;
use crate::magma::defines::MagmaCreateQueueInfo;
use crate::magma::defines::MagmaCreateSemaphoreInfo;
use crate::magma::defines::MagmaEnumeratePhysicalDevicesInfo;
use crate::magma::defines::MagmaFuchsiaEnumerateInfo;
use crate::magma::defines::MagmaHeap;
use crate::magma::defines::MagmaHeapBudget;
use crate::magma::defines::MagmaHeapFlag;
use crate::magma::defines::MagmaImportBufferInfo;
use crate::magma::defines::MagmaPhysicalDeviceInfo;
use crate::magma::defines::MagmaQueueFamilyProperties;
use crate::magma::defines::MagmaQueueFlags;
use crate::magma::defines::MagmaSyncCapability;
use crate::magma::defines::MagmaSyncProperties;
use crate::magma::defines::MagmaTimestampProperties;
use crate::magma::defines::MAGMA_BUS_TYPE_PCI;
use crate::magma::defines::MAGMA_VENDOR_ID_INTEL;
use crate::magma::device::matches_enumerate_info;
use crate::magma::device::PhysicalDevice;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::sys::fuchsia::fidl::magma_fidl_device_connect2;
use crate::magma::sys::fuchsia::fidl::magma_fidl_device_query;
use crate::magma::sys::fuchsia::fidl::magma_fidl_get_current_thread_koid;
use crate::magma::sys::fuchsia::fidl::magma_fidl_open_devices_in_dir;
use crate::magma::sys::fuchsia::fidl::zx_handle_t;
use crate::magma::sys::fuchsia::fidl::zx_status_to_result;
use crate::magma::sys::fuchsia::fidl::zx_system_get_physmem;
use crate::magma::sys::fuchsia::fidl::zx_vmo_read;
use crate::magma::sys::fuchsia::fidl::PrimaryConnection;
use crate::magma::sys::fuchsia::fidl::ZxHandle;
use crate::magma::sys::fuchsia::fidl::MAGMA_INTEL_GEN_QUERY_GTT_SIZE;
use crate::magma::sys::fuchsia::fidl::MAGMA_INTEL_GEN_QUERY_TIMESTAMP_FREQUENCY;
use crate::magma::sys::fuchsia::fidl::MAGMA_INTEL_GEN_QUERY_TOPOLOGY;
use crate::magma::sys::fuchsia::fidl::MAGMA_QUERY_DEVICE_ID;
use crate::magma::sys::fuchsia::fidl::MAGMA_QUERY_MAXIMUM_INFLIGHT_PARAMS;
use crate::magma::sys::fuchsia::fidl::MAGMA_QUERY_VENDOR_ID;
use crate::magma::sys::fuchsia::fidl::ZX_HANDLE_INVALID;
use crate::magma::sys::fuchsia::fidl::ZX_OK;
use crate::magma::sys::fuchsia::memory::FuchsiaAddressSpace;
use crate::magma::sys::fuchsia::memory::FuchsiaBuffer;
use crate::magma::sys::fuchsia::memory::MappedRange;
use crate::magma::sys::fuchsia::queue::FuchsiaQueue;
use crate::magma::sys::fuchsia::semaphore::FuchsiaSemaphore;
use crate::magma::sys::fuchsia::PlatformDevice;
use crate::magma::sys::fuchsia::PlatformPhysicalDevice;
use crate::magma::traits::write_vendor_query_bytes;
use crate::magma::traits::AsVirtGpu;
use crate::magma::traits::BackendAddressSpace;
use crate::magma::traits::BackendBuffer;
use crate::magma::traits::BackendDevice;
use crate::magma::traits::BackendPhysicalDevice;
use crate::magma::traits::BackendQueue;
use crate::magma::traits::BackendSemaphore;
use crate::magma::traits::GenericDevice;
use crate::magma::traits::GenericPhysicalDevice;
use crate::magma::traits::MagmaVendorQueryResult;
use crate::magma::traits::MagmaVendorQueryValue;
use crate::magma::vendor::intel::MagmaIntelConfigFlag;
use crate::magma::vendor::intel::MagmaIntelDeviceInfo;
use crate::magma::vendor::intel::MAGMA_INTEL_QUERY_DEVICE_INFO;
use crate::magma::vendor::intel::MAGMA_INTEL_QUERY_HWCONFIG;
use crate::util::IntoRawDescriptor;

#[derive(Debug)]
pub struct FuchsiaPhysicalDevice {
    device_channel: ZxHandle,
}

impl FuchsiaPhysicalDevice {
    pub fn new(device_channel: ZxHandle) -> Self {
        Self { device_channel }
    }

    pub fn query_simple(&self, query_id: u64) -> Result<u64> {
        let mut result_out = 0u64;
        let status = unsafe {
            magma_fidl_device_query(
                self.device_channel.raw(),
                query_id,
                null_mut(),
                &mut result_out,
            )
        };
        zx_status_to_result(status)?;
        Ok(result_out)
    }

    pub fn query_buffer(&self, query_id: u64) -> Result<ZxHandle> {
        let mut buffer_out: u32 = ZX_HANDLE_INVALID;
        let status = unsafe {
            magma_fidl_device_query(
                self.device_channel.raw(),
                query_id,
                &mut buffer_out,
                null_mut(),
            )
        };
        zx_status_to_result(status)?;
        Ok(ZxHandle::new(buffer_out))
    }

    fn query_intel_topology(&self) -> Option<(u64, u32, u64)> {
        let vmo = self.query_buffer(MAGMA_INTEL_GEN_QUERY_TOPOLOGY).ok()?;

        // struct magma_intel_gen_topology (packed): 4 x u32
        let mut header_bytes = [0u8; 16];
        let status = unsafe {
            zx_vmo_read(
                vmo.raw(),
                header_bytes.as_mut_ptr() as *mut c_void,
                0,
                header_bytes.len(),
            )
        };
        if status != ZX_OK {
            return None;
        }

        let max_slice_count = u32::from_le_bytes(header_bytes[0..4].try_into().ok()?);
        let max_subslice_count = u32::from_le_bytes(header_bytes[4..8].try_into().ok()?);
        let max_eu_count = u32::from_le_bytes(header_bytes[8..12].try_into().ok()?);
        let data_byte_count = u32::from_le_bytes(header_bytes[12..16].try_into().ok()?);

        if data_byte_count == 0 || data_byte_count > 4096 {
            return None;
        }

        let mut data = vec![0u8; data_byte_count as usize];
        let status = unsafe {
            zx_vmo_read(
                vmo.raw(),
                data.as_mut_ptr() as *mut c_void,
                header_bytes.len() as u64,
                data.len(),
            )
        };
        if status != ZX_OK {
            return None;
        }

        fn read_le_mask(data: &[u8], offset: &mut usize, num_bytes: usize) -> Option<u64> {
            if *offset + num_bytes > data.len() {
                return None;
            }
            let mut mask = 0u64;
            for i in 0..num_bytes.min(8) {
                mask |= (data[*offset + i] as u64) << (8 * i);
            }
            *offset += num_bytes;
            Some(mask)
        }

        let slice_bytes = (max_slice_count as usize).div_ceil(8);
        let subslice_bytes = (max_subslice_count as usize).div_ceil(8);
        let eu_bytes = (max_eu_count as usize).div_ceil(8);

        let mut offset = 0usize;
        let slice_mask = read_le_mask(&data, &mut offset, slice_bytes)?;

        let mut geo_dss_mask = 0u64;
        let mut eu_per_dss_mask = 0u64;

        for s in 0..max_slice_count {
            if s < 64 && (slice_mask & (1u64 << s)) != 0 {
                let ss_mask = read_le_mask(&data, &mut offset, subslice_bytes)?;
                for ss in 0..max_subslice_count {
                    if ss < 64 && (ss_mask & (1u64 << ss)) != 0 {
                        let dss = s.saturating_mul(max_subslice_count).saturating_add(ss);
                        if dss < 64 {
                            geo_dss_mask |= 1u64 << dss;
                        }
                        let eu_mask = read_le_mask(&data, &mut offset, eu_bytes)?;
                        eu_per_dss_mask |= eu_mask;
                    }
                }
            }
        }

        let total_dss = max_slice_count.saturating_mul(max_subslice_count);
        let geo_dss_num_bytes = total_dss.div_ceil(8).min(8);
        Some((geo_dss_mask, geo_dss_num_bytes, eu_per_dss_mask))
    }
}

impl PlatformPhysicalDevice for FuchsiaPhysicalDevice {}
impl AsVirtGpu for FuchsiaPhysicalDevice {}
impl BackendPhysicalDevice for FuchsiaPhysicalDevice {}

impl GenericPhysicalDevice for FuchsiaPhysicalDevice {
    fn create_device(
        self: Arc<Self>,
        device_info: &MagmaPhysicalDeviceInfo,
    ) -> Result<Arc<dyn BackendDevice>> {
        let device = FuchsiaDevice::new(self, device_info)?;
        Ok(Arc::new(device))
    }

    fn get_device_info(&self, info: &mut MagmaPhysicalDeviceInfo) -> Result<()> {
        let vendor_id = self.query_simple(MAGMA_QUERY_VENDOR_ID)? as u16;
        let device_id = self.query_simple(MAGMA_QUERY_DEVICE_ID)? as u16;
        debug!(
            "Fuchsia get_device_info: vendor_id=0x{:x}, device_id=0x{:x}",
            vendor_id, device_id
        );

        info.bus_type = MAGMA_BUS_TYPE_PCI;
        info.vendor_id = TryFromBytes::try_read_from_bytes(&vendor_id.to_ne_bytes())
            .map_err(|_| Error::Unimplemented)?;
        info.device_id = device_id;
        Ok(())
    }

    fn get_memory_heaps(&self) -> Result<Vec<MagmaHeap>> {
        let mut heap_size = unsafe { zx_system_get_physmem() };
        if heap_size == 0 {
            heap_size = 1u64 << 32;
        }
        Ok(vec![MagmaHeap {
            heap_size,
            heap_flags: MagmaHeapFlag::DeviceLocalBit | MagmaHeapFlag::CpuVisibleBit,
            supported_cache_modes: MagmaCacheMode::WriteBackCoherent
                | MagmaCacheMode::WriteCombining,
            supported_flags: MagmaBufferFlag::External | MagmaBufferFlag::Scanout,
            _padding: 0,
        }])
    }

    fn get_queue_family_properties(&self) -> Result<Vec<MagmaQueueFamilyProperties>> {
        Ok(vec![MagmaQueueFamilyProperties::new(
            MagmaQueueFlags::Graphics | MagmaQueueFlags::Compute | MagmaQueueFlags::Transfer,
            1,
        )])
    }

    fn get_address_space_properties(&self) -> Result<MagmaAddressSpaceProperties> {
        let is_intel =
            self.query_simple(MAGMA_QUERY_VENDOR_ID).ok() == Some(MAGMA_VENDOR_ID_INTEL as u64);
        let gtt_size = if is_intel {
            self.query_simple(MAGMA_INTEL_GEN_QUERY_GTT_SIZE)
                .unwrap_or(1u64 << 48)
        } else {
            1u64 << 48
        };
        Ok(MagmaAddressSpaceProperties::new(0, gtt_size, 4096))
    }

    fn get_timestamp_properties(&self) -> Result<MagmaTimestampProperties> {
        let is_intel =
            self.query_simple(MAGMA_QUERY_VENDOR_ID).ok() == Some(MAGMA_VENDOR_ID_INTEL as u64);
        let ts_freq = if is_intel {
            self.query_simple(MAGMA_INTEL_GEN_QUERY_TIMESTAMP_FREQUENCY)
                .unwrap_or(0)
        } else {
            0
        };
        Ok(MagmaTimestampProperties::new(ts_freq))
    }

    fn get_sync_properties(&self) -> Result<MagmaSyncProperties> {
        Ok(MagmaSyncProperties::new(
            (MagmaSyncCapability::Binary
                | MagmaSyncCapability::CpuWait
                | MagmaSyncCapability::CpuSignal
                | MagmaSyncCapability::WaitAny)
                .bits(),
            0,
        ))
    }

    fn query_vendor(
        &self,
        query_id: u64,
        buffer: Option<&mut [u8]>,
    ) -> Result<MagmaVendorQueryResult> {
        let vendor_id = self.query_simple(MAGMA_QUERY_VENDOR_ID)? as u16;
        match (vendor_id, query_id) {
            (MAGMA_VENDOR_ID_INTEL, MAGMA_INTEL_QUERY_DEVICE_INFO) => {
                let (geo_dss_mask, geo_dss_num_bytes, eu_per_dss_mask) =
                    self.query_intel_topology().unwrap_or((0, 0, 0));
                let info = MagmaIntelDeviceInfo {
                    l3_banks: 0,
                    geo_dss_num_bytes,
                    geo_dss_mask,
                    eu_per_dss_mask,
                    ip_ver_major: 0,
                    ip_ver_minor: 0,
                    ip_ver_rev: 0,
                    config_flags: MagmaIntelConfigFlag::empty(),
                };
                Ok(write_vendor_query_bytes(info.as_bytes(), buffer))
            }
            (MAGMA_VENDOR_ID_INTEL, MAGMA_INTEL_QUERY_HWCONFIG) => {
                Ok(write_vendor_query_bytes(&[], buffer))
            }
            _ => Err(Error::Unimplemented),
        }
    }

    fn export_vendor_queries(&self) -> Vec<(u64, MagmaVendorQueryValue)> {
        let mut entries = Vec::new();
        if self.query_simple(MAGMA_QUERY_VENDOR_ID).ok() == Some(MAGMA_VENDOR_ID_INTEL as u64) {
            let (geo_dss_mask, geo_dss_num_bytes, eu_per_dss_mask) =
                self.query_intel_topology().unwrap_or((0, 0, 0));
            let info = MagmaIntelDeviceInfo {
                l3_banks: 0,
                geo_dss_num_bytes,
                geo_dss_mask,
                eu_per_dss_mask,
                ip_ver_major: 0,
                ip_ver_minor: 0,
                ip_ver_rev: 0,
                config_flags: MagmaIntelConfigFlag::empty(),
            };
            entries.push((
                MAGMA_INTEL_QUERY_DEVICE_INFO,
                MagmaVendorQueryValue::Buffer(info.as_bytes().to_vec()),
            ));
            entries.push((
                MAGMA_INTEL_QUERY_HWCONFIG,
                MagmaVendorQueryValue::Buffer(Vec::new()),
            ));
        }
        entries
    }
}

pub struct FuchsiaDevice {
    _physical_device: Arc<FuchsiaPhysicalDevice>,
    connection: Arc<PrimaryConnection>,
    mappings: Arc<Mutex<BTreeMap<u64, MappedRange>>>,
    next_context_id: AtomicU32,
    mem_heaps: Vec<MagmaHeap>,
    info: MagmaPhysicalDeviceInfo,
}

impl FuchsiaDevice {
    pub fn new(
        physical_device: Arc<FuchsiaPhysicalDevice>,
        info: &MagmaPhysicalDeviceInfo,
    ) -> Result<Self> {
        let inflight_params = physical_device.query_simple(MAGMA_QUERY_MAXIMUM_INFLIGHT_PARAMS)?;
        let max_inflight_messages = inflight_params >> 32;
        let max_inflight_bytes = (inflight_params & 0xffff_ffff) * 1024 * 1024;

        let client_id = unsafe { magma_fidl_get_current_thread_koid() };
        let mut primary_raw: u32 = ZX_HANDLE_INVALID;
        let status = unsafe {
            magma_fidl_device_connect2(
                physical_device.device_channel.raw(),
                client_id,
                &mut primary_raw,
            )
        };
        zx_status_to_result(status)?;

        let connection = Arc::new(PrimaryConnection::new(
            ZxHandle::new(primary_raw),
            max_inflight_messages,
            max_inflight_bytes,
        ));

        let mem_heaps = physical_device.get_memory_heaps()?;

        Ok(Self {
            _physical_device: physical_device,
            connection,
            mappings: Arc::new(Mutex::new(BTreeMap::new())),
            next_context_id: AtomicU32::new(1),
            mem_heaps,
            info: *info,
        })
    }
}

impl PlatformDevice for FuchsiaDevice {}
impl BackendDevice for FuchsiaDevice {}

impl GenericDevice for FuchsiaDevice {
    fn get_memory_budget(&self, heap_idx: u32) -> Result<MagmaHeapBudget> {
        if let Some(heap) = self.mem_heaps.get(heap_idx as usize) {
            Ok(MagmaHeapBudget {
                budget: heap.heap_size,
                usage: 0,
            })
        } else {
            Err(Error::InvalidArgs)
        }
    }

    fn create_address_space(self: Arc<Self>) -> Result<Arc<dyn BackendAddressSpace>> {
        let supports_unmap_buffer = (self.info.vendor_id as u16) != MAGMA_VENDOR_ID_INTEL;
        Ok(Arc::new(FuchsiaAddressSpace::new(
            self.connection.clone(),
            self.mappings.clone(),
            supports_unmap_buffer,
        )))
    }

    fn create_queue(
        self: Arc<Self>,
        _address_space: &Arc<dyn BackendAddressSpace>,
        info: &MagmaCreateQueueInfo,
    ) -> Result<Arc<dyn BackendQueue>> {
        if (info.flags & MagmaQueueFlags::SparseBinding.bits()) != 0 {
            return Err(Error::Unimplemented);
        }
        let context_id = self.next_context_id.fetch_add(1, Ordering::Relaxed);
        let queue = FuchsiaQueue::new(
            self.connection.clone(),
            self.mappings.clone(),
            context_id,
            info,
        )?;
        Ok(Arc::new(queue))
    }

    fn create_buffer(
        self: Arc<Self>,
        create_info: &MagmaCreateBufferInfo,
    ) -> Result<Arc<dyn BackendBuffer>> {
        let buf = FuchsiaBuffer::new(self.connection.clone(), create_info, &self.mem_heaps)?;
        Ok(Arc::new(buf))
    }

    fn import(self: Arc<Self>, info: MagmaImportBufferInfo) -> Result<Arc<dyn BackendBuffer>> {
        if info.create_info.size == 0 {
            return Err(Error::InvalidArgs);
        }
        let _resolved_heaps = resolve_buffer_heaps(&self.mem_heaps, &info.create_info)?;
        let vmo_raw = info.handle.os_handle.into_raw_descriptor() as zx_handle_t;
        if vmo_raw == ZX_HANDLE_INVALID {
            return Err(Error::InvalidArgs);
        }
        let vmo = ZxHandle::new(vmo_raw);
        let buf = FuchsiaBuffer::from_vmo(
            self.connection.clone(),
            vmo,
            info.create_info.cache_mode.map_info(),
        )?;
        Ok(Arc::new(buf))
    }

    fn create_semaphore(
        self: Arc<Self>,
        info: &MagmaCreateSemaphoreInfo,
    ) -> Result<Arc<dyn BackendSemaphore>> {
        let sem = FuchsiaSemaphore::new(self.connection.clone(), info)?;
        Ok(Arc::new(sem))
    }

    fn import_semaphore(
        self: Arc<Self>,
        handle: crate::util::Handle,
    ) -> Result<Arc<dyn BackendSemaphore>> {
        let sem = FuchsiaSemaphore::from_handle(self.connection.clone(), handle)?;
        Ok(Arc::new(sem))
    }
}

unsafe extern "C" fn collect_device_channel(device_channel: u32, ctx: *mut c_void) {
    if device_channel == ZX_HANDLE_INVALID || ctx.is_null() {
        return;
    }
    let channels = &mut *(ctx as *mut Vec<ZxHandle>);
    channels.push(ZxHandle::new(device_channel));
}

fn get_fuchsia_enumerate_info(
    info: Option<&MagmaEnumeratePhysicalDevicesInfo>,
) -> Result<&MagmaFuchsiaEnumerateInfo> {
    let Some(fuchsia_info) = info.and_then(|i| i.fuchsia_enumerate_info()) else {
        error!(
            "Fuchsia requires MagmaFuchsiaEnumerateInfo chained in \
             MagmaEnumeratePhysicalDevicesInfo::p_next"
        );
        return Err(Error::InvalidArgs);
    };

    if fuchsia_info.directory_channel == ZX_HANDLE_INVALID {
        error!("MagmaFuchsiaEnumerateInfo::directory_channel must be a valid handle");
        return Err(Error::InvalidArgs);
    }

    Ok(fuchsia_info)
}

fn open_devices_in_dir(dir_channel: zx_handle_t) -> Result<Vec<ZxHandle>> {
    let mut channels: Vec<ZxHandle> = Vec::new();
    let status = unsafe {
        magma_fidl_open_devices_in_dir(
            dir_channel,
            collect_device_channel,
            (&mut channels as *mut Vec<ZxHandle>).cast::<c_void>(),
        )
    };
    zx_status_to_result(status)?;
    Ok(channels)
}

fn probe_device_channel(
    dev_channel: zx_handle_t,
    filter: Option<&MagmaEnumeratePhysicalDevicesInfo>,
) -> Result<Option<MagmaPhysicalDeviceInfo>> {
    // Borrow the channel without closing it on drop.
    let probe = ManuallyDrop::new(FuchsiaPhysicalDevice::new(ZxHandle::new(dev_channel)));
    let mut dev_info = MagmaPhysicalDeviceInfo::default();
    probe.get_device_info(&mut dev_info)?;
    if !matches_enumerate_info(&dev_info, filter) {
        return Ok(None);
    }
    if let Ok(queue_families) = probe.get_queue_family_properties() {
        dev_info.queue_family_count =
            queue_families.len().min(dev_info.queue_families.len()) as u32;
        for (i, qf) in queue_families.iter().enumerate() {
            if i >= dev_info.queue_families.len() {
                break;
            }
            dev_info.queue_families[i] = *qf;
        }
    }
    Ok(Some(dev_info))
}

pub fn count_devices(info: Option<&MagmaEnumeratePhysicalDevicesInfo>) -> Result<usize> {
    let fuchsia_info = get_fuchsia_enumerate_info(info)?;

    let channels = open_devices_in_dir(fuchsia_info.directory_channel)?;
    let mut count = 0;
    for handle in channels {
        if let Ok(Some(_)) = probe_device_channel(handle.raw(), info) {
            count += 1;
        }
    }
    Ok(count)
}

pub fn enumerate_devices(
    info: Option<&MagmaEnumeratePhysicalDevicesInfo>,
) -> Result<Vec<PhysicalDevice>> {
    let fuchsia_info = get_fuchsia_enumerate_info(info)?;

    let channels = open_devices_in_dir(fuchsia_info.directory_channel)?;
    let mut devices = Vec::new();
    for handle in channels {
        let Ok(Some(dev_info)) = probe_device_channel(handle.raw(), info) else {
            continue;
        };
        let physical_device = Arc::new(FuchsiaPhysicalDevice::new(handle));
        devices.push(PhysicalDevice::new(physical_device, dev_info));
    }

    Ok(devices)
}

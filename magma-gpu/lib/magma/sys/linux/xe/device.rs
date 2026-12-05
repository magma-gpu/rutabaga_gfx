// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::os::fd::AsFd;
use std::path::PathBuf;
use std::sync::Arc;

use zerocopy::IntoBytes;

use crate::util::Handle as MagmaGpuHandle;
use crate::util::OwnedDescriptor;

use crate::magma::defines::resolve_buffer_heaps;
use crate::magma::defines::MagmaAddressSpaceProperties;
use crate::magma::defines::MagmaCreateBufferInfo;
use crate::magma::defines::MagmaCreateQueueInfo;
use crate::magma::defines::MagmaCreateSemaphoreInfo;
use crate::magma::defines::MagmaHeap;
use crate::magma::defines::MagmaHeapBudget;
use crate::magma::defines::MagmaImportBufferInfo;
use crate::magma::defines::MagmaPhysicalDeviceInfo;
use crate::magma::defines::MagmaQueueFamilyProperties;
use crate::magma::defines::MagmaQueueFlags;
use crate::magma::defines::MagmaSyncType;
use crate::magma::defines::MagmaTimestampProperties;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::sys::linux::drm::DrmSemaphore;
use crate::magma::sys::linux::xe::ioctl::xe_query_config;
use crate::magma::sys::linux::xe::ioctl::xe_query_gt_list;
use crate::magma::sys::linux::xe::ioctl::xe_query_gt_topology;
use crate::magma::sys::linux::xe::ioctl::xe_query_hwconfig;
use crate::magma::sys::linux::xe::ioctl::xe_query_memory_heaps;
use crate::magma::sys::linux::xe::ioctl::xe_query_memory_regions;
use crate::magma::sys::linux::xe::memory::XeAddressSpace;
use crate::magma::sys::linux::xe::memory::XeBuffer;
use crate::magma::sys::linux::xe::queue::XeQueue;
use crate::magma::sys::linux::DrmDeviceDescriptor;
use crate::magma::sys::linux::LinuxDeviceNode;
use crate::magma::sys::linux::PlatformDevice;
use crate::magma::sys::linux::PlatformPhysicalDevice;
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
use crate::magma::traits::GenericSemaphore;
use crate::magma::traits::MagmaVendorQueryResult;
use crate::magma::traits::MagmaVendorQueryValue;
use crate::magma::vendor::intel::MagmaIntelConfigFlag;
use crate::magma::vendor::intel::MagmaIntelDeviceInfo;
use crate::magma::vendor::intel::MAGMA_INTEL_QUERY_DEVICE_INFO;
use crate::magma::vendor::intel::MAGMA_INTEL_QUERY_HWCONFIG;

#[derive(Debug)]
pub struct XePhysicalDevice {
    node: LinuxDeviceNode,
    mem_heaps: Option<Vec<MagmaHeap>>,
    address_space_properties: Option<MagmaAddressSpaceProperties>,
    timestamp_properties: Option<MagmaTimestampProperties>,
    intel_device_info: Option<MagmaIntelDeviceInfo>,
    hwconfig: Option<Vec<u8>>,
}

pub struct Xe {
    physical_device: Arc<dyn BackendPhysicalDevice>,
    ip_ver_major: u16,
    ip_ver_minor: u16,
    _gtt_size: u64,
    _mem_alignment: u64,
    mem_heaps: Vec<MagmaHeap>,
    has_vram: bool,
    sysmem_instance: u16,
    vram_instance: u16,
}

impl XePhysicalDevice {
    pub fn new(path: PathBuf, descriptor: OwnedDescriptor) -> XePhysicalDevice {
        let fd = descriptor.as_fd();
        let mem_heaps = xe_query_memory_heaps(fd).ok();
        let config = xe_query_config(fd).ok();
        let gt_list = xe_query_gt_list(fd).ok();
        let address_space_properties = config.map(|(gtt_size, mem_alignment, _)| {
            MagmaAddressSpaceProperties::new(0, gtt_size, mem_alignment)
        });
        let timestamp_properties = gt_list.map(|(reference_clock, _, _, _)| {
            MagmaTimestampProperties::new(reference_clock as u64)
        });
        let intel_device_info = (|| -> Option<MagmaIntelDeviceInfo> {
            let (_, _, raw_flags) = config?;
            let (_, ip_ver_major, ip_ver_minor, ip_ver_rev) = gt_list?;
            let (geo_dss_mask, geo_dss_num_bytes, eu_per_dss_mask, l3_banks) =
                xe_query_gt_topology(fd).ok()?;
            Some(MagmaIntelDeviceInfo {
                l3_banks,
                geo_dss_num_bytes,
                geo_dss_mask,
                eu_per_dss_mask,
                ip_ver_major: ip_ver_major as u32,
                ip_ver_minor: ip_ver_minor as u32,
                ip_ver_rev: ip_ver_rev as u32,
                config_flags: MagmaIntelConfigFlag::from_bits_retain(raw_flags),
            })
        })();
        let hwconfig = xe_query_hwconfig(fd).ok().map(|hw| hw.as_bytes().to_vec());

        XePhysicalDevice {
            node: LinuxDeviceNode::new(path, descriptor),
            mem_heaps,
            address_space_properties,
            timestamp_properties,
            intel_device_info,
            hwconfig,
        }
    }
}

impl PlatformPhysicalDevice for XePhysicalDevice {}

impl AsVirtGpu for XePhysicalDevice {}
impl BackendPhysicalDevice for XePhysicalDevice {}

impl GenericPhysicalDevice for XePhysicalDevice {
    fn create_device(
        self: Arc<XePhysicalDevice>,
        info: &MagmaPhysicalDeviceInfo,
    ) -> Result<Arc<dyn BackendDevice>> {
        let fd = self.node.take_or_open()?;
        let device_descriptor: Arc<dyn BackendPhysicalDevice> =
            Arc::new(DrmDeviceDescriptor::new(fd));
        Ok(Arc::new(Xe::new(device_descriptor, info)?))
    }

    fn get_memory_heaps(&self) -> Result<Vec<MagmaHeap>> {
        self.mem_heaps.clone().ok_or(Error::InternalError)
    }

    fn get_queue_family_properties(&self) -> Result<Vec<MagmaQueueFamilyProperties>> {
        Ok(vec![
            MagmaQueueFamilyProperties::new(
                MagmaQueueFlags::Graphics
                    | MagmaQueueFlags::Compute
                    | MagmaQueueFlags::Transfer
                    | MagmaQueueFlags::SparseBinding
                    | MagmaQueueFlags::Protected,
                1,
            ),
            MagmaQueueFamilyProperties::new(
                MagmaQueueFlags::Compute
                    | MagmaQueueFlags::Transfer
                    | MagmaQueueFlags::SparseBinding,
                1,
            ),
            MagmaQueueFamilyProperties::new(
                MagmaQueueFlags::Transfer | MagmaQueueFlags::Protected,
                1,
            ),
        ])
    }

    fn get_address_space_properties(&self) -> Result<MagmaAddressSpaceProperties> {
        self.address_space_properties.ok_or(Error::InternalError)
    }

    fn get_timestamp_properties(&self) -> Result<MagmaTimestampProperties> {
        self.timestamp_properties.ok_or(Error::InternalError)
    }

    fn query_vendor(
        &self,
        query_id: u64,
        buffer: Option<&mut [u8]>,
    ) -> Result<MagmaVendorQueryResult> {
        match query_id {
            MAGMA_INTEL_QUERY_DEVICE_INFO => {
                let info = self.intel_device_info.ok_or(Error::InternalError)?;
                Ok(write_vendor_query_bytes(info.as_bytes(), buffer))
            }
            MAGMA_INTEL_QUERY_HWCONFIG => {
                let hwconfig = self.hwconfig.as_deref().ok_or(Error::InternalError)?;
                Ok(write_vendor_query_bytes(hwconfig, buffer))
            }
            _ => Err(Error::Unimplemented),
        }
    }

    fn export_vendor_queries(&self) -> Vec<(u64, MagmaVendorQueryValue)> {
        let mut entries = Vec::new();
        if let Some(info) = self.intel_device_info {
            entries.push((
                MAGMA_INTEL_QUERY_DEVICE_INFO,
                MagmaVendorQueryValue::Buffer(info.as_bytes().to_vec()),
            ));
        }
        if let Some(ref hwconfig) = self.hwconfig {
            entries.push((
                MAGMA_INTEL_QUERY_HWCONFIG,
                MagmaVendorQueryValue::Buffer(hwconfig.clone()),
            ));
        }
        entries
    }
}

impl Xe {
    pub fn new(
        physical_device: Arc<dyn BackendPhysicalDevice>,
        _info: &MagmaPhysicalDeviceInfo,
    ) -> Result<Xe> {
        let fd = physical_device.as_fd().unwrap();
        let (_, ip_ver_major, ip_ver_minor, _) = xe_query_gt_list(fd)?;
        let (gtt_size, mem_alignment, _) = xe_query_config(fd)?;
        let memory_info = xe_query_memory_regions(fd)?;
        let mem_heaps = xe_query_memory_heaps(fd)?;
        let has_vram = memory_info.vram_size != 0 || memory_info.vram_cpu_visible_size != 0;

        Ok(Xe {
            physical_device,
            ip_ver_major,
            ip_ver_minor,
            _gtt_size: gtt_size,
            _mem_alignment: mem_alignment,
            mem_heaps,
            has_vram,
            sysmem_instance: memory_info.sysmem_instance,
            vram_instance: memory_info.vram_instance,
        })
    }
}

impl GenericDevice for Xe {
    fn get_memory_budget(&self, heap_idx: u32) -> Result<MagmaHeapBudget> {
        if heap_idx >= self.mem_heaps.len() as u32 {
            return Err(Error::InvalidArgs);
        }

        let fd = self.physical_device.as_fd().unwrap();
        let memory_info = xe_query_memory_regions(fd)?;
        let heap = &self.mem_heaps[heap_idx as usize];

        let (budget, usage) = if !self.has_vram {
            (memory_info.sysmem_size, memory_info.sysmem_used)
        } else if heap.is_device_local() && heap.is_cpu_visible() {
            (
                memory_info.vram_cpu_visible_size,
                memory_info.vram_cpu_visible_used,
            )
        } else if heap.is_device_local() {
            (memory_info.vram_size, memory_info.vram_used)
        } else if heap.is_cpu_visible() {
            (memory_info.sysmem_size, memory_info.sysmem_used)
        } else {
            return Err(Error::Unimplemented);
        };

        Ok(MagmaHeapBudget { budget, usage })
    }

    fn create_address_space(self: Arc<Xe>) -> Result<Arc<dyn BackendAddressSpace>> {
        let addr_space = XeAddressSpace::new(self.physical_device.clone(), 0)?;
        Ok(Arc::new(addr_space))
    }

    fn create_queue(
        self: Arc<Xe>,
        address_space: &Arc<dyn BackendAddressSpace>,
        info: &MagmaCreateQueueInfo,
    ) -> Result<Arc<dyn BackendQueue>> {
        let queue = XeQueue::new(self.physical_device.clone(), address_space, info)?;
        Ok(Arc::new(queue))
    }

    fn create_buffer(
        self: Arc<Xe>,
        create_info: &MagmaCreateBufferInfo,
    ) -> Result<Arc<dyn BackendBuffer>> {
        let buf = XeBuffer::new(
            self.physical_device.clone(),
            self.ip_ver_major,
            self.ip_ver_minor,
            create_info,
            &self.mem_heaps,
            self.has_vram,
            self.sysmem_instance,
            self.vram_instance,
        )?;
        let buf: Arc<dyn BackendBuffer> = Arc::new(buf);
        self.physical_device.register_buffer(&buf);
        Ok(buf)
    }

    fn import(self: Arc<Xe>, info: MagmaImportBufferInfo) -> Result<Arc<dyn BackendBuffer>> {
        if info.create_info.size == 0 {
            return Err(Error::InvalidArgs);
        }
        let _resolved_heaps = resolve_buffer_heaps(&self.mem_heaps, &info.create_info)?;
        let size: usize = info.create_info.size.try_into()?;
        let gem_handle = self.physical_device.import(info.handle)?;
        if let Some(existing) = self.physical_device.find_buffer(gem_handle) {
            return Ok(existing);
        }
        let buf = XeBuffer::from_existing(
            self.physical_device.clone(),
            self.ip_ver_major,
            self.ip_ver_minor,
            gem_handle,
            size,
            info.create_info.cache_mode.map_info(),
            info.create_info.cache_mode.is_cached(),
        )?;
        let buf: Arc<dyn BackendBuffer> = Arc::new(buf);
        self.physical_device.register_buffer(&buf);
        Ok(buf)
    }

    fn create_semaphore(
        self: Arc<Xe>,
        info: &MagmaCreateSemaphoreInfo,
    ) -> Result<Arc<dyn BackendSemaphore>> {
        let semaphore = DrmSemaphore::new_from_info(self.physical_device.clone(), info)?;
        Ok(Arc::new(semaphore))
    }

    fn import_semaphore(
        self: Arc<Xe>,
        handle: MagmaGpuHandle,
    ) -> Result<Arc<dyn BackendSemaphore>> {
        let semaphore = DrmSemaphore::new(self.physical_device.clone(), MagmaSyncType::Binary)?;
        semaphore.import(handle)?;
        Ok(Arc::new(semaphore))
    }
}

impl PlatformDevice for Xe {}
impl BackendDevice for Xe {}

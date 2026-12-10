// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::sync::Arc;

use zerocopy::TryFromBytes;

use crate::magma::defines::MagmaAddressSpaceProperties;
use crate::magma::defines::MagmaBufferFlag;
use crate::magma::defines::MagmaBufferProperties;
use crate::magma::defines::MagmaCacheMode;
use crate::magma::defines::MagmaCreateBufferInfo;
use crate::magma::defines::MagmaCreateQueueInfo;
use crate::magma::defines::MagmaCreateSemaphoreInfo;
use crate::magma::defines::MagmaDeviceType;
use crate::magma::defines::MagmaEnumeratePhysicalDevicesInfo;
use crate::magma::defines::MagmaHeap;
use crate::magma::defines::MagmaHeapBudget;
use crate::magma::defines::MagmaImageUsageFlags;
use crate::magma::defines::MagmaImportBufferInfo;
use crate::magma::defines::MagmaPhysicalDeviceFlags;
use crate::magma::defines::MagmaPhysicalDeviceInfo;
use crate::magma::defines::MagmaQueueFamilyProperties;
use crate::magma::defines::MagmaSyncProperties;
use crate::magma::defines::MagmaTimestampProperties;
use crate::magma::defines::MagmaVendorId;
use crate::magma::defines::MAGMA_STRUCTURE_TYPE_ENUMERATE_PHYSICAL_DEVICES_INFO;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::memory::AddressSpace;
use crate::magma::memory::Buffer;
use crate::magma::queue::Queue;
use crate::magma::semaphore::Semaphore;
use crate::magma::sys::platform::enumerate_devices as platform_enumerate_devices;
use crate::magma::traits::BackendDevice;
use crate::magma::traits::BackendPhysicalDevice;
use crate::magma::traits::MagmaVendorQueryResult;
use crate::magma::traits::MagmaVendorQueryValue;
use crate::magma::virtgpu_shared::kumquat::enumerate_devices as kumquat_enumerate_devices;
use crate::util::Handle as MagmaGpuHandle;

const VIRTGPU_KUMQUAT_ENABLED: &str = "VIRTGPU_KUMQUAT";

#[repr(C)]
#[derive(Clone)]
pub struct PhysicalDevice {
    physical_device: Arc<dyn BackendPhysicalDevice>,
    info: MagmaPhysicalDeviceInfo,
}

#[derive(Clone)]
pub struct Device {
    device: Arc<dyn BackendDevice>,
    flags: MagmaPhysicalDeviceFlags,
    mem_heaps: Vec<MagmaHeap>,
}

pub fn parse_enumerate_info(bytes: &[u8]) -> Result<MagmaEnumeratePhysicalDevicesInfo> {
    let parsed = <MagmaEnumeratePhysicalDevicesInfo as TryFromBytes>::try_read_from_bytes(bytes)
        .map_err(|_| Error::InvalidArgs)?;
    if parsed.header.stype != MAGMA_STRUCTURE_TYPE_ENUMERATE_PHYSICAL_DEVICES_INFO {
        return Err(Error::InvalidArgs);
    }
    Ok(parsed)
}

fn validate_enumerate_info(info: Option<&MagmaEnumeratePhysicalDevicesInfo>) -> Result<()> {
    if let Some(info) = info {
        if info.header.stype != 0
            && info.header.stype != MAGMA_STRUCTURE_TYPE_ENUMERATE_PHYSICAL_DEVICES_INFO
        {
            return Err(Error::InvalidArgs);
        }
        if info.flags != 0 {
            return Err(Error::InvalidArgs);
        }
    }
    Ok(())
}

fn matches_enumerate_info(
    dev_info: &MagmaPhysicalDeviceInfo,
    info: Option<&MagmaEnumeratePhysicalDevicesInfo>,
) -> bool {
    if let Some(info) = info {
        // All currently supported Magma physical device backends are GPUs.
        if !info.device_types.is_empty() && !info.device_types.contains(MagmaDeviceType::Gpu) {
            return false;
        }
        if info.vendor_id != MagmaVendorId::Undefined && dev_info.vendor_id != info.vendor_id {
            return false;
        }
    }
    true
}

pub fn enumerate_devices(
    info: Option<&MagmaEnumeratePhysicalDevicesInfo>,
) -> Result<Vec<PhysicalDevice>> {
    validate_enumerate_info(info)?;
    if let Some(info) = info {
        if !info.device_types.is_empty() && !info.device_types.contains(MagmaDeviceType::Gpu) {
            return Ok(Vec::new());
        }
    }

    let mut devices = match std::env::var(VIRTGPU_KUMQUAT_ENABLED) {
        Ok(_) => kumquat_enumerate_devices()?,
        Err(_) => platform_enumerate_devices(info)?,
    };
    devices.retain(|d| matches_enumerate_info(d.info(), info));
    Ok(devices)
}

pub fn count_devices(info: Option<&MagmaEnumeratePhysicalDevicesInfo>) -> Result<usize> {
    enumerate_devices(info).map(|devices| devices.len())
}

impl PhysicalDevice {
    pub fn new(
        physical_device: Arc<dyn BackendPhysicalDevice>,
        info: MagmaPhysicalDeviceInfo,
    ) -> PhysicalDevice {
        PhysicalDevice {
            physical_device,
            info,
        }
    }

    pub fn info(&self) -> &MagmaPhysicalDeviceInfo {
        &self.info
    }

    pub fn get_memory_heaps(&self) -> Result<Vec<MagmaHeap>> {
        self.physical_device.get_memory_heaps()
    }

    pub fn get_queue_family_properties(&self) -> Result<Vec<MagmaQueueFamilyProperties>> {
        self.physical_device.get_queue_family_properties()
    }

    pub fn get_address_space_properties(&self) -> Result<MagmaAddressSpaceProperties> {
        self.physical_device.get_address_space_properties()
    }

    pub fn get_timestamp_properties(&self) -> Result<MagmaTimestampProperties> {
        self.physical_device.get_timestamp_properties()
    }

    pub fn get_sync_properties(&self) -> Result<MagmaSyncProperties> {
        self.physical_device.get_sync_properties()
    }

    pub fn query_vendor(
        &self,
        query_id: u64,
        buffer: Option<&mut [u8]>,
    ) -> Result<MagmaVendorQueryResult> {
        self.physical_device.query_vendor(query_id, buffer)
    }

    pub fn export_vendor_queries(&self) -> Vec<(u64, MagmaVendorQueryValue)> {
        self.physical_device.export_vendor_queries()
    }

    pub fn create_device(&self) -> Result<Device> {
        let mem_heaps = self.physical_device.get_memory_heaps()?;
        let device = self.physical_device.clone().create_device(&self.info)?;
        Ok(Device {
            device,
            flags: self.info.flags,
            mem_heaps,
        })
    }
}

impl Device {
    fn validate_buffer_info(&self, info: &MagmaCreateBufferInfo) -> Result<MagmaCreateBufferInfo> {
        if let Some(image) = info.image_create_info() {
            if image.width == 0
                || image.height == 0
                || image.layers == 0
                || image.drm_format == 0
                || (image.usage.bits() & !MagmaImageUsageFlags::all().bits()) != 0
            {
                return Err(Error::InvalidArgs);
            }
            if !self.flags.contains(MagmaPhysicalDeviceFlags::ImageAlloc) {
                return Err(Error::Unimplemented);
            }
        } else if info.size == 0 {
            return Err(Error::InvalidArgs);
        }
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

        let resolved_heap_mask = if info.heap_mask != 0 {
            for bit in 0..32u32 {
                if (info.heap_mask & (1u32 << bit)) != 0 {
                    let heap = self.mem_heaps.get(bit as usize).ok_or(Error::InvalidArgs)?;
                    if !heap_compatible(heap) {
                        return Err(Error::InvalidArgs);
                    }
                }
            }
            info.heap_mask
        } else if let Some(idx) = self
            .mem_heaps
            .iter()
            .position(|h| h.is_device_local() && heap_compatible(h))
        {
            1u32 << idx
        } else if let Some(idx) = self.mem_heaps.iter().position(heap_compatible) {
            1u32 << idx
        } else {
            return Err(Error::InvalidArgs);
        };

        let mut normalized = *info;
        normalized.heap_mask = resolved_heap_mask;
        Ok(normalized)
    }

    pub fn supports_cache_mode(&self, mode: MagmaCacheMode) -> bool {
        self.mem_heaps
            .iter()
            .any(|h| h.is_cpu_visible() && h.supported_cache_modes.contains(mode))
    }

    pub fn get_memory_budget(&self, heap_idx: u32) -> Result<MagmaHeapBudget> {
        self.device.get_memory_budget(heap_idx)
    }

    pub fn create_address_space(&self) -> Result<AddressSpace> {
        let address_space = self.device.clone().create_address_space()?;
        Ok(AddressSpace::new(address_space, self.flags))
    }

    pub fn create_queue(
        &self,
        address_space: &AddressSpace,
        info: &MagmaCreateQueueInfo,
    ) -> Result<Queue> {
        let queue = self
            .device
            .clone()
            .create_queue(address_space.inner(), info)?;
        Ok(Queue::new(queue))
    }

    pub fn create_buffer(&self, create_info: &MagmaCreateBufferInfo) -> Result<Buffer> {
        let normalized = self.validate_buffer_info(create_info)?;
        let buffer = self.device.clone().create_buffer(&normalized)?;
        Ok(Buffer::new(
            buffer,
            MagmaBufferProperties::new(normalized.size, normalized.cache_mode),
        ))
    }

    pub fn import(&self, mut info: MagmaImportBufferInfo) -> Result<Buffer> {
        info.create_info = self.validate_buffer_info(&info.create_info)?;
        let default_properties =
            MagmaBufferProperties::new(info.create_info.size, info.create_info.cache_mode);
        let buffer = self.device.clone().import(info)?;
        Ok(Buffer::new(buffer, default_properties))
    }

    pub fn create_semaphore(&self, info: &MagmaCreateSemaphoreInfo) -> Result<Semaphore> {
        let semaphore = self.device.clone().create_semaphore(info)?;
        Ok(Semaphore::new(semaphore))
    }

    pub fn import_semaphore(&self, handle: MagmaGpuHandle) -> Result<Semaphore> {
        let semaphore = self.device.clone().import_semaphore(handle)?;
        Ok(Semaphore::new(semaphore))
    }
}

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
use crate::magma::sys::linux::bindings::panthor_bindings::drm_panthor_csif_info;
use crate::magma::sys::linux::bindings::panthor_bindings::drm_panthor_gpu_info;
use crate::magma::sys::linux::drm::DrmSemaphore;
use crate::magma::sys::linux::panthor::ioctl;
use crate::magma::sys::linux::panthor::memory::PanthorAddressSpace;
use crate::magma::sys::linux::panthor::memory::PanthorBuffer;
use crate::magma::sys::linux::panthor::queue::PanthorQueue;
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
use crate::magma::vendor::arm::MagmaArmDeviceInfo;
use crate::magma::vendor::arm::MAGMA_ARM_QUERY_DEVICE_INFO;

#[allow(dead_code)]
#[derive(Debug)]
pub struct PanthorPhysicalDevice {
    node: LinuxDeviceNode,
    gpu_info: drm_panthor_gpu_info,
    csif_info: drm_panthor_csif_info,
    timestamp_frequency: u64,
}

pub struct Panthor {
    physical_device: Arc<dyn BackendPhysicalDevice>,
    gpu_info: drm_panthor_gpu_info,
    mem_heaps: Vec<MagmaHeap>,
}

#[allow(dead_code)]
impl PanthorPhysicalDevice {
    pub fn new(path: PathBuf, descriptor: OwnedDescriptor) -> PanthorPhysicalDevice {
        let fd = descriptor.as_fd();
        let gpu_info = ioctl::query_gpu_info(fd).unwrap_or_default();
        let csif_info = ioctl::query_csif_info(fd).unwrap_or_default();
        let timestamp_frequency = ioctl::query_timestamp_info(fd)
            .unwrap_or_default()
            .timestamp_frequency;
        PanthorPhysicalDevice {
            node: LinuxDeviceNode::new(path, descriptor),
            gpu_info,
            csif_info,
            timestamp_frequency,
        }
    }

    pub fn gpu_info(&self) -> &drm_panthor_gpu_info {
        &self.gpu_info
    }

    pub fn csif_info(&self) -> &drm_panthor_csif_info {
        &self.csif_info
    }

    pub fn gpu_id(&self) -> u32 {
        self.gpu_info.gpu_id
    }

    pub fn device_id(&self) -> u16 {
        (self.gpu_info.gpu_id >> 12) as u16
    }
}

impl PlatformPhysicalDevice for PanthorPhysicalDevice {}

impl AsVirtGpu for PanthorPhysicalDevice {}
impl BackendPhysicalDevice for PanthorPhysicalDevice {}

impl GenericPhysicalDevice for PanthorPhysicalDevice {
    fn create_device(
        self: Arc<PanthorPhysicalDevice>,
        _device_info: &MagmaPhysicalDeviceInfo,
    ) -> Result<Arc<dyn BackendDevice>> {
        let fd = self.node.take_or_open()?;
        let device_descriptor: Arc<dyn BackendPhysicalDevice> =
            Arc::new(DrmDeviceDescriptor::new(fd));
        Ok(Arc::new(Panthor::new(
            device_descriptor,
            self.gpu_info,
            self.get_memory_heaps()?,
        )))
    }

    fn get_memory_heaps(&self) -> Result<Vec<MagmaHeap>> {
        Ok(ioctl::query_memory_heaps(&self.gpu_info))
    }

    fn get_queue_family_properties(&self) -> Result<Vec<MagmaQueueFamilyProperties>> {
        Ok(vec![
            MagmaQueueFamilyProperties::new(
                MagmaQueueFlags::Graphics
                    | MagmaQueueFlags::Compute
                    | MagmaQueueFlags::Transfer
                    | MagmaQueueFlags::SparseBinding,
                2,
            ),
            MagmaQueueFamilyProperties::new(MagmaQueueFlags::SparseBinding, 1),
        ])
    }

    fn get_address_space_properties(&self) -> Result<MagmaAddressSpaceProperties> {
        let va_bits = self.gpu_info.mmu_features & 0xff;
        let va_size = if va_bits > 0 && va_bits < 64 {
            1u64 << va_bits
        } else {
            1u64 << 48
        };
        Ok(MagmaAddressSpaceProperties::new(0, va_size, 4096))
    }

    fn get_timestamp_properties(&self) -> Result<MagmaTimestampProperties> {
        Ok(MagmaTimestampProperties::new(self.timestamp_frequency))
    }

    fn query_vendor(
        &self,
        query_id: u64,
        buffer: Option<&mut [u8]>,
    ) -> Result<MagmaVendorQueryResult> {
        match query_id {
            MAGMA_ARM_QUERY_DEVICE_INFO => {
                let info = self.build_arm_device_info();
                Ok(write_vendor_query_bytes(info.as_bytes(), buffer))
            }
            _ => Err(Error::Unimplemented),
        }
    }

    fn export_vendor_queries(&self) -> Vec<(u64, MagmaVendorQueryValue)> {
        let info = self.build_arm_device_info();
        vec![(
            MAGMA_ARM_QUERY_DEVICE_INFO,
            MagmaVendorQueryValue::Buffer(info.as_bytes().to_vec()),
        )]
    }
}

impl PanthorPhysicalDevice {
    fn build_arm_device_info(&self) -> MagmaArmDeviceInfo {
        let g = &self.gpu_info;
        let c = &self.csif_info;
        MagmaArmDeviceInfo {
            shader_present: g.shader_present,
            tiler_present: g.tiler_present,
            l2_present: g.l2_present,
            gpu_id: g.gpu_id,
            gpu_rev: g.gpu_rev,
            csf_id: g.csf_id,
            l2_features: g.l2_features,
            tiler_features: g.tiler_features,
            mem_features: g.mem_features,
            mmu_features: g.mmu_features,
            thread_features: g.thread_features,
            max_threads: g.max_threads,
            thread_max_workgroup_size: g.thread_max_workgroup_size,
            thread_max_barrier_size: g.thread_max_barrier_size,
            coherency_features: g.coherency_features,
            selected_coherency: g.selected_coherency,
            as_present: g.as_present,
            csg_slot_count: c.csg_slot_count,
            cs_slot_count: c.cs_slot_count,
            cs_reg_count: c.cs_reg_count,
            scoreboard_slot_count: c.scoreboard_slot_count,
        }
    }
}

impl Panthor {
    pub fn new(
        physical_device: Arc<dyn BackendPhysicalDevice>,
        gpu_info: drm_panthor_gpu_info,
        mem_heaps: Vec<MagmaHeap>,
    ) -> Panthor {
        Panthor {
            physical_device,
            gpu_info,
            mem_heaps,
        }
    }
}

impl PlatformDevice for Panthor {}
impl BackendDevice for Panthor {}

impl GenericDevice for Panthor {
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

    fn create_address_space(self: Arc<Panthor>) -> Result<Arc<dyn BackendAddressSpace>> {
        Ok(Arc::new(PanthorAddressSpace::new(
            self.physical_device.clone(),
        )?))
    }

    fn create_queue(
        self: Arc<Panthor>,
        address_space: &Arc<dyn BackendAddressSpace>,
        info: &MagmaCreateQueueInfo,
    ) -> Result<Arc<dyn BackendQueue>> {
        let vm_id = address_space.as_vm_id().ok_or(Error::Unimplemented)?;
        Ok(Arc::new(PanthorQueue::new(
            self.physical_device.clone(),
            &self.gpu_info,
            vm_id,
            info,
        )?))
    }

    fn create_buffer(
        self: Arc<Panthor>,
        create_info: &MagmaCreateBufferInfo,
    ) -> Result<Arc<dyn BackendBuffer>> {
        let buf = PanthorBuffer::new(self.physical_device.clone(), create_info, &self.mem_heaps)?;
        let buf: Arc<dyn BackendBuffer> = Arc::new(buf);
        self.physical_device.register_buffer(&buf);
        Ok(buf)
    }

    fn import(self: Arc<Panthor>, info: MagmaImportBufferInfo) -> Result<Arc<dyn BackendBuffer>> {
        if info.create_info.size == 0 {
            return Err(Error::InvalidArgs);
        }
        let _resolved_heaps = resolve_buffer_heaps(&self.mem_heaps, &info.create_info)?;
        let size: usize = info.create_info.size.try_into()?;
        let gem_handle = self.physical_device.import(info.handle)?;
        if let Some(existing) = self.physical_device.find_buffer(gem_handle) {
            return Ok(existing);
        }
        let buf = PanthorBuffer::from_existing(
            self.physical_device.clone(),
            gem_handle,
            size,
            info.create_info.cache_mode.map_info(),
        )?;
        let buf: Arc<dyn BackendBuffer> = Arc::new(buf);
        self.physical_device.register_buffer(&buf);
        Ok(buf)
    }

    fn create_semaphore(
        self: Arc<Panthor>,
        info: &MagmaCreateSemaphoreInfo,
    ) -> Result<Arc<dyn BackendSemaphore>> {
        let semaphore = DrmSemaphore::new_from_info(self.physical_device.clone(), info)?;
        Ok(Arc::new(semaphore))
    }

    fn import_semaphore(
        self: Arc<Panthor>,
        handle: MagmaGpuHandle,
    ) -> Result<Arc<dyn BackendSemaphore>> {
        let semaphore = DrmSemaphore::new(self.physical_device.clone(), MagmaSyncType::Binary)?;
        semaphore.import(handle)?;
        Ok(Arc::new(semaphore))
    }
}

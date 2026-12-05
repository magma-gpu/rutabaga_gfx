// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::os::fd::AsFd;
use std::os::fd::BorrowedFd;
use std::path::PathBuf;
use std::sync::Arc;

use zerocopy::IntoBytes;

use crate::util::Handle as MagmaGpuHandle;
use crate::util::OwnedDescriptor;

use crate::magma::defines::MagmaAddressSpaceProperties;
use crate::magma::defines::MagmaBufferFlag;
use crate::magma::defines::MagmaCacheMode;
use crate::magma::defines::MagmaCreateBufferInfo;
use crate::magma::defines::MagmaCreateQueueInfo;
use crate::magma::defines::MagmaCreateSemaphoreInfo;
use crate::magma::defines::MagmaHeap;
use crate::magma::defines::MagmaHeapBudget;
use crate::magma::defines::MagmaHeapFlag;
use crate::magma::defines::MagmaImportBufferInfo;
use crate::magma::defines::MagmaPhysicalDeviceInfo;
use crate::magma::defines::MagmaQueueFamilyProperties;
use crate::magma::defines::MagmaQueueFlags;
use crate::magma::defines::MagmaQueuePriority;
use crate::magma::defines::MagmaSyncType;
use crate::magma::defines::MagmaTimestampProperties;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::sys::linux::amdgpu::ioctl::amdgpu_info_dev;
use crate::magma::sys::linux::amdgpu::ioctl::amdgpu_info_gtt_usage;
use crate::magma::sys::linux::amdgpu::ioctl::amdgpu_info_hw_ip;
use crate::magma::sys::linux::amdgpu::ioctl::amdgpu_info_memory;
use crate::magma::sys::linux::amdgpu::ioctl::amdgpu_info_vis_vram_usage;
use crate::magma::sys::linux::amdgpu::ioctl::amdgpu_info_vram_gtt;
use crate::magma::sys::linux::amdgpu::ioctl::amdgpu_info_vram_usage;
use crate::magma::sys::linux::amdgpu::memory::AmdGpuAddressSpace;
use crate::magma::sys::linux::amdgpu::memory::AmdGpuBuffer;
use crate::magma::sys::linux::amdgpu::queue::AmdGpuQueue;
use crate::magma::sys::linux::bindings::amdgpu_bindings::drm_amdgpu_info_device;
use crate::magma::sys::linux::bindings::amdgpu_bindings::AMDGPU_HW_IP_COMPUTE;
use crate::magma::sys::linux::bindings::amdgpu_bindings::AMDGPU_HW_IP_GFX;
use crate::magma::sys::linux::bindings::amdgpu_bindings::AMDGPU_IDS_FLAGS_TMZ;
use crate::magma::sys::linux::drm::DrmSemaphore;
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
use crate::magma::vendor::amdgpu::MagmaAmdgpuDeviceInfo;
use crate::magma::vendor::amdgpu::MAGMA_AMDGPU_QUERY_DEVICE_INFO;

#[derive(Debug)]
pub struct AmdGpuPhysicalDevice {
    node: LinuxDeviceNode,
    mem_heaps: Vec<MagmaHeap>,
    has_vram: bool,
    queue_families: Vec<MagmaQueueFamilyProperties>,
    address_space_properties: Option<MagmaAddressSpaceProperties>,
    timestamp_properties: Option<MagmaTimestampProperties>,
    device_info: Option<MagmaAmdgpuDeviceInfo>,
}

pub struct AmdGpu {
    physical_device: Arc<dyn BackendPhysicalDevice>,
    mem_heaps: Vec<MagmaHeap>,
    has_vram: bool,
}

impl AmdGpuPhysicalDevice {
    pub fn new(path: PathBuf, descriptor: OwnedDescriptor) -> Result<AmdGpuPhysicalDevice> {
        let fd = descriptor.as_fd();
        let dev = amdgpu_info_dev(fd).ok();
        let (mem_heaps, has_vram) = Self::query_memory_heaps(fd, dev.as_ref())?;
        let queue_families = Self::query_queue_families(fd)?;
        let address_space_properties = dev.map(|d| {
            let va_start = d.virtual_address_offset;
            let va_size = d
                .virtual_address_max
                .saturating_sub(d.virtual_address_offset);
            let mem_alignment = d.virtual_address_alignment as u64;
            MagmaAddressSpaceProperties::new(va_start, va_size, mem_alignment)
        });
        let timestamp_properties =
            dev.map(|d| MagmaTimestampProperties::new(d.gpu_counter_freq as u64 * 1000));
        let device_info = dev.map(|d| MagmaAmdgpuDeviceInfo {
            max_engine_clock: d.max_engine_clock,
            max_memory_clock: d.max_memory_clock,
            ids_flags: d.ids_flags,
            chip_rev: d.chip_rev,
            external_rev: d.external_rev,
            family: d.family,
            num_shader_engines: d.num_shader_engines,
            num_shader_arrays_per_engine: d.num_shader_arrays_per_engine,
            cu_active_number: d.cu_active_number,
            enabled_rb_pipes_mask: d.enabled_rb_pipes_mask,
            num_rb_pipes: d.num_rb_pipes,
            vram_type: d.vram_type,
            vram_bit_width: d.vram_bit_width,
            wave_front_size: d.wave_front_size,
            num_shader_visible_vgprs: d.num_shader_visible_vgprs,
            num_cu_per_sh: d.num_cu_per_sh,
            num_tcc_blocks: d.num_tcc_blocks,
        });

        Ok(AmdGpuPhysicalDevice {
            node: LinuxDeviceNode::new(path, descriptor),
            mem_heaps,
            has_vram,
            queue_families,
            address_space_properties,
            timestamp_properties,
            device_info,
        })
    }

    fn query_memory_heaps(
        fd: BorrowedFd<'_>,
        dev: Option<&drm_amdgpu_info_device>,
    ) -> Result<(Vec<MagmaHeap>, bool)> {
        let memory_info = amdgpu_info_memory(fd)?;
        let protected_flag = dev
            .filter(|d| (d.ids_flags & AMDGPU_IDS_FLAGS_TMZ as u64) != 0)
            .map_or(MagmaBufferFlag::empty(), |_| MagmaBufferFlag::Protected);
        let mut heaps = Vec::new();
        let has_vram = memory_info.vram.total_heap_size > 0
            || memory_info.cpu_accessible_vram.total_heap_size > 0;

        if memory_info.gtt.total_heap_size > 0 {
            let mut heap_flags = MagmaHeapFlag::CpuVisibleBit;
            if !has_vram {
                heap_flags |= MagmaHeapFlag::DeviceLocalBit;
            }
            heaps.push(MagmaHeap {
                heap_size: memory_info.gtt.total_heap_size,
                heap_flags,
                supported_cache_modes: MagmaCacheMode::WriteBackCoherent
                    | MagmaCacheMode::WriteCombining,
                supported_flags: MagmaBufferFlag::External | protected_flag,
                _padding: 0,
            });
        }

        if memory_info.vram.total_heap_size > 0 {
            heaps.push(MagmaHeap {
                heap_size: memory_info.vram.total_heap_size,
                heap_flags: MagmaHeapFlag::DeviceLocalBit,
                supported_cache_modes: MagmaCacheMode::None,
                supported_flags: MagmaBufferFlag::External
                    | MagmaBufferFlag::Scanout
                    | protected_flag,
                _padding: 0,
            });
        }

        if memory_info.cpu_accessible_vram.total_heap_size > 0 {
            heaps.push(MagmaHeap {
                heap_size: memory_info.cpu_accessible_vram.total_heap_size,
                heap_flags: MagmaHeapFlag::DeviceLocalBit | MagmaHeapFlag::CpuVisibleBit,
                supported_cache_modes: MagmaCacheMode::WriteCombining,
                supported_flags: MagmaBufferFlag::External
                    | MagmaBufferFlag::Scanout
                    | protected_flag,
                _padding: 0,
            });
        }

        Ok((heaps, has_vram))
    }

    fn query_queue_families(fd: BorrowedFd<'_>) -> Result<Vec<MagmaQueueFamilyProperties>> {
        let mut queue_families: Vec<MagmaQueueFamilyProperties> = Vec::new();

        let gfx_hw_ip = amdgpu_info_hw_ip(fd, AMDGPU_HW_IP_GFX, 0)?;
        if gfx_hw_ip.available_rings > 0 {
            queue_families.push(MagmaQueueFamilyProperties::new(
                MagmaQueueFlags::Graphics | MagmaQueueFlags::Compute,
                1,
            ));
        }

        if let Ok(compute_hw_ip) = amdgpu_info_hw_ip(fd, AMDGPU_HW_IP_COMPUTE, 0) {
            if compute_hw_ip.available_rings > 0 {
                queue_families.push(MagmaQueueFamilyProperties::new(
                    MagmaQueueFlags::Compute,
                    compute_hw_ip.available_rings.count_ones(),
                ));
            }
        }

        if queue_families.is_empty() {
            return Err(Error::InternalError);
        }

        Ok(queue_families)
    }
}

impl PlatformPhysicalDevice for AmdGpuPhysicalDevice {}

impl AsVirtGpu for AmdGpuPhysicalDevice {}
impl BackendPhysicalDevice for AmdGpuPhysicalDevice {}

impl GenericPhysicalDevice for AmdGpuPhysicalDevice {
    fn create_device(
        self: Arc<AmdGpuPhysicalDevice>,
        _info: &MagmaPhysicalDeviceInfo,
    ) -> Result<Arc<dyn BackendDevice>> {
        let fd = self.node.take_or_open()?;
        let device_descriptor: Arc<dyn BackendPhysicalDevice> =
            Arc::new(DrmDeviceDescriptor::new(fd));
        Ok(Arc::new(AmdGpu::new(
            device_descriptor,
            self.mem_heaps.clone(),
            self.has_vram,
        )))
    }

    fn get_memory_heaps(&self) -> Result<Vec<MagmaHeap>> {
        Ok(self.mem_heaps.clone())
    }

    fn get_queue_family_properties(&self) -> Result<Vec<MagmaQueueFamilyProperties>> {
        Ok(self.queue_families.clone())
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
            MAGMA_AMDGPU_QUERY_DEVICE_INFO => {
                let info = self.device_info.ok_or(Error::InternalError)?;
                Ok(write_vendor_query_bytes(info.as_bytes(), buffer))
            }
            _ => Err(Error::Unimplemented),
        }
    }

    fn export_vendor_queries(&self) -> Vec<(u64, MagmaVendorQueryValue)> {
        let mut entries = Vec::new();
        if let Some(info) = self.device_info {
            entries.push((
                MAGMA_AMDGPU_QUERY_DEVICE_INFO,
                MagmaVendorQueryValue::Buffer(info.as_bytes().to_vec()),
            ));
        }
        entries
    }
}

impl AmdGpu {
    pub fn new(
        physical_device: Arc<dyn BackendPhysicalDevice>,
        mem_heaps: Vec<MagmaHeap>,
        has_vram: bool,
    ) -> AmdGpu {
        AmdGpu {
            physical_device,
            mem_heaps,
            has_vram,
        }
    }
}

impl GenericDevice for AmdGpu {
    fn get_memory_budget(&self, heap_idx: u32) -> Result<MagmaHeapBudget> {
        let heap = self
            .mem_heaps
            .get(heap_idx as usize)
            .ok_or(Error::InvalidArgs)?;
        let fd = self.physical_device.as_fd().unwrap();

        let vram_gtt = amdgpu_info_vram_gtt(fd)?;

        let (budget, usage) = if !self.has_vram {
            (vram_gtt.gtt_size, amdgpu_info_gtt_usage(fd)?)
        } else if heap.is_device_local() && heap.is_cpu_visible() {
            (
                vram_gtt.vram_cpu_accessible_size,
                amdgpu_info_vis_vram_usage(fd)?,
            )
        } else if heap.is_device_local() {
            (vram_gtt.vram_size, amdgpu_info_vram_usage(fd)?)
        } else if heap.is_cpu_visible() {
            (vram_gtt.gtt_size, amdgpu_info_gtt_usage(fd)?)
        } else {
            return Err(Error::Unimplemented);
        };

        Ok(MagmaHeapBudget { budget, usage })
    }

    fn create_address_space(self: Arc<AmdGpu>) -> Result<Arc<dyn BackendAddressSpace>> {
        Ok(Arc::new(AmdGpuAddressSpace {
            physical_device: self.physical_device.clone(),
        }))
    }

    fn create_queue(
        self: Arc<AmdGpu>,
        address_space: &Arc<dyn BackendAddressSpace>,
        info: &MagmaCreateQueueInfo,
    ) -> Result<Arc<dyn BackendQueue>> {
        let priority = match info.priority {
            MagmaQueuePriority::Low => -512,
            MagmaQueuePriority::Medium => 0,
            MagmaQueuePriority::High => 512,
            MagmaQueuePriority::Realtime => 1023,
        };
        let queue = AmdGpuQueue::new(
            self.physical_device.clone(),
            address_space.clone(),
            priority,
        )?;
        Ok(Arc::new(queue))
    }

    fn create_buffer(
        self: Arc<AmdGpu>,
        create_info: &MagmaCreateBufferInfo,
    ) -> Result<Arc<dyn BackendBuffer>> {
        let buf = AmdGpuBuffer::new(
            self.physical_device.clone(),
            create_info,
            &self.mem_heaps,
            self.has_vram,
        )?;
        let buf: Arc<dyn BackendBuffer> = Arc::new(buf);
        self.physical_device.register_buffer(&buf);
        Ok(buf)
    }

    fn import(self: Arc<AmdGpu>, info: MagmaImportBufferInfo) -> Result<Arc<dyn BackendBuffer>> {
        let map_info = info.create_info.cache_mode.map_info();
        let size: usize = info.create_info.size.try_into()?;
        let gem_handle = self.physical_device.import(info.handle)?;
        if let Some(existing) = self.physical_device.find_buffer(gem_handle) {
            return Ok(existing);
        }
        let buf =
            AmdGpuBuffer::from_existing(self.physical_device.clone(), gem_handle, size, map_info)?;
        let buf: Arc<dyn BackendBuffer> = Arc::new(buf);
        self.physical_device.register_buffer(&buf);
        Ok(buf)
    }

    fn create_semaphore(
        self: Arc<AmdGpu>,
        info: &MagmaCreateSemaphoreInfo,
    ) -> Result<Arc<dyn BackendSemaphore>> {
        let semaphore = DrmSemaphore::new_from_info(self.physical_device.clone(), info)?;
        Ok(Arc::new(semaphore))
    }

    fn import_semaphore(
        self: Arc<AmdGpu>,
        handle: MagmaGpuHandle,
    ) -> Result<Arc<dyn BackendSemaphore>> {
        let semaphore = DrmSemaphore::new(self.physical_device.clone(), MagmaSyncType::Binary)?;
        semaphore.import(handle)?;
        Ok(Arc::new(semaphore))
    }
}

impl BackendDevice for AmdGpu {}
impl PlatformDevice for AmdGpu {}

// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::os::fd::AsFd;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;

use log::error;
use zerocopy::IntoBytes;

use crate::log_status;
use crate::magma::defines::resolve_buffer_heaps;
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
use crate::magma::defines::MagmaTimestampProperties;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::sys::linux::bindings::kgsl_bindings::*;
use crate::magma::sys::linux::kgsl::ioctl;
use crate::magma::sys::linux::kgsl::memory::KgslAddressSpace;
use crate::magma::sys::linux::kgsl::memory::KgslBuffer;
use crate::magma::sys::linux::kgsl::queue::KgslQueue;
use crate::magma::sys::linux::kgsl::semaphore::KgslSemaphore;
use crate::magma::sys::linux::LinuxDescriptor;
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
use crate::magma::traits::MagmaVendorQueryResult;
use crate::magma::traits::MagmaVendorQueryValue;
use crate::magma::vendor::adreno::MagmaAdrenoDeviceInfo;
use crate::magma::vendor::adreno::MAGMA_ADRENO_QUERY_DEVICE_INFO;
use crate::util::Handle as MagmaGpuHandle;
use crate::util::MemoryMapping;
use crate::util::OwnedDescriptor;

#[derive(Debug)]
struct KgslDeviceDescriptor {
    descriptor: LinuxDescriptor,
}

impl KgslDeviceDescriptor {
    fn new(descriptor: OwnedDescriptor) -> Self {
        Self {
            descriptor: LinuxDescriptor::new(descriptor),
        }
    }
}

impl PlatformPhysicalDevice for KgslDeviceDescriptor {
    fn as_linux_descriptor(&self) -> Option<&LinuxDescriptor> {
        Some(&self.descriptor)
    }

    fn cpu_map(&self, offset: u64, size: usize) -> Result<MemoryMapping> {
        let desc = self.as_descriptor().ok_or(Error::Unimplemented)?;
        Ok(MemoryMapping::from_offset(desc, offset, size)?)
    }

    fn export(&self, _gem_handle: u32) -> Result<MagmaGpuHandle> {
        Err(Error::Unimplemented)
    }

    fn import(&self, handle: MagmaGpuHandle) -> Result<u32> {
        let fd = self.as_fd().unwrap();
        ioctl::gpuobj_import_dmabuf(fd, &handle, true)
    }

    fn close(&self, gem_handle: u32) {
        self.unregister_buffer(gem_handle);
        let result = ioctl::gpumem_free_id(self.as_fd().unwrap(), gem_handle);
        log_status!(result);
    }
}

impl AsVirtGpu for KgslDeviceDescriptor {}
impl GenericPhysicalDevice for KgslDeviceDescriptor {
    fn create_device(
        self: Arc<Self>,
        _device_info: &MagmaPhysicalDeviceInfo,
    ) -> Result<Arc<dyn BackendDevice>> {
        Err(Error::Unimplemented)
    }

    fn get_memory_heaps(&self) -> Result<Vec<MagmaHeap>> {
        Err(Error::Unimplemented)
    }

    fn get_queue_family_properties(&self) -> Result<Vec<MagmaQueueFamilyProperties>> {
        Err(Error::Unimplemented)
    }
}
impl BackendPhysicalDevice for KgslDeviceDescriptor {}

#[derive(Debug)]
#[allow(dead_code)]
pub struct KgslPhysicalDevice {
    node: LinuxDeviceNode,
    chip_id: u64,
    gpu_id: u32,
    gmem_size: u64,
    va_size: u64,
    adreno_info: MagmaAdrenoDeviceInfo,
    mem_heaps: Vec<MagmaHeap>,
}

pub struct Kgsl {
    physical_device: Arc<dyn BackendPhysicalDevice>,
    mem_heaps: Vec<MagmaHeap>,
    semaphore_notify: Arc<(Mutex<u64>, Condvar)>,
}

#[allow(dead_code)]
impl KgslPhysicalDevice {
    pub fn new(path: PathBuf, descriptor: OwnedDescriptor) -> KgslPhysicalDevice {
        let fd = descriptor.as_fd();
        let devinfo = ioctl::get_devinfo(fd).unwrap_or_default();
        let chip_id = devinfo.chip_id as u64;
        let gpu_id = if devinfo.gpu_id != 0 {
            devinfo.gpu_id
        } else {
            (((chip_id >> 24) & 0xff) * 100
                + ((chip_id >> 16) & 0xff) * 10
                + ((chip_id >> 8) & 0xff)) as u32
        };
        #[allow(clippy::unnecessary_cast)] // c_ulong is u32 on 32-bit targets
        let gmem_size = devinfo.gmem_sizebytes as u64;
        let va_size = ioctl::get_u64_prop(fd, KGSL_PROP_GPU_VA64_SIZE).unwrap_or(1u64 << 48);

        #[allow(clippy::unnecessary_cast)] // c_ulong is u32 on 32-bit targets
        let gmem_base = ioctl::get_u64_prop(fd, KGSL_PROP_UCHE_GMEM_VADDR)
            .unwrap_or(devinfo.gmem_gpubaseaddr as u64);
        let ubwc_mode = ioctl::get_u32_prop(fd, KGSL_PROP_UBWC_MODE).unwrap_or(0);
        let highest_bank_bit = ioctl::get_u32_prop(fd, KGSL_PROP_HIGHEST_BANK_BIT).unwrap_or(0);
        let raytracing = ioctl::get_u32_prop(fd, KGSL_PROP_IS_RAYTRACING_ENABLED).unwrap_or(0);

        // Translate KGSL UBWC version to (bank_swizzle_levels, macrotile_mode),
        // matching Turnip's tu_knl_kgsl mapping (0 = 4-channel, 1 = 8-channel).
        let (mut ubwc_swizzle, mut macrotile_mode) = match ubwc_mode {
            KGSL_UBWC_1_0 => (0x7, 0u32),
            KGSL_UBWC_2_0 | KGSL_UBWC_3_0 => (0x6, 0u32),
            KGSL_UBWC_4_0 | KGSL_UBWC_5_0 | KGSL_UBWC_6_0 => (0x6, 1u32),
            _ => (0, u32::MAX),
        };
        if matches!(gpu_id, 635 | 663 | 680) {
            macrotile_mode = 1;
        }
        if gpu_id == 663 {
            ubwc_swizzle = 0x4;
        }

        let adreno_info = MagmaAdrenoDeviceInfo {
            chip_id,
            gmem_size,
            gmem_base,
            gpu_id,
            highest_bank_bit,
            ubwc_swizzle,
            macrotile_mode,
            raytracing,
            flags: 0,
        };

        // 8 GiB unified memory heap
        let heap_size = 8 * 1024 * 1024 * 1024;
        // When /dev/dma_heap/system is accessible, KgslBuffer::new allocates WB +
        // IOCOHERENT dma-bufs exclusively; advertising only WriteBackCoherent
        // keeps guest/host Virtio-GPU cacheability identical.
        let has_dma_heap = std::fs::OpenOptions::new()
            .read(true)
            .open("/dev/dma_heap/system")
            .is_ok();
        let supported_cache_modes = if has_dma_heap {
            MagmaCacheMode::WriteBackCoherent
        } else {
            MagmaCacheMode::WriteBackCoherent | MagmaCacheMode::WriteCombining
        };
        let mem_heaps = vec![MagmaHeap {
            heap_size,
            heap_flags: MagmaHeapFlag::DeviceLocalBit | MagmaHeapFlag::CpuVisibleBit,
            supported_cache_modes,
            supported_flags: MagmaBufferFlag::External | MagmaBufferFlag::Scanout,
            _padding: 0,
        }];

        KgslPhysicalDevice {
            node: LinuxDeviceNode::new(path, descriptor),
            chip_id,
            gpu_id,
            gmem_size,
            va_size,
            adreno_info,
            mem_heaps,
        }
    }

    pub fn chip_id(&self) -> u64 {
        self.chip_id
    }

    pub fn gpu_id(&self) -> u32 {
        self.gpu_id
    }

    pub fn gmem_size(&self) -> u64 {
        self.gmem_size
    }
}

impl PlatformPhysicalDevice for KgslPhysicalDevice {}

impl AsVirtGpu for KgslPhysicalDevice {}
impl BackendPhysicalDevice for KgslPhysicalDevice {}

impl GenericPhysicalDevice for KgslPhysicalDevice {
    fn create_device(
        self: Arc<KgslPhysicalDevice>,
        _info: &MagmaPhysicalDeviceInfo,
    ) -> Result<Arc<dyn BackendDevice>> {
        let fd = self.node.take_or_open()?;
        let device_descriptor: Arc<dyn BackendPhysicalDevice> =
            Arc::new(KgslDeviceDescriptor::new(fd));
        Ok(Arc::new(Kgsl::new(
            device_descriptor,
            self.mem_heaps.clone(),
        )))
    }

    fn get_memory_heaps(&self) -> Result<Vec<MagmaHeap>> {
        Ok(self.mem_heaps.clone())
    }

    fn get_queue_family_properties(&self) -> Result<Vec<MagmaQueueFamilyProperties>> {
        Ok(vec![MagmaQueueFamilyProperties::new(
            MagmaQueueFlags::Graphics | MagmaQueueFlags::Compute,
            1,
        )])
    }

    // KGSL binds one SMMU pagetable per host PID, so multi-tenant guest
    // isolation relies on Broccolini spawning one worker process per Magma
    // context, each owning its own 64 GiB VBO. Remaining work: query
    // AddressSpaceProperties per context instead of caching probe-child
    // vbo_base in capsets, and cap MagmaVirtioGpuThreadPool to 1-2 threads.
    fn get_address_space_properties(&self) -> Result<MagmaAddressSpaceProperties> {
        Ok(MagmaAddressSpaceProperties::new(
            0x1_0000_0000,
            self.va_size,
            4096,
        ))
    }

    fn get_timestamp_properties(&self) -> Result<MagmaTimestampProperties> {
        Ok(MagmaTimestampProperties::new(19_200_000))
    }

    fn query_vendor(
        &self,
        query_id: u64,
        buffer: Option<&mut [u8]>,
    ) -> Result<MagmaVendorQueryResult> {
        match query_id {
            MAGMA_ADRENO_QUERY_DEVICE_INFO => Ok(write_vendor_query_bytes(
                self.adreno_info.as_bytes(),
                buffer,
            )),
            _ => Err(Error::Unimplemented),
        }
    }

    fn export_vendor_queries(&self) -> Vec<(u64, MagmaVendorQueryValue)> {
        vec![(
            MAGMA_ADRENO_QUERY_DEVICE_INFO,
            MagmaVendorQueryValue::Buffer(self.adreno_info.as_bytes().to_vec()),
        )]
    }
}

impl Kgsl {
    pub fn new(physical_device: Arc<dyn BackendPhysicalDevice>, mem_heaps: Vec<MagmaHeap>) -> Kgsl {
        Kgsl {
            physical_device,
            mem_heaps,
            semaphore_notify: Arc::new((Mutex::new(0), Condvar::new())),
        }
    }
}

impl GenericDevice for Kgsl {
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

    fn create_address_space(self: Arc<Kgsl>) -> Result<Arc<dyn BackendAddressSpace>> {
        Ok(Arc::new(KgslAddressSpace::new(
            self.physical_device.clone(),
        )?))
    }

    fn create_queue(
        self: Arc<Kgsl>,
        address_space: &Arc<dyn BackendAddressSpace>,
        _info: &MagmaCreateQueueInfo,
    ) -> Result<Arc<dyn BackendQueue>> {
        Ok(Arc::new(KgslQueue::new(
            self.physical_device.clone(),
            address_space.clone(),
        )?))
    }

    fn create_buffer(
        self: Arc<Kgsl>,
        create_info: &MagmaCreateBufferInfo,
    ) -> Result<Arc<dyn BackendBuffer>> {
        let buf = KgslBuffer::new(self.physical_device.clone(), create_info, &self.mem_heaps)?;
        let buf: Arc<dyn BackendBuffer> = Arc::new(buf);
        self.physical_device.register_buffer(&buf);
        Ok(buf)
    }

    fn import(self: Arc<Kgsl>, info: MagmaImportBufferInfo) -> Result<Arc<dyn BackendBuffer>> {
        if info.create_info.size == 0 {
            return Err(Error::InvalidArgs);
        }
        let _resolved_heaps = resolve_buffer_heaps(&self.mem_heaps, &info.create_info)?;
        let size: usize = info.create_info.size.try_into()?;
        let dmabuf_fd = info.handle.os_handle.try_clone()?;
        let id = self.physical_device.import(info.handle)?;
        if let Some(existing) = self.physical_device.find_buffer(id) {
            return Ok(existing);
        }
        let buf = KgslBuffer::from_existing(
            self.physical_device.clone(),
            id,
            size,
            info.create_info.cache_mode.map_info(),
            Some(dmabuf_fd),
        )?;
        let buf: Arc<dyn BackendBuffer> = Arc::new(buf);
        self.physical_device.register_buffer(&buf);
        Ok(buf)
    }

    fn create_semaphore(
        self: Arc<Kgsl>,
        info: &MagmaCreateSemaphoreInfo,
    ) -> Result<Arc<dyn BackendSemaphore>> {
        Ok(Arc::new(KgslSemaphore::new(
            self.physical_device.clone(),
            info,
            self.semaphore_notify.clone(),
        )?))
    }

    fn import_semaphore(
        self: Arc<Kgsl>,
        handle: MagmaGpuHandle,
    ) -> Result<Arc<dyn BackendSemaphore>> {
        Ok(Arc::new(KgslSemaphore::from_import(
            self.physical_device.clone(),
            &handle,
            self.semaphore_notify.clone(),
        )?))
    }
}

impl PlatformDevice for Kgsl {}
impl BackendDevice for Kgsl {}

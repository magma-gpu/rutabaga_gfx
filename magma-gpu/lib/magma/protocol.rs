// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT
//
// Generated via:
//   https://github.com/magma-gpu/rutabaga_gfx/tree/main/gorgonzola
//
// Submit patches, do not hand-edit.

#![allow(unused_imports)]
#![allow(dead_code)]

use bitflags::bitflags;
use zerocopy::{FromBytes, Immutable, IntoBytes, KnownLayout, TryFromBytes};

pub const MAGMA_OPCODE_PHYSICAL_DEVICE_CREATE_DEVICE: u16 = 1;
pub const MAGMA_OPCODE_DEVICE_GET_MEMORY_BUDGET: u16 = 2;
pub const MAGMA_OPCODE_DEVICE_CREATE_BUFFER: u16 = 3;
pub const MAGMA_OPCODE_DEVICE_CREATE_ADDRESS_SPACE: u16 = 4;
pub const MAGMA_OPCODE_DEVICE_CREATE_QUEUE: u16 = 5;
pub const MAGMA_OPCODE_DEVICE_RELEASE: u16 = 6;
pub const MAGMA_OPCODE_PHYSICAL_DEVICE_RELEASE: u16 = 7;
pub const MAGMA_OPCODE_BUFFER_RELEASE: u16 = 8;
pub const MAGMA_OPCODE_QUEUE_RELEASE: u16 = 9;
pub const MAGMA_OPCODE_ADDRESS_SPACE_RELEASE: u16 = 10;
pub const MAGMA_OPCODE_VIRTIO_CREATE_RING: u16 = 11;
pub const MAGMA_OPCODE_QUEUE_SUBMIT: u16 = 12;
pub const MAGMA_OPCODE_DEVICE_CREATE_SEMAPHORE: u16 = 13;
pub const MAGMA_OPCODE_SEMAPHORE_RELEASE: u16 = 14;
pub const MAGMA_OPCODE_SEMAPHORE_SIGNAL: u16 = 15;
pub const MAGMA_OPCODE_SEMAPHORE_TIMELINE_WAIT: u16 = 16;
pub const MAGMA_OPCODE_SEMAPHORE_TIMELINE_SIGNAL: u16 = 17;
pub const MAGMA_OPCODE_SEMAPHORE_TIMELINE_QUERY: u16 = 18;
pub const MAGMA_OPCODE_QUEUE_CHECK_STATUS: u16 = 19;
pub const MAGMA_OPCODE_VIRTIO_PING: u16 = 20;
pub const MAGMA_OPCODE_VIRTIO_CREATE_FENCE: u16 = 21;
pub const MAGMA_OPCODE_VIRTIO_IMPORT_BUFFER: u16 = 22;
pub const MAGMA_OPCODE_SEMAPHORE_RESET: u16 = 23;
pub const MAGMA_OPCODE_ADDRESS_SPACE_MAP_BUFFER: u16 = 24;
pub const MAGMA_OPCODE_ADDRESS_SPACE_UNMAP_BUFFER: u16 = 25;
pub const MAGMA_OPCODE_ADDRESS_SPACE_GET_PROPERTIES: u16 = 26;

pub const MAGMA_OPCODE_RESP_PHYSICAL_DEVICE_CREATE_DEVICE: u16 = 0x8001;
pub const MAGMA_OPCODE_RESP_DEVICE_GET_MEMORY_BUDGET: u16 = 0x8002;
pub const MAGMA_OPCODE_RESP_DEVICE_CREATE_BUFFER: u16 = 0x8003;
pub const MAGMA_OPCODE_RESP_DEVICE_CREATE_ADDRESS_SPACE: u16 = 0x8004;
pub const MAGMA_OPCODE_RESP_DEVICE_CREATE_QUEUE: u16 = 0x8005;
pub const MAGMA_OPCODE_RESP_QUEUE_SUBMIT: u16 = 0x800c;
pub const MAGMA_OPCODE_RESP_DEVICE_CREATE_SEMAPHORE: u16 = 0x800d;
pub const MAGMA_OPCODE_RESP_SEMAPHORE_SIGNAL: u16 = 0x800f;
pub const MAGMA_OPCODE_RESP_SEMAPHORE_TIMELINE_WAIT: u16 = 0x8010;
pub const MAGMA_OPCODE_RESP_SEMAPHORE_TIMELINE_SIGNAL: u16 = 0x8011;
pub const MAGMA_OPCODE_RESP_SEMAPHORE_TIMELINE_QUERY: u16 = 0x8012;
pub const MAGMA_OPCODE_RESP_QUEUE_CHECK_STATUS: u16 = 0x8013;
pub const MAGMA_OPCODE_RESP_SEMAPHORE_RESET: u16 = 0x8017;
pub const MAGMA_OPCODE_RESP_ADDRESS_SPACE_MAP_BUFFER: u16 = 0x8018;
pub const MAGMA_OPCODE_RESP_ADDRESS_SPACE_UNMAP_BUFFER: u16 = 0x8019;
pub const MAGMA_OPCODE_RESP_ADDRESS_SPACE_GET_PROPERTIES: u16 = 0x801a;

pub const MAGMA_MAX_MEMORY_HEAPS: usize = 32;
pub const MAGMA_MAX_QUEUES: usize = 16;
pub const MAGMA_TIMEOUT_INFINITE: u64 = 0xFFFFFFFFFFFFFFFF;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, TryFromBytes, IntoBytes, Immutable)]
#[repr(u16)]
pub enum MagmaVendorId {
    #[default]
    Undefined = 0,
    Amd = 4098,
    Arm = 5045,
    VirtGpu = 6900,
    Qualcomm = 21523,
    Intel = 32902,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, TryFromBytes, IntoBytes, Immutable)]
#[repr(i32)]
pub enum MagmaStatus {
    #[default]
    Success = 0,
    Incomplete = 1,
    InternalError = -1,
    InvalidArgs = -2,
    AccessDenied = -3,
    MemoryError = -4,
    ContextKilled = -5,
    TimedOut = -6,
    Unimplemented = -7,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, TryFromBytes, IntoBytes, Immutable)]
#[repr(i32)]
pub enum VirtioGpuBlobPreference {
    #[default]
    Undefined = 0,
    Guest = 1,
    Host = 2,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, TryFromBytes, IntoBytes, Immutable)]
#[repr(u32)]
pub enum MagmaQueuePriority {
    #[default]
    Medium = 0,
    Low = 1,
    High = 2,
    Realtime = 3,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, TryFromBytes, IntoBytes, Immutable)]
#[repr(u32)]
pub enum MagmaSemaphoreType {
    #[default]
    Binary = 0,
    Timeline = 1,
}

#[derive(
    Copy, Clone, Default, Debug, PartialEq, Eq, IntoBytes, FromBytes, Immutable, KnownLayout,
)]
#[repr(transparent)]
pub struct MagmaDeviceType(u32);
bitflags! {
    impl MagmaDeviceType: u32 {
        const Gpu = 1;
        const Npu = 2;
    }
}

#[derive(
    Copy, Clone, Default, Debug, PartialEq, Eq, IntoBytes, FromBytes, Immutable, KnownLayout,
)]
#[repr(transparent)]
pub struct MagmaCacheMode(u32);
bitflags! {
    impl MagmaCacheMode: u32 {
        const None = 0;
        const WriteCombining = 1;
        const WriteBack = 2;
        const WriteBackCoherent = 4;
        const Uncached = 8;
    }
}

#[derive(
    Copy, Clone, Default, Debug, PartialEq, Eq, IntoBytes, FromBytes, Immutable, KnownLayout,
)]
#[repr(transparent)]
pub struct MagmaQueueFlags(u32);
bitflags! {
    impl MagmaQueueFlags: u32 {
        const Graphics = 1;
        const Compute = 2;
        const Transfer = 4;
        const SparseBinding = 8;
        const Protected = 16;
    }
}

#[derive(
    Copy, Clone, Default, Debug, PartialEq, Eq, IntoBytes, FromBytes, Immutable, KnownLayout,
)]
#[repr(transparent)]
pub struct MagmaGpuMapFlags(u64);
bitflags! {
    impl MagmaGpuMapFlags: u64 {
        const Read = 1;
        const Write = 2;
        const Execute = 4;
        const GrowUp = 8;
        const GrowDown = 16;
    }
}

#[derive(
    Copy, Clone, Default, Debug, PartialEq, Eq, IntoBytes, FromBytes, Immutable, KnownLayout,
)]
#[repr(transparent)]
pub struct MagmaBufferFlag(u32);
bitflags! {
    impl MagmaBufferFlag: u32 {
        const External = 1;
        const Scanout = 2;
        const Protected = 4;
        const LazilyAllocated = 8;
    }
}

#[derive(
    Copy, Clone, Default, Debug, PartialEq, Eq, IntoBytes, FromBytes, Immutable, KnownLayout,
)]
#[repr(transparent)]
pub struct MagmaPhysicalDeviceFlags(u32);
bitflags! {
    impl MagmaPhysicalDeviceFlags: u32 {
        const DedicatedImageAlloc = 1;
    }
}

#[derive(
    Copy, Clone, Default, Debug, PartialEq, Eq, IntoBytes, FromBytes, Immutable, KnownLayout,
)]
#[repr(transparent)]
pub struct MagmaDedicatedUsageFlags(u32);
bitflags! {
    impl MagmaDedicatedUsageFlags: u32 {
        const Scanout = 1;
        const Render = 2;
        const Sampled = 4;
        const Linear = 8;
        const CpuRead = 16;
        const CpuWrite = 32;
        const Protected = 64;
    }
}

#[derive(
    Copy, Clone, Default, Debug, PartialEq, Eq, IntoBytes, FromBytes, Immutable, KnownLayout,
)]
#[repr(transparent)]
pub struct MagmaSyncCapability(u32);
bitflags! {
    impl MagmaSyncCapability: u32 {
        const Binary = 1;
        const Timeline = 2;
        const CpuWait = 4;
        const CpuSignal = 8;
        const ExportSyncFile = 16;
        const ImportSyncFile = 32;
        const WaitAny = 64;
    }
}

#[derive(
    Copy, Clone, Default, Debug, PartialEq, Eq, IntoBytes, FromBytes, Immutable, KnownLayout,
)]
#[repr(transparent)]
pub struct MagmaSemaphoreUseFlags(u32);
bitflags! {
    impl MagmaSemaphoreUseFlags: u32 {
        const Exportable = 1;
        const Fence = 2;
    }
}

#[derive(
    Copy, Clone, Default, Debug, PartialEq, Eq, IntoBytes, FromBytes, Immutable, KnownLayout,
)]
#[repr(transparent)]
pub struct MagmaSemaphoreWaitFlags(u32);
bitflags! {
    impl MagmaSemaphoreWaitFlags: u32 {
        const WaitPending = 1;
        const WaitAny = 2;
    }
}

#[derive(
    Copy, Clone, Default, Debug, PartialEq, Eq, IntoBytes, FromBytes, Immutable, KnownLayout,
)]
#[repr(transparent)]
pub struct MagmaHandleType(u32);
bitflags! {
    impl MagmaHandleType: u32 {
        const MemOpaqueFd = 1;
        const MemDmabuf = 2;
        const MemOpaqueWin32 = 3;
        const MemShm = 4;
        const MemZircon = 5;
        const SignalOpaqueFd = 16;
        const SignalSyncFd = 32;
        const SignalOpaqueWin32 = 48;
        const SignalZircon = 64;
        const SignalEventFd = 80;
    }
}

#[derive(
    Copy, Clone, Default, Debug, PartialEq, Eq, IntoBytes, FromBytes, Immutable, KnownLayout,
)]
#[repr(transparent)]
pub struct MagmaHeapFlag(u32);
bitflags! {
    impl MagmaHeapFlag: u32 {
        const DeviceLocalBit = 1;
        const CpuVisibleBit = 2;
    }
}

#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaHeap {
    pub heap_size: u64,
    pub heap_flags: MagmaHeapFlag,
    pub supported_cache_modes: MagmaCacheMode,
    pub supported_flags: MagmaBufferFlag,
    pub _padding: u32,
}

#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaHeapBudget {
    pub budget: u64,
    pub usage: u64,
}

#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaPciBusInfo {
    pub domain: u16,
    pub subvendor_id: u16,
    pub subdevice_id: u16,
    pub revision_id: u8,
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub _padding: [u8; 6],
}

#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaCreateQueueInfo {
    pub queue_family_idx: u32,
    pub priority: MagmaQueuePriority,
    pub flags: u32,
    pub _padding: u32,
}

#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaQueueFamilyProperties {
    pub queue_flags: MagmaQueueFlags,
    pub queue_count: u32,
}

pub const MAGMA_STRUCTURE_TYPE_CREATE_BUFFER_INFO: u32 = 1;
pub const MAGMA_STRUCTURE_TYPE_DEDICATED_CREATE_INFO: u32 = 23;
pub const MAGMA_STRUCTURE_TYPE_DEDICATED_LAYOUT_INFO: u32 = 24;
pub const MAGMA_STRUCTURE_TYPE_DEVICE_CREATE_INFO: u32 = 2;
pub const MAGMA_STRUCTURE_TYPE_SUBMIT_SYNC_INFO: u32 = 3;
pub const MAGMA_STRUCTURE_TYPE_SUBMIT_INFO: u32 = 4;
pub const MAGMA_STRUCTURE_TYPE_SUBMIT_ADDRESS_SPACE_INFO: u32 = 5;
pub const MAGMA_STRUCTURE_TYPE_SUBMIT_BUFFER_INFO: u32 = 6;
pub const MAGMA_STRUCTURE_TYPE_SUBMIT_MAP_BUFFER_INFO: u32 = 9;
pub const MAGMA_STRUCTURE_TYPE_SUBMIT_UNMAP_BUFFER_INFO: u32 = 10;
pub const MAGMA_STRUCTURE_TYPE_SUBMIT_RESOURCES_INFO: u32 = 18;
pub const MAGMA_STRUCTURE_TYPE_CREATE_SEMAPHORE_INFO: u32 = 7;
pub const MAGMA_STRUCTURE_TYPE_SYNC_PROPERTIES: u32 = 8;
pub const MAGMA_STRUCTURE_TYPE_MEMORY_PROPERTIES: u32 = 11;
pub const MAGMA_STRUCTURE_TYPE_VIRT_CAPABILITIES: u32 = 65537;
pub const MAGMA_STRUCTURE_TYPE_PHYSICAL_DEVICE_INFO: u32 = 65538;
pub const MAGMA_STRUCTURE_TYPE_ADDRESS_SPACE_PROPERTIES: u32 = 12;
pub const MAGMA_STRUCTURE_TYPE_TIMESTAMP_PROPERTIES: u32 = 13;
pub const MAGMA_STRUCTURE_TYPE_VIRT_VENDOR_QUERY: u32 = 65542;
pub const MAGMA_STRUCTURE_TYPE_PHYSICAL_DEVICE_MEMORY_HEAP: u32 = 65540;
pub const MAGMA_STRUCTURE_TYPE_VIRTIO_SEQNO_INFO: u32 = 65541;
pub const MAGMA_STRUCTURE_TYPE_ENUMERATE_PHYSICAL_DEVICES_INFO: u32 = 19;
pub const MAGMA_STRUCTURE_TYPE_FUCHSIA_ENUMERATE_INFO: u32 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, TryFromBytes, IntoBytes, Immutable)]
#[repr(u32)]
pub enum MagmaStructureType {
    CreateBufferInfo = 1,
    DedicatedCreateInfo = 23,
    DedicatedLayoutInfo = 24,
    DeviceCreateInfo = 2,
    SubmitSyncInfo = 3,
    SubmitInfo = 4,
    SubmitAddressSpaceInfo = 5,
    SubmitBufferInfo = 6,
    SubmitMapBufferInfo = 9,
    SubmitUnmapBufferInfo = 10,
    SubmitResourcesInfo = 18,
    CreateSemaphoreInfo = 7,
    SyncProperties = 8,
    MemoryProperties = 11,
    VirtCapabilities = 65537,
    PhysicalDeviceInfo = 65538,
    AddressSpaceProperties = 12,
    TimestampProperties = 13,
    VirtVendorQuery = 65542,
    PhysicalDeviceMemoryHeap = 65540,
    VirtioSeqnoInfo = 65541,
    EnumeratePhysicalDevicesInfo = 19,
    FuchsiaEnumerateInfo = 20,
}

#[derive(Debug, Default, Clone, Copy, FromBytes, IntoBytes, Immutable)]
#[repr(C, align(8))]
pub struct MagmaStructureTypeHeader {
    pub stype: u32,
    pub size: u32,
    pub p_next: u64,
}

/// Marker trait indicating that structure `Self` is allowed to extend structure `Root`.
///
/// # Safety
/// Implementors must only be declared when the specification allows `Self` to extend `Root`.
pub unsafe trait MagmaExtends<Root> {}

/// Trait implemented by extensible structures indicating their structure type.
///
/// # Safety
/// Implementors must guarantee that `STRUCTURE_TYPE` matches the actual header's stype
/// and that the structure begins with a valid `MagmaStructureTypeHeader`.
pub unsafe trait MagmaTaggedStructure {
    const STRUCTURE_TYPE: MagmaStructureType;
    fn header(&self) -> &MagmaStructureTypeHeader;
    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader;

    /// Find an extension in the `p_next` chain matching type `T`.
    fn get_extension<T: MagmaTaggedStructure + MagmaExtends<Self>>(&self) -> Option<&T>
    where
        Self: Sized,
    {
        let mut curr = self.header().p_next as usize;
        while curr != 0 {
            let header = unsafe { &*(curr as *const MagmaStructureTypeHeader) };
            if header.stype == T::STRUCTURE_TYPE as u32 {
                return Some(unsafe { &*(curr as *const T) });
            }
            curr = header.p_next as usize;
        }
        None
    }

    /// Find a mutable extension in the `p_next` chain matching type `T`.
    ///
    /// # Safety
    /// Caller must ensure exclusive access to the structures in the chain.
    unsafe fn get_extension_mut<T: MagmaTaggedStructure + MagmaExtends<Self>>(
        &mut self,
    ) -> Option<&mut T>
    where
        Self: Sized,
    {
        let mut curr = self.header().p_next as usize;
        while curr != 0 {
            let header = &mut *(curr as *mut MagmaStructureTypeHeader);
            if header.stype == T::STRUCTURE_TYPE as u32 {
                return Some(&mut *(curr as *mut T));
            }
            curr = header.p_next as usize;
        }
        None
    }

    /// Append an extension structure to the end of the `p_next` chain.
    ///
    /// # Safety
    /// `next` must point to a valid extensible structure whose memory remains valid
    /// while the chain is referenced.
    unsafe fn push_next<T: MagmaTaggedStructure + MagmaExtends<Self>>(&mut self, next: &mut T)
    where
        Self: Sized,
    {
        let mut curr: *mut MagmaStructureTypeHeader = self.header_mut();
        while ((*curr).p_next as usize) != 0 {
            curr = ((*curr).p_next as usize) as *mut MagmaStructureTypeHeader;
        }
        (*curr).p_next = (next.header_mut() as *mut MagmaStructureTypeHeader) as usize as u64;
    }
}

#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaCreateBufferInfo {
    pub header: MagmaStructureTypeHeader,
    pub size: u64,
    pub alignment: u32,
    pub heap_mask: u32,
    pub cache_mode: MagmaCacheMode,
    pub flags: MagmaBufferFlag,
    pub vendor_flags: u32,
    pub _padding: u32,
}

unsafe impl MagmaTaggedStructure for MagmaCreateBufferInfo {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::CreateBufferInfo;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaDedicatedCreateInfo {
    pub header: MagmaStructureTypeHeader,
    pub width: u32,
    pub height: u32,
    pub layers: u32,
    pub drm_format: u32,
    pub usage: MagmaDedicatedUsageFlags,
    pub _pad0: u32,
    pub modifier: u64,
}

unsafe impl MagmaTaggedStructure for MagmaDedicatedCreateInfo {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::DedicatedCreateInfo;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
unsafe impl MagmaExtends<MagmaCreateBufferInfo> for MagmaDedicatedCreateInfo {}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaDedicatedLayoutInfo {
    pub header: MagmaStructureTypeHeader,
    pub size: u64,
    pub modifier: u64,
    pub num_planes: u32,
    pub cache_mode: MagmaCacheMode,
    pub strides: [u32; 4],
    pub offsets: [u32; 4],
}

unsafe impl MagmaTaggedStructure for MagmaDedicatedLayoutInfo {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::DedicatedLayoutInfo;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
unsafe impl MagmaExtends<MagmaCreateBufferInfo> for MagmaDedicatedLayoutInfo {}
unsafe impl MagmaExtends<DeviceCreateBufferResp> for MagmaDedicatedLayoutInfo {}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaDeviceCreateInfo {
    pub header: MagmaStructureTypeHeader,
    pub flags: u32,
    pub _padding: u32,
}

unsafe impl MagmaTaggedStructure for MagmaDeviceCreateInfo {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::DeviceCreateInfo;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaWireSubmitSyncInfoHeader {
    pub header: MagmaStructureTypeHeader,
    pub num_wait_semaphores: u32,
    pub num_signal_semaphores: u32,
}

#[derive(Debug, Default, Clone)]
#[repr(C)]
pub struct MagmaWireSubmitSyncInfo {
    pub header: MagmaStructureTypeHeader,
    pub num_wait_semaphores: u32,
    pub num_signal_semaphores: u32,
    pub wait_semaphores: Vec<u32>,
    pub signal_semaphores: Vec<u32>,
    pub wait_points: Vec<u64>,
    pub signal_points: Vec<u64>,
}

unsafe impl MagmaTaggedStructure for MagmaWireSubmitSyncInfo {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::SubmitSyncInfo;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaWireSubmitInfoHeader {
    pub header: MagmaStructureTypeHeader,
    pub flags: u32,
    pub _pad0: u32,
    pub sync_info: MagmaWireSubmitSyncInfoHeader,
}

#[derive(Debug, Default, Clone)]
#[repr(C)]
pub struct MagmaWireSubmitInfo {
    pub header: MagmaStructureTypeHeader,
    pub flags: u32,
    pub _pad0: u32,
    pub sync_info: MagmaWireSubmitSyncInfo,
}

unsafe impl MagmaTaggedStructure for MagmaWireSubmitInfo {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::SubmitInfo;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaSubmitAddressSpaceInfo {
    pub header: MagmaStructureTypeHeader,
    pub command_va: u64,
    pub length: u64,
}

unsafe impl MagmaTaggedStructure for MagmaSubmitAddressSpaceInfo {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::SubmitAddressSpaceInfo;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
unsafe impl MagmaExtends<MagmaWireSubmitInfo> for MagmaSubmitAddressSpaceInfo {}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaWireSubmitBufferInfo {
    pub header: MagmaStructureTypeHeader,
    pub command_buffer: u32,
    pub _pad0: u32,
    pub start_offset: u64,
    pub length: u64,
}

unsafe impl MagmaTaggedStructure for MagmaWireSubmitBufferInfo {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::SubmitBufferInfo;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
unsafe impl MagmaExtends<MagmaWireSubmitInfo> for MagmaWireSubmitBufferInfo {}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaWireSubmitMapBufferInfo {
    pub header: MagmaStructureTypeHeader,
    pub buffer: u32,
    pub _pad0: u32,
    pub buffer_offset: u64,
    pub gpu_va: u64,
    pub size: u64,
    pub flags: MagmaGpuMapFlags,
}

unsafe impl MagmaTaggedStructure for MagmaWireSubmitMapBufferInfo {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::SubmitMapBufferInfo;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
unsafe impl MagmaExtends<MagmaWireSubmitInfo> for MagmaWireSubmitMapBufferInfo {}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaSubmitUnmapBufferInfo {
    pub header: MagmaStructureTypeHeader,
    pub gpu_va: u64,
    pub size: u64,
}

unsafe impl MagmaTaggedStructure for MagmaSubmitUnmapBufferInfo {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::SubmitUnmapBufferInfo;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
unsafe impl MagmaExtends<MagmaWireSubmitInfo> for MagmaSubmitUnmapBufferInfo {}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaWireSubmitResourcesInfoHeader {
    pub header: MagmaStructureTypeHeader,
    pub num_resources: u32,
    pub _padding: u32,
}

#[derive(Debug, Default, Clone)]
#[repr(C)]
pub struct MagmaWireSubmitResourcesInfo {
    pub header: MagmaStructureTypeHeader,
    pub num_resources: u32,
    pub _padding: u32,
    pub buffers: Vec<u32>,
}

unsafe impl MagmaTaggedStructure for MagmaWireSubmitResourcesInfo {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::SubmitResourcesInfo;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
unsafe impl MagmaExtends<MagmaWireSubmitInfo> for MagmaWireSubmitResourcesInfo {}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaCreateSemaphoreInfo {
    pub header: MagmaStructureTypeHeader,
    pub semaphore_type: u32,
    pub use_flags: MagmaSemaphoreUseFlags,
    pub initial_point: u64,
}

unsafe impl MagmaTaggedStructure for MagmaCreateSemaphoreInfo {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::CreateSemaphoreInfo;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaSyncProperties {
    pub header: MagmaStructureTypeHeader,
    pub capabilities: u32,
    pub _pad0: u32,
    pub max_timeline_value_difference: u64,
}

unsafe impl MagmaTaggedStructure for MagmaSyncProperties {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::SyncProperties;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaMemoryProperties {
    pub header: MagmaStructureTypeHeader,
    pub memory_heap_count: u32,
    pub _pad0: u32,
    pub memory_heaps: [MagmaHeap; MAGMA_MAX_MEMORY_HEAPS],
}

unsafe impl MagmaTaggedStructure for MagmaMemoryProperties {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::MemoryProperties;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaVirtCapabilities {
    pub header: MagmaStructureTypeHeader,
    pub capset_version: u32,
    pub num_physical_devices: u32,
    pub blob_preference: VirtioGpuBlobPreference,
    pub host_page_size: u32,
    pub ring_buffer_len: u64,
}

unsafe impl MagmaTaggedStructure for MagmaVirtCapabilities {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::VirtCapabilities;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaPhysicalDeviceInfo {
    pub header: MagmaStructureTypeHeader,
    pub bus_type: u32,
    pub vendor_id: MagmaVendorId,
    pub device_id: u16,
    pub flags: u32,
    pub pci_bus_info: MagmaPciBusInfo,
    pub queue_family_count: u32,
    pub queue_families: [MagmaQueueFamilyProperties; MAGMA_MAX_QUEUES],
}

unsafe impl MagmaTaggedStructure for MagmaPhysicalDeviceInfo {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::PhysicalDeviceInfo;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
unsafe impl MagmaExtends<MagmaVirtCapabilities> for MagmaPhysicalDeviceInfo {}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaAddressSpaceProperties {
    pub header: MagmaStructureTypeHeader,
    pub va_start: u64,
    pub va_size: u64,
    pub mem_alignment: u64,
}

unsafe impl MagmaTaggedStructure for MagmaAddressSpaceProperties {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::AddressSpaceProperties;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
unsafe impl MagmaExtends<MagmaPhysicalDeviceInfo> for MagmaAddressSpaceProperties {}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaTimestampProperties {
    pub header: MagmaStructureTypeHeader,
    pub timestamp_frequency: u64,
}

unsafe impl MagmaTaggedStructure for MagmaTimestampProperties {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::TimestampProperties;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
unsafe impl MagmaExtends<MagmaPhysicalDeviceInfo> for MagmaTimestampProperties {}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaVirtVendorQueryHeader {
    pub header: MagmaStructureTypeHeader,
    pub query_id: u64,
    pub result: u64,
    pub is_buffer: u32,
    pub data_size: u32,
}

#[derive(Debug, Default, Clone)]
#[repr(C)]
pub struct MagmaVirtVendorQuery {
    pub header: MagmaStructureTypeHeader,
    pub query_id: u64,
    pub result: u64,
    pub is_buffer: u32,
    pub data_size: u32,
    pub data: Vec<u8>,
}

unsafe impl MagmaTaggedStructure for MagmaVirtVendorQuery {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::VirtVendorQuery;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
unsafe impl MagmaExtends<MagmaPhysicalDeviceInfo> for MagmaVirtVendorQuery {}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaPhysicalDeviceMemoryHeap {
    pub header: MagmaStructureTypeHeader,
    pub heap_size: u64,
    pub heap_flags: MagmaHeapFlag,
    pub supported_cache_modes: MagmaCacheMode,
    pub supported_flags: MagmaBufferFlag,
    pub _padding: u32,
}

unsafe impl MagmaTaggedStructure for MagmaPhysicalDeviceMemoryHeap {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::PhysicalDeviceMemoryHeap;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
unsafe impl MagmaExtends<MagmaPhysicalDeviceInfo> for MagmaPhysicalDeviceMemoryHeap {}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaVirtioSeqnoInfo {
    pub header: MagmaStructureTypeHeader,
    pub ring_idx: u32,
    pub _pad0: u32,
    pub wait_seqno: u64,
}

unsafe impl MagmaTaggedStructure for MagmaVirtioSeqnoInfo {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::VirtioSeqnoInfo;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
unsafe impl MagmaExtends<QueueSubmit> for MagmaVirtioSeqnoInfo {}
unsafe impl MagmaExtends<BufferRelease> for MagmaVirtioSeqnoInfo {}
unsafe impl MagmaExtends<SemaphoreRelease> for MagmaVirtioSeqnoInfo {}
unsafe impl MagmaExtends<SemaphoreReset> for MagmaVirtioSeqnoInfo {}
unsafe impl MagmaExtends<SemaphoreSignal> for MagmaVirtioSeqnoInfo {}
unsafe impl MagmaExtends<SemaphoreTimelineSignal> for MagmaVirtioSeqnoInfo {}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaEnumeratePhysicalDevicesInfo {
    pub header: MagmaStructureTypeHeader,
    pub api_version: u32,
    pub flags: u32,
    pub device_types: MagmaDeviceType,
    pub vendor_id: MagmaVendorId,
    pub _padding: [u8; 2],
}

unsafe impl MagmaTaggedStructure for MagmaEnumeratePhysicalDevicesInfo {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::EnumeratePhysicalDevicesInfo;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaFuchsiaEnumerateInfo {
    pub header: MagmaStructureTypeHeader,
    pub directory_channel: u32,
    pub _padding: u32,
}

unsafe impl MagmaTaggedStructure for MagmaFuchsiaEnumerateInfo {
    const STRUCTURE_TYPE: MagmaStructureType = MagmaStructureType::FuchsiaEnumerateInfo;

    fn header(&self) -> &MagmaStructureTypeHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaStructureTypeHeader {
        &mut self.header
    }
}
unsafe impl MagmaExtends<MagmaEnumeratePhysicalDevicesInfo> for MagmaFuchsiaEnumerateInfo {}
#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
pub enum MagmaExtensibleStruct {
    CreateBufferInfo(MagmaCreateBufferInfo),
    DedicatedCreateInfo(MagmaDedicatedCreateInfo),
    DedicatedLayoutInfo(MagmaDedicatedLayoutInfo),
    DeviceCreateInfo(MagmaDeviceCreateInfo),
    WireSubmitSyncInfo(MagmaWireSubmitSyncInfo),
    WireSubmitInfo(MagmaWireSubmitInfo),
    SubmitAddressSpaceInfo(MagmaSubmitAddressSpaceInfo),
    WireSubmitBufferInfo(MagmaWireSubmitBufferInfo),
    WireSubmitMapBufferInfo(MagmaWireSubmitMapBufferInfo),
    SubmitUnmapBufferInfo(MagmaSubmitUnmapBufferInfo),
    WireSubmitResourcesInfo(MagmaWireSubmitResourcesInfo),
    CreateSemaphoreInfo(MagmaCreateSemaphoreInfo),
    SyncProperties(MagmaSyncProperties),
    MemoryProperties(MagmaMemoryProperties),
    VirtCapabilities(MagmaVirtCapabilities),
    PhysicalDeviceInfo(MagmaPhysicalDeviceInfo),
    AddressSpaceProperties(MagmaAddressSpaceProperties),
    TimestampProperties(MagmaTimestampProperties),
    VirtVendorQuery(MagmaVirtVendorQuery),
    PhysicalDeviceMemoryHeap(MagmaPhysicalDeviceMemoryHeap),
    VirtioSeqnoInfo(MagmaVirtioSeqnoInfo),
    EnumeratePhysicalDevicesInfo(MagmaEnumeratePhysicalDevicesInfo),
    FuchsiaEnumerateInfo(MagmaFuchsiaEnumerateInfo),
}

pub const MAGMA_COMMAND_FLAG_GENERATE_REPLY: u16 = 1 << 0;

#[repr(C, align(8))]
#[derive(Debug, Default, Copy, Clone, FromBytes, IntoBytes, Immutable)]
pub struct MagmaCommandHeader {
    pub opcode: u16,
    pub flags: u16,
    pub size: u32,
    pub p_next: u64,
}

impl MagmaCommandHeader {
    pub const fn new(opcode: u16, size: u32) -> Self {
        Self {
            opcode,
            flags: 0,
            size,
            p_next: 0,
        }
    }

    pub const fn with_flags(opcode: u16, flags: u16, size: u32) -> Self {
        Self {
            opcode,
            flags,
            size,
            p_next: 0,
        }
    }
}

/// Trait implemented by wire command structs supporting a `p_next` extension chain.
///
/// # Safety
/// Implementors must guarantee that `header` is the command's `MagmaCommandHeader`.
pub unsafe trait MagmaExtensibleCommand {
    fn header(&self) -> &MagmaCommandHeader;
    fn header_mut(&mut self) -> &mut MagmaCommandHeader;

    /// Append an extension structure to the end of the command's `p_next` chain.
    ///
    /// # Safety
    /// `next` must point to a valid extensible structure whose memory remains valid
    /// while the chain is referenced.
    unsafe fn push_next<T: MagmaTaggedStructure + MagmaExtends<Self>>(&mut self, next: &mut T)
    where
        Self: Sized,
    {
        if self.header().p_next == 0 {
            self.header_mut().p_next =
                (next.header_mut() as *mut MagmaStructureTypeHeader) as usize as u64;
        } else {
            let mut curr = self.header().p_next as usize as *mut MagmaStructureTypeHeader;
            while ((*curr).p_next as usize) != 0 {
                curr = ((*curr).p_next as usize) as *mut MagmaStructureTypeHeader;
            }
            (*curr).p_next = (next.header_mut() as *mut MagmaStructureTypeHeader) as usize as u64;
        }
    }
}

/// Trait implemented by wire request commands that can produce a reply.
pub trait MagmaCommandReply: MagmaExtensibleCommand {
    type Resp;
    const RESP_OPCODE: u16;
    fn try_from_protocol(msg: MagmaProtocol) -> Option<Self::Resp>;
}

/// Marker trait implemented by wire request commands that may be sent without a reply.
pub trait MagmaAsyncCommand {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct PhysicalDeviceCreateDevice {
    pub header: MagmaCommandHeader,
    pub physical_device: u32,
    pub device: u32,
}

unsafe impl MagmaExtensibleCommand for PhysicalDeviceCreateDevice {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for PhysicalDeviceCreateDevice {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct PhysicalDeviceCreateDeviceResp {
    pub header: MagmaCommandHeader,
    pub status: MagmaStatus,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for PhysicalDeviceCreateDeviceResp {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaCommandReply for PhysicalDeviceCreateDevice {
    type Resp = PhysicalDeviceCreateDeviceResp;
    const RESP_OPCODE: u16 = MAGMA_OPCODE_RESP_PHYSICAL_DEVICE_CREATE_DEVICE;

    fn try_from_protocol(msg: MagmaProtocol) -> Option<Self::Resp> {
        match msg {
            MagmaProtocol::PhysicalDeviceCreateDeviceResp(resp) => Some(resp),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct DeviceGetMemoryBudget {
    pub header: MagmaCommandHeader,
    pub device: u32,
    pub heap_idx: u32,
}

unsafe impl MagmaExtensibleCommand for DeviceGetMemoryBudget {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct DeviceGetMemoryBudgetResp {
    pub header: MagmaCommandHeader,
    pub status: MagmaStatus,
    pub _pad0: u32,
    pub budget: MagmaHeapBudget,
}

unsafe impl MagmaExtensibleCommand for DeviceGetMemoryBudgetResp {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaCommandReply for DeviceGetMemoryBudget {
    type Resp = DeviceGetMemoryBudgetResp;
    const RESP_OPCODE: u16 = MAGMA_OPCODE_RESP_DEVICE_GET_MEMORY_BUDGET;

    fn try_from_protocol(msg: MagmaProtocol) -> Option<Self::Resp> {
        match msg {
            MagmaProtocol::DeviceGetMemoryBudgetResp(resp) => Some(resp),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct DeviceCreateBuffer {
    pub header: MagmaCommandHeader,
    pub device: u32,
    pub _pad0: u32,
    pub info: MagmaCreateBufferInfo,
    pub buffer_out: u32,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for DeviceCreateBuffer {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for DeviceCreateBuffer {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct DeviceCreateBufferResp {
    pub header: MagmaCommandHeader,
    pub status: MagmaStatus,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for DeviceCreateBufferResp {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaCommandReply for DeviceCreateBuffer {
    type Resp = DeviceCreateBufferResp;
    const RESP_OPCODE: u16 = MAGMA_OPCODE_RESP_DEVICE_CREATE_BUFFER;

    fn try_from_protocol(msg: MagmaProtocol) -> Option<Self::Resp> {
        match msg {
            MagmaProtocol::DeviceCreateBufferResp(resp) => Some(resp),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct DeviceCreateAddressSpace {
    pub header: MagmaCommandHeader,
    pub device: u32,
    pub address_space: u32,
}

unsafe impl MagmaExtensibleCommand for DeviceCreateAddressSpace {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for DeviceCreateAddressSpace {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct DeviceCreateAddressSpaceResp {
    pub header: MagmaCommandHeader,
    pub status: MagmaStatus,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for DeviceCreateAddressSpaceResp {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaCommandReply for DeviceCreateAddressSpace {
    type Resp = DeviceCreateAddressSpaceResp;
    const RESP_OPCODE: u16 = MAGMA_OPCODE_RESP_DEVICE_CREATE_ADDRESS_SPACE;

    fn try_from_protocol(msg: MagmaProtocol) -> Option<Self::Resp> {
        match msg {
            MagmaProtocol::DeviceCreateAddressSpaceResp(resp) => Some(resp),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct DeviceCreateQueue {
    pub header: MagmaCommandHeader,
    pub device: u32,
    pub address_space: u32,
    pub info: MagmaCreateQueueInfo,
    pub queue: u32,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for DeviceCreateQueue {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for DeviceCreateQueue {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct DeviceCreateQueueResp {
    pub header: MagmaCommandHeader,
    pub status: MagmaStatus,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for DeviceCreateQueueResp {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaCommandReply for DeviceCreateQueue {
    type Resp = DeviceCreateQueueResp;
    const RESP_OPCODE: u16 = MAGMA_OPCODE_RESP_DEVICE_CREATE_QUEUE;

    fn try_from_protocol(msg: MagmaProtocol) -> Option<Self::Resp> {
        match msg {
            MagmaProtocol::DeviceCreateQueueResp(resp) => Some(resp),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct DeviceRelease {
    pub header: MagmaCommandHeader,
    pub device: u32,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for DeviceRelease {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for DeviceRelease {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct PhysicalDeviceRelease {
    pub header: MagmaCommandHeader,
    pub physical_device: u32,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for PhysicalDeviceRelease {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for PhysicalDeviceRelease {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct BufferRelease {
    pub header: MagmaCommandHeader,
    pub buffer: u32,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for BufferRelease {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for BufferRelease {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct QueueRelease {
    pub header: MagmaCommandHeader,
    pub queue: u32,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for QueueRelease {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for QueueRelease {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct AddressSpaceRelease {
    pub header: MagmaCommandHeader,
    pub address_space: u32,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for AddressSpaceRelease {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for AddressSpaceRelease {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct VirtioCreateRing {
    pub header: MagmaCommandHeader,
    pub ring_idx: u32,
    pub ring_blob_id: u32,
}

unsafe impl MagmaExtensibleCommand for VirtioCreateRing {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for VirtioCreateRing {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct QueueSubmitHeader {
    pub header: MagmaCommandHeader,
    pub queue: u32,
    pub _pad0: u32,
    pub submit_info: MagmaWireSubmitInfoHeader,
}

#[derive(Debug, Default, Clone)]
pub struct QueueSubmit {
    pub header: MagmaCommandHeader,
    pub queue: u32,
    pub _pad0: u32,
    pub submit_info: MagmaWireSubmitInfo,
}

unsafe impl MagmaExtensibleCommand for QueueSubmit {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for QueueSubmit {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct QueueSubmitResp {
    pub header: MagmaCommandHeader,
    pub status: MagmaStatus,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for QueueSubmitResp {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaCommandReply for QueueSubmit {
    type Resp = QueueSubmitResp;
    const RESP_OPCODE: u16 = MAGMA_OPCODE_RESP_QUEUE_SUBMIT;

    fn try_from_protocol(msg: MagmaProtocol) -> Option<Self::Resp> {
        match msg {
            MagmaProtocol::QueueSubmitResp(resp) => Some(resp),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct DeviceCreateSemaphore {
    pub header: MagmaCommandHeader,
    pub device: u32,
    pub _pad0: u32,
    pub info: MagmaCreateSemaphoreInfo,
    pub semaphore: u32,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for DeviceCreateSemaphore {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for DeviceCreateSemaphore {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct DeviceCreateSemaphoreResp {
    pub header: MagmaCommandHeader,
    pub status: MagmaStatus,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for DeviceCreateSemaphoreResp {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaCommandReply for DeviceCreateSemaphore {
    type Resp = DeviceCreateSemaphoreResp;
    const RESP_OPCODE: u16 = MAGMA_OPCODE_RESP_DEVICE_CREATE_SEMAPHORE;

    fn try_from_protocol(msg: MagmaProtocol) -> Option<Self::Resp> {
        match msg {
            MagmaProtocol::DeviceCreateSemaphoreResp(resp) => Some(resp),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct SemaphoreRelease {
    pub header: MagmaCommandHeader,
    pub semaphore: u32,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for SemaphoreRelease {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for SemaphoreRelease {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct SemaphoreSignal {
    pub header: MagmaCommandHeader,
    pub semaphore: u32,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for SemaphoreSignal {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for SemaphoreSignal {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct SemaphoreSignalResp {
    pub header: MagmaCommandHeader,
    pub status: MagmaStatus,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for SemaphoreSignalResp {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaCommandReply for SemaphoreSignal {
    type Resp = SemaphoreSignalResp;
    const RESP_OPCODE: u16 = MAGMA_OPCODE_RESP_SEMAPHORE_SIGNAL;

    fn try_from_protocol(msg: MagmaProtocol) -> Option<Self::Resp> {
        match msg {
            MagmaProtocol::SemaphoreSignalResp(resp) => Some(resp),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct SemaphoreTimelineWait {
    pub header: MagmaCommandHeader,
    pub semaphore: u32,
    pub _pad0: u32,
    pub point: u64,
    pub rel_timeout_ns: u64,
    pub flags: u32,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for SemaphoreTimelineWait {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct SemaphoreTimelineWaitResp {
    pub header: MagmaCommandHeader,
    pub status: MagmaStatus,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for SemaphoreTimelineWaitResp {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaCommandReply for SemaphoreTimelineWait {
    type Resp = SemaphoreTimelineWaitResp;
    const RESP_OPCODE: u16 = MAGMA_OPCODE_RESP_SEMAPHORE_TIMELINE_WAIT;

    fn try_from_protocol(msg: MagmaProtocol) -> Option<Self::Resp> {
        match msg {
            MagmaProtocol::SemaphoreTimelineWaitResp(resp) => Some(resp),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct SemaphoreTimelineSignal {
    pub header: MagmaCommandHeader,
    pub semaphore: u32,
    pub _pad0: u32,
    pub point: u64,
}

unsafe impl MagmaExtensibleCommand for SemaphoreTimelineSignal {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for SemaphoreTimelineSignal {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct SemaphoreTimelineSignalResp {
    pub header: MagmaCommandHeader,
    pub status: MagmaStatus,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for SemaphoreTimelineSignalResp {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaCommandReply for SemaphoreTimelineSignal {
    type Resp = SemaphoreTimelineSignalResp;
    const RESP_OPCODE: u16 = MAGMA_OPCODE_RESP_SEMAPHORE_TIMELINE_SIGNAL;

    fn try_from_protocol(msg: MagmaProtocol) -> Option<Self::Resp> {
        match msg {
            MagmaProtocol::SemaphoreTimelineSignalResp(resp) => Some(resp),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct SemaphoreTimelineQuery {
    pub header: MagmaCommandHeader,
    pub semaphore: u32,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for SemaphoreTimelineQuery {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct SemaphoreTimelineQueryResp {
    pub header: MagmaCommandHeader,
    pub status: MagmaStatus,
    pub _pad0: u32,
    pub point_out: u64,
}

unsafe impl MagmaExtensibleCommand for SemaphoreTimelineQueryResp {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaCommandReply for SemaphoreTimelineQuery {
    type Resp = SemaphoreTimelineQueryResp;
    const RESP_OPCODE: u16 = MAGMA_OPCODE_RESP_SEMAPHORE_TIMELINE_QUERY;

    fn try_from_protocol(msg: MagmaProtocol) -> Option<Self::Resp> {
        match msg {
            MagmaProtocol::SemaphoreTimelineQueryResp(resp) => Some(resp),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct QueueCheckStatus {
    pub header: MagmaCommandHeader,
    pub queue: u32,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for QueueCheckStatus {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct QueueCheckStatusResp {
    pub header: MagmaCommandHeader,
    pub status: MagmaStatus,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for QueueCheckStatusResp {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaCommandReply for QueueCheckStatus {
    type Resp = QueueCheckStatusResp;
    const RESP_OPCODE: u16 = MAGMA_OPCODE_RESP_QUEUE_CHECK_STATUS;

    fn try_from_protocol(msg: MagmaProtocol) -> Option<Self::Resp> {
        match msg {
            MagmaProtocol::QueueCheckStatusResp(resp) => Some(resp),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct VirtioPing {
    pub header: MagmaCommandHeader,
    pub ring_idx: u32,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for VirtioPing {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for VirtioPing {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct VirtioCreateFence {
    pub header: MagmaCommandHeader,
    pub ring_idx: u32,
    pub guest_sync_id: u32,
    pub wait_seqno: u64,
}

unsafe impl MagmaExtensibleCommand for VirtioCreateFence {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for VirtioCreateFence {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct VirtioImportBuffer {
    pub header: MagmaCommandHeader,
    pub res_handle: u32,
    pub buffer_out: u32,
    pub size: u64,
    pub cache_mode: MagmaCacheMode,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for VirtioImportBuffer {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for VirtioImportBuffer {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct SemaphoreReset {
    pub header: MagmaCommandHeader,
    pub semaphore: u32,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for SemaphoreReset {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for SemaphoreReset {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct SemaphoreResetResp {
    pub header: MagmaCommandHeader,
    pub status: MagmaStatus,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for SemaphoreResetResp {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaCommandReply for SemaphoreReset {
    type Resp = SemaphoreResetResp;
    const RESP_OPCODE: u16 = MAGMA_OPCODE_RESP_SEMAPHORE_RESET;

    fn try_from_protocol(msg: MagmaProtocol) -> Option<Self::Resp> {
        match msg {
            MagmaProtocol::SemaphoreResetResp(resp) => Some(resp),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct AddressSpaceMapBuffer {
    pub header: MagmaCommandHeader,
    pub address_space: u32,
    pub buffer: u32,
    pub buffer_offset: u64,
    pub gpu_va: u64,
    pub size: u64,
    pub flags: MagmaGpuMapFlags,
}

unsafe impl MagmaExtensibleCommand for AddressSpaceMapBuffer {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for AddressSpaceMapBuffer {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct AddressSpaceMapBufferResp {
    pub header: MagmaCommandHeader,
    pub status: MagmaStatus,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for AddressSpaceMapBufferResp {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaCommandReply for AddressSpaceMapBuffer {
    type Resp = AddressSpaceMapBufferResp;
    const RESP_OPCODE: u16 = MAGMA_OPCODE_RESP_ADDRESS_SPACE_MAP_BUFFER;

    fn try_from_protocol(msg: MagmaProtocol) -> Option<Self::Resp> {
        match msg {
            MagmaProtocol::AddressSpaceMapBufferResp(resp) => Some(resp),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct AddressSpaceUnmapBuffer {
    pub header: MagmaCommandHeader,
    pub address_space: u32,
    pub _pad0: u32,
    pub gpu_va: u64,
    pub size: u64,
}

unsafe impl MagmaExtensibleCommand for AddressSpaceUnmapBuffer {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaAsyncCommand for AddressSpaceUnmapBuffer {}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct AddressSpaceUnmapBufferResp {
    pub header: MagmaCommandHeader,
    pub status: MagmaStatus,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for AddressSpaceUnmapBufferResp {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaCommandReply for AddressSpaceUnmapBuffer {
    type Resp = AddressSpaceUnmapBufferResp;
    const RESP_OPCODE: u16 = MAGMA_OPCODE_RESP_ADDRESS_SPACE_UNMAP_BUFFER;

    fn try_from_protocol(msg: MagmaProtocol) -> Option<Self::Resp> {
        match msg {
            MagmaProtocol::AddressSpaceUnmapBufferResp(resp) => Some(resp),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct AddressSpaceGetProperties {
    pub header: MagmaCommandHeader,
    pub address_space: u32,
    pub _padding: u32,
}

unsafe impl MagmaExtensibleCommand for AddressSpaceGetProperties {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

#[repr(C)]
#[derive(Debug, Default, Copy, Clone, TryFromBytes, IntoBytes, Immutable)]
pub struct AddressSpaceGetPropertiesResp {
    pub header: MagmaCommandHeader,
    pub status: MagmaStatus,
    pub _pad0: u32,
    pub properties: MagmaAddressSpaceProperties,
}

unsafe impl MagmaExtensibleCommand for AddressSpaceGetPropertiesResp {
    fn header(&self) -> &MagmaCommandHeader {
        &self.header
    }

    fn header_mut(&mut self) -> &mut MagmaCommandHeader {
        &mut self.header
    }
}

impl MagmaCommandReply for AddressSpaceGetProperties {
    type Resp = AddressSpaceGetPropertiesResp;
    const RESP_OPCODE: u16 = MAGMA_OPCODE_RESP_ADDRESS_SPACE_GET_PROPERTIES;

    fn try_from_protocol(msg: MagmaProtocol) -> Option<Self::Resp> {
        match msg {
            MagmaProtocol::AddressSpaceGetPropertiesResp(resp) => Some(resp),
            _ => None,
        }
    }
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug)]
pub enum MagmaProtocol {
    PhysicalDeviceCreateDevice(PhysicalDeviceCreateDevice),
    DeviceGetMemoryBudget(DeviceGetMemoryBudget),
    DeviceCreateBuffer(DeviceCreateBuffer),
    DeviceCreateAddressSpace(DeviceCreateAddressSpace),
    DeviceCreateQueue(DeviceCreateQueue),
    DeviceRelease(DeviceRelease),
    PhysicalDeviceRelease(PhysicalDeviceRelease),
    BufferRelease(BufferRelease),
    QueueRelease(QueueRelease),
    AddressSpaceRelease(AddressSpaceRelease),
    VirtioCreateRing(VirtioCreateRing),
    QueueSubmit(QueueSubmit),
    DeviceCreateSemaphore(DeviceCreateSemaphore),
    SemaphoreRelease(SemaphoreRelease),
    SemaphoreSignal(SemaphoreSignal),
    SemaphoreTimelineWait(SemaphoreTimelineWait),
    SemaphoreTimelineSignal(SemaphoreTimelineSignal),
    SemaphoreTimelineQuery(SemaphoreTimelineQuery),
    QueueCheckStatus(QueueCheckStatus),
    VirtioPing(VirtioPing),
    VirtioCreateFence(VirtioCreateFence),
    VirtioImportBuffer(VirtioImportBuffer),
    SemaphoreReset(SemaphoreReset),
    AddressSpaceMapBuffer(AddressSpaceMapBuffer),
    AddressSpaceUnmapBuffer(AddressSpaceUnmapBuffer),
    AddressSpaceGetProperties(AddressSpaceGetProperties),

    PhysicalDeviceCreateDeviceResp(PhysicalDeviceCreateDeviceResp),
    DeviceGetMemoryBudgetResp(DeviceGetMemoryBudgetResp),
    DeviceCreateBufferResp(DeviceCreateBufferResp),
    DeviceCreateAddressSpaceResp(DeviceCreateAddressSpaceResp),
    DeviceCreateQueueResp(DeviceCreateQueueResp),
    QueueSubmitResp(QueueSubmitResp),
    DeviceCreateSemaphoreResp(DeviceCreateSemaphoreResp),
    SemaphoreSignalResp(SemaphoreSignalResp),
    SemaphoreTimelineWaitResp(SemaphoreTimelineWaitResp),
    SemaphoreTimelineSignalResp(SemaphoreTimelineSignalResp),
    SemaphoreTimelineQueryResp(SemaphoreTimelineQueryResp),
    QueueCheckStatusResp(QueueCheckStatusResp),
    SemaphoreResetResp(SemaphoreResetResp),
    AddressSpaceMapBufferResp(AddressSpaceMapBufferResp),
    AddressSpaceUnmapBufferResp(AddressSpaceUnmapBufferResp),
    AddressSpaceGetPropertiesResp(AddressSpaceGetPropertiesResp),
}

impl MagmaProtocol {
    pub fn header(&self) -> &MagmaCommandHeader {
        match self {
            MagmaProtocol::PhysicalDeviceCreateDevice(cmd) => &cmd.header,
            MagmaProtocol::DeviceGetMemoryBudget(cmd) => &cmd.header,
            MagmaProtocol::DeviceCreateBuffer(cmd) => &cmd.header,
            MagmaProtocol::DeviceCreateAddressSpace(cmd) => &cmd.header,
            MagmaProtocol::DeviceCreateQueue(cmd) => &cmd.header,
            MagmaProtocol::DeviceRelease(cmd) => &cmd.header,
            MagmaProtocol::PhysicalDeviceRelease(cmd) => &cmd.header,
            MagmaProtocol::BufferRelease(cmd) => &cmd.header,
            MagmaProtocol::QueueRelease(cmd) => &cmd.header,
            MagmaProtocol::AddressSpaceRelease(cmd) => &cmd.header,
            MagmaProtocol::VirtioCreateRing(cmd) => &cmd.header,
            MagmaProtocol::QueueSubmit(cmd) => &cmd.header,
            MagmaProtocol::DeviceCreateSemaphore(cmd) => &cmd.header,
            MagmaProtocol::SemaphoreRelease(cmd) => &cmd.header,
            MagmaProtocol::SemaphoreSignal(cmd) => &cmd.header,
            MagmaProtocol::SemaphoreTimelineWait(cmd) => &cmd.header,
            MagmaProtocol::SemaphoreTimelineSignal(cmd) => &cmd.header,
            MagmaProtocol::SemaphoreTimelineQuery(cmd) => &cmd.header,
            MagmaProtocol::QueueCheckStatus(cmd) => &cmd.header,
            MagmaProtocol::VirtioPing(cmd) => &cmd.header,
            MagmaProtocol::VirtioCreateFence(cmd) => &cmd.header,
            MagmaProtocol::VirtioImportBuffer(cmd) => &cmd.header,
            MagmaProtocol::SemaphoreReset(cmd) => &cmd.header,
            MagmaProtocol::AddressSpaceMapBuffer(cmd) => &cmd.header,
            MagmaProtocol::AddressSpaceUnmapBuffer(cmd) => &cmd.header,
            MagmaProtocol::AddressSpaceGetProperties(cmd) => &cmd.header,
            MagmaProtocol::PhysicalDeviceCreateDeviceResp(cmd) => &cmd.header,
            MagmaProtocol::DeviceGetMemoryBudgetResp(cmd) => &cmd.header,
            MagmaProtocol::DeviceCreateBufferResp(cmd) => &cmd.header,
            MagmaProtocol::DeviceCreateAddressSpaceResp(cmd) => &cmd.header,
            MagmaProtocol::DeviceCreateQueueResp(cmd) => &cmd.header,
            MagmaProtocol::QueueSubmitResp(cmd) => &cmd.header,
            MagmaProtocol::DeviceCreateSemaphoreResp(cmd) => &cmd.header,
            MagmaProtocol::SemaphoreSignalResp(cmd) => &cmd.header,
            MagmaProtocol::SemaphoreTimelineWaitResp(cmd) => &cmd.header,
            MagmaProtocol::SemaphoreTimelineSignalResp(cmd) => &cmd.header,
            MagmaProtocol::SemaphoreTimelineQueryResp(cmd) => &cmd.header,
            MagmaProtocol::QueueCheckStatusResp(cmd) => &cmd.header,
            MagmaProtocol::SemaphoreResetResp(cmd) => &cmd.header,
            MagmaProtocol::AddressSpaceMapBufferResp(cmd) => &cmd.header,
            MagmaProtocol::AddressSpaceUnmapBufferResp(cmd) => &cmd.header,
            MagmaProtocol::AddressSpaceGetPropertiesResp(cmd) => &cmd.header,
        }
    }

    pub fn wants_reply(&self) -> bool {
        (self.header().flags & MAGMA_COMMAND_FLAG_GENERATE_REPLY) != 0
    }

    pub fn supports_reply(&self) -> bool {
        matches!(
            self,
            MagmaProtocol::PhysicalDeviceCreateDevice(_)
                | MagmaProtocol::DeviceGetMemoryBudget(_)
                | MagmaProtocol::DeviceCreateBuffer(_)
                | MagmaProtocol::DeviceCreateAddressSpace(_)
                | MagmaProtocol::DeviceCreateQueue(_)
                | MagmaProtocol::QueueSubmit(_)
                | MagmaProtocol::DeviceCreateSemaphore(_)
                | MagmaProtocol::SemaphoreSignal(_)
                | MagmaProtocol::SemaphoreTimelineWait(_)
                | MagmaProtocol::SemaphoreTimelineSignal(_)
                | MagmaProtocol::SemaphoreTimelineQuery(_)
                | MagmaProtocol::QueueCheckStatus(_)
                | MagmaProtocol::SemaphoreReset(_)
                | MagmaProtocol::AddressSpaceMapBuffer(_)
                | MagmaProtocol::AddressSpaceUnmapBuffer(_)
                | MagmaProtocol::AddressSpaceGetProperties(_)
        )
    }

    pub fn requires_reply(&self) -> bool {
        matches!(
            self,
            MagmaProtocol::DeviceGetMemoryBudget(_)
                | MagmaProtocol::SemaphoreTimelineWait(_)
                | MagmaProtocol::SemaphoreTimelineQuery(_)
                | MagmaProtocol::QueueCheckStatus(_)
                | MagmaProtocol::AddressSpaceGetProperties(_)
        )
    }
}

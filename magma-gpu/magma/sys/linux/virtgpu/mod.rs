// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

mod ioctl;

use std::os::fd::AsFd;
use std::path::Path;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::util::AsRawDescriptor;
use crate::util::Handle as MagmaGpuHandle;
use crate::util::MappedRegion;
use crate::util::OwnedDescriptor;

use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::protocol::MagmaVirtCapabilities;
use crate::magma::ring::MAGMA_MAX_RINGS;
use crate::magma::sys::linux::virtgpu::ioctl::virtgpu_context_init;
use crate::magma::sys::linux::virtgpu::ioctl::virtgpu_execbuffer;
use crate::magma::sys::linux::virtgpu::ioctl::virtgpu_get_caps;
use crate::magma::sys::linux::virtgpu::ioctl::virtgpu_getparam;
use crate::magma::sys::linux::virtgpu::ioctl::virtgpu_map;
use crate::magma::sys::linux::virtgpu::ioctl::virtgpu_resource_create_blob;
use crate::magma::sys::linux::virtgpu::ioctl::virtgpu_resource_info;
use crate::magma::sys::linux::virtgpu::ioctl::virtgpu_syncobj_create;
use crate::magma::sys::linux::virtgpu::ioctl::virtgpu_syncobj_destroy;
use crate::magma::sys::linux::virtgpu::ioctl::virtgpu_syncobj_export;
use crate::magma::sys::linux::virtgpu::ioctl::virtgpu_syncobj_import;
use crate::magma::sys::linux::virtgpu::ioctl::virtgpu_syncobj_reset;
use crate::magma::sys::linux::virtgpu::ioctl::virtgpu_syncobj_signal;
use crate::magma::sys::linux::virtgpu::ioctl::virtgpu_syncobj_wait;
use crate::magma::sys::linux::virtgpu::ioctl::virtgpu_syncobj_wait_many;
use crate::magma::sys::linux::virtgpu::ioctl::virtgpu_wait;
use crate::magma::sys::linux::LinuxDescriptor;
use crate::magma::sys::linux::LinuxDeviceNode;
use crate::magma::sys::linux::PlatformPhysicalDevice;
use crate::magma::traits::AsVirtGpu;
use crate::magma::traits::BackendBuffer;
use crate::magma::traits::BackendPhysicalDevice;
use crate::magma::virtgpu_shared::decode_capabilities;
use crate::magma::virtgpu_shared::DecodedPhysicalDevice;
use crate::magma::virtgpu_shared::VirtGpuFeature;
use crate::magma::virtgpu_shared::VirtGpuFeatures;
use crate::magma::virtgpu_shared::VirtioGpuPhysicalTransport;
use crate::magma::virtgpu_shared::VirtioGpuTransport;

pub const VIRTGPU_CAPSET_MAGMA: u32 = 7;

#[derive(Debug)]
pub struct DrmVirtioGpuPhysicalDevice {
    node: LinuxDeviceNode,
    caps: MagmaVirtCapabilities,
    device: DecodedPhysicalDevice,
    pdev_idx: u32,
}

#[derive(Debug)]
pub struct DrmVirtioGpu {
    descriptor: LinuxDescriptor,
    pub caps: MagmaVirtCapabilities,
    pub device: DecodedPhysicalDevice,
    pub pdev_idx: u32,
    pub next_object_id: AtomicU32,
}

pub fn virtgpu_enumerate_devices(
    first_descriptor: OwnedDescriptor,
    render_path: &Path,
) -> Result<Vec<Arc<dyn BackendPhysicalDevice>>> {
    let features = VirtGpuFeatures::new(|param| {
        virtgpu_getparam(first_descriptor.as_fd(), param.param, &mut param.value);
    });

    if !features.support(VirtGpuFeature::ResourceBlob)
        || !features.support(VirtGpuFeature::ContextInit)
        || !features.support_capset(VIRTGPU_CAPSET_MAGMA)
    {
        return Err(Error::Unimplemented);
    }

    let mut caps_bytes = vec![0u8; 16384];
    virtgpu_get_caps(
        first_descriptor.as_fd(),
        VIRTGPU_CAPSET_MAGMA,
        &mut caps_bytes,
    )?;
    let decoded = decode_capabilities(&caps_bytes)?;

    let mut devices: Vec<Arc<dyn BackendPhysicalDevice>> = Vec::new();
    let mut first_desc_opt = Some(first_descriptor);

    for (idx, dev) in decoded.devices.into_iter().enumerate() {
        let node = match first_desc_opt.take() {
            Some(d) => LinuxDeviceNode::new(render_path.to_path_buf(), d),
            None => LinuxDeviceNode::from_path(render_path.to_path_buf()),
        };
        devices.push(Arc::new(DrmVirtioGpuPhysicalDevice {
            node,
            caps: decoded.caps,
            device: dev,
            pdev_idx: idx as u32,
        }));
    }

    Ok(devices)
}

impl PlatformPhysicalDevice for DrmVirtioGpuPhysicalDevice {}
impl AsVirtGpu for DrmVirtioGpuPhysicalDevice {}
impl BackendPhysicalDevice for DrmVirtioGpuPhysicalDevice {}

impl VirtioGpuPhysicalTransport for DrmVirtioGpuPhysicalDevice {
    type Transport = DrmVirtioGpu;

    fn device(&self) -> &DecodedPhysicalDevice {
        &self.device
    }

    fn open_transport(&self) -> Result<Arc<DrmVirtioGpu>> {
        let fd = self.node.take_or_open()?;
        Ok(Arc::new(DrmVirtioGpu {
            descriptor: LinuxDescriptor::new(fd),
            caps: self.caps,
            device: self.device.clone(),
            pdev_idx: self.pdev_idx,
            next_object_id: AtomicU32::new(1),
        }))
    }
}

impl PlatformPhysicalDevice for DrmVirtioGpu {
    fn as_linux_descriptor(&self) -> Option<&LinuxDescriptor> {
        Some(&self.descriptor)
    }
}

impl VirtioGpuTransport for DrmVirtioGpu {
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
        virtgpu_context_init(
            self.as_fd().unwrap(),
            VIRTGPU_CAPSET_MAGMA,
            MAGMA_MAX_RINGS as u64,
        )
    }

    fn create_blob(&self, blob_id: u64, size: usize) -> Result<(u32, u32)> {
        virtgpu_resource_create_blob(self.as_fd().unwrap(), blob_id, size)
    }

    fn map_blob(
        self: &Arc<DrmVirtioGpu>,
        bo_handle: u32,
        size: usize,
    ) -> Result<Arc<dyn MappedRegion>> {
        let offset = virtgpu_map(self.as_fd().unwrap(), bo_handle)?;
        let mapping = self.cpu_map(offset, size)?;
        Ok(Arc::new(mapping))
    }

    fn export_blob(&self, bo_handle: u32) -> Result<MagmaGpuHandle> {
        self.export(bo_handle)
    }

    fn import_blob(&self, handle: MagmaGpuHandle) -> Result<(u32, u32, usize)> {
        let raw_fd = handle.os_handle.as_raw_descriptor();
        let lseek_size = unsafe { libc::lseek(raw_fd, 0, libc::SEEK_END) };
        if lseek_size >= 0 {
            unsafe {
                libc::lseek(raw_fd, 0, libc::SEEK_SET);
            }
        }
        let bo_handle = self.import(handle)?;
        let (res_handle, info_size) = virtgpu_resource_info(self.as_fd().unwrap(), bo_handle)?;
        let size = if lseek_size > 0 {
            lseek_size as usize
        } else {
            info_size as usize
        };
        Ok((bo_handle, res_handle, size))
    }

    fn register_buffer(&self, buffer: &Arc<dyn BackendBuffer>) {
        PlatformPhysicalDevice::register_buffer(self, buffer);
    }

    fn find_buffer(&self, bo_handle: u32) -> Option<Arc<dyn BackendBuffer>> {
        PlatformPhysicalDevice::find_buffer(self, bo_handle)
    }

    fn close_blob(&self, bo_handle: u32) {
        self.close(bo_handle);
    }

    fn wait_blob(&self, bo_handle: u32) -> Result<()> {
        virtgpu_wait(self.as_fd().unwrap(), bo_handle)
    }

    fn submit_cmd(
        &self,
        cmd: &[u8],
        ring_idx: u32,
        bo_handles: &[u32],
        syncobjs: &[u32],
    ) -> Result<()> {
        virtgpu_execbuffer(self.as_fd().unwrap(), cmd, ring_idx, bo_handles, syncobjs)
    }

    fn syncobj_create(&self, initial_signaled: bool) -> Result<u32> {
        virtgpu_syncobj_create(self.as_fd().unwrap(), initial_signaled)
    }

    fn syncobj_destroy(&self, sync_handle: u32) {
        virtgpu_syncobj_destroy(self.as_fd().unwrap(), sync_handle);
    }

    fn syncobj_wait(&self, sync_handle: u32, rel_timeout_ns: u64) -> Result<()> {
        virtgpu_syncobj_wait(self.as_fd().unwrap(), sync_handle, rel_timeout_ns)
    }

    fn syncobj_wait_many(
        &self,
        sync_handles: &[u32],
        wait_any: bool,
        rel_timeout_ns: u64,
    ) -> Result<Vec<usize>> {
        virtgpu_syncobj_wait_many(
            self.as_fd().unwrap(),
            sync_handles,
            wait_any,
            rel_timeout_ns,
        )
    }

    fn syncobj_signal(&self, sync_handle: u32) -> Result<()> {
        virtgpu_syncobj_signal(self.as_fd().unwrap(), sync_handle)
    }

    fn syncobj_reset(&self, sync_handle: u32) -> Result<()> {
        virtgpu_syncobj_reset(self.as_fd().unwrap(), sync_handle)
    }

    fn syncobj_export(&self, sync_handle: u32, _is_cpu_signaled: bool) -> Result<MagmaGpuHandle> {
        virtgpu_syncobj_export(self.as_fd().unwrap(), sync_handle)
    }

    fn syncobj_import(&self, sync_handle: u32, handle: MagmaGpuHandle) -> Result<()> {
        virtgpu_syncobj_import(self.as_fd().unwrap(), sync_handle, handle)
    }
}

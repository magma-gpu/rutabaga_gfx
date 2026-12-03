// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

#![allow(dead_code)]

use std::mem::size_of;
use std::os::fd::AsFd;
use std::os::fd::BorrowedFd;
use std::os::raw::c_void;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;

use log::error;

use crate::ioctl_readwrite;
use crate::ioctl_write_ptr;
use crate::magma::defines::MagmaSubmitInfo;
use crate::magma::defines::MagmaSubmitPayload;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::sys::linux::bindings::kgsl_bindings::*;
use crate::util::AsRawDescriptor;
use crate::util::FromRawDescriptor;
use crate::util::Handle as MagmaGpuHandle;
use crate::util::OwnedDescriptor;
use crate::util::MAGMA_GPU_HANDLE_TYPE_SIGNAL_SYNC_FD;

const KGSL_IOC_TYPE: u32 = 0x09;

// On Adreno platforms with GPU_VA64_SIZE == 256 GiB, a 256 GiB VBO consumes 100% of
// the SVM VA pool and causes subsequent IOCTL_KGSL_GPUOBJ_IMPORT calls to fail with ENOMEM.
// Cap the VBO ladder at 64 GiB so ample VA space remains available for dma-buf imports.
pub const VBO_SIZE_LADDER: [u64; 3] = [
    0x10_0000_0000, // 64 GiB
    0x4_0000_0000,  // 16 GiB
    0x1_0000_0000,  // 4 GiB
];

#[repr(C)]
#[derive(Default, Copy, Clone)]
pub struct dma_heap_allocation_data {
    len: u64,
    fd: u32,
    fd_flags: u32,
    heap_flags: u64,
}

#[repr(C)]
#[derive(Default, Copy, Clone)]
pub struct dma_buf_sync {
    flags: u64,
}

const DMA_BUF_SYNC_READ: u64 = 1 << 0;
const DMA_BUF_SYNC_WRITE: u64 = 1 << 1;
const DMA_BUF_SYNC_START: u64 = 0 << 2;
const DMA_BUF_SYNC_END: u64 = 1 << 2;

#[repr(C)]
#[derive(Copy, Clone)]
pub struct sync_merge_data {
    name: [u8; 32],
    fd2: i32,
    fence: i32,
    flags: u32,
    pad: u32,
}

ioctl_readwrite!(
    dma_heap_ioctl_alloc,
    b'H' as u32,
    0x00,
    dma_heap_allocation_data
);

ioctl_write_ptr!(dma_buf_ioctl_sync, b'b' as u32, 0x00, dma_buf_sync);

ioctl_readwrite!(sync_ioc_merge, b'>' as u32, 3, sync_merge_data);

ioctl_readwrite!(
    kgsl_ioctl_device_getproperty,
    KGSL_IOC_TYPE,
    0x02,
    kgsl_device_getproperty
);

ioctl_readwrite!(
    kgsl_ioctl_drawctxt_create,
    KGSL_IOC_TYPE,
    0x13,
    kgsl_drawctxt_create
);

ioctl_write_ptr!(
    kgsl_ioctl_drawctxt_destroy,
    KGSL_IOC_TYPE,
    0x14,
    kgsl_drawctxt_destroy
);

ioctl_readwrite!(
    kgsl_ioctl_timestamp_event,
    KGSL_IOC_TYPE,
    0x33,
    kgsl_timestamp_event
);

ioctl_readwrite!(
    kgsl_ioctl_gpumem_alloc_id,
    KGSL_IOC_TYPE,
    0x34,
    kgsl_gpumem_alloc_id
);

ioctl_readwrite!(
    kgsl_ioctl_gpumem_free_id,
    KGSL_IOC_TYPE,
    0x35,
    kgsl_gpumem_free_id
);

ioctl_readwrite!(
    kgsl_ioctl_gpuobj_alloc,
    KGSL_IOC_TYPE,
    0x45,
    kgsl_gpuobj_alloc
);

ioctl_write_ptr!(
    kgsl_ioctl_gpuobj_free,
    KGSL_IOC_TYPE,
    0x46,
    kgsl_gpuobj_free
);

ioctl_readwrite!(
    kgsl_ioctl_gpuobj_info,
    KGSL_IOC_TYPE,
    0x47,
    kgsl_gpuobj_info
);

ioctl_readwrite!(
    kgsl_ioctl_gpuobj_import,
    KGSL_IOC_TYPE,
    0x48,
    kgsl_gpuobj_import
);

ioctl_readwrite!(
    kgsl_ioctl_gpu_command,
    KGSL_IOC_TYPE,
    0x4A,
    kgsl_gpu_command
);

ioctl_readwrite!(
    kgsl_ioctl_gpumem_bind_ranges,
    KGSL_IOC_TYPE,
    0x56,
    kgsl_gpumem_bind_ranges
);

ioctl_readwrite!(
    kgsl_ioctl_syncsource_create,
    KGSL_IOC_TYPE,
    0x40,
    kgsl_syncsource_create
);

ioctl_readwrite!(
    kgsl_ioctl_syncsource_destroy,
    KGSL_IOC_TYPE,
    0x41,
    kgsl_syncsource_destroy
);

ioctl_readwrite!(
    kgsl_ioctl_syncsource_create_fence,
    KGSL_IOC_TYPE,
    0x42,
    kgsl_syncsource_create_fence
);

ioctl_readwrite!(
    kgsl_ioctl_syncsource_signal_fence,
    KGSL_IOC_TYPE,
    0x43,
    kgsl_syncsource_signal_fence
);

pub fn dma_heap_alloc(size: u64) -> Result<OwnedDescriptor> {
    let aligned_size = (size.max(4096) + 4095) & !4095;
    let heap_file = std::fs::OpenOptions::new()
        .read(true)
        .open("/dev/dma_heap/system")?;
    let mut data = dma_heap_allocation_data {
        len: aligned_size,
        fd: 0,
        fd_flags: (libc::O_RDWR | libc::O_CLOEXEC) as u32,
        heap_flags: 0,
    };
    // SAFETY: heap_file is a valid /dev/dma_heap/system fd and data is properly initialized.
    unsafe {
        dma_heap_ioctl_alloc(heap_file.as_fd(), &mut data)?;
        Ok(OwnedDescriptor::from_raw_descriptor(data.fd as i32))
    }
}

pub fn get_devinfo(fd: BorrowedFd<'_>) -> Result<kgsl_devinfo> {
    let mut info: kgsl_devinfo = Default::default();
    let mut getprop = kgsl_device_getproperty {
        type_: KGSL_PROP_DEVICE_INFO,
        value: &mut info as *mut _ as *mut c_void,
        sizebytes: size_of::<kgsl_devinfo>() as _,
    };
    // SAFETY: fd is valid and info is properly aligned and sized.
    unsafe {
        kgsl_ioctl_device_getproperty(fd, &mut getprop)?;
    }
    Ok(info)
}

pub fn get_u32_prop(fd: BorrowedFd<'_>, prop_type: u32) -> Result<u32> {
    let mut val: u32 = 0;
    let mut getprop = kgsl_device_getproperty {
        type_: prop_type,
        value: &mut val as *mut _ as *mut c_void,
        sizebytes: size_of::<u32>() as _,
    };
    // SAFETY: fd is valid and val is properly aligned and sized.
    unsafe {
        kgsl_ioctl_device_getproperty(fd, &mut getprop)?;
    }
    Ok(val)
}

pub fn get_u64_prop(fd: BorrowedFd<'_>, prop_type: u32) -> Result<u64> {
    let mut val: u64 = 0;
    let mut getprop = kgsl_device_getproperty {
        type_: prop_type,
        value: &mut val as *mut _ as *mut c_void,
        sizebytes: size_of::<u64>() as _,
    };
    // SAFETY: fd is valid and val is properly aligned and sized.
    unsafe {
        kgsl_ioctl_device_getproperty(fd, &mut getprop)?;
    }
    Ok(val)
}

pub fn gpuobj_import_dmabuf(
    fd: BorrowedFd<'_>,
    handle: &MagmaGpuHandle,
    is_cached: bool,
) -> Result<u32> {
    let mut import_dmabuf = kgsl_gpuobj_import_dma_buf {
        fd: handle.os_handle.as_raw_descriptor(),
    };
    let preferred_flags = if is_cached {
        ((KGSL_CACHEMODE_WRITEBACK as u64) << (KGSL_CACHEMODE_SHIFT as u64))
            | (KGSL_MEMFLAGS_IOCOHERENT as u64)
    } else {
        (KGSL_CACHEMODE_WRITECOMBINE as u64) << (KGSL_CACHEMODE_SHIFT as u64)
    };
    for flags in [preferred_flags, KGSL_MEMFLAGS_IOCOHERENT as u64, 0u64] {
        let mut req = kgsl_gpuobj_import {
            priv_: &mut import_dmabuf as *mut _ as u64,
            priv_len: size_of::<kgsl_gpuobj_import_dma_buf>() as u64,
            flags,
            type_: KGSL_USER_MEM_TYPE_DMABUF,
            id: 0,
        };
        // SAFETY: fd is valid and req references valid import payload.
        if unsafe { kgsl_ioctl_gpuobj_import(fd, &mut req).is_ok() } {
            return Ok(req.id);
        }
    }
    Err(Error::InternalError)
}

pub fn dmabuf_flush(fd: BorrowedFd<'_>) {
    let start = dma_buf_sync {
        flags: DMA_BUF_SYNC_START | DMA_BUF_SYNC_WRITE,
    };
    let end = dma_buf_sync {
        flags: DMA_BUF_SYNC_END | DMA_BUF_SYNC_WRITE,
    };
    // SAFETY: fd is a valid dma-buf fd.
    unsafe {
        let _ = dma_buf_ioctl_sync(fd, &start);
        let _ = dma_buf_ioctl_sync(fd, &end);
    }
}

pub fn dmabuf_invalidate(fd: BorrowedFd<'_>) {
    let start = dma_buf_sync {
        flags: DMA_BUF_SYNC_START | DMA_BUF_SYNC_READ,
    };
    let end = dma_buf_sync {
        flags: DMA_BUF_SYNC_END | DMA_BUF_SYNC_READ,
    };
    // SAFETY: fd is a valid dma-buf fd.
    unsafe {
        let _ = dma_buf_ioctl_sync(fd, &start);
        let _ = dma_buf_ioctl_sync(fd, &end);
    }
}

pub fn gpumem_free_id(fd: BorrowedFd<'_>, gem_handle: u32) -> Result<()> {
    let mut req = kgsl_gpumem_free_id {
        id: gem_handle,
        __pad: 0,
    };
    // SAFETY: fd is valid and req is properly initialized.
    unsafe {
        kgsl_ioctl_gpumem_free_id(fd, &mut req)?;
    }
    Ok(())
}

pub fn gpumem_alloc_id(fd: BorrowedFd<'_>, size: u64, is_cached: bool) -> Result<(u32, u64)> {
    let flags = if is_cached {
        (KGSL_CACHEMODE_WRITEBACK << KGSL_CACHEMODE_SHIFT) | KGSL_MEMFLAGS_IOCOHERENT
    } else {
        KGSL_CACHEMODE_WRITECOMBINE << KGSL_CACHEMODE_SHIFT
    };

    let mut req = kgsl_gpumem_alloc_id {
        size: size as _,
        flags,
        ..Default::default()
    };

    // SAFETY: Underlying descriptor is valid.
    unsafe {
        kgsl_ioctl_gpumem_alloc_id(fd, &mut req)?;
    }

    Ok((req.id, req.gpuaddr as _))
}

pub fn gpuobj_info_gpuaddr(fd: BorrowedFd<'_>, id: u32) -> u64 {
    let mut info_req = kgsl_gpuobj_info {
        id,
        ..Default::default()
    };
    // SAFETY: Underlying descriptor is valid.
    unsafe {
        if kgsl_ioctl_gpuobj_info(fd, &mut info_req).is_ok() {
            info_req.gpuaddr
        } else {
            0
        }
    }
}

pub fn vbo_alloc(fd: BorrowedFd<'_>) -> (u32, u64, u64) {
    let mut vbo_id = 0;
    let mut vbo_base = 0;
    let mut vbo_size = 0;

    for &size in &VBO_SIZE_LADDER {
        let mut req = kgsl_gpuobj_alloc {
            size,
            flags: KGSL_MEMFLAGS_VBO | KGSL_MEMFLAGS_VBO_NO_MAP_ZERO,
            ..Default::default()
        };

        // SAFETY: fd is valid and req is properly initialized.
        if unsafe { kgsl_ioctl_gpuobj_alloc(fd, &mut req).is_ok() } {
            let mut info = kgsl_gpuobj_info {
                id: req.id,
                ..Default::default()
            };
            // SAFETY: fd is valid and info is properly initialized.
            if unsafe { kgsl_ioctl_gpuobj_info(fd, &mut info).is_ok() } {
                vbo_id = req.id;
                vbo_base = info.gpuaddr;
                vbo_size = size;
                break;
            } else {
                let _ = gpumem_free_id(fd, req.id);
            }
        }
    }

    (vbo_id, vbo_base, vbo_size)
}

pub fn gpumem_bind_range(
    fd: BorrowedFd<'_>,
    vbo_id: u32,
    child_id: u32,
    child_offset: u64,
    target_offset: u64,
    length: u64,
) -> Result<()> {
    let range = kgsl_gpumem_bind_range {
        child_offset,
        target_offset,
        length,
        child_id,
        op: KGSL_GPUMEM_RANGE_OP_BIND,
    };

    let mut req = kgsl_gpumem_bind_ranges {
        ranges: &range as *const _ as u64,
        ranges_nents: 1,
        ranges_size: size_of::<kgsl_gpumem_bind_range>() as u32,
        id: vbo_id,
        flags: 0,
        fence_id: 0,
        padding: 0,
    };

    // SAFETY: Underlying descriptor is valid and req references valid range struct.
    unsafe {
        kgsl_ioctl_gpumem_bind_ranges(fd, &mut req)?;
    }
    Ok(())
}

pub fn gpumem_unbind_range(
    fd: BorrowedFd<'_>,
    vbo_id: u32,
    target_offset: u64,
    length: u64,
) -> Result<()> {
    let range = kgsl_gpumem_bind_range {
        child_offset: 0,
        target_offset,
        length,
        child_id: 0,
        op: KGSL_GPUMEM_RANGE_OP_UNBIND,
    };

    let mut req = kgsl_gpumem_bind_ranges {
        ranges: &range as *const _ as u64,
        ranges_nents: 1,
        ranges_size: size_of::<kgsl_gpumem_bind_range>() as u32,
        id: vbo_id,
        flags: 0,
        fence_id: 0,
        padding: 0,
    };

    // SAFETY: Underlying descriptor is valid and req references valid range struct.
    unsafe {
        kgsl_ioctl_gpumem_bind_ranges(fd, &mut req)?;
    }
    Ok(())
}

pub fn drawctxt_create(fd: BorrowedFd<'_>) -> Result<u32> {
    let mut create_req = kgsl_drawctxt_create {
        flags: KGSL_CONTEXT_SAVE_GMEM | KGSL_CONTEXT_NO_GMEM_ALLOC | KGSL_CONTEXT_PREAMBLE,
        drawctxt_id: 0,
    };
    // SAFETY: Underlying descriptor is valid.
    unsafe {
        kgsl_ioctl_drawctxt_create(fd, &mut create_req)?;
    }
    Ok(create_req.drawctxt_id)
}

pub fn drawctxt_destroy(fd: BorrowedFd<'_>, context_id: u32) {
    let destroy_req = kgsl_drawctxt_destroy {
        drawctxt_id: context_id,
    };
    // SAFETY: Descriptor is valid and context_id corresponds to a created drawctxt.
    unsafe {
        let _ = kgsl_ioctl_drawctxt_destroy(fd, &destroy_req);
    }
}

pub fn timestamp_event_fence(fd: BorrowedFd<'_>, context_id: u32, timestamp: u32) -> Result<i32> {
    let mut fence = kgsl_timestamp_event_fence { fence_fd: -1 };
    let mut ev = kgsl_timestamp_event {
        type_: KGSL_TIMESTAMP_EVENT_FENCE as i32,
        timestamp,
        context_id,
        priv_: &mut fence as *mut _ as *mut c_void,
        len: size_of::<kgsl_timestamp_event_fence>() as _,
    };
    // SAFETY: fd is valid and ev references a valid kgsl_timestamp_event_fence struct.
    unsafe {
        kgsl_ioctl_timestamp_event(fd, &mut ev)?;
    }
    if fence.fence_fd < 0 {
        return Err(Error::InternalError);
    }
    Ok(fence.fence_fd)
}

pub fn gpu_command_submit(
    fd: BorrowedFd<'_>,
    context_id: &AtomicU32,
    submit_info: &MagmaSubmitInfo,
) -> Result<()> {
    let mut cmd_objs: Vec<kgsl_command_object> = Vec::new();
    for payload in submit_info.payloads() {
        match payload {
            MagmaSubmitPayload::AddressSpace(as_info) if as_info.length > 0 => {
                cmd_objs.push(kgsl_command_object {
                    offset: 0,
                    gpuaddr: as_info.command_va,
                    size: as_info.length,
                    flags: KGSL_CMDLIST_IB,
                    id: 0,
                });
            }
            MagmaSubmitPayload::Buffer(buf_info) if buf_info.length > 0 => {
                let cmd_id = buf_info.command_buffer_handle().ok_or(Error::InvalidArgs)?;
                cmd_objs.push(kgsl_command_object {
                    offset: buf_info.start_offset,
                    gpuaddr: 0,
                    size: buf_info.length,
                    flags: KGSL_CMDLIST_IB,
                    id: cmd_id,
                });
            }
            _ => {}
        }
    }

    // Sync-only submission (e.g. vkQueueSubmit with 0 command buffers or bind-only sync):
    if cmd_objs.is_empty() {
        let mut merged_wait_fd: i32 = -1;
        for (semaphore, wait_point) in submit_info.sync_info.wait_semaphores_with_points() {
            if let Some(wfd) = semaphore.export_wait_fence_fd(wait_point) {
                if let Ok(m) = merge_fence_fds(merged_wait_fd, wfd) {
                    close_fence_fd(merged_wait_fd);
                    merged_wait_fd = m;
                }
                close_fence_fd(wfd);
            }
        }
        for (semaphore, point) in submit_info.sync_info.signal_semaphores_with_points() {
            if merged_wait_fd >= 0 {
                let _ = semaphore.install_fence_fd(merged_wait_fd, point);
            } else if point > 0 {
                let _ = semaphore.timeline_signal(point);
            } else {
                let _ = semaphore.signal();
            }
        }
        close_fence_fd(merged_wait_fd);
        return Ok(());
    }

    let mut owned_wait_fds: Vec<i32> = Vec::new();
    let mut sync_fences: Vec<kgsl_cmd_syncpoint_fence> = Vec::new();
    let mut syncpoints: Vec<kgsl_command_syncpoint> = Vec::new();

    for (semaphore, wait_point) in submit_info.sync_info.wait_semaphores_with_points() {
        if let Some(wfd) = semaphore.export_wait_fence_fd(wait_point) {
            owned_wait_fds.push(wfd);
            sync_fences.push(kgsl_cmd_syncpoint_fence { fd: wfd });
        }
    }

    for fence in &sync_fences {
        syncpoints.push(kgsl_command_syncpoint {
            priv_: fence as *const _ as u64,
            size: size_of::<kgsl_cmd_syncpoint_fence>() as u64,
            type_: KGSL_CMD_SYNCPOINT_TYPE_FENCE,
        });
    }

    let mut req = kgsl_gpu_command {
        flags: KGSL_CMDBATCH_SUBMIT_IB_LIST as u64,
        cmdlist: cmd_objs.as_ptr() as u64,
        cmdsize: size_of::<kgsl_command_object>() as u32,
        numcmds: cmd_objs.len() as u32,
        synclist: if syncpoints.is_empty() {
            0
        } else {
            syncpoints.as_ptr() as u64
        },
        syncsize: size_of::<kgsl_command_syncpoint>() as u32,
        numsyncs: syncpoints.len() as u32,
        context_id: context_id.load(Ordering::Acquire),
        ..Default::default()
    };

    // SAFETY: Descriptor is valid and req references valid command object slice.
    let mut submit_res = unsafe { kgsl_ioctl_gpu_command(fd, &mut req) };
    if submit_res.is_err() {
        if let Ok(new_ctx) = drawctxt_create(fd) {
            let old_ctx = context_id.swap(new_ctx, Ordering::AcqRel);
            drawctxt_destroy(fd, old_ctx);
            req.context_id = new_ctx;
            submit_res = unsafe { kgsl_ioctl_gpu_command(fd, &mut req) };
        }
    }
    for wfd in owned_wait_fds {
        close_fence_fd(wfd);
    }
    if let Err(err) = submit_res {
        error!("kgsl_ioctl_gpu_command failed after retry: {err:?}");
        for (semaphore, point) in submit_info.sync_info.signal_semaphores_with_points() {
            if point > 0 {
                let _ = semaphore.timeline_signal(point);
            } else {
                let _ = semaphore.signal();
            }
        }
        return Err(err.into());
    }

    let active_ctx = req.context_id;
    if let Ok(hw_fence_fd) = timestamp_event_fence(fd, active_ctx, req.timestamp) {
        for (semaphore, point) in submit_info.sync_info.signal_semaphores_with_points() {
            let _ = semaphore.install_fence_fd(hw_fence_fd, point);
        }
        close_fence_fd(hw_fence_fd);
    } else {
        for (semaphore, point) in submit_info.sync_info.signal_semaphores_with_points() {
            if point > 0 {
                let _ = semaphore.timeline_signal(point);
            } else {
                let _ = semaphore.signal();
            }
        }
    }
    Ok(())
}

pub fn syncsource_create_only(fd: BorrowedFd<'_>) -> Result<u32> {
    let mut create = kgsl_syncsource_create {
        id: 0,
        ..Default::default()
    };
    // SAFETY: Valid fd and struct.
    unsafe {
        kgsl_ioctl_syncsource_create(fd, &mut create)?;
    }
    Ok(create.id)
}

pub fn syncsource_create_fence(fd: BorrowedFd<'_>, syncsource_id: u32) -> Result<i32> {
    let mut create_fence = kgsl_syncsource_create_fence {
        id: syncsource_id,
        fence_fd: -1,
        ..Default::default()
    };
    // SAFETY: Valid fd and struct.
    unsafe {
        kgsl_ioctl_syncsource_create_fence(fd, &mut create_fence)?;
    }
    Ok(create_fence.fence_fd)
}

pub fn syncsource_create_with_fence(fd: BorrowedFd<'_>) -> Result<(u32, i32)> {
    let id = syncsource_create_only(fd)?;
    let fence_fd = syncsource_create_fence(fd, id)?;
    Ok((id, fence_fd))
}

pub fn syncsource_destroy(fd: BorrowedFd<'_>, syncsource_id: u32) {
    let mut destroy = kgsl_syncsource_destroy {
        id: syncsource_id,
        ..Default::default()
    };
    // SAFETY: Valid fd and struct.
    unsafe {
        let _ = kgsl_ioctl_syncsource_destroy(fd, &mut destroy);
    }
}

pub fn syncsource_signal_fence(
    fd: BorrowedFd<'_>,
    syncsource_id: u32,
    fence_fd: i32,
) -> Result<()> {
    let mut sig = kgsl_syncsource_signal_fence {
        id: syncsource_id,
        fence_fd,
        ..Default::default()
    };
    // SAFETY: Valid fd and struct.
    unsafe {
        kgsl_ioctl_syncsource_signal_fence(fd, &mut sig)?;
    }
    Ok(())
}

pub fn merge_fence_fds(fd1: i32, fd2: i32) -> Result<i32> {
    if fd1 < 0 && fd2 < 0 {
        return Ok(-1);
    }
    if fd1 < 0 {
        return dup_fence_fd(fd2);
    }
    if fd2 < 0 {
        return dup_fence_fd(fd1);
    }
    if poll_fence_fd(fd1, 0).is_ok() {
        return dup_fence_fd(fd2);
    }
    if poll_fence_fd(fd2, 0).is_ok() {
        return dup_fence_fd(fd1);
    }
    let mut data = sync_merge_data {
        name: *b"magma_kgsl_merge\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0",
        fd2,
        fence: -1,
        flags: 0,
        pad: 0,
    };
    // SAFETY: fd1 and fd2 are valid sync_file descriptors.
    let res = unsafe { sync_ioc_merge(BorrowedFd::borrow_raw(fd1), &mut data) };
    if res.is_ok() && data.fence >= 0 {
        Ok(data.fence)
    } else {
        let _ = poll_fence_fd(fd1, u64::MAX);
        dup_fence_fd(fd2)
    }
}

pub fn close_fence_fd(fence_fd: i32) {
    if fence_fd >= 0 {
        // SAFETY: Closing an owned raw fd.
        unsafe {
            libc::close(fence_fd);
        }
    }
}

pub fn dup_fence_fd(raw_fd: i32) -> Result<i32> {
    // SAFETY: Duplicating a valid file descriptor.
    let dup_fd = unsafe { libc::dup(raw_fd) };
    if dup_fd < 0 {
        Err(Error::InternalError)
    } else {
        Ok(dup_fd)
    }
}

pub fn export_fence_fd(fence_fd: i32) -> Result<MagmaGpuHandle> {
    if fence_fd < 0 {
        return Err(Error::Unimplemented);
    }
    let dup_fd = dup_fence_fd(fence_fd)?;
    // SAFETY: dup_fd is a newly duplicated owned file descriptor.
    let descriptor = unsafe { OwnedDescriptor::from_raw_descriptor(dup_fd) };
    Ok(MagmaGpuHandle {
        os_handle: descriptor,
        handle_type: MAGMA_GPU_HANDLE_TYPE_SIGNAL_SYNC_FD,
    })
}

pub fn poll_fence_fd(fence_fd: i32, timeout_ns: u64) -> Result<()> {
    if fence_fd < 0 {
        return Ok(());
    }
    poll_fence_fds(&[fence_fd], timeout_ns).map(|_| ())
}

pub fn poll_fence_fds(fds: &[i32], timeout_ns: u64) -> Result<Vec<usize>> {
    if fds.is_empty() {
        return Ok(Vec::new());
    }
    let start = (timeout_ns != 0 && timeout_ns != u64::MAX).then(std::time::Instant::now);
    let mut pfds: Vec<libc::pollfd> = fds
        .iter()
        .map(|&fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        })
        .collect();
    loop {
        let timeout_ms = if timeout_ns == u64::MAX {
            -1
        } else if timeout_ns == 0 {
            0
        } else {
            let elapsed = start.unwrap().elapsed().as_nanos().min(u64::MAX as u128) as u64;
            let rem = timeout_ns.saturating_sub(elapsed);
            if rem == 0 {
                0
            } else {
                rem.div_ceil(1_000_000).min(i32::MAX as u64) as i32
            }
        };
        // SAFETY: Valid pollfd slice and fds.
        let ret = unsafe { libc::poll(pfds.as_mut_ptr(), pfds.len() as libc::nfds_t, timeout_ms) };
        if ret < 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            return Err(Error::InternalError);
        }
        if ret == 0 {
            return Err(Error::TimedOut);
        }
        let ready: Vec<usize> = pfds
            .iter()
            .enumerate()
            .filter_map(|(idx, pfd)| {
                ((pfd.revents & (libc::POLLIN | libc::POLLERR | libc::POLLHUP)) != 0).then_some(idx)
            })
            .collect();
        if ready.is_empty() {
            return Err(Error::InternalError);
        }
        return Ok(ready);
    }
}

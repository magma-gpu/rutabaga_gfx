// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::any::Any;
use std::ffi::CString;
use std::os::fd::AsFd;
use std::os::fd::AsRawFd;
use std::os::raw::c_char;
use std::os::raw::c_uint;
use std::ptr::null_mut;
use std::sync::Arc;

use crate::util::AsRawDescriptor;
use crate::util::FromRawDescriptor;
use crate::util::Handle as MagmaGpuHandle;
use crate::util::OwnedDescriptor;
use crate::util::MAGMA_GPU_HANDLE_TYPE_SIGNAL_SYNC_FD;

use crate::ioctl_readwrite;
use crate::ioctl_write_ptr;
use crate::magma::defines::MagmaCreateSemaphoreInfo;
use crate::magma::defines::MagmaSemaphoreWaitFlags;
use crate::magma::defines::MagmaSyncType;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::sys::linux::bindings::drm_bindings::__kernel_size_t;
use crate::magma::sys::linux::bindings::drm_bindings::drm_gem_close;
use crate::magma::sys::linux::bindings::drm_bindings::drm_prime_handle;
use crate::magma::sys::linux::bindings::drm_bindings::drm_syncobj_array;
use crate::magma::sys::linux::bindings::drm_bindings::drm_syncobj_create;
use crate::magma::sys::linux::bindings::drm_bindings::drm_syncobj_destroy;
use crate::magma::sys::linux::bindings::drm_bindings::drm_syncobj_handle;
use crate::magma::sys::linux::bindings::drm_bindings::drm_syncobj_timeline_array;
use crate::magma::sys::linux::bindings::drm_bindings::drm_syncobj_timeline_wait;
use crate::magma::sys::linux::bindings::drm_bindings::drm_syncobj_wait;
use crate::magma::sys::linux::bindings::drm_bindings::drm_version;
use crate::magma::sys::linux::bindings::drm_bindings::DRM_IOCTL_BASE;
use crate::magma::traits::AsVirtioSemaphore;
use crate::magma::traits::BackendPhysicalDevice;
use crate::magma::traits::BackendSemaphore;
use crate::magma::traits::GenericSemaphore;

pub const DRM_DIR_NAME: &str = "/dev/dri";
pub const DRM_RENDER_MINOR_NAME: &str = "renderD";
const DRM_IOCTL_VERSION: c_uint = 0x00;

pub const DRM_IOCTL_SYNCOBJ_CREATE: c_uint = 0xbf;
pub const DRM_IOCTL_SYNCOBJ_DESTROY: c_uint = 0xc0;
pub const DRM_IOCTL_SYNCOBJ_HANDLE_TO_FD: c_uint = 0xc1;
pub const DRM_IOCTL_SYNCOBJ_FD_TO_HANDLE: c_uint = 0xc2;
pub const DRM_IOCTL_SYNCOBJ_WAIT: c_uint = 0xc3;
pub const DRM_IOCTL_SYNCOBJ_RESET: c_uint = 0xc4;
pub const DRM_IOCTL_SYNCOBJ_SIGNAL: c_uint = 0xc5;
pub const DRM_IOCTL_SYNCOBJ_TIMELINE_WAIT: c_uint = 0xca;
pub const DRM_IOCTL_SYNCOBJ_QUERY: c_uint = 0xcb;
pub const DRM_IOCTL_SYNCOBJ_TIMELINE_SIGNAL: c_uint = 0xcd;

pub const DRM_SYNCOBJ_WAIT_FLAGS_WAIT_ALL: u32 = 1 << 0;
pub const DRM_SYNCOBJ_WAIT_FLAGS_WAIT_FOR_SUBMIT: u32 = 1 << 1;
#[allow(dead_code)]
pub const DRM_SYNCOBJ_WAIT_FLAGS_WAIT_AVAILABLE: u32 = 1 << 2;

pub const DRM_SYNCOBJ_HANDLE_TO_FD_FLAGS_EXPORT_SYNC_FILE: u32 = 1 << 0;
pub const DRM_SYNCOBJ_FD_TO_HANDLE_FLAGS_IMPORT_SYNC_FILE: u32 = 1 << 0;

ioctl_readwrite!(
    drm_get_version,
    DRM_IOCTL_BASE,
    DRM_IOCTL_VERSION,
    drm_version
);

ioctl_readwrite!(
    drm_ioctl_prime_handle_to_fd,
    DRM_IOCTL_BASE,
    0x2d,
    drm_prime_handle
);

ioctl_readwrite!(
    drm_ioctl_prime_fd_to_handle,
    DRM_IOCTL_BASE,
    0x2e,
    drm_prime_handle
);

ioctl_write_ptr!(drm_ioctl_gem_close, DRM_IOCTL_BASE, 0x09, drm_gem_close);

ioctl_readwrite!(
    drm_ioctl_syncobj_create,
    DRM_IOCTL_BASE,
    DRM_IOCTL_SYNCOBJ_CREATE,
    drm_syncobj_create
);

ioctl_readwrite!(
    drm_ioctl_syncobj_destroy,
    DRM_IOCTL_BASE,
    DRM_IOCTL_SYNCOBJ_DESTROY,
    drm_syncobj_destroy
);

ioctl_readwrite!(
    drm_ioctl_syncobj_handle_to_fd,
    DRM_IOCTL_BASE,
    DRM_IOCTL_SYNCOBJ_HANDLE_TO_FD,
    drm_syncobj_handle
);

ioctl_readwrite!(
    drm_ioctl_syncobj_fd_to_handle,
    DRM_IOCTL_BASE,
    DRM_IOCTL_SYNCOBJ_FD_TO_HANDLE,
    drm_syncobj_handle
);

ioctl_readwrite!(
    drm_ioctl_syncobj_wait,
    DRM_IOCTL_BASE,
    DRM_IOCTL_SYNCOBJ_WAIT,
    drm_syncobj_wait
);

ioctl_readwrite!(
    drm_ioctl_syncobj_reset,
    DRM_IOCTL_BASE,
    DRM_IOCTL_SYNCOBJ_RESET,
    drm_syncobj_array
);

ioctl_readwrite!(
    drm_ioctl_syncobj_signal,
    DRM_IOCTL_BASE,
    DRM_IOCTL_SYNCOBJ_SIGNAL,
    drm_syncobj_array
);

ioctl_readwrite!(
    drm_ioctl_syncobj_timeline_wait,
    DRM_IOCTL_BASE,
    DRM_IOCTL_SYNCOBJ_TIMELINE_WAIT,
    drm_syncobj_timeline_wait
);

ioctl_readwrite!(
    drm_ioctl_syncobj_query,
    DRM_IOCTL_BASE,
    DRM_IOCTL_SYNCOBJ_QUERY,
    drm_syncobj_timeline_array
);

ioctl_readwrite!(
    drm_ioctl_syncobj_timeline_signal,
    DRM_IOCTL_BASE,
    DRM_IOCTL_SYNCOBJ_TIMELINE_SIGNAL,
    drm_syncobj_timeline_array
);

pub struct DrmSemaphore {
    physical_device: Arc<dyn BackendPhysicalDevice>,
    handle: u32,
    sync_type: MagmaSyncType,
}

impl DrmSemaphore {
    pub fn new_from_info(
        physical_device: Arc<dyn BackendPhysicalDevice>,
        info: &MagmaCreateSemaphoreInfo,
    ) -> Result<DrmSemaphore> {
        let sync_type = MagmaSyncType::from(info.semaphore_type);
        let obj = DrmSemaphore::new(physical_device, sync_type)?;
        if info.initial_point > 0 {
            obj.timeline_signal(info.initial_point)?;
        }
        Ok(obj)
    }

    pub fn new(
        physical_device: Arc<dyn BackendPhysicalDevice>,
        sync_type: MagmaSyncType,
    ) -> Result<DrmSemaphore> {
        let fd = physical_device.as_fd().unwrap();
        let mut create = drm_syncobj_create {
            handle: 0,
            flags: 0,
        };
        unsafe {
            drm_ioctl_syncobj_create(fd, &mut create)?;
        }
        Ok(DrmSemaphore {
            physical_device,
            handle: create.handle,
            sync_type,
        })
    }
}

impl Drop for DrmSemaphore {
    fn drop(&mut self) {
        let fd = self.physical_device.as_fd().unwrap();
        let mut destroy = drm_syncobj_destroy {
            handle: self.handle,
            pad: 0,
        };
        unsafe {
            let _ = drm_ioctl_syncobj_destroy(fd, &mut destroy);
        }
    }
}

/// Converts a Magma relative timeout in nanoseconds (`0` = non-blocking poll,
/// `MAGMA_TIMEOUT_INFINITE` = infinite) into a signed absolute `CLOCK_MONOTONIC`
/// deadline suitable for `DRM_IOCTL_SYNCOBJ_{WAIT,TIMELINE_WAIT}`.
pub(crate) fn relative_timeout_to_drm_abs_ns(rel_timeout_ns: u64) -> i64 {
    if rel_timeout_ns == 0 {
        return 0;
    }
    if rel_timeout_ns >= i64::MAX as u64 {
        return i64::MAX;
    }
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `ts` is a valid mutable stack pointer.
    let ret = unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    if ret != 0 || ts.tv_sec < 0 {
        return i64::MAX;
    }
    let now_ns = (ts.tv_sec as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add(ts.tv_nsec as u64);
    now_ns.saturating_add(rel_timeout_ns).min(i64::MAX as u64) as i64
}

impl GenericSemaphore for DrmSemaphore {
    fn get_type(&self) -> MagmaSyncType {
        self.sync_type
    }

    fn wait(&self, rel_timeout_ns: u64) -> Result<()> {
        let fd = self.physical_device.as_fd().unwrap();
        let timeout_nsec = relative_timeout_to_drm_abs_ns(rel_timeout_ns);
        let mut wait_arg = drm_syncobj_wait {
            handles: &self.handle as *const _ as u64,
            timeout_nsec,
            count_handles: 1,
            flags: DRM_SYNCOBJ_WAIT_FLAGS_WAIT_ALL | DRM_SYNCOBJ_WAIT_FLAGS_WAIT_FOR_SUBMIT,
            first_signaled: 0,
            pad: 0,
            deadline_nsec: 0,
        };
        loop {
            match unsafe { drm_ioctl_syncobj_wait(fd, &mut wait_arg) } {
                Ok(_) => return Ok(()),
                Err(e) if e.raw_os_error() == Some(libc::EINTR) => continue,
                Err(e) if e.raw_os_error() == Some(libc::ETIME) => return Err(Error::TimedOut),
                Err(e) => return Err(Error::PlatformError(e.into())),
            }
        }
    }

    fn signal(&self) -> Result<()> {
        let fd = self.physical_device.as_fd().unwrap();
        let mut signal_arg = drm_syncobj_array {
            handles: &self.handle as *const _ as u64,
            count_handles: 1,
            pad: 0,
        };
        unsafe {
            drm_ioctl_syncobj_signal(fd, &mut signal_arg)?;
        }
        Ok(())
    }

    fn reset(&self) -> Result<()> {
        let fd = self.physical_device.as_fd().unwrap();
        let mut reset_arg = drm_syncobj_array {
            handles: &self.handle as *const _ as u64,
            count_handles: 1,
            pad: 0,
        };
        unsafe {
            drm_ioctl_syncobj_reset(fd, &mut reset_arg)?;
        }
        Ok(())
    }

    fn timeline_wait(&self, point: u64, rel_timeout_ns: u64, flags: u32) -> Result<()> {
        let fd = self.physical_device.as_fd().unwrap();
        let timeout_nsec = relative_timeout_to_drm_abs_ns(rel_timeout_ns);
        let mut drm_flags =
            DRM_SYNCOBJ_WAIT_FLAGS_WAIT_ALL | DRM_SYNCOBJ_WAIT_FLAGS_WAIT_FOR_SUBMIT;
        if (flags & MagmaSemaphoreWaitFlags::WaitPending.bits()) != 0 {
            drm_flags |= DRM_SYNCOBJ_WAIT_FLAGS_WAIT_AVAILABLE;
        }
        let mut wait_arg = drm_syncobj_timeline_wait {
            handles: &self.handle as *const _ as u64,
            points: &point as *const _ as u64,
            timeout_nsec,
            count_handles: 1,
            flags: drm_flags,
            first_signaled: 0,
            pad: 0,
            deadline_nsec: 0,
        };
        loop {
            match unsafe { drm_ioctl_syncobj_timeline_wait(fd, &mut wait_arg) } {
                Ok(_) => return Ok(()),
                Err(e) if e.raw_os_error() == Some(libc::EINTR) => continue,
                Err(e) if e.raw_os_error() == Some(libc::ETIME) => return Err(Error::TimedOut),
                Err(e) => return Err(Error::PlatformError(e.into())),
            }
        }
    }

    fn wait_many(
        &self,
        semaphores: &[&Arc<dyn BackendSemaphore>],
        points: Option<&[u64]>,
        flags: u32,
        rel_timeout_ns: u64,
    ) -> Result<()> {
        if semaphores.is_empty() {
            return Ok(());
        }
        let fd = self.physical_device.as_fd().ok_or(Error::InvalidArgs)?;
        let raw_fd = fd.as_raw_fd();
        let wait_any = (flags & MagmaSemaphoreWaitFlags::WaitAny.bits()) != 0;
        let wait_pending = (flags & MagmaSemaphoreWaitFlags::WaitPending.bits()) != 0;

        let mut handles: Vec<u32> = Vec::with_capacity(semaphores.len());
        let mut wait_points: Vec<u64> = Vec::with_capacity(semaphores.len());
        let mut has_timeline = false;

        for (i, sem) in semaphores.iter().enumerate() {
            let drm_sem = sem
                .as_any()
                .and_then(|a| a.downcast_ref::<DrmSemaphore>())
                .ok_or(Error::InvalidArgs)?;
            let other_fd = drm_sem
                .physical_device
                .as_fd()
                .map(|f| f.as_raw_fd())
                .ok_or(Error::InvalidArgs)?;
            if other_fd != raw_fd {
                return Err(Error::InvalidArgs);
            }
            if drm_sem.sync_type == MagmaSyncType::Timeline {
                let pt = points.map_or(0, |pts| pts[i]);
                if pt == 0 {
                    if wait_any {
                        return Ok(());
                    }
                    continue;
                }
                has_timeline = true;
                handles.push(drm_sem.handle);
                wait_points.push(pt);
            } else {
                handles.push(drm_sem.handle);
                wait_points.push(0);
            }
        }

        if handles.is_empty() {
            return Ok(());
        }

        let timeout_nsec = relative_timeout_to_drm_abs_ns(rel_timeout_ns);
        let mut drm_flags = DRM_SYNCOBJ_WAIT_FLAGS_WAIT_FOR_SUBMIT;
        if !wait_any {
            drm_flags |= DRM_SYNCOBJ_WAIT_FLAGS_WAIT_ALL;
        }

        if wait_pending || has_timeline {
            if wait_pending {
                drm_flags |= DRM_SYNCOBJ_WAIT_FLAGS_WAIT_AVAILABLE;
            }
            let mut wait_arg = drm_syncobj_timeline_wait {
                handles: handles.as_ptr() as u64,
                points: wait_points.as_ptr() as u64,
                timeout_nsec,
                count_handles: handles.len() as u32,
                flags: drm_flags,
                first_signaled: 0,
                pad: 0,
                deadline_nsec: 0,
            };
            loop {
                match unsafe { drm_ioctl_syncobj_timeline_wait(fd, &mut wait_arg) } {
                    Ok(_) => return Ok(()),
                    Err(e) if e.raw_os_error() == Some(libc::EINTR) => continue,
                    Err(e) if e.raw_os_error() == Some(libc::ETIME) => return Err(Error::TimedOut),
                    Err(e) => return Err(Error::PlatformError(e.into())),
                }
            }
        } else {
            let mut wait_arg = drm_syncobj_wait {
                handles: handles.as_ptr() as u64,
                timeout_nsec,
                count_handles: handles.len() as u32,
                flags: drm_flags,
                first_signaled: 0,
                pad: 0,
                deadline_nsec: 0,
            };
            loop {
                match unsafe { drm_ioctl_syncobj_wait(fd, &mut wait_arg) } {
                    Ok(_) => return Ok(()),
                    Err(e) if e.raw_os_error() == Some(libc::EINTR) => continue,
                    Err(e) if e.raw_os_error() == Some(libc::ETIME) => return Err(Error::TimedOut),
                    Err(e) => return Err(Error::PlatformError(e.into())),
                }
            }
        }
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }

    fn timeline_signal(&self, point: u64) -> Result<()> {
        let fd = self.physical_device.as_fd().unwrap();
        let mut signal_arg = drm_syncobj_timeline_array {
            handles: &self.handle as *const _ as u64,
            points: &point as *const _ as u64,
            count_handles: 1,
            flags: 0,
        };
        unsafe {
            drm_ioctl_syncobj_timeline_signal(fd, &mut signal_arg)?;
        }
        Ok(())
    }

    fn timeline_query(&self) -> Result<u64> {
        let fd = self.physical_device.as_fd().unwrap();
        let mut point: u64 = 0;
        let mut query_arg = drm_syncobj_timeline_array {
            handles: &self.handle as *const _ as u64,
            points: &mut point as *mut _ as u64,
            count_handles: 1,
            flags: 0,
        };
        unsafe {
            drm_ioctl_syncobj_query(fd, &mut query_arg)?;
        }
        Ok(point)
    }

    fn export_fence(&self) -> Result<MagmaGpuHandle> {
        let fd = self.physical_device.as_fd().unwrap();
        let mut handle_arg = drm_syncobj_handle {
            handle: self.handle,
            flags: DRM_SYNCOBJ_HANDLE_TO_FD_FLAGS_EXPORT_SYNC_FILE,
            fd: -1,
            pad: 0,
        };
        unsafe {
            drm_ioctl_syncobj_handle_to_fd(fd, &mut handle_arg)?;
        }
        let descriptor = unsafe { OwnedDescriptor::from_raw_descriptor(handle_arg.fd) };
        Ok(MagmaGpuHandle {
            os_handle: descriptor,
            handle_type: MAGMA_GPU_HANDLE_TYPE_SIGNAL_SYNC_FD,
        })
    }

    fn import(&self, handle: MagmaGpuHandle) -> Result<()> {
        let fd = self.physical_device.as_fd().unwrap();
        let mut sync_handle = drm_syncobj_handle {
            handle: self.handle,
            flags: DRM_SYNCOBJ_FD_TO_HANDLE_FLAGS_IMPORT_SYNC_FILE,
            fd: handle.os_handle.as_raw_descriptor(),
            pad: 0,
        };
        unsafe {
            drm_ioctl_syncobj_fd_to_handle(fd, &mut sync_handle)?;
        }
        Ok(())
    }

    fn as_raw_handle(&self) -> Option<u32> {
        Some(self.handle)
    }
}

impl AsVirtioSemaphore for DrmSemaphore {}
impl BackendSemaphore for DrmSemaphore {}

pub fn get_drm_device_name(descriptor: &OwnedDescriptor) -> Result<String> {
    let mut version = drm_version {
        version_major: 0,
        version_minor: 0,
        version_patchlevel: 0,
        name_len: 0,
        name: null_mut(),
        date_len: 0,
        date: null_mut(),
        desc_len: 0,
        desc: null_mut(),
    };

    // SAFETY:
    // Descriptor is valid and borrowed properly..
    unsafe {
        drm_get_version(descriptor.as_fd(), &mut version)?;
    }

    // Enough bytes to hold the device name and terminating null character.
    let mut name_bytes: Vec<u8> = vec![0; (version.name_len + 1) as usize];
    let mut version = drm_version {
        version_major: 0,
        version_minor: 0,
        version_patchlevel: 0,
        name_len: name_bytes.len() as __kernel_size_t,
        name: name_bytes.as_mut_ptr() as *mut c_char,
        date_len: 0,
        date: null_mut(),
        desc_len: 0,
        desc: null_mut(),
    };

    // SAFETY:
    // No more than name_len + 1 bytes will be written to name.
    unsafe {
        drm_get_version(descriptor.as_fd(), &mut version)?;
    }

    CString::new(&name_bytes[..(version.name_len as usize)])?
        .into_string()
        .map_err(|_| Error::InvalidArgs)
}

// Copyright 2026 Google
// SPDX-License-Identifier: MIT

use std::ffi::CStr;
use std::os::fd::AsRawFd;
use std::os::fd::IntoRawFd;
use std::os::unix::io::OwnedFd;

use rustix::fs::fcntl_add_seals;
use rustix::fs::fcntl_get_seals;
use rustix::fs::fstat;
use rustix::fs::fstatfs;
use rustix::fs::ftruncate;
use rustix::fs::memfd_create;
use rustix::fs::seek;
use rustix::fs::FileType;
use rustix::fs::FsWord;
use rustix::fs::MemfdFlags;
use rustix::fs::SealFlags;
use rustix::fs::SeekFrom;

use crate::util::descriptor::AsRawDescriptor;
use crate::util::descriptor::IntoRawDescriptor;
use crate::util::Error;
use crate::util::Handle;
use crate::util::RawDescriptor;
use crate::util::Result;
use crate::util::MAGMA_GPU_HANDLE_TYPE_MEM_DMABUF;
use crate::util::MAGMA_GPU_HANDLE_TYPE_MEM_OPAQUE_FD;
use crate::util::MAGMA_GPU_HANDLE_TYPE_MEM_SHM;
use crate::util::MAGMA_MAP_ACCESS_WRITE;

// Linux kernel filesystem magic numbers (`uapi/linux/magic.h`).
const ANON_INODE_FS_MAGIC: FsWord = 0x0904_1934;
const DMA_BUF_MAGIC: FsWord = 0x444d_4142;

pub struct SharedMemory {
    fd: OwnedFd,
    size: u64,
}

impl SharedMemory {
    /// Creates a new shared memory file descriptor with zero size.
    ///
    /// If a name is given, it will appear in `/proc/self/fd/<shm fd>` for the purposes of
    /// debugging. The name does not need to be unique.
    ///
    /// The file descriptor is opened with the close on exec flag and allows memfd sealing.
    pub fn new(debug_name: &CStr, size: u64) -> Result<SharedMemory> {
        let fd = memfd_create(debug_name, MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING)?;

        ftruncate(&fd, size)?;

        Ok(SharedMemory { fd, size })
    }

    /// Gets the size in bytes of the shared memory.
    ///
    /// The size returned here does not reflect changes by other interfaces or users of the shared
    /// memory file descriptor..
    pub fn size(&self) -> u64 {
        self.size
    }
}

impl AsRawDescriptor for SharedMemory {
    fn as_raw_descriptor(&self) -> RawDescriptor {
        self.fd.as_raw_fd()
    }
}

impl IntoRawDescriptor for SharedMemory {
    fn into_raw_descriptor(self) -> RawDescriptor {
        self.fd.into_raw_fd()
    }
}

pub fn page_size() -> Result<u64> {
    // TODO: Once all platforms support it, use rustix page_size() function everywhere.
    Ok(rustix::param::page_size() as _)
}

fn validate_untrusted_shm_fd(handle: &Handle, min_size: u64, required_access: u32) -> Result<()> {
    let mut seals = fcntl_get_seals(&handle.os_handle)?;
    let need_seal = !seals.contains(SealFlags::SHRINK)
        || ((required_access & MAGMA_MAP_ACCESS_WRITE) != 0 && !seals.contains(SealFlags::SEAL));
    if need_seal {
        fcntl_add_seals(
            &handle.os_handle,
            SealFlags::SHRINK | SealFlags::GROW | SealFlags::SEAL,
        )?;
        seals = fcntl_get_seals(&handle.os_handle)?;
    }
    if !seals.contains(SealFlags::SHRINK)
        || ((required_access & MAGMA_MAP_ACCESS_WRITE) != 0 && !seals.contains(SealFlags::SEAL))
    {
        return Err(Error::WithContext(
            "shared memory handle is missing required seals",
        ));
    }

    if required_access != 0 {
        let actual_access = handle.os_handle.determine_map_access_mode()?;
        if (actual_access & required_access) != required_access {
            return Err(Error::WithContext(
                "shared memory handle does not satisfy required access mode",
            ));
        }
    }

    let st = fstat(&handle.os_handle)?;
    if st.st_size < 0 || (st.st_size as u64) < min_size {
        return Err(Error::WithContext(
            "shared memory handle is smaller than required size",
        ));
    }

    Ok(())
}

fn validate_untrusted_dmabuf_fd(handle: &Handle, min_size: u64) -> Result<()> {
    let fs_stat = fstatfs(&handle.os_handle)?;
    if fs_stat.f_type != DMA_BUF_MAGIC {
        return Err(Error::WithContext(
            "dmabuf handle is not backed by a kernel dma-buf",
        ));
    }

    let size = seek(&handle.os_handle, SeekFrom::End(0))?;
    let _ = seek(&handle.os_handle, SeekFrom::Start(0));
    if size < min_size {
        return Err(Error::WithContext(
            "dmabuf handle is smaller than required size",
        ));
    }

    Ok(())
}

fn validate_untrusted_opaque_fd(
    handle: &Handle,
    min_size: u64,
    required_access: u32,
) -> Result<()> {
    let fs_stat = fstatfs(&handle.os_handle)?;
    if fs_stat.f_type == DMA_BUF_MAGIC {
        return validate_untrusted_dmabuf_fd(handle, min_size);
    }
    if fcntl_get_seals(&handle.os_handle).is_ok() {
        return validate_untrusted_shm_fd(handle, min_size, required_access);
    }
    let st = fstat(&handle.os_handle)?;
    if fs_stat.f_type == ANON_INODE_FS_MAGIC
        || FileType::from_raw_mode(st.st_mode) == FileType::CharacterDevice
    {
        return Ok(());
    }
    Err(Error::WithContext(
        "opaque fd handle has unexpected kernel descriptor type",
    ))
}

pub fn validate_untrusted_handle(
    handle: &mut Handle,
    min_size: u64,
    required_access: u32,
) -> Result<()> {
    match handle.handle_type {
        MAGMA_GPU_HANDLE_TYPE_MEM_SHM => {
            validate_untrusted_shm_fd(handle, min_size, required_access)
        }
        MAGMA_GPU_HANDLE_TYPE_MEM_DMABUF => validate_untrusted_dmabuf_fd(handle, min_size),
        MAGMA_GPU_HANDLE_TYPE_MEM_OPAQUE_FD => {
            validate_untrusted_opaque_fd(handle, min_size, required_access)
        }
        _ => Err(Error::InvalidMagmaHandle),
    }
}

// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::fs::File;
use std::fs::OpenOptions;
use std::os::fd::AsFd;
use std::os::fd::BorrowedFd;

use crate::ioctl_readwrite;
use crate::ioctl_write_ptr;
use crate::magma::error::Result;
use crate::util::round_up_to_page_size;
use crate::util::FromRawDescriptor;
use crate::util::OwnedDescriptor;

const DMA_HEAP_SYSTEM_PATH: &str = "/dev/dma_heap/system";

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

ioctl_readwrite!(
    dma_heap_ioctl_alloc,
    b'H' as u32,
    0x00,
    dma_heap_allocation_data
);

ioctl_write_ptr!(dma_buf_ioctl_sync, b'b' as u32, 0x00, dma_buf_sync);

#[derive(Debug)]
pub struct DmaHeap {
    file: File,
}

impl DmaHeap {
    pub fn open() -> Result<Self> {
        let file = OpenOptions::new().read(true).open(DMA_HEAP_SYSTEM_PATH)?;
        Ok(Self { file })
    }

    pub fn alloc(&self, size: u64) -> Result<OwnedDescriptor> {
        let aligned_size = round_up_to_page_size(size.max(1))?;
        let mut data = dma_heap_allocation_data {
            len: aligned_size,
            fd: 0,
            fd_flags: (libc::O_RDWR | libc::O_CLOEXEC) as u32,
            heap_flags: 0,
        };
        // SAFETY: `self.file` is a valid /dev/dma_heap/system fd and `data` is properly initialized.
        unsafe {
            dma_heap_ioctl_alloc(self.file.as_fd(), &mut data)?;
            Ok(OwnedDescriptor::from_raw_descriptor(data.fd as i32))
        }
    }
}

pub fn dmabuf_flush(fd: BorrowedFd<'_>) {
    let start = dma_buf_sync {
        flags: DMA_BUF_SYNC_START | DMA_BUF_SYNC_WRITE,
    };
    let end = dma_buf_sync {
        flags: DMA_BUF_SYNC_END | DMA_BUF_SYNC_WRITE,
    };
    // SAFETY: `fd` is a valid dma-buf fd.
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
    // SAFETY: `fd` is a valid dma-buf fd.
    unsafe {
        let _ = dma_buf_ioctl_sync(fd, &start);
        let _ = dma_buf_ioctl_sync(fd, &end);
    }
}

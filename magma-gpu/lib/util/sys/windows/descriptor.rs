// Copyright 2026 Google
// SPDX-License-Identifier: MIT

use std::fs::File;
use std::io::Error;
use std::io::ErrorKind;
use std::io::Result;
use std::os::windows::io::AsRawHandle;
use std::os::windows::io::FromRawHandle;
use std::os::windows::io::IntoRawHandle;
use std::os::windows::io::OwnedHandle;
use std::os::windows::io::RawHandle;
use std::os::windows::raw::HANDLE;

use crate::util::descriptor::AsRawDescriptor;
use crate::util::descriptor::FromRawDescriptor;
use crate::util::descriptor::IntoRawDescriptor;
use crate::util::DescriptorType;

pub type RawDescriptor = RawHandle;
// Same as winapi::um::handleapi::INVALID_HANDLE_VALUE, but avoids compile issues.
pub const DEFAULT_RAW_DESCRIPTOR: RawDescriptor = -1isize as HANDLE;

#[derive(Debug)]
pub struct OwnedDescriptor {
    owned: OwnedHandle,
}

impl OwnedDescriptor {
    /// Validates and adopts an inherited descriptor passed from a parent process.
    ///
    /// # Safety
    ///
    /// Caller must ensure exclusive ownership was transferred and nothing else
    /// in this process aliases or closes `raw`.
    pub unsafe fn try_from_inherited(raw: i64) -> Result<OwnedDescriptor> {
        let raw_isize = isize::try_from(raw).map_err(|_| Error::from(ErrorKind::InvalidInput))?;
        if raw_isize <= 0 {
            return Err(Error::from(ErrorKind::InvalidInput));
        }
        // SAFETY: `raw_isize > 0`, so it is neither null nor `INVALID_HANDLE_VALUE`
        // (`-1`). By `try_from_inherited`'s `# Safety` contract, the caller
        // transferred exclusive ownership of a valid inherited handle with no
        // aliases in this process.
        let owned = unsafe { OwnedHandle::from_raw_handle(raw_isize as RawHandle) };
        Ok(OwnedDescriptor { owned })
    }

    pub fn set_cloexec(&self, _cloexec: bool) -> Result<()> {
        Err(Error::from(ErrorKind::Unsupported))
    }

    pub fn try_clone(&self) -> Result<OwnedDescriptor> {
        let clone = self.owned.try_clone()?;
        Ok(OwnedDescriptor { owned: clone })
    }

    pub fn determine_type(&self) -> Result<DescriptorType> {
        Err(Error::from(ErrorKind::Unsupported))
    }

    pub fn determine_map_access_mode(&self) -> Result<u32> {
        Err(Error::from(ErrorKind::Unsupported))
    }
}

impl AsRawDescriptor for OwnedDescriptor {
    fn as_raw_descriptor(&self) -> RawDescriptor {
        self.owned.as_raw_handle()
    }
}

impl FromRawDescriptor for OwnedDescriptor {
    // SAFETY: It is caller's responsibility to ensure that the descriptor is valid.
    unsafe fn from_raw_descriptor(descriptor: RawDescriptor) -> Self {
        OwnedDescriptor {
            owned: OwnedHandle::from_raw_handle(descriptor),
        }
    }
}

impl IntoRawDescriptor for OwnedDescriptor {
    fn into_raw_descriptor(self) -> RawDescriptor {
        self.owned.into_raw_handle()
    }
}

impl IntoRawDescriptor for File {
    fn into_raw_descriptor(self) -> RawDescriptor {
        self.into_raw_handle()
    }
}

impl From<File> for OwnedDescriptor {
    fn from(f: File) -> OwnedDescriptor {
        OwnedDescriptor { owned: f.into() }
    }
}

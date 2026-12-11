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

pub const MAGMA_ADRENO_QUERY_DEVICE_INFO: u64 = 0x0000541300000001;

#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaAdrenoDeviceInfo {
    pub chip_id: u64,
    pub gmem_size: u64,
    pub gmem_base: u64,
    pub uche_trap_base: u64,
    pub gpu_id: u32,
    pub highest_bank_bit: u32,
    pub ubwc_swizzle: u32,
    pub macrotile_mode: u32,
    pub raytracing: u32,
    pub flags: u32,
}

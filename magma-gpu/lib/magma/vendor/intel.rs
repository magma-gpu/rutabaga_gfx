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

pub const MAGMA_INTEL_QUERY_DEVICE_INFO: u64 = 0x0000808600000001;
pub const MAGMA_INTEL_QUERY_HWCONFIG: u64 = 0x0000808600000002;

#[derive(
    Copy, Clone, Default, Debug, PartialEq, Eq, IntoBytes, FromBytes, Immutable, KnownLayout,
)]
#[repr(transparent)]
pub struct MagmaIntelConfigFlag(u32);
bitflags! {
    impl MagmaIntelConfigFlag: u32 {
        const HasVram = 1;
        const HasLowLatency = 2;
        const HasCpuAddrMirror = 4;
        const HasNoCompressionHint = 8;
        const HasStateCachePerfFix = 16;
        const HasPurgingSupport = 32;
    }
}

#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaIntelDeviceInfo {
    pub l3_banks: u32,
    pub geo_dss_num_bytes: u32,
    pub geo_dss_mask: u64,
    pub eu_per_dss_mask: u64,
    pub ip_ver_major: u32,
    pub ip_ver_minor: u32,
    pub ip_ver_rev: u32,
    pub config_flags: MagmaIntelConfigFlag,
}

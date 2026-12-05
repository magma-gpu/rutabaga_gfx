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

pub const MAGMA_AMDGPU_QUERY_DEVICE_INFO: u64 = 0x0000100200000001;

#[derive(Debug, Default, Clone, Copy, TryFromBytes, IntoBytes, Immutable)]
#[repr(C)]
pub struct MagmaAmdgpuDeviceInfo {
    pub max_engine_clock: u64,
    pub max_memory_clock: u64,
    pub ids_flags: u64,
    pub chip_rev: u32,
    pub external_rev: u32,
    pub family: u32,
    pub num_shader_engines: u32,
    pub num_shader_arrays_per_engine: u32,
    pub cu_active_number: u32,
    pub enabled_rb_pipes_mask: u32,
    pub num_rb_pipes: u32,
    pub vram_type: u32,
    pub vram_bit_width: u32,
    pub wave_front_size: u32,
    pub num_shader_visible_vgprs: u32,
    pub num_cu_per_sh: u32,
    pub num_tcc_blocks: u32,
}

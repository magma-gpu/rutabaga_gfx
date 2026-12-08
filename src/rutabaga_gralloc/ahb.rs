// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

//! Implements graphics buffer allocation using Android `AHardwareBuffer`.

#![cfg(target_os = "android")]

use std::io::Error;
use std::os::fd::IntoRawFd;

use magma_gpu::util::AsRawDescriptor;
use magma_gpu::util::Error as MagmaGpuError;
use magma_gpu::util::FromRawDescriptor;
use magma_gpu::util::OwnedDescriptor;
use nativewindow::AHardwareBuffer_Format;
use nativewindow::AHardwareBuffer_UsageFlags;
use nativewindow::AhbInfo as NativeAhbInfo;
use nativewindow::HardwareBuffer;
use nativewindow::HardwareBufferDescription;

use crate::handle::AhbInfo;
use crate::handle::RutabagaHandle;
use crate::rutabaga_gralloc::formats::DRM_FORMAT_MOD_LINEAR;
use crate::rutabaga_gralloc::formats::DRM_FORMAT_MOD_QCOM_COMPRESSED;
use crate::rutabaga_gralloc::formats::DRM_FORMAT_R8;
use crate::rutabaga_gralloc::gralloc::Gralloc;
use crate::rutabaga_gralloc::gralloc::ImageAllocationInfo;
use crate::rutabaga_gralloc::gralloc::ImageMemoryRequirements;
use crate::rutabaga_gralloc::gralloc::RutabagaGrallocFlags;
use crate::rutabaga_gralloc::gralloc::RUTABAGA_GRALLOC_USE_LINEAR;
use crate::rutabaga_gralloc::gralloc::RUTABAGA_GRALLOC_USE_PROTECTED;
use crate::rutabaga_gralloc::gralloc::RUTABAGA_GRALLOC_USE_RENDERING;
use crate::rutabaga_gralloc::gralloc::RUTABAGA_GRALLOC_USE_SCANOUT;
use crate::rutabaga_gralloc::gralloc::RUTABAGA_GRALLOC_USE_SW_READ_OFTEN;
use crate::rutabaga_gralloc::gralloc::RUTABAGA_GRALLOC_USE_SW_WRITE_OFTEN;
use crate::rutabaga_gralloc::gralloc::RUTABAGA_GRALLOC_USE_TEXTURING;
use crate::rutabaga_utils::RutabagaError;
use crate::rutabaga_utils::RutabagaResult;
use crate::rutabaga_utils::RUTABAGA_MAP_CACHE_CACHED;
use crate::rutabaga_utils::RUTABAGA_MAP_CACHE_WC;

// Qualcomm private_handle_t magic and UBWC flag, matching Mesa's
// src/util/u_gralloc/u_gralloc_fallback.c
const QCOM_HANDLE_MAGIC: u32 = u32::from_be_bytes(*b"gmsm");
const QCOM_PRIV_FLAGS_UBWC_ALIGNED: u32 = 0x0800_0000;

// See AOSP platform/external/minigbm/cros_gralloc/cros_gralloc_handle.h.
//   0..5:   fds[5] (DRV_MAX_FDS = 4 planes + 1 reserved region)
//   5..9:   strides[4]
//   9..13:  offsets[4]
//   13..17: sizes[4]
//   17..22: id, width, height, format, tiling
//   22..24: format_modifier (u64 split into lo, hi)
//   24..26: use_flags (u64)
//   26:     magic (0xabcd_dcba)
//   27..31: pixel_stride, droid_format, usage fields
//   31:     num_planes
//   32..36: reserved_region_size (u64), total_size (u64)
const CROS_GRALLOC_MAGIC: u32 = 0xabcd_dcba;
const CROS_GRALLOC_MAX_FDS: usize = 5;
const CROS_GRALLOC_STRIDES_WORD: usize = 5;
const CROS_GRALLOC_OFFSETS_WORD: usize = 9;
const CROS_GRALLOC_MODIFIER_LO_WORD: usize = 22;
const CROS_GRALLOC_MODIFIER_HI_WORD: usize = 23;
const CROS_GRALLOC_MAGIC_WORD: usize = 26;
const CROS_GRALLOC_NUM_PLANES_WORD: usize = 31;
const CROS_GRALLOC_HANDLE_WORDS: usize = 36;

fn rutabaga_gralloc_flags_to_ahb_usage(
    flags: RutabagaGrallocFlags,
    ahb_format: AHardwareBuffer_Format::Type,
) -> AHardwareBuffer_UsageFlags {
    let mut usage = AHardwareBuffer_UsageFlags(0);

    if flags.0 & RUTABAGA_GRALLOC_USE_PROTECTED != 0 {
        usage |= AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_PROTECTED_CONTENT;
    } else {
        if flags.0 & RUTABAGA_GRALLOC_USE_SW_READ_OFTEN != 0 {
            usage |= AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_CPU_READ_OFTEN;
        }
        if flags.0 & RUTABAGA_GRALLOC_USE_SW_WRITE_OFTEN != 0 {
            usage |= AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN;
        } else if flags.0 & RUTABAGA_GRALLOC_USE_LINEAR != 0 {
            // Force linear allocation on Android gralloc implementations (matching Mesa vk_android).
            usage |= AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_CPU_WRITE_RARELY;
        }
    }

    if ahb_format == AHardwareBuffer_Format::AHARDWAREBUFFER_FORMAT_BLOB {
        usage |= AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_GPU_DATA_BUFFER;
        return usage;
    }

    if flags.0 & RUTABAGA_GRALLOC_USE_SCANOUT != 0 {
        usage |= AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_COMPOSER_OVERLAY
            | AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE;
    }
    if flags.0 & RUTABAGA_GRALLOC_USE_RENDERING != 0 {
        usage |= AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_GPU_FRAMEBUFFER;
    }
    if flags.0 & RUTABAGA_GRALLOC_USE_TEXTURING != 0 {
        usage |= AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE;
    }

    let gpu_mask = AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE
        | AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_GPU_FRAMEBUFFER
        | AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_COMPOSER_OVERLAY;
    if (usage & gpu_mask).0 == 0 {
        usage |= AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE;
    }

    usage
}

// Inspect vendor-specific native_handle_t payloads when Android's AHardwareBuffer
// API does not expose the DRM modifier directly:
fn inspect_vendor_layout(handle_ints: &[u32], num_fds: usize, reqs: &mut ImageMemoryRequirements) {
    if handle_ints.len() >= 2 && handle_ints[0] == QCOM_HANDLE_MAGIC {
        reqs.modifier = if (handle_ints[1] & QCOM_PRIV_FLAGS_UBWC_ALIGNED) != 0 {
            DRM_FORMAT_MOD_QCOM_COMPRESSED
        } else {
            DRM_FORMAT_MOD_LINEAR
        };
        return;
    }

    if num_fds <= CROS_GRALLOC_MAX_FDS
        && num_fds + handle_ints.len() == CROS_GRALLOC_HANDLE_WORDS
        && handle_ints[CROS_GRALLOC_MAGIC_WORD - num_fds] == CROS_GRALLOC_MAGIC
    {
        let mod_lo = handle_ints[CROS_GRALLOC_MODIFIER_LO_WORD - num_fds] as u64;
        let mod_hi = handle_ints[CROS_GRALLOC_MODIFIER_HI_WORD - num_fds] as u64;
        reqs.modifier = mod_lo | (mod_hi << 32);

        let num_planes = (handle_ints[CROS_GRALLOC_NUM_PLANES_WORD - num_fds] as usize).min(4);
        for plane in 0..num_planes {
            let stride = handle_ints[CROS_GRALLOC_STRIDES_WORD + plane - num_fds];
            if stride != 0 {
                reqs.strides[plane] = stride;
            }
            reqs.offsets[plane] = handle_ints[CROS_GRALLOC_OFFSETS_WORD + plane - num_fds];
        }
    }
}

/// A gralloc implementation backed by Android AHardwareBuffer.
pub struct AhbGralloc {
    last_buffer: Option<(ImageAllocationInfo, AhbInfo)>,
}

impl AhbGralloc {
    pub fn init() -> RutabagaResult<Box<dyn Gralloc>> {
        Ok(Box::new(AhbGralloc { last_buffer: None }))
    }

    fn alloc_ahb(
        &self,
        info: ImageAllocationInfo,
    ) -> RutabagaResult<(ImageMemoryRequirements, AhbInfo)> {
        if info.width == 0 || info.height == 0 {
            return Err(RutabagaError::InvalidGrallocDimensions);
        }

        let layout = info.drm_format.planar_layout()?;
        let bpp = layout.bytes_per_pixel[0];
        let ahb_format = if info.height == 1 && info.drm_format.to_bytes() == DRM_FORMAT_R8 {
            AHardwareBuffer_Format::AHARDWAREBUFFER_FORMAT_BLOB
        } else {
            info.drm_format.ahb_format()?
        };
        let usage = rutabaga_gralloc_flags_to_ahb_usage(info.flags, ahb_format);

        let desc = HardwareBufferDescription::new(info.width, info.height, 1, ahb_format, usage, 0);

        let hw_buffer = HardwareBuffer::new(&desc).ok_or(MagmaGpuError::Unsupported)?;
        let actual_desc = hw_buffer.description();

        let native_handle = hw_buffer
            .cloned_native_handle()
            .ok_or(MagmaGpuError::InvalidMagmaHandle)?;
        let handle_ints: Vec<u32> = native_handle.ints().iter().map(|&v| v as u32).collect();
        let num_fds = native_handle.fds().len();
        drop(native_handle);

        let native_info =
            NativeAhbInfo::try_from(hw_buffer).map_err(|_| MagmaGpuError::Unsupported)?;

        let fds: Vec<OwnedDescriptor> = native_info
            .fds
            .into_iter()
            .map(|fd| {
                // SAFETY: Each `OwnedFd` in `native_info.fds` is valid and uniquely owned.
                unsafe { OwnedDescriptor::from_raw_descriptor(fd.into_raw_fd()) }
            })
            .collect();

        if fds.is_empty() {
            return Err(MagmaGpuError::InvalidMagmaHandle.into());
        }

        let raw_fd = fds[0].as_raw_descriptor();
        // SAFETY: `raw_fd` is an open file descriptor owned by `fds[0]`.
        let end = unsafe { libc::lseek(raw_fd, 0, libc::SEEK_END) };
        if end < 0 {
            return Err(MagmaGpuError::IoError(Error::last_os_error()).into());
        }
        // SAFETY: Reset offset on the open dma-buf fd.
        unsafe {
            libc::lseek(raw_fd, 0, libc::SEEK_SET);
        }

        let stride_bytes =
            actual_desc
                .stride()
                .checked_mul(bpp)
                .ok_or(RutabagaError::CheckedArithmetic {
                    field1: ("stride", actual_desc.stride() as usize),
                    field2: ("bpp", bpp as usize),
                    op: "*",
                })?;

        let cpu_mask = AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_CPU_READ_MASK
            | AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_CPU_WRITE_MASK;
        let map_info = if (usage & cpu_mask).0 != 0 {
            RUTABAGA_MAP_CACHE_CACHED
        } else {
            RUTABAGA_MAP_CACHE_WC
        };

        let mut reqs = ImageMemoryRequirements {
            info,
            map_info,
            strides: [stride_bytes, 0, 0, 0],
            offsets: [0; 4],
            modifier: DRM_FORMAT_MOD_LINEAR,
            size: end as u64,
            vulkan_info: None,
        };

        inspect_vendor_layout(&handle_ints, num_fds, &mut reqs);

        let ahb_info = AhbInfo {
            fds,
            metadata: native_info.data,
        };

        Ok((reqs, ahb_info))
    }
}

impl Gralloc for AhbGralloc {
    fn supports_external_gpu_memory(&self) -> bool {
        true
    }

    fn supports_dmabuf(&self) -> bool {
        true
    }

    fn get_image_memory_requirements(
        &mut self,
        info: ImageAllocationInfo,
    ) -> RutabagaResult<ImageMemoryRequirements> {
        let (reqs, ahb_info) = self.alloc_ahb(info)?;
        self.last_buffer = Some((info, ahb_info));
        Ok(reqs)
    }

    fn allocate_memory(&mut self, reqs: ImageMemoryRequirements) -> RutabagaResult<RutabagaHandle> {
        if let Some((cached_info, ahb_info)) = self.last_buffer.take() {
            if cached_info == reqs.info {
                return Ok(RutabagaHandle::AhbInfo(ahb_info));
            }
        }

        let (_, ahb_info) = self.alloc_ahb(reqs.info)?;
        Ok(RutabagaHandle::AhbInfo(ahb_info))
    }

    fn allocate_image(
        &mut self,
        info: ImageAllocationInfo,
    ) -> RutabagaResult<(ImageMemoryRequirements, RutabagaHandle)> {
        let (reqs, ahb_info) = self.alloc_ahb(info)?;
        Ok((reqs, RutabagaHandle::AhbInfo(ahb_info)))
    }
}

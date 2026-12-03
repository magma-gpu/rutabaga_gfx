// Copyright 2018 The ChromiumOS Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! A crate for handling 2D and 3D virtio-gpu hypercalls, along with graphics
//! swapchain allocation and mapping.

mod context_common;
mod cross_domain;
mod generated;
mod gfxstream;
mod handle;
#[cfg(feature = "magma")]
mod magma;
#[macro_use]
mod macros;
mod remote;
#[cfg(any(feature = "gfxstream", feature = "virgl_renderer"))]
mod renderer_utils;
mod resource;
mod rutabaga_2d;
mod rutabaga_core;
mod rutabaga_gralloc;
mod rutabaga_utils;
mod snapshot;
mod virgl_renderer;

pub use magma_gpu::util::AsRawDescriptor as RutabagaAsRawDescriptor;
pub use magma_gpu::util::Error::Unsupported as RutabagaUnsupported;
pub use magma_gpu::util::FromRawDescriptor as RutabagaFromRawDescriptor;
pub use magma_gpu::util::Handle as RutabagaMagmaHandle;
pub use magma_gpu::util::IntoRawDescriptor as RutabagaIntoRawDescriptor;
pub use magma_gpu::util::MappedRegion as RutabagaMappedRegion;
pub use magma_gpu::util::OwnedDescriptor as RutabagaDescriptor;
pub use magma_gpu::util::RawDescriptor as RutabagaRawDescriptor;
pub use magma_gpu::util::MAGMA_GPU_HANDLE_TYPE_MEM_DMABUF as RUTABAGA_HANDLE_TYPE_MEM_DMABUF;
pub use magma_gpu::util::MAGMA_GPU_HANDLE_TYPE_MEM_OPAQUE_FD as RUTABAGA_HANDLE_TYPE_MEM_OPAQUE_FD;
pub use magma_gpu::util::MAGMA_GPU_HANDLE_TYPE_MEM_SHM as RUTABAGA_HANDLE_TYPE_MEM_SHM;

pub use crate::cross_domain::CrossDomainSendAhb;
pub use crate::cross_domain::CROSS_DOMAIN_WAYLAND_SEND_AHB;
pub use crate::handle::AhbInfo;
pub use crate::handle::RutabagaHandle;
pub use crate::rutabaga_core::calculate_capset_mask;
pub use crate::rutabaga_core::calculate_capset_names;
pub use crate::rutabaga_core::Rutabaga;
pub use crate::rutabaga_core::RutabagaBuilder;
pub use crate::rutabaga_core::VirtioFsLookup;
pub use crate::rutabaga_gralloc::DrmFormat;
pub use crate::rutabaga_gralloc::ImageAllocationInfo;
pub use crate::rutabaga_gralloc::ImageMemoryRequirements;
pub use crate::rutabaga_gralloc::RutabagaGralloc;
pub use crate::rutabaga_gralloc::RutabagaGrallocBackendFlags;
pub use crate::rutabaga_gralloc::RutabagaGrallocFlags;
pub use crate::rutabaga_utils::*;

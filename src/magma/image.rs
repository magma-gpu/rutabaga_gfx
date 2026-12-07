// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use crate::magma::device_state::GrallocBufferInfo;
use crate::magma::device_state::HostBuffer;
use crate::magma::device_state::MagmaDeviceState;
use crate::rutabaga_gralloc::DrmFormat;
use crate::rutabaga_gralloc::ImageAllocationInfo;
use crate::rutabaga_gralloc::RutabagaGrallocFlags;
use crate::rutabaga_utils::RutabagaError;
use crate::rutabaga_utils::RutabagaResult;
use crate::rutabaga_utils::RUTABAGA_MAP_CACHE_CACHED;
use crate::rutabaga_utils::RUTABAGA_MAP_CACHE_MASK;
use crate::rutabaga_utils::RUTABAGA_MAP_CACHE_WC;
use magma_gpu::magma::decoder::decode_extensible_struct;
use magma_gpu::magma::protocol::DeviceCreateBuffer;
use magma_gpu::magma::protocol::MagmaBufferFlag;
use magma_gpu::magma::protocol::MagmaCacheMode;
use magma_gpu::magma::protocol::MagmaCreateBufferInfo;
use magma_gpu::magma::protocol::MagmaExtensibleStruct;
use magma_gpu::magma::protocol::MagmaImageCreateInfo;
use magma_gpu::magma::protocol::MagmaImageProperties;
use magma_gpu::magma::protocol::MagmaImageUsageFlags;
use magma_gpu::magma::protocol::MagmaStatus;
use magma_gpu::magma::protocol::MagmaStructureTypeHeader;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_CREATE_BUFFER_INFO;
use magma_gpu::magma::protocol::MAGMA_STRUCTURE_TYPE_IMAGE_PROPERTIES;
use magma_gpu::magma::MagmaImportBufferInfo;
use magma_gpu::util::Reader;

pub fn decode_create_buffer_extensions(
    reader: &mut Reader,
    mut next_ptr: u64,
) -> RutabagaResult<Option<MagmaImageCreateInfo>> {
    let mut image = None;
    while next_ptr != 0 {
        match decode_extensible_struct(reader) {
            Some(MagmaExtensibleStruct::ImageCreateInfo(mut info)) => {
                next_ptr = info.header.p_next;
                info.header.p_next = 0;
                image = Some(info);
            }
            _ => return Err(RutabagaError::InvalidCommandBuffer),
        }
    }
    Ok(image)
}

fn image_usage_to_gralloc_flags(
    usage: MagmaImageUsageFlags,
    buffer_flags: MagmaBufferFlag,
) -> RutabagaGrallocFlags {
    RutabagaGrallocFlags::empty()
        .use_scanout(buffer_flags.contains(MagmaBufferFlag::Scanout))
        .use_rendering(usage.contains(MagmaImageUsageFlags::Render))
        .use_texturing(usage.contains(MagmaImageUsageFlags::Sampled))
        .use_linear(usage.contains(MagmaImageUsageFlags::Linear))
        .use_sw_read(usage.contains(MagmaImageUsageFlags::CpuRead))
        .use_sw_write(usage.contains(MagmaImageUsageFlags::CpuWrite))
        .use_protected(buffer_flags.contains(MagmaBufferFlag::Protected))
}

pub fn create_image_buffer(
    state: &MagmaDeviceState,
    cmd: &DeviceCreateBuffer,
    image: MagmaImageCreateInfo,
) -> Result<HostBuffer, MagmaStatus> {
    let dev = state.get_device().ok_or(MagmaStatus::InvalidArgs)?;
    let gralloc = state.gralloc.as_ref().ok_or(MagmaStatus::Unimplemented)?;

    let alloc_info = ImageAllocationInfo {
        width: image.width,
        height: image.height,
        drm_format: DrmFormat(image.drm_format),
        flags: image_usage_to_gralloc_flags(image.usage, cmd.info.flags),
    };

    let (reqs, rutabaga_handle) = gralloc
        .lock()
        .unwrap()
        .allocate_image(alloc_info)
        .map_err(|_| MagmaStatus::InternalError)?;

    let dmabuf_handle = rutabaga_handle
        .try_clone_magma_handle()
        .map_err(|_| MagmaStatus::InternalError)?;

    let cache_mode = match reqs.map_info & RUTABAGA_MAP_CACHE_MASK {
        RUTABAGA_MAP_CACHE_CACHED if dev.supports_cache_mode(MagmaCacheMode::WriteBackCoherent) => {
            MagmaCacheMode::WriteBackCoherent
        }
        RUTABAGA_MAP_CACHE_CACHED => MagmaCacheMode::WriteBack,
        RUTABAGA_MAP_CACHE_WC if dev.supports_cache_mode(MagmaCacheMode::WriteCombining) => {
            MagmaCacheMode::WriteCombining
        }
        _ => MagmaCacheMode::empty(),
    };

    let import_create_info = MagmaCreateBufferInfo {
        header: MagmaStructureTypeHeader {
            stype: MAGMA_STRUCTURE_TYPE_CREATE_BUFFER_INFO,
            size: std::mem::size_of::<MagmaCreateBufferInfo>() as u32,
            p_next: 0,
        },
        size: reqs.size,
        alignment: cmd.info.alignment,
        heap_mask: 0,
        cache_mode,
        flags: cmd.info.flags | MagmaBufferFlag::External,
        vendor_flags: cmd.info.vendor_flags,
        _padding: 0,
    };

    let buffer = dev
        .import(MagmaImportBufferInfo {
            handle: dmabuf_handle,
            create_info: import_create_info,
        })
        .map_err(MagmaStatus::from)?;

    let num_planes = reqs.strides.iter().take_while(|&&s| s != 0).count() as u32;

    let image_props = MagmaImageProperties {
        header: MagmaStructureTypeHeader {
            stype: MAGMA_STRUCTURE_TYPE_IMAGE_PROPERTIES,
            size: std::mem::size_of::<MagmaImageProperties>() as u32,
            p_next: 0,
        },
        modifier: reqs.modifier,
        num_planes,
        strides: reqs.strides,
        offsets: reqs.offsets,
        _padding: 0,
    };

    Ok(HostBuffer {
        buffer,
        gralloc: Some(Box::new(GrallocBufferInfo {
            handle: rutabaga_handle,
            image_properties: image_props,
        })),
    })
}

// Copyright 2026 The ChromiumOS Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use std::cmp::max;
use std::cmp::min;
use std::cmp::Ordering;
use std::io::IoSlice;
use std::io::IoSliceMut;
use std::sync::Arc;

use magma_gpu::util::Error as MagmaGpuError;
use magma_gpu::util::MemoryMapping;
use serde::Deserialize;
use serde::Serialize;

use crate::handle::RutabagaHandle;
use crate::rutabaga_utils::Resource3DInfo;
use crate::rutabaga_utils::ResourceCreate3D;
use crate::rutabaga_utils::RutabagaComponentType;
use crate::rutabaga_utils::RutabagaError;
use crate::rutabaga_utils::RutabagaIovec;
use crate::rutabaga_utils::RutabagaResult;
use crate::rutabaga_utils::Transfer3D;
use crate::rutabaga_utils::VulkanInfo;
use crate::rutabaga_utils::RUTABAGA_BLOB_MEM_GUEST;

/// Information required for 2D functionality.
#[derive(Clone, Deserialize, Serialize)]
pub struct Rutabaga2DInfo {
    pub width: u32,
    pub height: u32,
    pub host_mem: Option<Vec<u8>>,
    pub scanout_stride: Option<u32>,
}

impl Rutabaga2DInfo {
    fn new_host_mem(width: u32, height: u32) -> RutabagaResult<Vec<u8>> {
        // All virtio formats are 4 bytes per pixel.
        let size = width
            .checked_mul(4)
            .and_then(|stride| stride.checked_mul(height))
            .and_then(|size| usize::try_from(size).ok())
            .ok_or(RutabagaError::Invalid2DInfo)?;
        Ok(vec![0; size])
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Rutabaga2DSnapshot {
    pub(crate) width: u32,
    pub(crate) height: u32,
    #[serde(default)]
    pub(crate) scanout_stride: Option<u32>,
}

impl Rutabaga2DSnapshot {
    fn restore(self, blob: bool, blob_mem: u32) -> RutabagaResult<Rutabaga2DInfo> {
        let host_mem = if blob {
            if blob_mem != RUTABAGA_BLOB_MEM_GUEST {
                return Err(RutabagaError::Invalid2DInfo);
            }
            None
        } else {
            Some(Rutabaga2DInfo::new_host_mem(self.width, self.height)?)
        };
        Ok(Rutabaga2DInfo {
            width: self.width,
            height: self.height,
            host_mem,
            scanout_stride: self.scanout_stride,
        })
    }
}

/// A Rutabaga resource, supporting 2D and 3D rutabaga features.  Assumes a single-threaded library.
pub struct RutabagaResource {
    pub resource_id: u32,
    pub handle: Option<Arc<RutabagaHandle>>,
    pub blob: bool,
    pub blob_mem: u32,
    pub blob_flags: u32,
    pub map_info: Option<u32>,
    pub info_2d: Option<Rutabaga2DInfo>,
    pub info_3d: Option<Resource3DInfo>,
    pub vulkan_info: Option<VulkanInfo>,
    pub backing_iovecs: Option<Vec<RutabagaIovec>>,
    /// Bitmask of components that have already imported this resource
    pub component_mask: u8,
    pub size: u64,
    pub mapping: Option<Arc<MemoryMapping>>,
}

/// The preserved fields of `RutabagaResource` that are saved and loaded across snapshot and
/// restore.
#[derive(Deserialize, Serialize)]
pub(crate) struct RutabagaResourceSnapshot {
    pub(crate) resource_id: u32,
    pub(crate) blob: bool,
    pub(crate) blob_mem: u32,
    pub(crate) blob_flags: u32,
    pub(crate) map_info: Option<u32>,
    pub(crate) info_2d: Option<Rutabaga2DSnapshot>,
    pub(crate) info_3d: Option<Resource3DInfo>,
    pub(crate) vulkan_info: Option<VulkanInfo>,
    pub(crate) component_mask: u8,
    pub(crate) size: u64,
}

impl TryFrom<&RutabagaResource> for RutabagaResourceSnapshot {
    type Error = RutabagaError;
    fn try_from(resource: &RutabagaResource) -> Result<Self, Self::Error> {
        Ok(RutabagaResourceSnapshot {
            resource_id: resource.resource_id,
            blob: resource.blob,
            blob_mem: resource.blob_mem,
            blob_flags: resource.blob_flags,
            map_info: resource.map_info,
            info_2d: resource.info_2d.as_ref().map(|info| Rutabaga2DSnapshot {
                width: info.width,
                height: info.height,
                scanout_stride: info.scanout_stride,
            }),
            info_3d: resource.info_3d,
            vulkan_info: resource.vulkan_info,
            size: resource.size,
            component_mask: resource.component_mask,
        })
    }
}

impl TryFrom<RutabagaResourceSnapshot> for RutabagaResource {
    type Error = RutabagaError;
    fn try_from(snapshot: RutabagaResourceSnapshot) -> Result<Self, Self::Error> {
        let info_2d = snapshot
            .info_2d
            .map(|info| info.restore(snapshot.blob, snapshot.blob_mem))
            .transpose()?;

        Ok(RutabagaResource {
            resource_id: snapshot.resource_id,
            handle: None,
            blob: snapshot.blob,
            blob_mem: snapshot.blob_mem,
            blob_flags: snapshot.blob_flags,
            map_info: snapshot.map_info,
            info_2d,
            info_3d: snapshot.info_3d,
            vulkan_info: snapshot.vulkan_info,
            backing_iovecs: None,
            size: snapshot.size,
            component_mask: snapshot.component_mask,
            mapping: None,
        })
    }
}

impl RutabagaResource {
    pub fn new_2d(
        resource_id: u32,
        resource_create_3d: ResourceCreate3D,
        component_type: RutabagaComponentType,
    ) -> RutabagaResult<RutabagaResource> {
        let host_mem =
            Rutabaga2DInfo::new_host_mem(resource_create_3d.width, resource_create_3d.height)?;
        let resource_size = host_mem.len() as u64;
        let info_2d = Rutabaga2DInfo {
            width: resource_create_3d.width,
            height: resource_create_3d.height,
            host_mem: Some(host_mem),
            scanout_stride: None,
        };

        Ok(RutabagaResource {
            resource_id,
            handle: None,
            blob: false,
            blob_mem: 0,
            blob_flags: 0,
            map_info: None,
            info_2d: Some(info_2d),
            info_3d: None,
            vulkan_info: None,
            backing_iovecs: None,
            component_mask: 1 << (component_type as u8),
            size: resource_size,
            mapping: None,
        })
    }

    pub fn transfer_write_2d(
        &mut self,
        transfer: Transfer3D,
        buf: Option<IoSlice>,
    ) -> RutabagaResult<()> {
        transfer_write_2d(self, transfer, buf)
    }

    pub fn transfer_read_2d(
        &mut self,
        transfer: Transfer3D,
        buf: Option<IoSliceMut>,
    ) -> RutabagaResult<()> {
        transfer_read_2d(self, transfer, buf)
    }
}

/// Transfers a resource from potentially many chunked src slices to a dst slice.
#[allow(clippy::too_many_arguments)]
pub fn transfer_2d(
    resource_w: u32,
    resource_h: u32,
    rect_x: u32,
    rect_y: u32,
    rect_w: u32,
    rect_h: u32,
    dst_stride: u32,
    dst_offset: u64,
    mut dst: IoSliceMut,
    src_stride: u32,
    src_offset: u64,
    srcs: &[&[u8]],
) -> RutabagaResult<()> {
    if rect_w == 0 || rect_h == 0 {
        return Ok(());
    }

    checked_range!(checked_arithmetic!(rect_x + rect_w)?; <= resource_w)?;
    checked_range!(checked_arithmetic!(rect_y + rect_h)?; <= resource_h)?;

    let bytes_per_pixel: u64 = 4;

    let rect_x = rect_x as u64;
    let rect_y = rect_y as u64;
    let rect_w = rect_w as u64;
    let rect_h = rect_h as u64;

    let dst_stride = dst_stride as u64;
    let dst_resource_offset = dst_offset + (rect_y * dst_stride) + (rect_x * bytes_per_pixel);

    let src_stride = src_stride as u64;
    let src_resource_offset = src_offset + (rect_y * src_stride) + (rect_x * bytes_per_pixel);

    let mut next_src;
    let mut next_line;
    let mut current_height: u64 = 0;
    let mut srcs = srcs.iter();
    let mut src_opt = srcs.next();

    // Cumulative start offset of the current src.
    let mut src_start_offset: u64 = 0;
    while let Some(src) = src_opt {
        if current_height >= rect_h {
            break;
        }

        let src_size = src.len() as u64;

        // Cumulative end offset of the current src.
        let src_end_offset = checked_arithmetic!(src_start_offset + src_size)?;

        let src_line_vertical_offset = checked_arithmetic!(current_height * src_stride)?;
        let src_line_horizontal_offset = checked_arithmetic!(rect_w * bytes_per_pixel)?;

        // Cumulative start/end offsets of the next line to copy within all srcs.
        let src_line_start_offset =
            checked_arithmetic!(src_resource_offset + src_line_vertical_offset)?;
        let src_line_end_offset =
            checked_arithmetic!(src_line_start_offset + src_line_horizontal_offset)?;

        // Clamp the line start/end offset to be inside the current src.
        let src_copyable_start_offset = max(src_line_start_offset, src_start_offset);
        let src_copyable_end_offset = min(src_line_end_offset, src_end_offset);

        if src_copyable_start_offset < src_copyable_end_offset {
            let copyable_size =
                checked_arithmetic!(src_copyable_end_offset - src_copyable_start_offset)?;

            let offset_within_src = src_copyable_start_offset.saturating_sub(src_start_offset);

            match src_line_end_offset.cmp(&src_end_offset) {
                Ordering::Greater => {
                    next_src = true;
                    next_line = false;
                }
                Ordering::Equal => {
                    next_src = true;
                    next_line = true;
                }
                Ordering::Less => {
                    next_src = false;
                    next_line = true;
                }
            }

            let src_end = offset_within_src + copyable_size;
            let src_subslice = src
                .get(offset_within_src as usize..src_end as usize)
                .ok_or(RutabagaError::InvalidIovec)?;

            let dst_line_vertical_offset = checked_arithmetic!(current_height * dst_stride)?;
            let dst_line_horizontal_offset =
                checked_arithmetic!(src_copyable_start_offset - src_line_start_offset)?;
            let dst_line_offset =
                checked_arithmetic!(dst_line_vertical_offset + dst_line_horizontal_offset)?;
            let dst_start_offset = checked_arithmetic!(dst_resource_offset + dst_line_offset)?;

            let dst_end_offset = dst_start_offset + copyable_size;
            let dst_subslice = dst
                .get_mut(dst_start_offset as usize..dst_end_offset as usize)
                .ok_or(RutabagaError::InvalidIovec)?;

            dst_subslice.copy_from_slice(src_subslice);
        } else if src_line_start_offset >= src_start_offset {
            next_src = true;
            next_line = false;
        } else {
            next_src = false;
            next_line = true;
        };

        if next_src {
            src_start_offset = checked_arithmetic!(src_start_offset + src_size)?;
            src_opt = srcs.next();
        }

        if next_line {
            current_height += 1;
        }
    }

    Ok(())
}

pub fn transfer_write_2d(
    resource: &mut RutabagaResource,
    transfer: Transfer3D,
    buf: Option<IoSlice>,
) -> RutabagaResult<()> {
    if transfer.is_empty() {
        return Ok(());
    }

    if buf.is_some() {
        return Err(MagmaGpuError::Unsupported.into());
    }

    let info_2d = resource
        .info_2d
        .as_mut()
        .ok_or(RutabagaError::Invalid2DInfo)?;

    // For guest-only blobs, transfer_write to host_mem is a no-op.
    if info_2d.host_mem.is_none() && resource.blob_mem == RUTABAGA_BLOB_MEM_GUEST {
        return Ok(());
    }

    let iovecs = resource
        .backing_iovecs
        .as_ref()
        .ok_or(RutabagaError::InvalidIovec)?;

    // All official virtio_gpu formats are 4 bytes per pixel.
    let resource_bpp = 4;
    let mut src_slices = Vec::with_capacity(iovecs.len());
    for iovec in iovecs {
        let slice = if iovec.len == 0 {
            &[]
        } else if iovec.base.is_null() || iovec.len > isize::MAX as usize {
            return Err(RutabagaError::InvalidIovec);
        } else {
            // SAFETY:
            // `iovec.base` is non-null and `0 < iovec.len <= isize::MAX` (checked above);
            // Rutabaga users must ensure attached iovecs remain valid for reads.
            unsafe { std::slice::from_raw_parts(iovec.base as *const u8, iovec.len) }
        };
        src_slices.push(slice);
    }

    let src_stride = resource_bpp * info_2d.width;
    let src_offset = transfer.offset;

    let dst_stride = resource_bpp * info_2d.width;
    let dst_offset = 0;

    transfer_2d(
        info_2d.width,
        info_2d.height,
        transfer.x,
        transfer.y,
        transfer.w,
        transfer.h,
        dst_stride,
        dst_offset,
        IoSliceMut::new(info_2d.host_mem.as_mut().unwrap().as_mut_slice()),
        src_stride,
        src_offset,
        &src_slices,
    )?;

    Ok(())
}

pub fn transfer_read_2d(
    resource: &mut RutabagaResource,
    transfer: Transfer3D,
    buf: Option<IoSliceMut>,
) -> RutabagaResult<()> {
    let src_offset = 0;
    let dst_offset = 0;

    let dst_slice = buf.ok_or(MagmaGpuError::WithContext(
        "need a destination slice for transfer read",
    ))?;

    let info_2d = resource
        .info_2d
        .as_mut()
        .ok_or(RutabagaError::Invalid2DInfo)?;

    let (width, height, src_slices, src_stride) = if let Some(host_mem) = &mut info_2d.host_mem {
        // All official virtio_gpu formats are 4 bytes per pixel.
        let resource_bpp = 4;
        let src_stride = resource_bpp * info_2d.width;

        (
            info_2d.width,
            info_2d.height,
            vec![host_mem.as_slice()],
            src_stride,
        )
    } else {
        // Blob (guest only) provides stride in the scanout command.
        let Some(scanout_stride) = info_2d.scanout_stride else {
            return Err(RutabagaError::InvalidResourceId);
        };

        let iovecs = resource
            .backing_iovecs
            .as_ref()
            .ok_or(RutabagaError::InvalidIovec)?;

        let mut src_slices = Vec::with_capacity(iovecs.len());
        for iovec in iovecs {
            let slice = if iovec.len == 0 {
                &[]
            } else if iovec.base.is_null() || iovec.len > isize::MAX as usize {
                return Err(RutabagaError::InvalidIovec);
            } else {
                // SAFETY:
                // `iovec.base` is non-null and `0 < iovec.len <= isize::MAX` (checked above);
                // Rutabaga users must ensure attached iovecs remain valid for reads.
                unsafe { std::slice::from_raw_parts(iovec.base as *const u8, iovec.len) }
            };
            src_slices.push(slice);
        }

        (transfer.w, transfer.h, src_slices, scanout_stride)
    };

    transfer_2d(
        width,
        height,
        transfer.x,
        transfer.y,
        transfer.w,
        transfer.h,
        transfer.stride,
        dst_offset,
        dst_slice,
        src_stride,
        src_offset,
        &src_slices,
    )?;

    Ok(())
}

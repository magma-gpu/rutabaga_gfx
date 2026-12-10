// Copyright 2026 The ChromiumOS Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use std::boxed::Box;
use std::ffi::c_void;
use std::panic::catch_unwind;
use std::panic::AssertUnwindSafe;
use std::slice::from_raw_parts;
use std::slice::from_raw_parts_mut;

use log::{debug, error};

use magma_gpu::magma::count_devices;
use magma_gpu::magma::enumerate_devices;
use magma_gpu::magma::parse_enumerate_info;
use magma_gpu::magma::Buffer;
use magma_gpu::magma::Device;
use magma_gpu::magma::MagmaAddressSpaceProperties;
use magma_gpu::magma::MagmaBufferProperties;
use magma_gpu::magma::MagmaCreateBufferInfo;
use magma_gpu::magma::MagmaEnumeratePhysicalDevicesInfo;
use magma_gpu::magma::MagmaHandle;
use magma_gpu::magma::MagmaImageCreateInfo;
use magma_gpu::magma::MagmaImageProperties;
use magma_gpu::magma::MagmaImportBufferInfo;
use magma_gpu::magma::MagmaImportHandleInfo;
use magma_gpu::magma::MagmaMemoryProperties;
use magma_gpu::magma::MagmaPhysicalDeviceInfo;
use magma_gpu::magma::MagmaStatus;
use magma_gpu::magma::MagmaStructureTypeHeader;
use magma_gpu::magma::MagmaSyncProperties;
use magma_gpu::magma::MagmaTimestampProperties;
use magma_gpu::magma::MagmaVendorQuery;
use magma_gpu::magma::MagmaVendorQueryResult;
use magma_gpu::magma::PhysicalDevice;
use magma_gpu::magma::Semaphore;
use magma_gpu::magma::MAGMA_MAX_MEMORY_HEAPS;
use magma_gpu::magma::MAGMA_STRUCTURE_TYPE_ADDRESS_SPACE_PROPERTIES;
use magma_gpu::magma::MAGMA_STRUCTURE_TYPE_BUFFER_PROPERTIES;
use magma_gpu::magma::MAGMA_STRUCTURE_TYPE_CREATE_BUFFER_INFO;
use magma_gpu::magma::MAGMA_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
use magma_gpu::magma::MAGMA_STRUCTURE_TYPE_IMAGE_PROPERTIES;
use magma_gpu::magma::MAGMA_STRUCTURE_TYPE_IMPORT_HANDLE_INFO;
use magma_gpu::magma::MAGMA_STRUCTURE_TYPE_MEMORY_PROPERTIES;
use magma_gpu::magma::MAGMA_STRUCTURE_TYPE_PHYSICAL_DEVICE_INFO;
use magma_gpu::magma::MAGMA_STRUCTURE_TYPE_SYNC_PROPERTIES;
use magma_gpu::magma::MAGMA_STRUCTURE_TYPE_TIMESTAMP_PROPERTIES;
use magma_gpu::magma::MAGMA_STRUCTURE_TYPE_VENDOR_QUERY;
use magma_gpu::util::FromRawDescriptor;
use magma_gpu::util::Handle as MagmaGpuHandle;
use magma_gpu::util::IntoRawDescriptor;
use magma_gpu::util::OwnedDescriptor;
use magma_gpu::util::RawDescriptor;

const NO_ERROR: i32 = 0;

macro_rules! return_on_error {
    ($result:expr) => {
        match $result {
            Ok(t) => t,
            Err(e) => {
                error!("An error occurred: {e}");
                return e.into();
            }
        }
    };
}

// The following structs (in defines.rs) must be ABI-compatible with the FFI
// header (magma.h).
#[allow(non_camel_case_types)]
type magma_physical_device = PhysicalDevice;
#[allow(non_camel_case_types)]
type magma_device = Device;
#[allow(non_camel_case_types)]
type magma_buffer = Buffer;
#[allow(non_camel_case_types)]
type magma_semaphore = Semaphore;
#[allow(non_camel_case_types)]
type magma_handle = MagmaHandle;
#[allow(non_camel_case_types)]
type magma_create_buffer_info = MagmaCreateBufferInfo;
#[allow(non_camel_case_types)]
type magma_buffer_properties = MagmaBufferProperties;
#[allow(non_camel_case_types)]
type magma_enumerate_physical_devices_info = MagmaEnumeratePhysicalDevicesInfo;

unsafe fn adopt_magma_handle(handle: MagmaHandle) -> Option<MagmaGpuHandle> {
    #[cfg(all(unix, not(target_os = "fuchsia")))]
    if handle.os_handle < 0 {
        return None;
    }
    #[cfg(any(target_os = "windows", target_os = "fuchsia"))]
    if handle.os_handle == 0 {
        return None;
    }
    let descriptor = OwnedDescriptor::from_raw_descriptor(handle.os_handle as RawDescriptor);
    Some(MagmaGpuHandle {
        os_handle: descriptor,
        handle_type: handle.handle_type,
    })
}

#[no_mangle]
pub unsafe extern "C" fn magma_enumerate_physical_devices(
    info: *const magma_enumerate_physical_devices_info,
    num_devices: *mut u32,
    physical_devices: *mut *mut magma_physical_device,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if num_devices.is_null() {
            return MagmaStatus::InvalidArgs as i32;
        }

        let info_copy = if info.is_null() {
            None
        } else {
            let bytes = from_raw_parts(
                info as *const u8,
                std::mem::size_of::<MagmaEnumeratePhysicalDevicesInfo>(),
            );
            Some(return_on_error!(parse_enumerate_info(bytes)))
        };
        let info_ref = info_copy.as_ref();

        if physical_devices.is_null() {
            let count = return_on_error!(count_devices(info_ref));
            *num_devices = match u32::try_from(count) {
                Ok(c) => c,
                Err(_) => return MagmaStatus::InternalError as i32,
            };
            return MagmaStatus::Success as i32;
        }

        let capacity = *num_devices as usize;
        if capacity == 0 {
            let total = return_on_error!(count_devices(info_ref));
            *num_devices = 0;
            return if total > 0 {
                MagmaStatus::Incomplete as i32
            } else {
                MagmaStatus::Success as i32
            };
        }

        let phys_devs = return_on_error!(enumerate_devices(info_ref));
        let total = phys_devs.len();
        let count = total.min(capacity);
        *num_devices = count as u32;

        let out_slice = from_raw_parts_mut(physical_devices, count);
        for (slot, phys_dev) in out_slice.iter_mut().zip(phys_devs) {
            *slot = Box::into_raw(Box::new(phys_dev)) as _;
        }

        if total > capacity {
            MagmaStatus::Incomplete as i32
        } else {
            MagmaStatus::Success as i32
        }
    }))
    .unwrap_or(MagmaStatus::InternalError as i32)
}

#[no_mangle]
pub unsafe extern "C" fn magma_semaphore_wait_many(
    semaphores: *const *const magma_semaphore,
    points: *const u64,
    count: u32,
    flags: u32,
    rel_timeout_ns: u64,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if count == 0 {
            return NO_ERROR;
        }
        if semaphores.is_null() {
            return MagmaStatus::InvalidArgs as i32;
        }
        let n = count as usize;
        let raw_ptrs = from_raw_parts(semaphores, n);
        let mut sems: Vec<&Semaphore> = Vec::with_capacity(n);
        for &ptr in raw_ptrs {
            if ptr.is_null() {
                return MagmaStatus::InvalidArgs as i32;
            }
            sems.push(&*ptr);
        }
        let points_slice = if points.is_null() {
            None
        } else {
            Some(from_raw_parts(points, n))
        };
        match Semaphore::wait_many(&sems, points_slice, flags, rel_timeout_ns) {
            Ok(()) => NO_ERROR,
            Err(e) => {
                debug!("magma_semaphore_wait_many error: {e:?}");
                e.into()
            }
        }
    }))
    .unwrap_or(MagmaStatus::InternalError as i32)
}

#[no_mangle]
pub unsafe extern "C" fn magma_semaphore_export(
    semaphore: &mut magma_semaphore,
    handle_out: &mut magma_handle,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let result = semaphore.export_fence();
        let handle = return_on_error!(result);
        *handle_out = MagmaHandle {
            os_handle: handle.os_handle.into_raw_descriptor() as i64,
            handle_type: handle.handle_type,
        };
        NO_ERROR
    }))
    .unwrap_or(MagmaStatus::InternalError as i32)
}

#[no_mangle]
pub unsafe extern "C" fn magma_semaphore_import(
    semaphore: &mut magma_semaphore,
    handle: &magma_handle,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(gpu_handle) = adopt_magma_handle(*handle) else {
            return MagmaStatus::InvalidArgs as i32;
        };
        let result = semaphore.import(gpu_handle);
        return_on_error!(result);
        NO_ERROR
    }))
    .unwrap_or(MagmaStatus::InternalError as i32)
}

#[no_mangle]
pub unsafe extern "C" fn magma_buffer_export(
    buffer: &mut magma_buffer,
    handle_out: &mut magma_handle,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let result = buffer.export();
        let handle = return_on_error!(result);
        *handle_out = MagmaHandle {
            os_handle: handle.os_handle.into_raw_descriptor() as i64,
            handle_type: handle.handle_type,
        };
        NO_ERROR
    }))
    .unwrap_or(MagmaStatus::InternalError as i32)
}

#[no_mangle]
pub unsafe extern "C" fn magma_device_create_buffer(
    device: &mut magma_device,
    info: &magma_create_buffer_info,
    buffer_out: &mut *mut magma_buffer,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        debug!("call: magma_device_create_buffer");
        if info.header.stype != MAGMA_STRUCTURE_TYPE_CREATE_BUFFER_INFO {
            return MagmaStatus::InvalidArgs as i32;
        }

        let mut import_ext: Option<MagmaImportHandleInfo> = None;
        let mut has_image_create = false;
        let mut curr = info.header.p_next as usize;
        while curr != 0 {
            let header = &*(curr as *const MagmaStructureTypeHeader);
            let next = header.p_next as usize;
            match header.stype {
                MAGMA_STRUCTURE_TYPE_IMPORT_HANDLE_INFO => {
                    if import_ext.is_some()
                        || header.size != std::mem::size_of::<MagmaImportHandleInfo>() as u32
                    {
                        return MagmaStatus::InvalidArgs as i32;
                    }
                    import_ext = Some(*(curr as *const MagmaImportHandleInfo));
                }
                MAGMA_STRUCTURE_TYPE_IMAGE_CREATE_INFO => {
                    if has_image_create
                        || header.size != std::mem::size_of::<MagmaImageCreateInfo>() as u32
                    {
                        return MagmaStatus::InvalidArgs as i32;
                    }
                    has_image_create = true;
                }
                _ => return MagmaStatus::InvalidArgs as i32,
            }
            curr = next;
        }

        if import_ext.is_some() && has_image_create {
            return MagmaStatus::InvalidArgs as i32;
        }

        if let Some(ext) = import_ext {
            let Some(gpu_handle) = adopt_magma_handle(ext.handle) else {
                return MagmaStatus::InvalidArgs as i32;
            };
            let mut create_info = *info;
            create_info.header.p_next = 0;
            let import_info = MagmaImportBufferInfo {
                handle: gpu_handle,
                create_info,
            };
            let result = device.import(import_info);
            let buffer = return_on_error!(result);
            *buffer_out = Box::into_raw(Box::new(buffer)) as _;
            return NO_ERROR;
        }

        let result = device.create_buffer(info);
        let res = return_on_error!(result);
        *buffer_out = Box::into_raw(Box::new(res)) as _;
        NO_ERROR
    }))
    .unwrap_or(MagmaStatus::InternalError as i32)
}

#[no_mangle]
pub unsafe extern "C" fn magma_buffer_get_properties(
    buffer: &mut magma_buffer,
    properties: *mut magma_buffer_properties,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        debug!("call: magma_buffer_get_properties");
        if properties.is_null() {
            return MagmaStatus::InvalidArgs as i32;
        }
        let properties = &mut *properties;
        if properties.header.stype != MAGMA_STRUCTURE_TYPE_BUFFER_PROPERTIES
            || properties.header.size != std::mem::size_of::<MagmaBufferProperties>() as u32
        {
            return MagmaStatus::InvalidArgs as i32;
        }

        let mut image_props_out: Option<*mut MagmaImageProperties> = None;
        let mut curr = properties.header.p_next as usize;
        while curr != 0 {
            let header = &*(curr as *const MagmaStructureTypeHeader);
            let next = header.p_next as usize;
            match header.stype {
                MAGMA_STRUCTURE_TYPE_IMAGE_PROPERTIES => {
                    if image_props_out.is_some()
                        || header.size != std::mem::size_of::<MagmaImageProperties>() as u32
                    {
                        return MagmaStatus::InvalidArgs as i32;
                    }
                    image_props_out = Some(curr as *mut MagmaImageProperties);
                }
                _ => return MagmaStatus::InvalidArgs as i32,
            }
            curr = next;
        }

        let (props, image_props) = return_on_error!(buffer.get_properties());
        if image_props_out.is_some() && image_props.is_none() {
            return MagmaStatus::InvalidArgs as i32;
        }

        properties.size = props.size;
        properties.cache_mode = props.cache_mode;
        if let (Some(out_ptr), Some(img)) = (image_props_out, image_props) {
            let out = &mut *out_ptr;
            let saved_header = out.header;
            *out = img;
            out.header = saved_header;
        }
        NO_ERROR
    }))
    .unwrap_or(MagmaStatus::InternalError as i32)
}

#[no_mangle]
pub unsafe extern "C" fn magma_physical_device_query(
    physical_device: &mut magma_physical_device,
    query: *mut c_void,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if query.is_null() {
            return MagmaStatus::InvalidArgs as i32;
        }

        let mut overall_status = NO_ERROR;
        let mut curr = query as usize;
        while curr != 0 {
            let header = &*(curr as *const MagmaStructureTypeHeader);
            let next = header.p_next as usize;
            match header.stype {
                MAGMA_STRUCTURE_TYPE_PHYSICAL_DEVICE_INFO => {
                    let out = &mut *(curr as *mut MagmaPhysicalDeviceInfo);
                    *out = *physical_device.info();
                    out.header.stype = MAGMA_STRUCTURE_TYPE_PHYSICAL_DEVICE_INFO;
                    out.header.size = std::mem::size_of::<MagmaPhysicalDeviceInfo>() as u32;
                    out.header.p_next = next as u64;
                }
                MAGMA_STRUCTURE_TYPE_MEMORY_PROPERTIES => {
                    let out = &mut *(curr as *mut MagmaMemoryProperties);
                    let mem_heaps = return_on_error!(physical_device.get_memory_heaps());
                    let heap_count = mem_heaps.len().min(MAGMA_MAX_MEMORY_HEAPS);
                    out.memory_heap_count = heap_count as u32;
                    out.memory_heaps = [Default::default(); MAGMA_MAX_MEMORY_HEAPS];
                    out.memory_heaps[..heap_count].copy_from_slice(&mem_heaps[..heap_count]);
                }
                MAGMA_STRUCTURE_TYPE_SYNC_PROPERTIES => {
                    let out = &mut *(curr as *mut MagmaSyncProperties);
                    *out = return_on_error!(physical_device.get_sync_properties());
                    out.header.p_next = next as u64;
                }
                MAGMA_STRUCTURE_TYPE_ADDRESS_SPACE_PROPERTIES => {
                    let out = &mut *(curr as *mut MagmaAddressSpaceProperties);
                    *out = return_on_error!(physical_device.get_address_space_properties());
                    out.header.p_next = next as u64;
                }
                MAGMA_STRUCTURE_TYPE_TIMESTAMP_PROPERTIES => {
                    let out = &mut *(curr as *mut MagmaTimestampProperties);
                    *out = return_on_error!(physical_device.get_timestamp_properties());
                    out.header.p_next = next as u64;
                }
                MAGMA_STRUCTURE_TYPE_VENDOR_QUERY => {
                    let out = &mut *(curr as *mut MagmaVendorQuery);
                    let res = if out.buffer.is_null() {
                        physical_device.query_vendor(out.query_id, None)
                    } else {
                        let Ok(cap) = usize::try_from(out.buffer_size) else {
                            return MagmaStatus::InvalidArgs as i32;
                        };
                        let buf = from_raw_parts_mut(out.buffer as *mut u8, cap);
                        physical_device.query_vendor(out.query_id, Some(buf))
                    };
                    match res {
                        Ok(MagmaVendorQueryResult::Simple(val)) => {
                            out.result = val;
                            out.buffer_size = 0;
                        }
                        Ok(MagmaVendorQueryResult::Buffer(len)) => {
                            out.buffer_size = len as u64;
                        }
                        Ok(MagmaVendorQueryResult::Incomplete { required }) => {
                            out.buffer_size = required as u64;
                            overall_status = MagmaStatus::Incomplete as i32;
                        }
                        Err(e) => {
                            debug!(
                                "magma_physical_device_query vendor query 0x{:016x} failed: {:?}",
                                out.query_id, e
                            );
                            return e.into();
                        }
                    }
                    out.header.p_next = next as u64;
                }
                _ => return MagmaStatus::InvalidArgs as i32,
            }
            curr = next;
        }

        overall_status
    }))
    .unwrap_or(MagmaStatus::InternalError as i32)
}

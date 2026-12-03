// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::ffi::c_void;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::sync::Mutex;

use log::error;

use crate::magma::error::Error;
use crate::magma::error::Result;

#[allow(non_camel_case_types)]
pub type zx_handle_t = u32;
#[allow(non_camel_case_types)]
pub type zx_status_t = i32;
#[allow(non_camel_case_types)]
pub type zx_time_t = i64;
#[allow(non_camel_case_types)]
pub type zx_duration_t = i64;
#[allow(non_camel_case_types)]
pub type zx_signals_t = u32;

pub const ZX_HANDLE_INVALID: zx_handle_t = 0;
pub const ZX_OK: zx_status_t = 0;
pub const ZX_ERR_INTERNAL: zx_status_t = -1;
pub const ZX_ERR_NOT_SUPPORTED: zx_status_t = -2;
pub const ZX_ERR_NO_RESOURCES: zx_status_t = -3;
pub const ZX_ERR_NO_MEMORY: zx_status_t = -4;
pub const ZX_ERR_INVALID_ARGS: zx_status_t = -10;
pub const ZX_ERR_BAD_HANDLE: zx_status_t = -11;
pub const ZX_ERR_WRONG_TYPE: zx_status_t = -12;
pub const ZX_ERR_BAD_STATE: zx_status_t = -20;
pub const ZX_ERR_TIMED_OUT: zx_status_t = -21;
pub const ZX_ERR_SHOULD_WAIT: zx_status_t = -22;
pub const ZX_ERR_CANCELED: zx_status_t = -23;
pub const ZX_ERR_PEER_CLOSED: zx_status_t = -24;
pub const ZX_ERR_ACCESS_DENIED: zx_status_t = -30;
pub const ZX_ERR_IO: zx_status_t = -40;

pub const ZX_CHANNEL_READABLE: zx_signals_t = 1 << 0;
pub const ZX_CHANNEL_PEER_CLOSED: zx_signals_t = 1 << 2;
pub const ZX_EVENT_SIGNALED: zx_signals_t = 1 << 3;

pub const MAGMA_QUERY_VENDOR_ID: u64 = 0;
pub const MAGMA_QUERY_DEVICE_ID: u64 = 1;
pub const MAGMA_QUERY_MAXIMUM_INFLIGHT_PARAMS: u64 = 5;
pub const MAGMA_QUERY_VENDOR_PARAM_0: u64 = 10000;
pub const MAGMA_INTEL_GEN_QUERY_GTT_SIZE: u64 = MAGMA_QUERY_VENDOR_PARAM_0 + 1;
pub const MAGMA_INTEL_GEN_QUERY_TOPOLOGY: u64 = MAGMA_QUERY_VENDOR_PARAM_0 + 4;
pub const MAGMA_INTEL_GEN_QUERY_TIMESTAMP_FREQUENCY: u64 = MAGMA_QUERY_VENDOR_PARAM_0 + 6;

pub const MAGMA_FIDL_MAP_FLAG_READ: u64 = 0x1;
pub const MAGMA_FIDL_MAP_FLAG_WRITE: u64 = 0x2;
pub const MAGMA_FIDL_MAP_FLAG_EXECUTE: u64 = 0x4;
pub const MAGMA_FIDL_MAP_FLAG_GROWABLE: u64 = 0x8;

pub const MAGMA_FIDL_OBJECT_TYPE_BUFFER: u32 = 11;
pub const MAGMA_FIDL_OBJECT_TYPE_SEMAPHORE: u32 = 12;
pub const MAGMA_FIDL_IMPORT_FLAG_SEMAPHORE_ONE_SHOT: u64 = 0x1;

pub const MAGMA_FIDL_PRIORITY_LOW: u64 = 128;
pub const MAGMA_FIDL_PRIORITY_MEDIUM: u64 = 256;
pub const MAGMA_FIDL_PRIORITY_HIGH: u64 = 512;
pub const MAGMA_FIDL_PRIORITY_REALTIME: u64 = 1024;

pub const ZX_RIGHT_SAME_RIGHTS: u32 = 1 << 31;
pub const ZX_CACHE_POLICY_WRITE_COMBINING: u32 = 2;
pub const ZX_VMO_OP_CACHE_INVALIDATE: u32 = 7;
pub const ZX_VMO_OP_CACHE_CLEAN: u32 = 8;
pub const ZX_VM_PERM_READ: u32 = 1 << 0;
pub const ZX_VM_PERM_WRITE: u32 = 1 << 1;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MagmaFidlBufferRange {
    pub buffer_id: u64,
    pub offset: u64,
    pub size: u64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MagmaFidlCommandBuffer {
    pub resource_index: u32,
    pub _pad: u32,
    pub start_offset: u64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ZxWaitItem {
    pub handle: zx_handle_t,
    pub waitfor: zx_signals_t,
    pub pending: zx_signals_t,
}

extern "C" {
    pub fn zx_channel_read(
        handle: zx_handle_t,
        options: u32,
        bytes: *mut c_void,
        handles: *mut zx_handle_t,
        num_bytes: u32,
        num_handles: u32,
        actual_bytes: *mut u32,
        actual_handles: *mut u32,
    ) -> zx_status_t;
    pub fn zx_handle_close(handle: zx_handle_t) -> zx_status_t;
    pub fn zx_event_create(options: u32, out: *mut zx_handle_t) -> zx_status_t;
    pub fn zx_object_signal(
        handle: zx_handle_t,
        clear_mask: zx_signals_t,
        set_mask: zx_signals_t,
    ) -> zx_status_t;
    pub fn zx_object_wait_one(
        handle: zx_handle_t,
        signals: zx_signals_t,
        deadline: zx_time_t,
        observed: *mut zx_signals_t,
    ) -> zx_status_t;
    pub fn zx_object_wait_many(
        items: *mut ZxWaitItem,
        num_items: usize,
        deadline: zx_time_t,
    ) -> zx_status_t;
    pub fn zx_deadline_after(nanoseconds: zx_duration_t) -> zx_time_t;
    pub fn zx_system_get_physmem() -> u64;
    pub fn zx_vmo_create(size: u64, options: u32, out: *mut zx_handle_t) -> zx_status_t;
    pub fn zx_vmo_get_size(handle: zx_handle_t, size: *mut u64) -> zx_status_t;
    pub fn zx_vmo_set_cache_policy(handle: zx_handle_t, cache_policy: u32) -> zx_status_t;
    pub fn zx_vmo_op_range(
        handle: zx_handle_t,
        op: u32,
        offset: u64,
        size: u64,
        buffer: *mut c_void,
        buffer_size: usize,
    ) -> zx_status_t;
    pub fn zx_handle_duplicate(
        handle: zx_handle_t,
        rights: u32,
        out: *mut zx_handle_t,
    ) -> zx_status_t;
    pub fn zx_vmo_read(
        handle: zx_handle_t,
        buffer: *mut c_void,
        offset: u64,
        buffer_size: usize,
    ) -> zx_status_t;
    pub fn zx_vmar_root_self() -> zx_handle_t;
    pub fn zx_vmar_map(
        handle: zx_handle_t,
        options: u32,
        vmar_offset: usize,
        vmo: zx_handle_t,
        vmo_offset: u64,
        len: usize,
        mapped_addr: *mut usize,
    ) -> zx_status_t;
    pub fn zx_vmar_unmap(handle: zx_handle_t, addr: usize, len: usize) -> zx_status_t;

    pub fn magma_fidl_open_devices_in_dir(
        dir_channel: u32,
        callback: unsafe extern "C" fn(device_channel: u32, ctx: *mut c_void),
        ctx: *mut c_void,
    ) -> zx_status_t;
    pub fn magma_fidl_get_current_thread_koid() -> u64;
    pub fn magma_fidl_device_query(
        device_channel: u32,
        query_id: u64,
        result_buffer_out: *mut u32,
        result_out: *mut u64,
    ) -> zx_status_t;
    pub fn magma_fidl_device_connect2(
        device_channel: u32,
        client_id: u64,
        primary_channel_out: *mut u32,
    ) -> zx_status_t;
    pub fn magma_fidl_primary_enable_flow_control(primary_channel: u32) -> zx_status_t;
    pub fn magma_fidl_primary_flush(primary_channel: u32) -> zx_status_t;
    pub fn magma_fidl_primary_handle_one_event(
        primary_channel: u32,
        messages_consumed_out: *mut u64,
        memory_imported_out: *mut u64,
    ) -> zx_status_t;
    pub fn magma_fidl_primary_map_buffer(
        primary_channel: u32,
        hw_va: u64,
        buffer_id: u64,
        offset: u64,
        size: u64,
        flags: u64,
    ) -> zx_status_t;
    pub fn magma_fidl_primary_unmap_buffer(
        primary_channel: u32,
        hw_va: u64,
        buffer_id: u64,
    ) -> zx_status_t;
    pub fn magma_fidl_primary_import_object(
        primary_channel: u32,
        handle: u32,
        object_type: u32,
        object_id: u64,
        flags: u64,
    ) -> zx_status_t;
    pub fn magma_fidl_primary_release_object(
        primary_channel: u32,
        object_id: u64,
        object_type: u32,
    ) -> zx_status_t;
    pub fn magma_fidl_primary_create_context2(
        primary_channel: u32,
        context_id: u32,
        priority: u64,
    ) -> zx_status_t;
    pub fn magma_fidl_primary_destroy_context(primary_channel: u32, context_id: u32)
        -> zx_status_t;
    pub fn magma_fidl_primary_execute_command(
        primary_channel: u32,
        context_id: u32,
        resources: *const MagmaFidlBufferRange,
        resource_count: u32,
        command_buffers: *const MagmaFidlCommandBuffer,
        command_buffer_count: u32,
        wait_semaphores: *const u64,
        wait_semaphore_count: u32,
        signal_semaphores: *const u64,
        signal_semaphore_count: u32,
        flags: u64,
    ) -> zx_status_t;
}

pub fn zx_status_to_result(status: zx_status_t) -> Result<()> {
    match status {
        ZX_OK => Ok(()),
        ZX_ERR_INVALID_ARGS | ZX_ERR_BAD_HANDLE | ZX_ERR_WRONG_TYPE => Err(Error::InvalidArgs),
        ZX_ERR_ACCESS_DENIED => Err(Error::AccessDenied),
        ZX_ERR_NO_MEMORY | ZX_ERR_NO_RESOURCES => Err(Error::MemoryError),
        ZX_ERR_IO | ZX_ERR_PEER_CLOSED | ZX_ERR_CANCELED => Err(Error::ContextKilled),
        ZX_ERR_TIMED_OUT | ZX_ERR_SHOULD_WAIT => Err(Error::TimedOut),
        ZX_ERR_NOT_SUPPORTED => Err(Error::Unimplemented),
        ZX_ERR_INTERNAL | ZX_ERR_BAD_STATE | _ => Err(Error::InternalError),
    }
}

#[derive(Debug)]
pub struct ZxHandle(zx_handle_t);

impl ZxHandle {
    pub fn new(handle: zx_handle_t) -> Self {
        Self(handle)
    }

    pub fn raw(&self) -> zx_handle_t {
        self.0
    }

    pub fn release(mut self) -> zx_handle_t {
        let handle = self.0;
        self.0 = ZX_HANDLE_INVALID;
        handle
    }
}

impl Drop for ZxHandle {
    fn drop(&mut self) {
        if self.0 != ZX_HANDLE_INVALID {
            unsafe {
                zx_handle_close(self.0);
            }
        }
    }
}

#[derive(Default)]
struct FlowControlState {
    inflight_count: u64,
    inflight_bytes: u64,
}

pub struct PrimaryConnection {
    primary_channel: ZxHandle,
    max_inflight_messages: u64,
    max_inflight_bytes: u64,
    flow_control_enabled: bool,
    next_object_id: AtomicU64,
    state: Mutex<FlowControlState>,
}

impl PrimaryConnection {
    pub fn new(
        primary_channel: ZxHandle,
        max_inflight_messages: u64,
        max_inflight_bytes: u64,
    ) -> Self {
        let mut flow_control_enabled = false;
        if max_inflight_messages != 0 && max_inflight_bytes != 0 {
            let status = unsafe { magma_fidl_primary_enable_flow_control(primary_channel.raw()) };
            if status == ZX_OK {
                flow_control_enabled = true;
            }
        }
        Self {
            primary_channel,
            max_inflight_messages,
            max_inflight_bytes,
            flow_control_enabled,
            next_object_id: AtomicU64::new(1),
            state: Mutex::new(FlowControlState::default()),
        }
    }

    pub fn alloc_object_id(&self) -> u64 {
        self.next_object_id.fetch_add(1, Ordering::Relaxed)
    }

    pub fn primary_raw(&self) -> zx_handle_t {
        self.primary_channel.raw()
    }

    pub fn log_peer_closed(&self) {
        let mut buf = [0u8; 64];
        let mut actual_bytes: u32 = 0;
        let mut actual_handles: u32 = 0;
        let mut epitaph: Option<zx_status_t> = None;
        loop {
            let status = unsafe {
                zx_channel_read(
                    self.primary_channel.raw(),
                    0,
                    buf.as_mut_ptr() as *mut c_void,
                    std::ptr::null_mut(),
                    buf.len() as u32,
                    0,
                    &mut actual_bytes,
                    &mut actual_handles,
                )
            };
            if status != ZX_OK {
                break;
            }
            // FIDL epitaph: 16-byte header (ordinal = 0xffffffff_ffffffff at bytes 8..16)
            // followed by an i32 status code at bytes 16..20.
            if actual_bytes >= 20 {
                let ordinal = u64::from_le_bytes(buf[8..16].try_into().unwrap_or([0; 8]));
                if ordinal == u64::MAX {
                    epitaph = Some(i32::from_le_bytes(buf[16..20].try_into().unwrap_or([0; 4])));
                }
            }
        }
        error!(
            "FuchsiaPrimaryConnection: PEER_CLOSED (epitaph={:?})",
            epitaph
        );
    }

    fn should_wait(
        state: &FlowControlState,
        max_inflight_messages: u64,
        max_inflight_bytes: u64,
        new_bytes: u64,
    ) -> (bool, u64, u64) {
        let count = state.inflight_count + 1;
        let bytes = state.inflight_bytes + new_bytes;

        if count > max_inflight_messages {
            return (true, count, bytes);
        }

        if new_bytes != 0 && state.inflight_bytes < max_inflight_bytes / 2 {
            return (false, count, bytes);
        }

        (new_bytes != 0 && bytes > max_inflight_bytes, count, bytes)
    }

    pub fn with_flow_control<F>(&self, new_bytes: u64, f: F) -> Result<()>
    where
        F: FnOnce(zx_handle_t) -> zx_status_t,
    {
        let mut state = self.state.lock().map_err(|_| Error::InternalError)?;
        self.flow_control(&mut state, new_bytes);
        let status = f(self.primary_channel.raw());
        if status == ZX_OK {
            self.update_flow_control(&mut state, new_bytes);
        }
        zx_status_to_result(status)
    }

    fn flow_control(&self, state: &mut FlowControlState, new_bytes: u64) {
        if !self.flow_control_enabled {
            return;
        }

        let (mut wait, _, _) = Self::should_wait(
            state,
            self.max_inflight_messages,
            self.max_inflight_bytes,
            new_bytes,
        );

        loop {
            let deadline = if wait {
                unsafe { zx_deadline_after(5_000_000_000) }
            } else {
                0
            };

            let mut observed: zx_signals_t = 0;
            let status = unsafe {
                zx_object_wait_one(
                    self.primary_channel.raw(),
                    ZX_CHANNEL_READABLE | ZX_CHANNEL_PEER_CLOSED,
                    deadline,
                    &mut observed,
                )
            };

            if status == ZX_OK {
                if (observed & ZX_CHANNEL_READABLE) != 0 {
                    let mut consumed = 0u64;
                    let mut imported = 0u64;
                    let ev_status = unsafe {
                        magma_fidl_primary_handle_one_event(
                            self.primary_channel.raw(),
                            &mut consumed,
                            &mut imported,
                        )
                    };
                    if ev_status != ZX_OK {
                        return;
                    }
                    state.inflight_count = state.inflight_count.saturating_sub(consumed);
                    state.inflight_bytes = state.inflight_bytes.saturating_sub(imported);
                } else if (observed & ZX_CHANNEL_PEER_CLOSED) != 0 {
                    return;
                }
            } else if status == ZX_ERR_TIMED_OUT {
                if wait {
                    continue;
                }
            } else {
                return;
            }

            (wait, _, _) = Self::should_wait(
                state,
                self.max_inflight_messages,
                self.max_inflight_bytes,
                new_bytes,
            );
            if !wait {
                break;
            }
        }
    }

    fn update_flow_control(&self, state: &mut FlowControlState, new_bytes: u64) {
        if !self.flow_control_enabled {
            return;
        }
        state.inflight_count += 1;
        state.inflight_bytes += new_bytes;
    }

    #[allow(dead_code)]
    pub fn flush(&self) -> Result<()> {
        let status = unsafe { magma_fidl_primary_flush(self.primary_channel.raw()) };
        zx_status_to_result(status)
    }
}

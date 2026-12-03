// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::any::Any;
use std::sync::Arc;
use std::sync::Mutex;

use crate::magma::defines::MagmaCreateSemaphoreInfo;
use crate::magma::defines::MagmaSemaphoreWaitFlags;
use crate::magma::defines::MagmaSyncType;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::protocol::MagmaHandleType;
use crate::magma::protocol::MagmaSemaphoreUseFlags;
use crate::magma::sys::fuchsia::fidl::magma_fidl_primary_import_object;
use crate::magma::sys::fuchsia::fidl::magma_fidl_primary_release_object;
use crate::magma::sys::fuchsia::fidl::zx_deadline_after;
use crate::magma::sys::fuchsia::fidl::zx_duration_t;
use crate::magma::sys::fuchsia::fidl::zx_event_create;
use crate::magma::sys::fuchsia::fidl::zx_handle_duplicate;
use crate::magma::sys::fuchsia::fidl::zx_handle_t;
use crate::magma::sys::fuchsia::fidl::zx_object_signal;
use crate::magma::sys::fuchsia::fidl::zx_object_wait_many;
use crate::magma::sys::fuchsia::fidl::zx_status_to_result;
use crate::magma::sys::fuchsia::fidl::zx_time_t;
use crate::magma::sys::fuchsia::fidl::PrimaryConnection;
use crate::magma::sys::fuchsia::fidl::ZxHandle;
use crate::magma::sys::fuchsia::fidl::ZxWaitItem;
use crate::magma::sys::fuchsia::fidl::MAGMA_FIDL_IMPORT_FLAG_SEMAPHORE_ONE_SHOT;
use crate::magma::sys::fuchsia::fidl::MAGMA_FIDL_OBJECT_TYPE_SEMAPHORE;
use crate::magma::sys::fuchsia::fidl::ZX_CHANNEL_PEER_CLOSED;
use crate::magma::sys::fuchsia::fidl::ZX_EVENT_SIGNALED;
use crate::magma::sys::fuchsia::fidl::ZX_HANDLE_INVALID;
use crate::magma::sys::fuchsia::fidl::ZX_RIGHT_SAME_RIGHTS;
use crate::magma::traits::AsVirtioSemaphore;
use crate::magma::traits::BackendSemaphore;
use crate::magma::traits::GenericSemaphore;
use crate::util::FromRawDescriptor;
use crate::util::Handle as MagmaGpuHandle;
use crate::util::IntoRawDescriptor;
use crate::util::OwnedDescriptor;
use crate::util::RawDescriptor;

struct FuchsiaEvent {
    connection: Arc<PrimaryConnection>,
    event: ZxHandle,
    object_id: u64,
}

impl FuchsiaEvent {
    fn from_event(connection: Arc<PrimaryConnection>, event: ZxHandle) -> Result<Self> {
        let object_id = connection.alloc_object_id();

        let mut dup_raw: zx_handle_t = ZX_HANDLE_INVALID;
        let status =
            unsafe { zx_handle_duplicate(event.raw(), ZX_RIGHT_SAME_RIGHTS, &mut dup_raw) };
        zx_status_to_result(status)?;
        let dup = ZxHandle::new(dup_raw);

        connection.with_flow_control(0, |ch| unsafe {
            magma_fidl_primary_import_object(
                ch,
                dup.release(),
                MAGMA_FIDL_OBJECT_TYPE_SEMAPHORE,
                object_id,
                MAGMA_FIDL_IMPORT_FLAG_SEMAPHORE_ONE_SHOT,
            )
        })?;

        Ok(Self {
            connection,
            event,
            object_id,
        })
    }
}

impl Drop for FuchsiaEvent {
    fn drop(&mut self) {
        let _ = self.connection.with_flow_control(0, |ch| unsafe {
            magma_fidl_primary_release_object(ch, self.object_id, MAGMA_FIDL_OBJECT_TYPE_SEMAPHORE)
        });
    }
}

pub struct FuchsiaSemaphore {
    connection: Arc<PrimaryConnection>,
    inner: Mutex<Arc<FuchsiaEvent>>,
    use_flags: MagmaSemaphoreUseFlags,
}

impl FuchsiaSemaphore {
    pub fn new(
        connection: Arc<PrimaryConnection>,
        info: &MagmaCreateSemaphoreInfo,
    ) -> Result<Self> {
        if MagmaSyncType::from(info.semaphore_type) == MagmaSyncType::Timeline {
            return Err(Error::Unimplemented);
        }

        let mut event_raw: zx_handle_t = ZX_HANDLE_INVALID;
        let status = unsafe { zx_event_create(0, &mut event_raw) };
        zx_status_to_result(status)?;
        let event = ZxHandle::new(event_raw);

        if info.initial_point != 0 {
            let status = unsafe { zx_object_signal(event.raw(), 0, ZX_EVENT_SIGNALED) };
            zx_status_to_result(status)?;
        }

        let fuchsia_event = Arc::new(FuchsiaEvent::from_event(connection.clone(), event)?);
        Ok(Self {
            connection,
            inner: Mutex::new(fuchsia_event),
            use_flags: info.use_flags,
        })
    }

    pub fn from_handle(connection: Arc<PrimaryConnection>, handle: MagmaGpuHandle) -> Result<Self> {
        let event_raw = handle.os_handle.into_raw_descriptor() as zx_handle_t;
        if event_raw == ZX_HANDLE_INVALID {
            return Err(Error::InvalidArgs);
        }
        let fuchsia_event = Arc::new(FuchsiaEvent::from_event(
            connection.clone(),
            ZxHandle::new(event_raw),
        )?);
        Ok(Self {
            connection,
            inner: Mutex::new(fuchsia_event),
            use_flags: MagmaSemaphoreUseFlags::Exportable,
        })
    }

    fn current_event(&self) -> Result<Arc<FuchsiaEvent>> {
        self.inner
            .lock()
            .map(|guard| guard.clone())
            .map_err(|_| Error::InternalError)
    }
}

impl GenericSemaphore for FuchsiaSemaphore {
    fn get_type(&self) -> MagmaSyncType {
        MagmaSyncType::Binary
    }

    fn wait(&self, rel_timeout_ns: u64) -> Result<()> {
        let ev = self.current_event()?;
        let deadline: zx_time_t = if rel_timeout_ns == 0 {
            0
        } else if rel_timeout_ns >= i64::MAX as u64 {
            i64::MAX
        } else {
            // SAFETY: Zircon syscall with no pointer arguments.
            unsafe { zx_deadline_after(rel_timeout_ns as zx_duration_t) }
        };
        let mut wait_items = [
            ZxWaitItem {
                handle: ev.event.raw(),
                waitfor: ZX_EVENT_SIGNALED,
                pending: 0,
            },
            ZxWaitItem {
                handle: self.connection.primary_raw(),
                waitfor: ZX_CHANNEL_PEER_CLOSED,
                pending: 0,
            },
        ];
        // SAFETY: Valid Zircon handles and stack-allocated wait_items slice.
        let status =
            unsafe { zx_object_wait_many(wait_items.as_mut_ptr(), wait_items.len(), deadline) };
        zx_status_to_result(status)?;
        if (wait_items[0].pending & ZX_EVENT_SIGNALED) != 0 {
            return Ok(());
        }
        if (wait_items[1].pending & ZX_CHANNEL_PEER_CLOSED) != 0 {
            self.connection.log_peer_closed();
            return Err(Error::ContextKilled);
        }
        Err(Error::InternalError)
    }

    fn wait_many(
        &self,
        semaphores: &[&Arc<dyn BackendSemaphore>],
        _points: Option<&[u64]>,
        flags: u32,
        rel_timeout_ns: u64,
    ) -> Result<()> {
        if semaphores.is_empty() {
            return Ok(());
        }
        if (flags & MagmaSemaphoreWaitFlags::WaitPending.bits()) != 0 {
            return Err(Error::Unimplemented);
        }
        let wait_any = (flags & MagmaSemaphoreWaitFlags::WaitAny.bits()) != 0;

        const ZX_WAIT_MANY_MAX_ITEMS: usize = 64;

        let mut events: Vec<Arc<FuchsiaEvent>> = Vec::with_capacity(semaphores.len());
        let mut connections: Vec<Arc<PrimaryConnection>> = Vec::new();
        for sem in semaphores {
            let fsem = sem
                .as_any()
                .and_then(|a| a.downcast_ref::<FuchsiaSemaphore>())
                .ok_or(Error::InvalidArgs)?;
            events.push(fsem.current_event()?);
            let raw_ch = fsem.connection.primary_raw();
            if !connections.iter().any(|c| c.primary_raw() == raw_ch) {
                connections.push(fsem.connection.clone());
            }
        }

        let deadline: zx_time_t = if rel_timeout_ns == 0 {
            0
        } else if rel_timeout_ns >= i64::MAX as u64 {
            i64::MAX
        } else {
            // SAFETY: Zircon syscall with no pointer arguments.
            unsafe { zx_deadline_after(rel_timeout_ns as zx_duration_t) }
        };

        if wait_any {
            if events.len() + connections.len() > ZX_WAIT_MANY_MAX_ITEMS {
                return Err(Error::InvalidArgs);
            }
            let mut wait_items: Vec<ZxWaitItem> =
                Vec::with_capacity(events.len() + connections.len());
            for ev in &events {
                wait_items.push(ZxWaitItem {
                    handle: ev.event.raw(),
                    waitfor: ZX_EVENT_SIGNALED,
                    pending: 0,
                });
            }
            for conn in &connections {
                wait_items.push(ZxWaitItem {
                    handle: conn.primary_raw(),
                    waitfor: ZX_CHANNEL_PEER_CLOSED,
                    pending: 0,
                });
            }
            // SAFETY: `events` and `connections` keep all handles alive across the wait.
            let status =
                unsafe { zx_object_wait_many(wait_items.as_mut_ptr(), wait_items.len(), deadline) };
            zx_status_to_result(status)?;
            if wait_items[..events.len()]
                .iter()
                .any(|item| (item.pending & ZX_EVENT_SIGNALED) != 0)
            {
                return Ok(());
            }
            for (item, conn) in wait_items[events.len()..].iter().zip(connections.iter()) {
                if (item.pending & ZX_CHANNEL_PEER_CLOSED) != 0 {
                    conn.log_peer_closed();
                    return Err(Error::ContextKilled);
                }
            }
            return Err(Error::InternalError);
        }

        // WAIT_ALL: batch up to (ZX_WAIT_MANY_MAX_ITEMS - connections.len())
        // unsignaled events per zx_object_wait_many call until all are signaled.
        let max_batch = ZX_WAIT_MANY_MAX_ITEMS
            .checked_sub(connections.len())
            .filter(|&n| n > 0)
            .ok_or(Error::InvalidArgs)?;
        let mut remaining: Vec<usize> = (0..events.len()).collect();
        let mut wait_items: Vec<ZxWaitItem> = Vec::with_capacity(ZX_WAIT_MANY_MAX_ITEMS);

        while !remaining.is_empty() {
            let batch_len = remaining.len().min(max_batch);
            wait_items.clear();
            for &idx in &remaining[..batch_len] {
                wait_items.push(ZxWaitItem {
                    handle: events[idx].event.raw(),
                    waitfor: ZX_EVENT_SIGNALED,
                    pending: 0,
                });
            }
            for conn in &connections {
                wait_items.push(ZxWaitItem {
                    handle: conn.primary_raw(),
                    waitfor: ZX_CHANNEL_PEER_CLOSED,
                    pending: 0,
                });
            }
            // SAFETY: `events` and `connections` keep all handles alive across the wait.
            let status =
                unsafe { zx_object_wait_many(wait_items.as_mut_ptr(), wait_items.len(), deadline) };
            zx_status_to_result(status)?;

            let mut any_signaled = false;
            let mut next_remaining = Vec::with_capacity(remaining.len());
            for (pos, &idx) in remaining[..batch_len].iter().enumerate() {
                if (wait_items[pos].pending & ZX_EVENT_SIGNALED) != 0 {
                    any_signaled = true;
                } else {
                    next_remaining.push(idx);
                }
            }
            next_remaining.extend_from_slice(&remaining[batch_len..]);
            remaining = next_remaining;

            if remaining.is_empty() {
                return Ok(());
            }
            for (item, conn) in wait_items[batch_len..].iter().zip(connections.iter()) {
                if (item.pending & ZX_CHANNEL_PEER_CLOSED) != 0 {
                    conn.log_peer_closed();
                    return Err(Error::ContextKilled);
                }
            }
            if !any_signaled {
                return Err(Error::InternalError);
            }
        }
        Ok(())
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }

    fn signal(&self) -> Result<()> {
        let ev = self.current_event()?;
        let status = unsafe { zx_object_signal(ev.event.raw(), 0, ZX_EVENT_SIGNALED) };
        zx_status_to_result(status)
    }

    fn reset(&self) -> Result<()> {
        if !self.use_flags.contains(MagmaSemaphoreUseFlags::Exportable) {
            // Replace the underlying event with a fresh unsignaled one so that
            // an immediate reset after submit (e.g. vk_queue.c) cannot clear
            // ZX_EVENT_SIGNALED before the MSD consumes an in-flight wait on
            // the previous event. Primary.ReleaseObject on the dropped old
            // event is ordered strictly after prior ExecuteCommand messages on
            // the FIFO Primary channel.
            let mut event_raw: zx_handle_t = ZX_HANDLE_INVALID;
            let status = unsafe { zx_event_create(0, &mut event_raw) };
            zx_status_to_result(status)?;
            let new_event = Arc::new(FuchsiaEvent::from_event(
                self.connection.clone(),
                ZxHandle::new(event_raw),
            )?);
            let old_event = {
                let mut guard = self.inner.lock().map_err(|_| Error::InternalError)?;
                std::mem::replace(&mut *guard, new_event)
            };
            drop(old_event);
            return Ok(());
        }

        let ev = self.current_event()?;
        let status = unsafe { zx_object_signal(ev.event.raw(), ZX_EVENT_SIGNALED, 0) };
        zx_status_to_result(status)
    }

    fn export_fence(&self) -> Result<MagmaGpuHandle> {
        let ev = self.current_event()?;
        let mut dup_raw: zx_handle_t = ZX_HANDLE_INVALID;
        let status =
            unsafe { zx_handle_duplicate(ev.event.raw(), ZX_RIGHT_SAME_RIGHTS, &mut dup_raw) };
        zx_status_to_result(status)?;
        let os_handle = unsafe { OwnedDescriptor::from_raw_descriptor(dup_raw as RawDescriptor) };
        Ok(MagmaGpuHandle {
            os_handle,
            handle_type: MagmaHandleType::SignalZircon.bits(),
        })
    }

    fn import(&self, handle: MagmaGpuHandle) -> Result<()> {
        let event_raw = handle.os_handle.into_raw_descriptor() as zx_handle_t;
        if event_raw == ZX_HANDLE_INVALID {
            return Err(Error::InvalidArgs);
        }
        let new_event = Arc::new(FuchsiaEvent::from_event(
            self.connection.clone(),
            ZxHandle::new(event_raw),
        )?);
        let mut guard = self.inner.lock().map_err(|_| Error::InternalError)?;
        *guard = new_event;
        Ok(())
    }

    fn as_raw_handle(&self) -> Option<u32> {
        self.current_event().ok().map(|ev| ev.event.raw())
    }

    fn object_id(&self) -> Option<u64> {
        self.current_event().ok().map(|ev| ev.object_id)
    }

    fn use_flags(&self) -> MagmaSemaphoreUseFlags {
        self.use_flags
    }
}

impl AsVirtioSemaphore for FuchsiaSemaphore {}
impl BackendSemaphore for FuchsiaSemaphore {}

// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::any::Any;
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::time::Duration;
use std::time::Instant;

use crate::util::Handle as MagmaGpuHandle;
use zerocopy::IntoBytes;

use crate::magma::encoder::Encoder;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::protocol::MagmaCommandHeader;
use crate::magma::protocol::MagmaSemaphoreType;
use crate::magma::protocol::MagmaSemaphoreUseFlags;
use crate::magma::protocol::MagmaSemaphoreWaitFlags;
use crate::magma::protocol::SemaphoreRelease;
use crate::magma::protocol::SemaphoreReset;
use crate::magma::protocol::SemaphoreSignal;
use crate::magma::protocol::SemaphoreTimelineSignal;
use crate::magma::protocol::VirtioCreateFence;
use crate::magma::protocol::MAGMA_OPCODE_SEMAPHORE_RELEASE;
use crate::magma::protocol::MAGMA_OPCODE_SEMAPHORE_RESET;
use crate::magma::protocol::MAGMA_OPCODE_SEMAPHORE_SIGNAL;
use crate::magma::protocol::MAGMA_OPCODE_SEMAPHORE_TIMELINE_SIGNAL;
use crate::magma::protocol::MAGMA_OPCODE_VIRTIO_CREATE_FENCE;
use crate::magma::protocol::MAGMA_TIMEOUT_INFINITE;
use crate::magma::ring::RingDeps;
use crate::magma::ring::RingSeqno;
use crate::magma::traits::AsVirtioSemaphore;
use crate::magma::traits::BackendSemaphore;
use crate::magma::traits::GenericSemaphore;
use crate::magma::traits::VirtioSemaphore;
use crate::magma::traits::VirtioSemaphoreOp;
use crate::magma::virtgpu_shared::device::VirtioGpu;
use crate::magma::virtgpu_shared::VirtioGpuTransport;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemaphoreState {
    Unsubmitted,
    CpuSignaled,
    Imported,
    Submitted {
        sync: RingSeqno,
        fence_created: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitProbe {
    Satisfied,
    NeedsGpuWait,
    Unsubmitted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemaphoreResetInfo {
    pub needs_host_reset: bool,
    pub needs_guest_syncobj_reset: bool,
    pub used_rings: RingDeps,
}

pub struct SemaphoreInner {
    pub state: SemaphoreState,
    pub timeline_point: u64,
    pub pending_point: u64,
    pub used_rings: RingDeps,
    pub signal_rings: RingDeps,
}

pub struct SemaphoreTracker {
    inner: Mutex<SemaphoreInner>,
    condvar: Condvar,
}

pub struct VirtioGpuSemaphore<T: VirtioGpuTransport> {
    pub device: Arc<VirtioGpu<T>>,
    pub object_id: u32,
    pub guest_syncobj_handle: u32,
    pub use_flags: MagmaSemaphoreUseFlags,
    pub sync_type: MagmaSemaphoreType,
    pub tracker: SemaphoreTracker,
}

impl SemaphoreTracker {
    pub fn new(initial_point: u64) -> SemaphoreTracker {
        let initial_state = if initial_point > 0 {
            SemaphoreState::CpuSignaled
        } else {
            SemaphoreState::Unsubmitted
        };
        SemaphoreTracker {
            inner: Mutex::new(SemaphoreInner {
                state: initial_state,
                timeline_point: initial_point,
                pending_point: initial_point,
                used_rings: RingDeps::new(),
                signal_rings: RingDeps::new(),
            }),
            condvar: Condvar::new(),
        }
    }

    pub fn used_rings(&self) -> RingDeps {
        self.inner
            .lock()
            .map(|inner| inner.used_rings.clone())
            .unwrap_or_default()
    }

    pub fn take_used_rings(&self) -> RingDeps {
        self.inner
            .lock()
            .map(|mut inner| std::mem::take(&mut inner.used_rings))
            .unwrap_or_default()
    }

    pub fn append_signal_ring_deps(&self, deps: &mut RingDeps) {
        if let Ok(inner) = self.inner.lock() {
            deps.merge(&inner.signal_rings);
        }
    }

    pub fn has_imported_fence(&self) -> bool {
        self.inner
            .lock()
            .map(|inner| inner.state == SemaphoreState::Imported)
            .unwrap_or(false)
    }

    pub fn last_ring_idx(&self) -> u32 {
        self.inner
            .lock()
            .map(|inner| match inner.state {
                SemaphoreState::Submitted { sync, .. } => sync.ring_idx,
                _ => 0,
            })
            .unwrap_or(0)
    }

    pub fn record_submission(&self, op: VirtioSemaphoreOp) {
        if let Ok(mut inner) = self.inner.lock() {
            match op {
                VirtioSemaphoreOp::Wait(sync) => {
                    inner.used_rings.record_queue(sync);
                }
                VirtioSemaphoreOp::Signal { sync, point } => {
                    inner.used_rings.record_queue(sync);
                    inner.signal_rings.record_queue(sync);
                    inner.state = SemaphoreState::Submitted {
                        sync,
                        fence_created: false,
                    };
                    if point > inner.pending_point {
                        inner.pending_point = point;
                    }
                    self.condvar.notify_all();
                }
            }
        }
    }

    fn wait_while<'a, F>(
        &'a self,
        mut guard: MutexGuard<'a, SemaphoreInner>,
        rel_timeout_ns: u64,
        mut should_wait: F,
    ) -> Result<MutexGuard<'a, SemaphoreInner>>
    where
        F: FnMut(&SemaphoreInner) -> bool,
    {
        if !should_wait(&guard) {
            return Ok(guard);
        }
        if rel_timeout_ns == 0 {
            return Err(Error::TimedOut);
        }
        let deadline = if rel_timeout_ns == MAGMA_TIMEOUT_INFINITE {
            None
        } else {
            Instant::now().checked_add(Duration::from_nanos(rel_timeout_ns))
        };
        while should_wait(&guard) {
            match deadline {
                None => {
                    guard = self.condvar.wait(guard).map_err(|_| Error::InternalError)?;
                }
                Some(dl) => {
                    let remaining = dl.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        return Err(Error::TimedOut);
                    }
                    let (next_guard, wait_res) = self
                        .condvar
                        .wait_timeout(guard, remaining)
                        .map_err(|_| Error::InternalError)?;
                    guard = next_guard;
                    if !should_wait(&guard) {
                        return Ok(guard);
                    }
                    if wait_res.timed_out() {
                        return Err(Error::TimedOut);
                    }
                }
            }
        }
        Ok(guard)
    }

    pub fn wait_for_submission<F>(
        &self,
        rel_timeout_ns: u64,
        create_fence_for_ring: F,
    ) -> Result<SemaphoreState>
    where
        F: FnOnce(RingSeqno) -> Result<()>,
    {
        let inner = self.inner.lock().map_err(|_| Error::InternalError)?;
        let mut inner = self.wait_while(inner, rel_timeout_ns, |s| {
            s.state == SemaphoreState::Unsubmitted
        })?;

        if let SemaphoreState::Submitted {
            sync,
            fence_created: false,
        } = inner.state
        {
            create_fence_for_ring(sync)?;
            inner.state = SemaphoreState::Submitted {
                sync,
                fence_created: true,
            };
        }

        Ok(inner.state)
    }

    /// Waits until a binary semaphore's state is no longer `Unsubmitted`, without
    /// creating a host fence or waiting for GPU execution.
    pub fn wait_for_pending(&self, rel_timeout_ns: u64) -> Result<()> {
        let inner = self.inner.lock().map_err(|_| Error::InternalError)?;
        let _inner = self.wait_while(inner, rel_timeout_ns, |s| {
            s.state == SemaphoreState::Unsubmitted
        })?;
        Ok(())
    }

    /// Waits until `timeline_point >= point` or `pending_point >= point`.
    /// Returns `Ok(true)` if `timeline_point >= point` is already satisfied in userspace,
    /// or `Ok(false)` if the caller should now wait on the underlying GPU fence.
    pub fn wait_for_timeline_point(&self, point: u64, rel_timeout_ns: u64) -> Result<bool> {
        if point == 0 {
            return Ok(true);
        }
        let inner = self.inner.lock().map_err(|_| Error::InternalError)?;
        if inner.timeline_point >= point {
            return Ok(true);
        }
        let inner = self.wait_while(inner, rel_timeout_ns, |s| {
            s.timeline_point < point && s.pending_point < point
        })?;
        Ok(inner.timeline_point >= point)
    }

    /// Non-blockingly inspects semaphore readiness and ensures a host fence is
    /// created if the semaphore is already submitted and needs a GPU wait.
    pub fn try_prepare_wait<F>(
        &self,
        is_timeline: bool,
        point: u64,
        wait_pending: bool,
        create_fence_for_ring: F,
    ) -> Result<WaitProbe>
    where
        F: FnOnce(RingSeqno) -> Result<()>,
    {
        let mut inner = self.inner.lock().map_err(|_| Error::InternalError)?;
        if is_timeline {
            if point == 0 || inner.timeline_point >= point {
                return Ok(WaitProbe::Satisfied);
            }
            if inner.pending_point < point {
                return Ok(WaitProbe::Unsubmitted);
            }
            if wait_pending {
                return Ok(WaitProbe::Satisfied);
            }
            match inner.state {
                SemaphoreState::CpuSignaled => Ok(WaitProbe::Satisfied),
                SemaphoreState::Unsubmitted => Ok(WaitProbe::Unsubmitted),
                SemaphoreState::Imported => Ok(WaitProbe::NeedsGpuWait),
                SemaphoreState::Submitted {
                    sync,
                    fence_created,
                } => {
                    if !fence_created {
                        create_fence_for_ring(sync)?;
                        inner.state = SemaphoreState::Submitted {
                            sync,
                            fence_created: true,
                        };
                    }
                    Ok(WaitProbe::NeedsGpuWait)
                }
            }
        } else {
            match inner.state {
                SemaphoreState::Unsubmitted => Ok(WaitProbe::Unsubmitted),
                SemaphoreState::CpuSignaled => Ok(WaitProbe::Satisfied),
                SemaphoreState::Imported => {
                    if wait_pending {
                        Ok(WaitProbe::Satisfied)
                    } else {
                        Ok(WaitProbe::NeedsGpuWait)
                    }
                }
                SemaphoreState::Submitted {
                    sync,
                    fence_created,
                } => {
                    if wait_pending {
                        return Ok(WaitProbe::Satisfied);
                    }
                    if !fence_created {
                        create_fence_for_ring(sync)?;
                        inner.state = SemaphoreState::Submitted {
                            sync,
                            fence_created: true,
                        };
                    }
                    Ok(WaitProbe::NeedsGpuWait)
                }
            }
        }
    }

    pub fn complete_gpu_wait(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            if inner.pending_point > inner.timeline_point {
                inner.timeline_point = inner.pending_point;
            }
        }
    }

    pub fn mark_cpu_signaled(&self, point: Option<u64>, synced_rings: &RingDeps) -> Result<()> {
        let mut inner = self.inner.lock().map_err(|_| Error::InternalError)?;
        inner.used_rings.clear_up_to(synced_rings);
        inner.signal_rings.clear_up_to(synced_rings);
        if let Some(pt) = point {
            if pt > inner.timeline_point {
                inner.timeline_point = pt;
            }
            if pt > inner.pending_point {
                inner.pending_point = pt;
            }
        }
        inner.state = SemaphoreState::CpuSignaled;
        self.condvar.notify_all();
        Ok(())
    }

    pub fn mark_imported(&self) -> Result<()> {
        let mut inner = self.inner.lock().map_err(|_| Error::InternalError)?;
        inner.signal_rings.clear();
        inner.state = SemaphoreState::Imported;
        self.condvar.notify_all();
        Ok(())
    }

    pub fn timeline_query(&self) -> Result<u64> {
        let inner = self.inner.lock().map_err(|_| Error::InternalError)?;
        Ok(inner.timeline_point.max(inner.pending_point))
    }

    pub fn reset(&self) -> Result<SemaphoreResetInfo> {
        let mut inner = self.inner.lock().map_err(|_| Error::InternalError)?;
        let needs_host_reset = inner.state != SemaphoreState::Unsubmitted;
        let needs_guest_syncobj_reset = matches!(
            inner.state,
            SemaphoreState::CpuSignaled
                | SemaphoreState::Imported
                | SemaphoreState::Submitted {
                    fence_created: true,
                    ..
                }
        );
        let used_rings = std::mem::take(&mut inner.used_rings);
        inner.signal_rings.clear();
        inner.state = SemaphoreState::Unsubmitted;
        inner.timeline_point = 0;
        inner.pending_point = 0;
        Ok(SemaphoreResetInfo {
            needs_host_reset,
            needs_guest_syncobj_reset,
            used_rings,
        })
    }
}

fn remaining_timeout_ns(start: Option<Instant>, rel_timeout_ns: u64) -> u64 {
    match start {
        Some(t) => {
            let elapsed = t.elapsed().as_nanos().min(u64::MAX as u128) as u64;
            rel_timeout_ns.saturating_sub(elapsed)
        }
        None => rel_timeout_ns,
    }
}

impl<T: VirtioGpuTransport> VirtioGpuSemaphore<T> {
    fn create_fence_for_ring(&self, sync: RingSeqno) -> Result<()> {
        if sync.ring_idx == 0 {
            return Err(Error::Unimplemented);
        }
        let req = VirtioCreateFence {
            header: MagmaCommandHeader {
                opcode: MAGMA_OPCODE_VIRTIO_CREATE_FENCE,
                size: std::mem::size_of::<VirtioCreateFence>() as u32,
                p_next: 0,
            },
            ring_idx: sync.ring_idx,
            guest_sync_id: self.object_id,
            wait_seqno: sync.seqno,
        };
        self.device.submit_encoded_cmd(
            req.as_bytes(),
            sync.ring_idx,
            &[],
            &[self.guest_syncobj_handle],
        )
    }

    fn wait_for_submission(&self, rel_timeout_ns: u64) -> Result<SemaphoreState> {
        self.tracker
            .wait_for_submission(rel_timeout_ns, |sync| self.create_fence_for_ring(sync))
    }
}

impl<T: VirtioGpuTransport> GenericSemaphore for VirtioGpuSemaphore<T> {
    fn get_type(&self) -> MagmaSemaphoreType {
        self.sync_type
    }

    fn wait(&self, rel_timeout_ns: u64) -> Result<()> {
        let start =
            (rel_timeout_ns != 0 && rel_timeout_ns != MAGMA_TIMEOUT_INFINITE).then(Instant::now);
        let state = self.wait_for_submission(rel_timeout_ns)?;
        if state == SemaphoreState::CpuSignaled {
            return Ok(());
        }
        if self.guest_syncobj_handle == 0 {
            return Err(Error::InvalidArgs);
        }
        let remaining = remaining_timeout_ns(start, rel_timeout_ns);
        self.device
            .transport
            .syncobj_wait(self.guest_syncobj_handle, remaining)?;
        self.tracker.complete_gpu_wait();
        Ok(())
    }

    fn signal(&self) -> Result<()> {
        let prior_rings = self.tracker.used_rings();
        let req = SemaphoreSignal {
            header: MagmaCommandHeader {
                opcode: MAGMA_OPCODE_SEMAPHORE_SIGNAL,
                size: std::mem::size_of::<SemaphoreSignal>() as u32,
                p_next: 0,
            },
            semaphore: self.object_id,
            _padding: 0,
        };
        self.device
            .submit_cpu_cmd(req, &prior_rings, Encoder::encode_semaphore_signal)?;
        if self.guest_syncobj_handle != 0 {
            self.device
                .transport
                .syncobj_signal(self.guest_syncobj_handle)?;
        }
        let res = self.tracker.mark_cpu_signaled(None, &prior_rings);
        self.device.notify_semaphore_change();
        res
    }

    fn reset(&self) -> Result<()> {
        let reset_info = self.tracker.reset()?;
        if reset_info.needs_host_reset {
            let req = SemaphoreReset {
                header: MagmaCommandHeader {
                    opcode: MAGMA_OPCODE_SEMAPHORE_RESET,
                    size: std::mem::size_of::<SemaphoreReset>() as u32,
                    p_next: 0,
                },
                semaphore: self.object_id,
                _padding: 0,
            };
            self.device.submit_cpu_cmd(
                req,
                &reset_info.used_rings,
                Encoder::encode_semaphore_reset,
            )?;
        }
        if reset_info.needs_guest_syncobj_reset && self.guest_syncobj_handle != 0 {
            self.device
                .transport
                .syncobj_reset(self.guest_syncobj_handle)?;
        }
        Ok(())
    }

    fn timeline_wait(&self, point: u64, rel_timeout_ns: u64, flags: u32) -> Result<()> {
        let wait_pending = (flags & MagmaSemaphoreWaitFlags::WaitPending.bits()) != 0;
        if self.sync_type == MagmaSemaphoreType::Binary {
            if wait_pending {
                return self.tracker.wait_for_pending(rel_timeout_ns);
            }
            return self.wait(rel_timeout_ns);
        }
        let start =
            (rel_timeout_ns != 0 && rel_timeout_ns != MAGMA_TIMEOUT_INFINITE).then(Instant::now);
        if self
            .tracker
            .wait_for_timeline_point(point, rel_timeout_ns)?
            || wait_pending
        {
            return Ok(());
        }
        self.wait(remaining_timeout_ns(start, rel_timeout_ns))
    }

    fn wait_many(
        &self,
        semaphores: &[&Arc<dyn BackendSemaphore>],
        points: Option<&[u64]>,
        flags: u32,
        rel_timeout_ns: u64,
    ) -> Result<()> {
        if semaphores.is_empty() {
            return Ok(());
        }
        let wait_any = (flags & MagmaSemaphoreWaitFlags::WaitAny.bits()) != 0;
        let wait_pending = (flags & MagmaSemaphoreWaitFlags::WaitPending.bits()) != 0;

        let mut vsems: Vec<&VirtioGpuSemaphore<T>> = Vec::with_capacity(semaphores.len());
        for sem in semaphores {
            let vsem = sem
                .as_any()
                .and_then(|a| a.downcast_ref::<VirtioGpuSemaphore<T>>())
                .ok_or(Error::InvalidArgs)?;
            if !Arc::ptr_eq(&self.device, &vsem.device) {
                return Err(Error::InvalidArgs);
            }
            vsems.push(vsem);
        }

        let start =
            (rel_timeout_ns != 0 && rel_timeout_ns != MAGMA_TIMEOUT_INFINITE).then(Instant::now);

        if !wait_any {
            let mut gpu_waits: Vec<(&VirtioGpuSemaphore<T>, u32)> = Vec::new();
            for (i, &vsem) in vsems.iter().enumerate() {
                let remaining = remaining_timeout_ns(start, rel_timeout_ns);
                if vsem.sync_type == MagmaSemaphoreType::Timeline {
                    let pt = points.map_or(0, |pts| pts[i]);
                    if pt == 0 {
                        continue;
                    }
                    if vsem.tracker.wait_for_timeline_point(pt, remaining)? || wait_pending {
                        continue;
                    }
                } else if wait_pending {
                    vsem.tracker.wait_for_pending(remaining)?;
                    continue;
                }
                let remaining = remaining_timeout_ns(start, rel_timeout_ns);
                let state = vsem.wait_for_submission(remaining)?;
                if state == SemaphoreState::CpuSignaled {
                    continue;
                }
                if vsem.guest_syncobj_handle == 0 {
                    return Err(Error::InvalidArgs);
                }
                gpu_waits.push((vsem, vsem.guest_syncobj_handle));
            }
            if gpu_waits.is_empty() {
                return Ok(());
            }
            let handles: Vec<u32> = gpu_waits.iter().map(|&(_, h)| h).collect();
            let remaining = remaining_timeout_ns(start, rel_timeout_ns);
            self.device
                .transport
                .syncobj_wait_many(&handles, false, remaining)?;
            for (vsem, _) in gpu_waits {
                vsem.tracker.complete_gpu_wait();
            }
            return Ok(());
        }

        // WAIT_ANY
        loop {
            // Snapshot epoch before probing individual trackers so any concurrent
            // signal or submission cannot be lost before waiting on the condvar.
            let epoch = *self
                .device
                .semaphore_notify
                .0
                .lock()
                .map_err(|_| Error::InternalError)?;

            let mut gpu_waits: Vec<(&VirtioGpuSemaphore<T>, u32)> = Vec::new();
            let mut has_unsubmitted = false;

            for (i, &vsem) in vsems.iter().enumerate() {
                let is_timeline = vsem.sync_type == MagmaSemaphoreType::Timeline;
                let pt = if is_timeline {
                    points.map_or(0, |pts| pts[i])
                } else {
                    0
                };
                match vsem
                    .tracker
                    .try_prepare_wait(is_timeline, pt, wait_pending, |sync| {
                        vsem.create_fence_for_ring(sync)
                    })? {
                    WaitProbe::Satisfied => return Ok(()),
                    WaitProbe::NeedsGpuWait => {
                        if vsem.guest_syncobj_handle == 0 {
                            return Err(Error::InvalidArgs);
                        }
                        gpu_waits.push((vsem, vsem.guest_syncobj_handle));
                    }
                    WaitProbe::Unsubmitted => has_unsubmitted = true,
                }
            }

            let remaining = remaining_timeout_ns(start, rel_timeout_ns);

            if !gpu_waits.is_empty() && !has_unsubmitted {
                let handles: Vec<u32> = gpu_waits.iter().map(|&(_, h)| h).collect();
                let ready = self
                    .device
                    .transport
                    .syncobj_wait_many(&handles, true, remaining)?;
                for idx in ready {
                    if let Some(&(vsem, _)) = gpu_waits.get(idx) {
                        vsem.tracker.complete_gpu_wait();
                    }
                }
                return Ok(());
            }

            if gpu_waits.is_empty() {
                if rel_timeout_ns == 0 {
                    return Err(Error::TimedOut);
                }
                let guard = self
                    .device
                    .semaphore_notify
                    .0
                    .lock()
                    .map_err(|_| Error::InternalError)?;
                if *guard != epoch {
                    continue;
                }
                if rel_timeout_ns == MAGMA_TIMEOUT_INFINITE {
                    drop(
                        self.device
                            .semaphore_notify
                            .1
                            .wait(guard)
                            .map_err(|_| Error::InternalError)?,
                    );
                } else {
                    let rem = remaining_timeout_ns(start, rel_timeout_ns);
                    if rem == 0 {
                        return Err(Error::TimedOut);
                    }
                    let (next_guard, wait_res) = self
                        .device
                        .semaphore_notify
                        .1
                        .wait_timeout(guard, Duration::from_nanos(rem))
                        .map_err(|_| Error::InternalError)?;
                    if wait_res.timed_out() && *next_guard == epoch {
                        return Err(Error::TimedOut);
                    }
                }
                continue;
            }

            // Mixed case: some semaphores have live GPU fences and some are still
            // unsubmitted. Bound each GPU wait slice so concurrent CPU signals or
            // submissions on the unsubmitted semaphores are observed promptly.
            const MIXED_SLICE_NS: u64 = 1_000_000;
            let slice_ns = if rel_timeout_ns == 0 {
                0
            } else if rel_timeout_ns == MAGMA_TIMEOUT_INFINITE {
                MIXED_SLICE_NS
            } else {
                remaining.min(MIXED_SLICE_NS)
            };
            let handles: Vec<u32> = gpu_waits.iter().map(|&(_, h)| h).collect();
            match self
                .device
                .transport
                .syncobj_wait_many(&handles, true, slice_ns)
            {
                Ok(ready) => {
                    for idx in ready {
                        if let Some(&(vsem, _)) = gpu_waits.get(idx) {
                            vsem.tracker.complete_gpu_wait();
                        }
                    }
                    return Ok(());
                }
                Err(Error::TimedOut) => {
                    if rel_timeout_ns == 0
                        || (start.is_some() && remaining_timeout_ns(start, rel_timeout_ns) == 0)
                    {
                        return Err(Error::TimedOut);
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }

    fn timeline_signal(&self, point: u64) -> Result<()> {
        let prior_rings = self.tracker.used_rings();
        let req = SemaphoreTimelineSignal {
            header: MagmaCommandHeader {
                opcode: MAGMA_OPCODE_SEMAPHORE_TIMELINE_SIGNAL,
                size: std::mem::size_of::<SemaphoreTimelineSignal>() as u32,
                p_next: 0,
            },
            semaphore: self.object_id,
            _pad0: 0,
            point,
        };
        self.device
            .submit_cpu_cmd(req, &prior_rings, Encoder::encode_semaphore_timeline_signal)?;
        if self.guest_syncobj_handle != 0 {
            self.device
                .transport
                .syncobj_signal(self.guest_syncobj_handle)?;
        }
        let res = self.tracker.mark_cpu_signaled(Some(point), &prior_rings);
        self.device.notify_semaphore_change();
        res
    }

    fn timeline_query(&self) -> Result<u64> {
        self.tracker.timeline_query()
    }

    fn export_fence(&self) -> Result<MagmaGpuHandle> {
        let state = self.wait_for_submission(MAGMA_TIMEOUT_INFINITE)?;
        if self.guest_syncobj_handle == 0 {
            return Err(Error::Unimplemented);
        }
        self.device.transport.syncobj_export(
            self.guest_syncobj_handle,
            state == SemaphoreState::CpuSignaled,
        )
    }

    fn import(&self, handle: MagmaGpuHandle) -> Result<()> {
        if self.guest_syncobj_handle == 0 {
            return Err(Error::InvalidArgs);
        }
        self.device
            .transport
            .syncobj_import(self.guest_syncobj_handle, handle)?;
        let res = self.tracker.mark_imported();
        self.device.notify_semaphore_change();
        res
    }

    fn as_raw_handle(&self) -> Option<u32> {
        Some(self.object_id)
    }

    fn use_flags(&self) -> MagmaSemaphoreUseFlags {
        self.use_flags
    }
}

impl<T: VirtioGpuTransport> VirtioSemaphore for VirtioGpuSemaphore<T> {
    fn host_object_id(&self) -> u32 {
        self.object_id
    }

    fn guest_syncobj_handle(&self) -> u32 {
        self.guest_syncobj_handle
    }

    fn has_imported_fence(&self) -> bool {
        self.tracker.has_imported_fence()
    }

    fn last_ring_idx(&self) -> u32 {
        self.tracker.last_ring_idx()
    }

    fn append_signal_ring_deps(&self, deps: &mut RingDeps) {
        self.tracker.append_signal_ring_deps(deps);
    }

    fn record_submission(&self, op: VirtioSemaphoreOp) {
        self.tracker.record_submission(op);
        if matches!(op, VirtioSemaphoreOp::Signal { .. }) {
            self.device.notify_semaphore_change();
        }
    }
}

impl<T: VirtioGpuTransport> AsVirtioSemaphore for VirtioGpuSemaphore<T> {
    fn as_virtio_semaphore(&self) -> Option<&dyn VirtioSemaphore> {
        Some(self)
    }
}

impl<T: VirtioGpuTransport> Drop for VirtioGpuSemaphore<T> {
    fn drop(&mut self) {
        let used_rings = self.tracker.take_used_rings();
        if self.guest_syncobj_handle != 0 {
            self.device
                .transport
                .syncobj_destroy(self.guest_syncobj_handle);
        }
        let req = SemaphoreRelease {
            header: MagmaCommandHeader {
                opcode: MAGMA_OPCODE_SEMAPHORE_RELEASE,
                size: std::mem::size_of::<SemaphoreRelease>() as u32,
                p_next: 0,
            },
            semaphore: self.object_id,
            _padding: 0,
        };
        let _ = self
            .device
            .submit_cpu_cmd(req, &used_rings, Encoder::encode_semaphore_release);
    }
}

impl<T: VirtioGpuTransport> BackendSemaphore for VirtioGpuSemaphore<T> {}

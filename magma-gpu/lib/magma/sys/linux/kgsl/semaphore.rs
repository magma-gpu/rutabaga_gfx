// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::any::Any;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;

use crate::magma::defines::MagmaCreateSemaphoreInfo;
use crate::magma::defines::MagmaSemaphoreWaitFlags;
use crate::magma::defines::MagmaSyncType;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::protocol::MagmaSemaphoreUseFlags;
use crate::magma::protocol::MAGMA_TIMEOUT_INFINITE;
use crate::magma::sys::linux::kgsl::ioctl;
use crate::magma::traits::AsVirtioSemaphore;
use crate::magma::traits::BackendPhysicalDevice;
use crate::magma::traits::BackendSemaphore;
use crate::magma::traits::GenericSemaphore;
use crate::util::AsRawDescriptor;
use crate::util::Handle as MagmaGpuHandle;

struct KgslSyncInner {
    syncsource_id: u32,
    fence_fd: i32,
    cpu_signaled: bool,
    cpu_timeline_point: u64,
    completed_timeline_point: u64,
    submitted_timeline_point: u64,
    point_fences: BTreeMap<u64, i32>,
}

impl KgslSyncInner {
    fn refresh_completed_points(&mut self) {
        while let Some((&pt, &pfd)) = self.point_fences.iter().next() {
            if ioctl::poll_fence_fd(pfd, 0).is_ok() {
                self.point_fences.remove(&pt);
                ioctl::close_fence_fd(pfd);
                if pt > self.completed_timeline_point {
                    self.completed_timeline_point = pt;
                }
            } else {
                break;
            }
        }
    }

    fn effective_timeline_point(&mut self) -> u64 {
        self.refresh_completed_points();
        self.completed_timeline_point.max(self.cpu_timeline_point)
    }
}

pub struct KgslSemaphore {
    physical_device: Arc<dyn BackendPhysicalDevice>,
    sync_type: MagmaSyncType,
    use_flags: MagmaSemaphoreUseFlags,
    inner: Mutex<KgslSyncInner>,
    condvar: Condvar,
    notify: Arc<(Mutex<u64>, Condvar)>,
}

impl KgslSemaphore {
    fn notify_change(&self) {
        self.condvar.notify_all();
        if let Ok(mut epoch) = self.notify.0.lock() {
            *epoch = epoch.wrapping_add(1);
            self.notify.1.notify_all();
        }
    }

    pub fn new(
        physical_device: Arc<dyn BackendPhysicalDevice>,
        info: &MagmaCreateSemaphoreInfo,
        notify: Arc<(Mutex<u64>, Condvar)>,
    ) -> Result<KgslSemaphore> {
        let fd = physical_device.as_fd().unwrap();
        let syncsource_id = ioctl::syncsource_create_only(fd)?;
        let sync_type = MagmaSyncType::from(info.semaphore_type);
        let mut fence_fd = -1;
        let mut cpu_signaled = false;
        if info.initial_point > 0 {
            if let Ok(new_fd) = ioctl::syncsource_create_fence(fd, syncsource_id) {
                let _ = ioctl::syncsource_signal_fence(fd, syncsource_id, new_fd);
                fence_fd = new_fd;
            }
            cpu_signaled = true;
        }
        Ok(KgslSemaphore {
            physical_device,
            sync_type,
            use_flags: info.use_flags,
            inner: Mutex::new(KgslSyncInner {
                syncsource_id,
                fence_fd,
                cpu_signaled,
                cpu_timeline_point: info.initial_point,
                completed_timeline_point: info.initial_point,
                submitted_timeline_point: info.initial_point,
                point_fences: BTreeMap::new(),
            }),
            condvar: Condvar::new(),
            notify,
        })
    }

    pub fn from_import(
        physical_device: Arc<dyn BackendPhysicalDevice>,
        handle: &MagmaGpuHandle,
        notify: Arc<(Mutex<u64>, Condvar)>,
    ) -> Result<KgslSemaphore> {
        let dup_fd = ioctl::dup_fence_fd(handle.os_handle.as_raw_descriptor())?;
        Ok(KgslSemaphore {
            physical_device,
            sync_type: MagmaSyncType::Binary,
            use_flags: MagmaSemaphoreUseFlags::Exportable | MagmaSemaphoreUseFlags::Fence,
            inner: Mutex::new(KgslSyncInner {
                syncsource_id: 0,
                fence_fd: dup_fd,
                cpu_signaled: false,
                cpu_timeline_point: 0,
                completed_timeline_point: 0,
                submitted_timeline_point: 0,
                point_fences: BTreeMap::new(),
            }),
            condvar: Condvar::new(),
            notify,
        })
    }
}

impl Drop for KgslSemaphore {
    fn drop(&mut self) {
        let mut inner = self.inner.lock().unwrap();
        ioctl::close_fence_fd(inner.fence_fd);
        inner.fence_fd = -1;
        for (_, pfd) in std::mem::take(&mut inner.point_fences) {
            ioctl::close_fence_fd(pfd);
        }
        if inner.syncsource_id != 0 {
            ioctl::syncsource_destroy(self.physical_device.as_fd().unwrap(), inner.syncsource_id);
        }
    }
}

impl GenericSemaphore for KgslSemaphore {
    fn get_type(&self) -> MagmaSyncType {
        self.sync_type
    }

    fn use_flags(&self) -> MagmaSemaphoreUseFlags {
        self.use_flags
    }

    fn install_fence_fd(&self, fd: i32, point: u64) -> Result<()> {
        if fd < 0 {
            return Ok(());
        }
        let mut inner = self.inner.lock().unwrap();
        let merged = ioctl::merge_fence_fds(inner.fence_fd, fd)?;
        ioctl::close_fence_fd(inner.fence_fd);
        inner.fence_fd = merged;
        inner.cpu_signaled = false;

        if point > 0 {
            inner.refresh_completed_points();
            let point_merged = if let Some(&existing_pfd) = inner.point_fences.get(&point) {
                let m = ioctl::merge_fence_fds(existing_pfd, fd)?;
                ioctl::close_fence_fd(existing_pfd);
                m
            } else {
                ioctl::dup_fence_fd(fd)?
            };
            inner.point_fences.insert(point, point_merged);
            if point > inner.submitted_timeline_point {
                inner.submitted_timeline_point = point;
            }
        }
        drop(inner);
        self.notify_change();
        Ok(())
    }

    fn reset(&self) -> Result<()> {
        let mut inner = self.inner.lock().unwrap();
        ioctl::close_fence_fd(inner.fence_fd);
        inner.fence_fd = -1;
        inner.cpu_signaled = false;
        inner.cpu_timeline_point = 0;
        inner.completed_timeline_point = 0;
        inner.submitted_timeline_point = 0;
        for (_, pfd) in std::mem::take(&mut inner.point_fences) {
            ioctl::close_fence_fd(pfd);
        }
        drop(inner);
        self.notify_change();
        Ok(())
    }

    fn wait(&self, rel_timeout_ns: u64) -> Result<()> {
        let deadline = if rel_timeout_ns == MAGMA_TIMEOUT_INFINITE {
            None
        } else {
            Instant::now().checked_add(Duration::from_nanos(rel_timeout_ns))
        };

        let dup_fd = {
            let mut inner = self.inner.lock().unwrap();
            while inner.fence_fd < 0 && !inner.cpu_signaled {
                if rel_timeout_ns == 0 {
                    return Err(Error::TimedOut);
                }
                if let Some(dl) = deadline {
                    let now = Instant::now();
                    if now >= dl {
                        return Err(Error::TimedOut);
                    }
                    let (guard, res) = self.condvar.wait_timeout(inner, dl - now).unwrap();
                    inner = guard;
                    if res.timed_out() && inner.fence_fd < 0 && !inner.cpu_signaled {
                        return Err(Error::TimedOut);
                    }
                } else {
                    inner = self.condvar.wait(inner).unwrap();
                }
            }
            if inner.fence_fd < 0 {
                return Ok(());
            }
            ioctl::dup_fence_fd(inner.fence_fd)?
        };

        let poll_ns = match deadline {
            None => u64::MAX,
            Some(dl) => dl.saturating_duration_since(Instant::now()).as_nanos() as u64,
        };
        let res = ioctl::poll_fence_fd(dup_fd, poll_ns);
        ioctl::close_fence_fd(dup_fd);
        res
    }

    fn signal(&self) -> Result<()> {
        let fd = self.physical_device.as_fd().unwrap();
        let mut inner = self.inner.lock().unwrap();
        // Never overwrite an unsignaled hardware fence_fd: if GPU work is in flight on this
        // semaphore, keep that hardware fence intact so GPU/host waiters still wait for it.
        let need_cpu_fence = if inner.fence_fd < 0 {
            true
        } else {
            ioctl::poll_fence_fd(inner.fence_fd, 0).is_ok()
        };
        if need_cpu_fence && inner.syncsource_id != 0 && inner.fence_fd < 0 {
            if let Ok(new_fence_fd) = ioctl::syncsource_create_fence(fd, inner.syncsource_id) {
                let _ = ioctl::syncsource_signal_fence(fd, inner.syncsource_id, new_fence_fd);
                inner.fence_fd = new_fence_fd;
            }
        }
        inner.cpu_signaled = true;
        drop(inner);
        self.notify_change();
        Ok(())
    }

    fn timeline_wait(&self, point: u64, rel_timeout_ns: u64, flags: u32) -> Result<()> {
        let wait_pending = (flags & MagmaSemaphoreWaitFlags::WaitPending.bits()) != 0;
        if point == 0 && !wait_pending {
            return Ok(());
        }
        let deadline = if rel_timeout_ns == MAGMA_TIMEOUT_INFINITE {
            None
        } else {
            Instant::now().checked_add(Duration::from_nanos(rel_timeout_ns))
        };

        let wait_fd = {
            let mut inner = self.inner.lock().unwrap();
            if point > 0 && inner.effective_timeline_point() >= point {
                return Ok(());
            }
            while (point > 0 && inner.submitted_timeline_point < point)
                || (point == 0 && inner.fence_fd < 0 && !inner.cpu_signaled)
            {
                if rel_timeout_ns == 0 {
                    return Err(Error::TimedOut);
                }
                if let Some(dl) = deadline {
                    let now = Instant::now();
                    if now >= dl {
                        return Err(Error::TimedOut);
                    }
                    let (guard, res) = self.condvar.wait_timeout(inner, dl - now).unwrap();
                    inner = guard;
                    if point > 0 && inner.effective_timeline_point() >= point {
                        return Ok(());
                    }
                    if res.timed_out()
                        && ((point > 0 && inner.submitted_timeline_point < point)
                            || (point == 0 && inner.fence_fd < 0 && !inner.cpu_signaled))
                    {
                        return Err(Error::TimedOut);
                    }
                } else {
                    inner = self.condvar.wait(inner).unwrap();
                    if point > 0 && inner.effective_timeline_point() >= point {
                        return Ok(());
                    }
                }
            }

            if wait_pending {
                return Ok(());
            }
            if point > 0 && inner.effective_timeline_point() >= point {
                return Ok(());
            }

            let mut merged_fd = -1;
            for (_, &pfd) in inner.point_fences.range(..=point) {
                if let Ok(m) = ioctl::merge_fence_fds(merged_fd, pfd) {
                    ioctl::close_fence_fd(merged_fd);
                    merged_fd = m;
                }
            }
            if merged_fd < 0 && inner.fence_fd >= 0 && inner.cpu_timeline_point < point {
                merged_fd = ioctl::dup_fence_fd(inner.fence_fd)?;
            }
            if merged_fd < 0 {
                return Ok(());
            }
            merged_fd
        };

        let poll_ns = match deadline {
            None => u64::MAX,
            Some(dl) => dl.saturating_duration_since(Instant::now()).as_nanos() as u64,
        };
        let res = ioctl::poll_fence_fd(wait_fd, poll_ns);
        ioctl::close_fence_fd(wait_fd);
        if res.is_ok() {
            let mut inner = self.inner.lock().unwrap();
            inner.refresh_completed_points();
            drop(inner);
            self.notify_change();
        }
        res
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
        let single_flags = flags & !MagmaSemaphoreWaitFlags::WaitAny.bits();

        let start =
            (rel_timeout_ns != 0 && rel_timeout_ns != MAGMA_TIMEOUT_INFINITE).then(Instant::now);
        let remaining_ns = || -> u64 {
            match start {
                Some(t) => {
                    let elapsed = t.elapsed().as_nanos().min(u64::MAX as u128) as u64;
                    rel_timeout_ns.saturating_sub(elapsed)
                }
                None => rel_timeout_ns,
            }
        };

        if !wait_any {
            for (i, sem) in semaphores.iter().enumerate() {
                let rem = remaining_ns();
                if sem.is_timeline() {
                    let pt = points.map_or(0, |pts| pts[i]);
                    if pt == 0 {
                        continue;
                    }
                    sem.timeline_wait(pt, rem, single_flags)?;
                } else if wait_pending {
                    sem.timeline_wait(0, rem, single_flags)?;
                } else {
                    sem.wait(rem)?;
                }
            }
            return Ok(());
        }

        let mut ksems: Vec<&KgslSemaphore> = Vec::with_capacity(semaphores.len());
        for sem in semaphores {
            let ksem = sem
                .as_any()
                .and_then(|a| a.downcast_ref::<KgslSemaphore>())
                .ok_or(Error::InvalidArgs)?;
            if !Arc::ptr_eq(&self.notify, &ksem.notify) {
                return Err(Error::InvalidArgs);
            }
            ksems.push(ksem);
        }

        let close_all = |fds: &mut Vec<(usize, i32)>| {
            for (_, fd) in fds.drain(..) {
                ioctl::close_fence_fd(fd);
            }
        };

        loop {
            let epoch = *self.notify.0.lock().map_err(|_| Error::InternalError)?;
            let mut poll_entries: Vec<(usize, i32)> = Vec::new();
            let mut has_unsubmitted = false;

            for (i, &ksem) in ksems.iter().enumerate() {
                let mut inner = ksem.inner.lock().unwrap();
                if ksem.sync_type == MagmaSyncType::Timeline {
                    let pt = points.map_or(0, |pts| pts[i]);
                    if pt == 0 || inner.effective_timeline_point() >= pt {
                        drop(inner);
                        close_all(&mut poll_entries);
                        return Ok(());
                    }
                    if inner.submitted_timeline_point < pt {
                        has_unsubmitted = true;
                        continue;
                    }
                    if wait_pending {
                        drop(inner);
                        close_all(&mut poll_entries);
                        return Ok(());
                    }
                    let mut merged_fd = -1;
                    for (_, &pfd) in inner.point_fences.range(..=pt) {
                        if let Ok(m) = ioctl::merge_fence_fds(merged_fd, pfd) {
                            ioctl::close_fence_fd(merged_fd);
                            merged_fd = m;
                        }
                    }
                    if merged_fd < 0 && inner.fence_fd >= 0 && inner.cpu_timeline_point < pt {
                        if let Ok(dup) = ioctl::dup_fence_fd(inner.fence_fd) {
                            merged_fd = dup;
                        }
                    }
                    if merged_fd < 0 {
                        drop(inner);
                        close_all(&mut poll_entries);
                        return Ok(());
                    }
                    poll_entries.push((i, merged_fd));
                } else {
                    if inner.fence_fd < 0 && !inner.cpu_signaled {
                        has_unsubmitted = true;
                        continue;
                    }
                    if wait_pending || inner.fence_fd < 0 {
                        drop(inner);
                        close_all(&mut poll_entries);
                        return Ok(());
                    }
                    match ioctl::dup_fence_fd(inner.fence_fd) {
                        Ok(dup) => poll_entries.push((i, dup)),
                        Err(e) => {
                            drop(inner);
                            close_all(&mut poll_entries);
                            return Err(e);
                        }
                    }
                }
            }

            let rem = remaining_ns();

            if !poll_entries.is_empty() && !has_unsubmitted {
                let raw_fds: Vec<i32> = poll_entries.iter().map(|&(_, fd)| fd).collect();
                let timeout_ns = if rel_timeout_ns == MAGMA_TIMEOUT_INFINITE {
                    u64::MAX
                } else {
                    rem
                };
                let res = ioctl::poll_fence_fds(&raw_fds, timeout_ns);
                let indices: Vec<usize> = poll_entries.iter().map(|&(idx, _)| idx).collect();
                close_all(&mut poll_entries);
                let ready = res?;
                for pos in ready {
                    if let Some(&sem_idx) = indices.get(pos) {
                        let ksem = ksems[sem_idx];
                        if ksem.sync_type == MagmaSyncType::Timeline {
                            let mut inner = ksem.inner.lock().unwrap();
                            inner.refresh_completed_points();
                            drop(inner);
                            ksem.notify_change();
                        }
                    }
                }
                return Ok(());
            }

            if poll_entries.is_empty() {
                if rel_timeout_ns == 0 {
                    return Err(Error::TimedOut);
                }
                let guard = self.notify.0.lock().map_err(|_| Error::InternalError)?;
                if *guard != epoch {
                    continue;
                }
                if rel_timeout_ns == MAGMA_TIMEOUT_INFINITE {
                    drop(
                        self.notify
                            .1
                            .wait(guard)
                            .map_err(|_| Error::InternalError)?,
                    );
                } else {
                    let rem = remaining_ns();
                    if rem == 0 {
                        return Err(Error::TimedOut);
                    }
                    let (next_guard, wait_res) = self
                        .notify
                        .1
                        .wait_timeout(guard, Duration::from_nanos(rem))
                        .map_err(|_| Error::InternalError)?;
                    if wait_res.timed_out() && *next_guard == epoch {
                        return Err(Error::TimedOut);
                    }
                }
                continue;
            }

            const MIXED_SLICE_NS: u64 = 1_000_000;
            let slice_ns = if rel_timeout_ns == 0 {
                0
            } else if rel_timeout_ns == MAGMA_TIMEOUT_INFINITE {
                MIXED_SLICE_NS
            } else {
                rem.min(MIXED_SLICE_NS)
            };
            let raw_fds: Vec<i32> = poll_entries.iter().map(|&(_, fd)| fd).collect();
            let indices: Vec<usize> = poll_entries.iter().map(|&(idx, _)| idx).collect();
            let res = ioctl::poll_fence_fds(&raw_fds, slice_ns);
            close_all(&mut poll_entries);
            match res {
                Ok(ready) => {
                    for pos in ready {
                        if let Some(&sem_idx) = indices.get(pos) {
                            let ksem = ksems[sem_idx];
                            if ksem.sync_type == MagmaSyncType::Timeline {
                                let mut inner = ksem.inner.lock().unwrap();
                                inner.refresh_completed_points();
                                drop(inner);
                                ksem.notify_change();
                            }
                        }
                    }
                    return Ok(());
                }
                Err(Error::TimedOut) => {
                    if rel_timeout_ns == 0 || (start.is_some() && remaining_ns() == 0) {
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
        let fd = self.physical_device.as_fd().unwrap();
        let mut inner = self.inner.lock().unwrap();
        if point > inner.cpu_timeline_point {
            inner.cpu_timeline_point = point;
        }
        if point > inner.completed_timeline_point {
            inner.completed_timeline_point = point;
        }
        if point > inner.submitted_timeline_point {
            inner.submitted_timeline_point = point;
        }
        // Only install a CPU-signaled fence if no hardware fence exists at all; never clobber an
        // in-flight hardware fence.
        if inner.fence_fd < 0 && inner.syncsource_id != 0 {
            if let Ok(new_fence_fd) = ioctl::syncsource_create_fence(fd, inner.syncsource_id) {
                let _ = ioctl::syncsource_signal_fence(fd, inner.syncsource_id, new_fence_fd);
                inner.fence_fd = new_fence_fd;
            }
        }
        inner.cpu_signaled = true;
        drop(inner);
        self.notify_change();
        Ok(())
    }

    fn timeline_query(&self) -> Result<u64> {
        let mut inner = self.inner.lock().unwrap();
        Ok(inner.effective_timeline_point())
    }

    fn export_fence(&self) -> Result<MagmaGpuHandle> {
        let fd = self.physical_device.as_fd().unwrap();
        let mut inner = self.inner.lock().unwrap();
        if inner.fence_fd < 0 && inner.cpu_signaled && inner.syncsource_id != 0 {
            if let Ok(new_fence_fd) = ioctl::syncsource_create_fence(fd, inner.syncsource_id) {
                let _ = ioctl::syncsource_signal_fence(fd, inner.syncsource_id, new_fence_fd);
                inner.fence_fd = new_fence_fd;
            }
        }
        ioctl::export_fence_fd(inner.fence_fd)
    }

    fn import(&self, handle: MagmaGpuHandle) -> Result<()> {
        let dup_fd = ioctl::dup_fence_fd(handle.os_handle.as_raw_descriptor())?;
        let mut inner = self.inner.lock().unwrap();
        ioctl::close_fence_fd(inner.fence_fd);
        inner.fence_fd = dup_fd;
        inner.cpu_signaled = false;
        drop(inner);
        self.notify_change();
        Ok(())
    }

    fn export_wait_fence_fd(&self, point: u64) -> Option<i32> {
        let mut inner = self.inner.lock().unwrap();
        if point > 0 {
            inner.refresh_completed_points();
            if inner.effective_timeline_point() >= point {
                return None;
            }
            let mut merged_fd = -1;
            for (_, &pfd) in inner.point_fences.range(..=point) {
                if let Ok(m) = ioctl::merge_fence_fds(merged_fd, pfd) {
                    ioctl::close_fence_fd(merged_fd);
                    merged_fd = m;
                }
            }
            if merged_fd >= 0 {
                return Some(merged_fd);
            }
        }
        if inner.fence_fd >= 0 {
            ioctl::dup_fence_fd(inner.fence_fd).ok()
        } else {
            None
        }
    }

    fn as_raw_handle(&self) -> Option<u32> {
        let inner = self.inner.lock().unwrap();
        if inner.fence_fd >= 0 {
            Some(inner.fence_fd as u32)
        } else {
            None
        }
    }
}

impl AsVirtioSemaphore for KgslSemaphore {}
impl BackendSemaphore for KgslSemaphore {}

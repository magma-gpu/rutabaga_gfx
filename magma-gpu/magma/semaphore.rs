// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::sync::Arc;

use crate::util::Handle as MagmaGpuHandle;

use crate::magma::defines::MagmaSyncType;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::protocol::MagmaSemaphoreUseFlags;
use crate::magma::protocol::MagmaSemaphoreWaitFlags;
use crate::magma::traits::BackendSemaphore;

#[derive(Clone)]
pub struct Semaphore {
    pub semaphore: Arc<dyn BackendSemaphore>,
}

impl Semaphore {
    pub fn new(semaphore: Arc<dyn BackendSemaphore>) -> Semaphore {
        Semaphore { semaphore }
    }

    pub fn wait(&self, rel_timeout_ns: u64) -> Result<()> {
        self.semaphore.wait(rel_timeout_ns)
    }

    pub fn wait_many(
        semaphores: &[&Semaphore],
        points: Option<&[u64]>,
        flags: u32,
        rel_timeout_ns: u64,
    ) -> Result<()> {
        let valid_flags =
            (MagmaSemaphoreWaitFlags::WaitPending | MagmaSemaphoreWaitFlags::WaitAny).bits();
        if (flags & !valid_flags) != 0 {
            return Err(Error::InvalidArgs);
        }
        if let Some(pts) = points {
            if pts.len() != semaphores.len() {
                return Err(Error::InvalidArgs);
            }
        }
        if semaphores.is_empty() {
            return Ok(());
        }
        if semaphores.len() == 1 {
            let sem = semaphores[0];
            let single_flags = flags & !MagmaSemaphoreWaitFlags::WaitAny.bits();
            let wait_pending = (single_flags & MagmaSemaphoreWaitFlags::WaitPending.bits()) != 0;
            if sem.is_timeline() {
                let point = points.map_or(0, |p| p[0]);
                if point == 0 {
                    return Ok(());
                }
                return sem.timeline_wait(point, rel_timeout_ns, single_flags);
            }
            if wait_pending {
                return sem.timeline_wait(0, rel_timeout_ns, single_flags);
            }
            return sem.wait(rel_timeout_ns);
        }
        let backend_sems: Vec<&Arc<dyn BackendSemaphore>> =
            semaphores.iter().map(|s| s.semaphore()).collect();
        backend_sems[0].wait_many(&backend_sems, points, flags, rel_timeout_ns)
    }

    pub fn signal(&self) -> Result<()> {
        self.semaphore.signal()
    }

    pub fn reset(&self) -> Result<()> {
        self.semaphore.reset()
    }

    pub fn timeline_wait(&self, point: u64, rel_timeout_ns: u64, flags: u32) -> Result<()> {
        self.semaphore.timeline_wait(point, rel_timeout_ns, flags)
    }

    pub fn timeline_signal(&self, point: u64) -> Result<()> {
        self.semaphore.timeline_signal(point)
    }

    pub fn timeline_query(&self) -> Result<u64> {
        self.semaphore.timeline_query()
    }

    pub fn export_fence(&self) -> Result<MagmaGpuHandle> {
        self.semaphore.export_fence()
    }

    pub fn import(&self, handle: MagmaGpuHandle) -> Result<()> {
        self.semaphore.import(handle)
    }

    pub fn as_raw_handle(&self) -> Option<u32> {
        self.semaphore.as_raw_handle()
    }

    pub fn use_flags(&self) -> MagmaSemaphoreUseFlags {
        self.semaphore.use_flags()
    }

    pub fn get_type(&self) -> MagmaSyncType {
        self.semaphore.get_type()
    }

    pub fn semaphore(&self) -> &Arc<dyn BackendSemaphore> {
        &self.semaphore
    }

    pub fn is_timeline(&self) -> bool {
        self.semaphore.is_timeline()
    }
}

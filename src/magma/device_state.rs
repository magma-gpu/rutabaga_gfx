// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::collections::BTreeMap as Map;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::Weak;

use magma_gpu::magma::protocol::MagmaImageProperties;
use magma_gpu::magma::ring::RingSeqno;
use magma_gpu::magma::ring::MAGMA_MAX_RINGS;
use magma_gpu::magma::AddressSpace;
use magma_gpu::magma::Buffer;
use magma_gpu::magma::Device;
use magma_gpu::magma::PhysicalDevice;
use magma_gpu::magma::Queue;
use magma_gpu::magma::Semaphore;
use magma_gpu::util::Handle as MagmaGpuHandle;

use crate::handle::RutabagaHandle;
use crate::magma::object_table::ObjectTable;
use crate::magma::thread::MagmaRingChannel;
use crate::magma::thread::MagmaVirtioGpuThreadPool;
use crate::rutabaga_gralloc::RutabagaGralloc;

#[derive(Default)]
struct RingSync {
    channel: Weak<MagmaRingChannel>,
    waiters: Vec<(u64, Weak<MagmaRingChannel>)>,
}

#[derive(Default)]
struct RingSyncSlot {
    completed: AtomicU64,
    state: Mutex<RingSync>,
    cv: Condvar,
}

pub struct GrallocBufferInfo {
    pub handle: RutabagaHandle,
    pub image_properties: MagmaImageProperties,
}

pub struct HostBuffer {
    pub buffer: Buffer,
    pub gralloc: Option<Box<GrallocBufferInfo>>,
}

impl HostBuffer {
    pub fn new(buffer: Buffer) -> Self {
        Self {
            buffer,
            gralloc: None,
        }
    }
}

/// Shared state container for a Magma device context, accessible across all per-queue worker threads.
pub struct MagmaDeviceState {
    pub physical_devices: Vec<PhysicalDevice>,
    pub gralloc: Option<Arc<Mutex<RutabagaGralloc>>>,
    pub device: Mutex<Option<Arc<Device>>>,
    pub address_spaces: ObjectTable<u32, AddressSpace>,
    pub buffers: ObjectTable<u32, HostBuffer>,
    pub queues: ObjectTable<u32, Queue>,
    pub semaphores: ObjectTable<u32, Semaphore>,
    pub pending_queue_fences: Mutex<Map<u32, VecDeque<MagmaGpuHandle>>>,
    ring_sync: [RingSyncSlot; MAGMA_MAX_RINGS],
    pool: Weak<MagmaVirtioGpuThreadPool>,
}

// SAFETY: Underlying kernel driver objects are thread-safe and internal access is
// synchronized via Mutex and RwLock.
unsafe impl Send for MagmaDeviceState {}
unsafe impl Sync for MagmaDeviceState {}

impl MagmaDeviceState {
    pub fn new(
        physical_devices: Vec<PhysicalDevice>,
        gralloc: Option<Arc<Mutex<RutabagaGralloc>>>,
        pool: Weak<MagmaVirtioGpuThreadPool>,
    ) -> Self {
        Self {
            physical_devices,
            gralloc,
            device: Mutex::new(None),
            address_spaces: ObjectTable::new(),
            buffers: ObjectTable::new(),
            queues: ObjectTable::new(),
            semaphores: ObjectTable::new(),
            pending_queue_fences: Mutex::new(Map::new()),
            ring_sync: std::array::from_fn(|_| RingSyncSlot::default()),
            pool,
        }
    }

    fn ring_slot(&self, ring_idx: u32) -> &RingSyncSlot {
        &self.ring_sync[(ring_idx as usize) % MAGMA_MAX_RINGS]
    }

    pub fn register_ring_channel(&self, ring_idx: u32, channel: &Arc<MagmaRingChannel>) {
        self.ring_slot(ring_idx).state.lock().unwrap().channel = Arc::downgrade(channel);
    }

    pub fn set_device(&self, device: Device) {
        let mut dev_lock = self.device.lock().unwrap();
        *dev_lock = Some(Arc::new(device));
    }

    pub fn get_device(&self) -> Option<Arc<Device>> {
        self.device.lock().unwrap().clone()
    }

    pub fn is_ring_seqno_completed(&self, target: RingSeqno) -> bool {
        target.seqno == 0
            || self
                .ring_slot(target.ring_idx)
                .completed
                .load(Ordering::Acquire)
                >= target.seqno
    }

    /// Parks `waiter` on `dep.ring_idx`'s waiter list until `dep.seqno` completes.
    /// Returns `true` if parked (caller should yield its worker thread), or `false` if already met.
    pub fn try_park_on_ring_seqno(&self, dep: RingSeqno, waiter: &Arc<MagmaRingChannel>) -> bool {
        if self.is_ring_seqno_completed(dep) {
            return false;
        }
        let slot = self.ring_slot(dep.ring_idx);
        let dep_channel = {
            let mut guard = slot.state.lock().unwrap();
            if slot.completed.load(Ordering::Relaxed) >= dep.seqno {
                return false;
            }
            let weak = Arc::downgrade(waiter);
            if let Some((existing, _)) = guard.waiters.iter_mut().find(|(_, w)| w.ptr_eq(&weak)) {
                *existing = dep.seqno;
            } else {
                guard.waiters.push((dep.seqno, weak));
            }
            guard.channel.upgrade()
        };
        if let (Some(pool), Some(channel)) = (self.pool.upgrade(), dep_channel) {
            pool.schedule(channel);
        }
        true
    }

    pub fn complete_ring_seqno(&self, done: RingSeqno) {
        let slot = self.ring_slot(done.ring_idx);
        let ready_waiters = {
            let mut guard = slot.state.lock().unwrap();
            if done.seqno <= slot.completed.load(Ordering::Relaxed) {
                return;
            }
            slot.completed.store(done.seqno, Ordering::Release);

            let mut ready = Vec::new();
            guard.waiters.retain(|(target, weak)| {
                if *target <= done.seqno {
                    if let Some(ch) = weak.upgrade() {
                        ready.push(ch);
                    }
                    false
                } else {
                    weak.strong_count() > 0
                }
            });
            ready
        };

        slot.cv.notify_all();
        if let Some(pool) = self.pool.upgrade() {
            for channel in ready_waiters {
                pool.schedule(channel);
            }
        }
    }

    /// Blocks the calling VMM control thread until `target` completes.
    /// Workers must use `try_park_on_ring_seqno` instead so they never starve the pool.
    pub fn wait_ring_seqno(&self, target: RingSeqno) {
        if self.is_ring_seqno_completed(target) {
            return;
        }
        let slot = self.ring_slot(target.ring_idx);
        let channel = slot.state.lock().unwrap().channel.upgrade();
        if let (Some(pool), Some(channel)) = (self.pool.upgrade(), channel) {
            pool.schedule(channel);
        }
        let mut guard = slot.state.lock().unwrap();
        while slot.completed.load(Ordering::Relaxed) < target.seqno {
            guard = slot.cv.wait(guard).unwrap();
        }
    }
}

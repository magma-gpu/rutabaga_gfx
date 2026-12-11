// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;
use std::thread;

use log::error;

use crate::magma::device_state::MagmaDeviceState;
use crate::magma::dispatcher::DispatchOutcome;
use crate::magma::dispatcher::DispatchReply;
use crate::magma::dispatcher::MagmaDispatcher;
use magma_gpu::magma::decoder::decode;
use magma_gpu::magma::encoder::Encoder;
use magma_gpu::magma::ring::MagmaRingBuffer;
use magma_gpu::magma::ring::RingSeqno;
use magma_gpu::magma::ring::RING_STATUS_ACTIVE;
use magma_gpu::magma::ring::RING_STATUS_ASLEEP;
use magma_gpu::magma::ring::RING_STATUS_SPINNING;
use magma_gpu::util::AtomicMemorySentinel;
use magma_gpu::util::Reader;

const DEFAULT_SPIN_COUNT: u32 = 2000;

/// Represents a distinct execution ring channel in shared memory (e.g. CPU ring = 0, queue rings = 1..N).
pub struct MagmaRingChannel {
    pub ring_idx: u32,
    pub ring: MagmaRingBuffer,
    pub sentinel: Arc<AtomicMemorySentinel>,
    pub dispatcher: MagmaDispatcher,
    pub state: Arc<MagmaDeviceState>,
    pub is_scheduled: AtomicBool,
    pub is_processing: Mutex<()>,
}

impl MagmaRingChannel {
    pub fn new(
        ring_idx: u32,
        ring: MagmaRingBuffer,
        sentinel: Arc<AtomicMemorySentinel>,
        state: Arc<MagmaDeviceState>,
    ) -> Self {
        Self {
            ring_idx,
            ring,
            sentinel,
            dispatcher: MagmaDispatcher::new(state.clone(), ring_idx),
            state,
            is_scheduled: AtomicBool::new(false),
            is_processing: Mutex::new(()),
        }
    }

    #[inline]
    pub fn ping(&self) {
        let _ = self.sentinel.signal();
    }
}

struct PoolState {
    queue: VecDeque<Arc<MagmaRingChannel>>,
    shutdown: bool,
}

/// Component-level thread pool that services work across all active MagmaRingChannels.
pub struct MagmaVirtioGpuThreadPool {
    state: Arc<Mutex<PoolState>>,
    condvar: Arc<Condvar>,
    workers: Mutex<Vec<thread::JoinHandle<()>>>,
}

impl MagmaVirtioGpuThreadPool {
    pub fn new() -> Arc<Self> {
        let num_threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .max(2);
        let state = Arc::new(Mutex::new(PoolState {
            queue: VecDeque::new(),
            shutdown: false,
        }));
        let condvar = Arc::new(Condvar::new());
        let mut workers = Vec::with_capacity(num_threads);

        for i in 0..num_threads {
            let thread_state = state.clone();
            let thread_condvar = condvar.clone();
            let builder = thread::Builder::new().name(format!("magma_worker_{i}"));
            let handle = builder
                .spawn(move || loop {
                    let channel = {
                        let mut guard = thread_state.lock().unwrap();
                        loop {
                            if guard.shutdown {
                                return;
                            }
                            if let Some(channel) = guard.queue.pop_front() {
                                break channel;
                            }
                            guard = thread_condvar.wait(guard).unwrap();
                        }
                    };

                    Self::process_ring(&channel);
                })
                .expect("failed to spawn magma worker");
            workers.push(handle);
        }

        Arc::new(Self {
            state,
            condvar,
            workers: Mutex::new(workers),
        })
    }

    pub fn schedule(&self, channel: Arc<MagmaRingChannel>) {
        if !channel.is_scheduled.swap(true, Ordering::SeqCst) {
            let mut guard = self.state.lock().unwrap();
            guard.queue.push_back(channel);
            self.condvar.notify_one();
        }
    }

    fn process_ring(channel: &Arc<MagmaRingChannel>) {
        // Only one thread at a time drains any particular ring channel, preserving intra-channel FIFO order.
        let _proc_guard = channel.is_processing.lock().unwrap();
        channel.is_scheduled.store(false, Ordering::SeqCst);
        channel.ring.set_status(RING_STATUS_ACTIVE);

        loop {
            let mut blocked_on = None;
            while channel.ring.has_data() {
                channel.ring.set_status(RING_STATUS_ACTIVE);
                let consumed = channel.ring.read_available(|slice| {
                    let initial_available = slice.len();
                    let mut reader = Reader::new(slice);
                    let mut consumed_bytes = 0;
                    while reader.available_bytes() > 0 {
                        let Some(msg) = decode(&mut reader) else {
                            break;
                        };
                        let completed = channel.ring.completed_seqno() + 1;
                        match channel.dispatcher.dispatch(msg, &mut reader) {
                            Ok(DispatchOutcome::Blocked(dep)) => {
                                blocked_on = Some(dep);
                                return consumed_bytes;
                            }
                            Ok(DispatchOutcome::Completed(Some(reply))) => {
                                if !channel.ring.has_reply_buffer() {
                                    error!(
                                        "Magma ring {} has no reply buffer for reply",
                                        channel.ring_idx
                                    );
                                } else {
                                    let reply_buf = match reply {
                                        DispatchReply::Message(resp) => {
                                            let mut buf =
                                                Vec::with_capacity(resp.header().size as usize);
                                            let mut encoder = Encoder::new(&mut buf);
                                            match encoder.encode_msg(&resp) {
                                                Ok(()) => Some(buf),
                                                Err(err) => {
                                                    error!(
                                                        "Magma ring {} failed to encode reply: {err:?}",
                                                        channel.ring_idx
                                                    );
                                                    None
                                                }
                                            }
                                        }
                                        DispatchReply::Encoded(buf) => Some(buf),
                                    };
                                    if let Some(reply_buf) = reply_buf {
                                        if let Err(err) =
                                            channel.ring.write_reply(completed, &reply_buf)
                                        {
                                            error!(
                                                "Magma ring {} failed to write reply: {err:?}",
                                                channel.ring_idx
                                            );
                                        }
                                    }
                                }
                            }
                            Ok(DispatchOutcome::Completed(None)) => {}
                            Err(err) => {
                                error!(
                                    "Magma ring {} command failed after decode: {err:?}",
                                    channel.ring_idx
                                );
                            }
                        }
                        consumed_bytes = initial_available - reader.available_bytes();
                        channel.ring.set_completed_seqno(completed);
                        channel
                            .state
                            .complete_ring_seqno(RingSeqno::new(channel.ring_idx, completed));
                    }
                    consumed_bytes
                });

                if blocked_on.is_some() || consumed == 0 {
                    break;
                }
            }

            if let Some(dep) = blocked_on {
                if channel.state.try_park_on_ring_seqno(dep, channel) {
                    // Keep status ACTIVE while parked; `dep.ring_idx` reschedules us on completion.
                    return;
                }
                continue;
            }

            // Spin briefly for back-to-back incoming commands
            channel.ring.set_status(RING_STATUS_SPINNING);
            let mut got_work = false;
            for _ in 0..DEFAULT_SPIN_COUNT {
                std::hint::spin_loop();
                if channel.ring.has_data() {
                    got_work = true;
                    break;
                }
            }

            if got_work && channel.ring.has_data() {
                continue;
            }

            // No pending data: mark ASLEEP
            channel.ring.set_status(RING_STATUS_ASLEEP);
            std::sync::atomic::fence(Ordering::SeqCst);

            // Final check to prevent lost wakeups if data arrived right before setting ASLEEP
            if channel.ring.has_data() {
                channel.ring.set_status(RING_STATUS_ACTIVE);
                continue;
            }

            break;
        }
    }
}

impl Drop for MagmaVirtioGpuThreadPool {
    fn drop(&mut self) {
        {
            let mut guard = self.state.lock().unwrap();
            guard.shutdown = true;
        }
        self.condvar.notify_all();
        let mut workers = self.workers.lock().unwrap();
        for worker in workers.drain(..) {
            let _ = worker.join();
        }
    }
}

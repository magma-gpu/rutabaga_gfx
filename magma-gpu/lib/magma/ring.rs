// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::mem::size_of;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::util::MappedRegion;
use crate::util::MemoryMapping;

use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::protocol::MagmaVirtioSeqnoInfo;

pub const MAGMA_RING_MAGIC: u32 = 0x4d41474d; // "MAGM"
/// Maximum number of virtio-gpu timeline rings per context (`VIRTGPU_CONTEXT_PARAM_NUM_RINGS`).
/// Ring 0 is reserved for the CPU/control ring; rings `1..MAGMA_MAX_RINGS` are queue rings.
pub const MAGMA_MAX_RINGS: usize = 64;
/// Default size of the host->guest reply region reserved at the tail of ring 0.
pub const MAGMA_RING_REPLY_SIZE: usize = 4096;
pub const RING_STATUS_ACTIVE: u32 = 0;
pub const RING_STATUS_SPINNING: u32 = 1;
pub const RING_STATUS_ASLEEP: u32 = 2;

const REPLY_TIMEOUT: Duration = Duration::from_secs(10);

/// Identifies a specific sequence point on a virtio-gpu ring channel.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RingSeqno {
    pub ring_idx: u32,
    pub seqno: u64,
}

impl RingSeqno {
    pub const fn new(ring_idx: u32, seqno: u64) -> Self {
        Self { ring_idx, seqno }
    }
}

/// Deduplicated per-ring high-water-mark set of [`RingSeqno`] dependencies.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RingDeps(Vec<RingSeqno>);

impl RingDeps {
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    /// Records `dep`, keeping the maximum `seqno` per `ring_idx`. Ignores `seqno == 0`.
    pub fn record(&mut self, dep: RingSeqno) {
        if dep.seqno == 0 {
            return;
        }
        if let Some(entry) = self.0.iter_mut().find(|d| d.ring_idx == dep.ring_idx) {
            if dep.seqno > entry.seqno {
                entry.seqno = dep.seqno;
            }
        } else {
            self.0.push(dep);
        }
    }

    /// Like [`record`](Self::record), but ignores the CPU ring (`ring_idx == 0`).
    pub fn record_queue(&mut self, dep: RingSeqno) {
        if dep.ring_idx != 0 {
            self.record(dep);
        }
    }

    pub fn merge(&mut self, other: &RingDeps) {
        for &dep in &other.0 {
            self.record(dep);
        }
    }

    pub fn clear_up_to(&mut self, synced: &RingDeps) {
        if synced.0.is_empty() {
            return;
        }
        self.0.retain(|dep| {
            !synced
                .0
                .iter()
                .any(|s| s.ring_idx == dep.ring_idx && s.seqno >= dep.seqno)
        });
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Builds a `p_next`-linked chain of `MagmaVirtioSeqnoInfo` extensions for all
    /// dependencies on rings other than `exclude_ring`.
    pub fn to_seqno_exts(&self, exclude_ring: u32) -> Box<[MagmaVirtioSeqnoInfo]> {
        let mut exts: Box<[MagmaVirtioSeqnoInfo]> = self
            .0
            .iter()
            .filter(|d| d.ring_idx != exclude_ring && d.seqno > 0)
            .map(|d| MagmaVirtioSeqnoInfo::new(d.ring_idx, d.seqno))
            .collect();
        for i in (0..exts.len()).rev() {
            let next = if i + 1 < exts.len() {
                &exts[i + 1].header as *const _ as u64
            } else {
                0
            };
            exts[i].header.p_next = next;
        }
        exts
    }
}

/// Shared control header placed at the beginning of the ring buffer memory mapping.
/// Padded to 64 bytes so the command ring data starts on a clean cacheline boundary.
#[repr(C)]
pub struct MagmaRingControl {
    /// Sentinel word at offset 0, watched by AtomicMemorySentinel (futex).
    pub sentinel: AtomicU32,
    /// Magic identifier for verification ("MAGM").
    pub magic: u32,
    /// Size of the circular data region in bytes.
    pub ring_size: u32,
    /// Read offset updated by host consumer (Release store, Acquire load by guest).
    pub read_offset: AtomicU32,
    /// Write offset updated by guest producer (Release store, Acquire load by host).
    pub write_offset: AtomicU32,
    /// Current thread status: 0 = ACTIVE, 1 = SPINNING, 2 = ASLEEP.
    pub status: AtomicU32,
    /// Latest seqno submitted by guest producer.
    pub submitted_seqno: AtomicU64,
    /// Latest seqno completed by host consumer.
    pub completed_seqno: AtomicU64,
    /// Seqno of the latest reply written to the reply region (Release by host, Acquire by guest).
    pub reply_seqno: AtomicU64,
    /// Byte offset from the ring base to the reply region (0 if absent).
    pub reply_offset: u32,
    /// Byte capacity of the reply region (0 if absent).
    pub reply_size: u32,
    /// Byte length of the latest reply written into the reply region.
    pub reply_len: AtomicU32,
    /// Padding to align header to 64 bytes.
    pub _pad: u32,
}

const _: () = assert!(size_of::<MagmaRingControl>() == 64);

pub const CONTROL_HEADER_SIZE: usize = size_of::<MagmaRingControl>();

pub struct MagmaRingBuffer {
    _mapping: Option<MemoryMapping>,
    control: *mut MagmaRingControl,
    data_ptr: *mut u8,
    data_size: usize,
    reply_ptr: *mut u8,
    reply_size: usize,
    write_lock: Mutex<()>,
    reply_lock: Mutex<()>,
}

// SAFETY: MagmaRingBuffer operates on thread-safe atomic control pointers
// and raw ring memory mapped from a shared descriptor, with producer writes
// serialized by `write_lock` and synchronous replies serialized by `reply_lock`.
unsafe impl Send for MagmaRingBuffer {}
unsafe impl Sync for MagmaRingBuffer {}

impl MagmaRingBuffer {
    pub fn new(mapping: MemoryMapping) -> Result<MagmaRingBuffer> {
        let base_ptr = mapping.as_ptr();
        let size = mapping.size();
        let mut ring = unsafe { MagmaRingBuffer::from_raw_parts(base_ptr, size, 0)? };
        ring._mapping = Some(mapping);
        Ok(ring)
    }

    /// Initializes or attaches a ring buffer over `base_ptr`, reserving `requested_reply_size`
    /// bytes at the tail for host->guest replies when initializing a fresh ring header. If the
    /// header is already initialized (`magic == MAGMA_RING_MAGIC`), its layout fields are
    /// validated and adopted.
    ///
    /// # Safety
    ///
    /// The caller must ensure that `base_ptr` points to a valid, properly aligned,
    /// and accessible region of memory of at least `total_size` bytes for the lifetime
    /// of the returned `MagmaRingBuffer`.
    pub unsafe fn from_raw_parts(
        base_ptr: *mut u8,
        total_size: usize,
        requested_reply_size: usize,
    ) -> Result<MagmaRingBuffer> {
        if total_size <= CONTROL_HEADER_SIZE || total_size > u32::MAX as usize {
            return Err(Error::InvalidArgs);
        }

        let control = base_ptr as *mut MagmaRingControl;
        let data_ptr = unsafe { base_ptr.add(CONTROL_HEADER_SIZE) };

        let (data_size, reply_ptr, reply_size) = if unsafe { (*control).magic } != MAGMA_RING_MAGIC
        {
            let reserved = CONTROL_HEADER_SIZE
                .checked_add(requested_reply_size)
                .ok_or(Error::InvalidArgs)?;
            if reserved >= total_size {
                return Err(Error::InvalidArgs);
            }
            let data_size = total_size - reserved;
            let reply_offset = if requested_reply_size > 0 {
                total_size - requested_reply_size
            } else {
                0
            };

            // Initialize non-atomic geometry fields through raw pointer before creating
            // any shared `&MagmaRingControl` reference, writing `magic` last.
            unsafe {
                (*control).ring_size = data_size as u32;
                (*control).reply_offset = reply_offset as u32;
                (*control).reply_size = requested_reply_size as u32;
            }
            let ctrl_ref = unsafe { &*control };
            ctrl_ref.sentinel.store(0, Ordering::Relaxed);
            ctrl_ref.read_offset.store(0, Ordering::Relaxed);
            ctrl_ref.write_offset.store(0, Ordering::Relaxed);
            ctrl_ref.status.store(RING_STATUS_ASLEEP, Ordering::Relaxed);
            ctrl_ref.submitted_seqno.store(0, Ordering::Relaxed);
            ctrl_ref.completed_seqno.store(0, Ordering::Relaxed);
            ctrl_ref.reply_seqno.store(0, Ordering::Relaxed);
            ctrl_ref.reply_len.store(0, Ordering::Relaxed);
            unsafe {
                (*control).magic = MAGMA_RING_MAGIC;
            }

            let reply_ptr = if requested_reply_size > 0 {
                unsafe { base_ptr.add(reply_offset) }
            } else {
                null_mut()
            };
            (data_size, reply_ptr, requested_reply_size)
        } else {
            let data_size = unsafe { (*control).ring_size } as usize;
            let reply_offset = unsafe { (*control).reply_offset } as usize;
            let reply_size = unsafe { (*control).reply_size } as usize;

            let data_end = CONTROL_HEADER_SIZE
                .checked_add(data_size)
                .ok_or(Error::InvalidArgs)?;
            if data_size == 0 || data_end > total_size {
                return Err(Error::InvalidArgs);
            }

            let reply_ptr = if reply_size > 0 {
                let reply_end = reply_offset
                    .checked_add(reply_size)
                    .ok_or(Error::InvalidArgs)?;
                if reply_offset < data_end || reply_end > total_size {
                    return Err(Error::InvalidArgs);
                }
                unsafe { base_ptr.add(reply_offset) }
            } else {
                null_mut()
            };

            (data_size, reply_ptr, reply_size)
        };

        Ok(MagmaRingBuffer {
            _mapping: None,
            control,
            data_ptr,
            data_size,
            reply_ptr,
            reply_size,
            write_lock: Mutex::new(()),
            reply_lock: Mutex::new(()),
        })
    }

    #[inline]
    pub fn control(&self) -> &MagmaRingControl {
        unsafe { &*self.control }
    }

    #[inline]
    pub fn has_data(&self) -> bool {
        let ctrl = self.control();
        ctrl.read_offset.load(Ordering::Relaxed) != ctrl.write_offset.load(Ordering::Acquire)
    }

    #[inline]
    pub fn status(&self) -> u32 {
        self.control().status.load(Ordering::Acquire)
    }

    #[inline]
    pub fn set_status(&self, status: u32) {
        self.control().status.store(status, Ordering::Release);
    }

    #[inline]
    pub fn submitted_seqno(&self) -> u64 {
        self.control().submitted_seqno.load(Ordering::Acquire)
    }

    #[inline]
    pub fn set_submitted_seqno(&self, seqno: u64) {
        self.control()
            .submitted_seqno
            .store(seqno, Ordering::Release);
    }

    #[inline]
    pub fn completed_seqno(&self) -> u64 {
        self.control().completed_seqno.load(Ordering::Acquire)
    }

    #[inline]
    pub fn set_completed_seqno(&self, seqno: u64) {
        self.control()
            .completed_seqno
            .store(seqno, Ordering::Release);
    }

    /// Write a command into the circular buffer.
    pub fn write(&self, bytes: &[u8]) -> Result<usize> {
        let ctrl = self.control();
        let ring_size = self.data_size;
        let write_len = bytes.len();

        if write_len == 0 {
            return Ok(0);
        }
        if write_len >= ring_size {
            return Err(Error::InvalidArgs);
        }

        let mut spin_count = 0;
        loop {
            let read = ctrl.read_offset.load(Ordering::Acquire) as usize;
            let write = ctrl.write_offset.load(Ordering::Relaxed) as usize;

            let available = if write >= read {
                ring_size - 1 - (write - read)
            } else {
                read - write - 1
            };

            if write_len <= available {
                if write + write_len <= ring_size {
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            bytes.as_ptr(),
                            self.data_ptr.add(write),
                            write_len,
                        );
                    }
                    let new_write = (write + write_len) % ring_size;
                    ctrl.write_offset.store(new_write as u32, Ordering::Release);
                } else {
                    let first_chunk = ring_size - write;
                    let second_chunk = write_len - first_chunk;
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            bytes.as_ptr(),
                            self.data_ptr.add(write),
                            first_chunk,
                        );
                        std::ptr::copy_nonoverlapping(
                            bytes.as_ptr().add(first_chunk),
                            self.data_ptr,
                            second_chunk,
                        );
                    }
                    ctrl.write_offset
                        .store(second_chunk as u32, Ordering::Release);
                }
                return Ok(write_len);
            }

            spin_count += 1;
            if spin_count > 100_000 {
                return Err(Error::TimedOut);
            }
            std::hint::spin_loop();
        }
    }

    /// Writes command bytes to the ring, increments submitted seqno, applies a memory fence,
    /// and invokes `ping` if the consumer thread is not active.
    /// Lockless SPSC fast-path for single-producer queue rings.
    pub fn write_and_ping<F>(&self, bytes: &[u8], ping: F) -> Result<u64>
    where
        F: FnOnce() -> Result<()>,
    {
        self.write(bytes)?;
        let next_seq = self.submitted_seqno() + 1;
        self.set_submitted_seqno(next_seq);
        std::sync::atomic::fence(Ordering::SeqCst);
        if self.status() == RING_STATUS_ASLEEP {
            ping()?;
        }
        Ok(next_seq)
    }

    /// Locked MPSC variant of `write_and_ping` for rings shared across multiple producer threads
    /// (such as the device-wide `cpu_ring`). Drops `write_lock` before invoking `ping` so IPC
    /// roundtrips do not block other producers from writing to shared memory.
    pub fn write_and_ping_locked<F>(&self, bytes: &[u8], ping: F) -> Result<u64>
    where
        F: FnOnce() -> Result<()>,
    {
        let (next_seq, needs_ping) = {
            let _guard = self.write_lock.lock().map_err(|_| Error::InternalError)?;
            self.write(bytes)?;
            let next_seq = self.submitted_seqno() + 1;
            self.set_submitted_seqno(next_seq);
            std::sync::atomic::fence(Ordering::SeqCst);
            (next_seq, self.status() == RING_STATUS_ASLEEP)
        };
        if needs_ping {
            ping()?;
        }
        Ok(next_seq)
    }

    /// Reads commands into a host-private bounce buffer.
    ///
    /// Exposing shared memory directly as `&[u8]` causes aliasing UB if the guest mutates
    /// it concurrently, and invites TOCTOU bugs during packet decoding.
    ///
    /// Note: `copy_nonoverlapping` is technically a data race under LLVM's abstract machine
    /// if the guest writes concurrently. Production hypervisors can use inline assembly
    /// (`rep movsb` on x86_64), `read_volatile`, or a `VolatileSlice` abstraction to avoid
    /// compiler assumptions and allow zero-copy parsing.
    pub fn read_available<F>(&self, mut consumer: F) -> usize
    where
        F: FnMut(&[u8]) -> usize,
    {
        let ctrl = self.control();
        let read = ctrl.read_offset.load(Ordering::Relaxed) as usize;
        let write = ctrl.write_offset.load(Ordering::Acquire) as usize;

        if read == write || self.data_size == 0 {
            return 0;
        }

        let ring_size = self.data_size;
        let available = if write >= read {
            write - read
        } else {
            (ring_size - read) + write
        };

        const SCRATCH_SIZE: usize = 8192;
        let mut scratch = [0u8; SCRATCH_SIZE];
        let copy_len = available.min(SCRATCH_SIZE);

        let copy_chunk = |dst: *mut u8, offset: usize, len: usize| unsafe {
            std::ptr::copy_nonoverlapping(self.data_ptr.add(offset), dst, len);
        };

        if write >= read {
            copy_chunk(scratch.as_mut_ptr(), read, copy_len);
        } else {
            let first = (ring_size - read).min(copy_len);
            let second = copy_len - first;
            copy_chunk(scratch.as_mut_ptr(), read, first);
            if second > 0 {
                copy_chunk(scratch.as_mut_ptr().wrapping_add(first), 0, second);
            }
        }

        let consumed = consumer(&scratch[..copy_len]);
        if consumed > 0 {
            let new_read = (read + consumed) % ring_size;
            ctrl.read_offset.store(new_read as u32, Ordering::Release);
        }

        consumed
    }

    pub fn has_reply_buffer(&self) -> bool {
        self.reply_size > 0
    }

    /// Writes a reply payload for command sequence `seqno` into the host->guest reply region.
    /// Must be called by the host consumer before advancing `completed_seqno` to `seqno`.
    pub fn write_reply(&self, seqno: u64, bytes: &[u8]) -> Result<()> {
        if self.reply_size == 0 || bytes.is_empty() || bytes.len() > self.reply_size {
            return Err(Error::InvalidArgs);
        }
        // SAFETY: `reply_ptr` was bounds-checked against the ring mapping for `self.reply_size`
        // bytes, and guest synchronous RPCs hold `reply_lock` until reading the reply.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.reply_ptr, bytes.len());
        }
        let ctrl = self.control();
        ctrl.reply_len.store(bytes.len() as u32, Ordering::Relaxed);
        ctrl.reply_seqno.store(seqno, Ordering::Release);
        Ok(())
    }

    /// Submits a synchronous command on this ring and waits for the host to publish its reply.
    ///
    /// Serialized by `reply_lock` so concurrent synchronous RPCs never overwrite each other's
    /// reply payload; asynchronous fire-and-forget commands on the same ring do not write to the
    /// reply buffer and can still be enqueued concurrently via `write_and_ping_locked`.
    pub fn call_and_wait_reply<F>(&self, req_bytes: &[u8], ping: F) -> Result<Vec<u8>>
    where
        F: FnOnce() -> Result<()>,
    {
        if self.reply_size == 0 {
            return Err(Error::Unimplemented);
        }

        let _reply_guard = self.reply_lock.lock().map_err(|_| Error::InternalError)?;
        let target_seq = self.write_and_ping_locked(req_bytes, ping)?;

        let mut spin_count = 0u32;
        let mut deadline: Option<Instant> = None;
        while self.completed_seqno() < target_seq {
            if spin_count < 2000 {
                std::hint::spin_loop();
                spin_count += 1;
            } else if spin_count < 2064 {
                std::thread::yield_now();
                spin_count += 1;
            } else {
                let d = *deadline.get_or_insert_with(|| Instant::now() + REPLY_TIMEOUT);
                if Instant::now() >= d {
                    return Err(Error::TimedOut);
                }
                std::thread::sleep(Duration::from_micros(50));
            }
        }

        let ctrl = self.control();
        let reply_seq = ctrl.reply_seqno.load(Ordering::Acquire);
        if reply_seq != target_seq {
            return Err(Error::InternalError);
        }
        let reply_len = ctrl.reply_len.load(Ordering::Relaxed) as usize;
        if reply_len == 0 || reply_len > self.reply_size {
            return Err(Error::InternalError);
        }

        let mut out = vec![0u8; reply_len];
        // SAFETY: `reply_ptr` is valid for `self.reply_size` bytes and host completed the
        // copy before the Release store to `reply_seqno` / `completed_seqno`.
        unsafe {
            std::ptr::copy_nonoverlapping(self.reply_ptr, out.as_mut_ptr(), reply_len);
        }
        Ok(out)
    }
}

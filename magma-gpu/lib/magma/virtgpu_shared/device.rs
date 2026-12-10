// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;

use crate::util::MappedRegion;
use crate::util::Reader;
use zerocopy::IntoBytes;

use crate::magma::decoder::decode;
use crate::magma::decoder::decode_extensible_struct;
use crate::magma::defines::MagmaCreateBufferInfo;
use crate::magma::defines::MagmaCreateQueueInfo;
use crate::magma::defines::MagmaDedicatedCreateInfo;
use crate::magma::defines::MagmaDedicatedLayoutInfo;
use crate::magma::defines::MagmaImportBufferInfo;
use crate::magma::defines::MagmaStructureTypeHeader;
use crate::magma::defines::MAGMA_STRUCTURE_TYPE_DEDICATED_LAYOUT_INFO;
use crate::magma::encoder::Encoder;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::protocol::DeviceCreateAddressSpace;
use crate::magma::protocol::DeviceCreateBuffer;
use crate::magma::protocol::DeviceCreateQueue;
use crate::magma::protocol::DeviceCreateSemaphore;
use crate::magma::protocol::DeviceGetMemoryBudget;
use crate::magma::protocol::MagmaAsyncCommand;
use crate::magma::protocol::MagmaCommandHeader;
use crate::magma::protocol::MagmaCommandReply;
use crate::magma::protocol::MagmaCreateSemaphoreInfo;
use crate::magma::protocol::MagmaExtends;
use crate::magma::protocol::MagmaExtensibleCommand;
use crate::magma::protocol::MagmaExtensibleStruct;
use crate::magma::protocol::MagmaHeapBudget;
use crate::magma::protocol::MagmaSemaphoreType;
use crate::magma::protocol::MagmaVirtCapabilities;
use crate::magma::protocol::MagmaVirtioSeqnoInfo;
use crate::magma::protocol::PhysicalDeviceCreateDevice;
use crate::magma::protocol::VirtioCreateRing;
use crate::magma::protocol::VirtioImportBuffer;
use crate::magma::protocol::VirtioPing;
use crate::magma::protocol::MAGMA_COMMAND_FLAG_GENERATE_REPLY;
use crate::magma::protocol::MAGMA_OPCODE_DEVICE_CREATE_ADDRESS_SPACE;
use crate::magma::protocol::MAGMA_OPCODE_DEVICE_CREATE_BUFFER;
use crate::magma::protocol::MAGMA_OPCODE_DEVICE_CREATE_QUEUE;
use crate::magma::protocol::MAGMA_OPCODE_DEVICE_CREATE_SEMAPHORE;
use crate::magma::protocol::MAGMA_OPCODE_DEVICE_GET_MEMORY_BUDGET;
use crate::magma::protocol::MAGMA_OPCODE_PHYSICAL_DEVICE_CREATE_DEVICE;
use crate::magma::protocol::MAGMA_OPCODE_VIRTIO_CREATE_RING;
use crate::magma::protocol::MAGMA_OPCODE_VIRTIO_IMPORT_BUFFER;
use crate::magma::protocol::MAGMA_OPCODE_VIRTIO_PING;
use crate::magma::ring::MagmaRingBuffer;
use crate::magma::ring::RingDeps;
use crate::magma::ring::MAGMA_MAX_RINGS;
use crate::magma::ring::MAGMA_RING_REPLY_SIZE;
use crate::magma::sys::platform::PlatformDevice;
use crate::magma::traits::BackendAddressSpace;
use crate::magma::traits::BackendBuffer;
use crate::magma::traits::BackendDevice;
use crate::magma::traits::BackendQueue;
use crate::magma::traits::BackendSemaphore;
use crate::magma::traits::GenericDevice;
use crate::magma::virtgpu_shared::memory::VirtioGpuAddressSpace;
use crate::magma::virtgpu_shared::memory::VirtioGpuBuffer;
use crate::magma::virtgpu_shared::queue::VirtioGpuQueue;
use crate::magma::virtgpu_shared::semaphore::SemaphoreTracker;
use crate::magma::virtgpu_shared::semaphore::VirtioGpuSemaphore;
use crate::magma::virtgpu_shared::validate_ring_buffer_len;
use crate::magma::virtgpu_shared::VirtioGpuTransport;

pub struct VirtioGpu<T: VirtioGpuTransport> {
    pub transport: Arc<T>,
    pub caps: MagmaVirtCapabilities,
    pub object_id: u32,
    pub ring_counter: AtomicU32,
    pub cpu_ring: MagmaRingBuffer,
    pub _cpu_bo_handle: u32,
    pub _cpu_mapping: Arc<dyn MappedRegion>,
    pub semaphore_notify: (Mutex<u64>, Condvar),
}

impl<T: VirtioGpuTransport> VirtioGpu<T> {
    pub fn new(transport: Arc<T>) -> Result<VirtioGpu<T>> {
        transport.init_context()?;

        let ring_size = validate_ring_buffer_len(transport.caps())?;
        let (cpu_bo_handle, cpu_res_handle) = transport.create_blob(0, ring_size)?;
        let cpu_mapping = transport.map_blob(cpu_bo_handle, ring_size)?;
        let cpu_ring = unsafe {
            MagmaRingBuffer::from_raw_parts(cpu_mapping.as_ptr(), ring_size, MAGMA_RING_REPLY_SIZE)?
        };

        let object_id = transport.next_object_id();

        let device = VirtioGpu {
            caps: *transport.caps(),
            transport,
            object_id,
            ring_counter: AtomicU32::new(0),
            cpu_ring,
            _cpu_bo_handle: cpu_bo_handle,
            _cpu_mapping: cpu_mapping,
            semaphore_notify: (Mutex::new(0), Condvar::new()),
        };

        device.create_ring(0, cpu_res_handle)?;

        let create_dev = PhysicalDeviceCreateDevice {
            header: MagmaCommandHeader::new(
                MAGMA_OPCODE_PHYSICAL_DEVICE_CREATE_DEVICE,
                std::mem::size_of::<PhysicalDeviceCreateDevice>() as u32,
            ),
            physical_device: device.transport.pdev_idx(),
            device: device.object_id,
        };
        let resp = device.call_cpu_cmd(create_dev)?;
        Error::from_status(resp.status)?;

        Ok(device)
    }

    pub fn create_ring(&self, ring_idx: u32, ring_blob_id: u32) -> Result<()> {
        let req = VirtioCreateRing {
            header: MagmaCommandHeader::new(
                MAGMA_OPCODE_VIRTIO_CREATE_RING,
                std::mem::size_of::<VirtioCreateRing>() as u32,
            ),
            ring_idx,
            ring_blob_id,
        };
        self.submit_encoded_cmd(req.as_bytes(), ring_idx, &[], &[])
    }

    pub fn ping_ring(&self, ring_idx: u32) -> Result<()> {
        let req = VirtioPing {
            header: MagmaCommandHeader::new(
                MAGMA_OPCODE_VIRTIO_PING,
                std::mem::size_of::<VirtioPing>() as u32,
            ),
            ring_idx,
            _padding: 0,
        };
        self.submit_encoded_cmd(req.as_bytes(), ring_idx, &[], &[])
    }

    pub fn submit_encoded_cmd(
        &self,
        cmd: &[u8],
        ring_idx: u32,
        bo_handles: &[u32],
        syncobjs: &[u32],
    ) -> Result<()> {
        self.transport
            .submit_cmd(cmd, ring_idx, bo_handles, syncobjs)
    }

    pub fn submit_encoded_cpu_cmd(&self, cmd: &[u8]) -> Result<()> {
        self.cpu_ring
            .write_and_ping_locked(cmd, || self.ping_ring(0))?;
        Ok(())
    }

    pub fn submit_async_cpu_cmd<C>(&self, cmd: &C) -> Result<()>
    where
        C: MagmaAsyncCommand + zerocopy::IntoBytes + zerocopy::Immutable,
    {
        self.submit_encoded_cpu_cmd(cmd.as_bytes())
    }

    pub fn call_cpu_cmd_raw(&self, cmd: &[u8]) -> Result<Vec<u8>> {
        self.cpu_ring
            .call_and_wait_reply(cmd, || self.ping_ring(0))
    }

    pub fn call_cpu_cmd<C>(&self, mut cmd: C) -> Result<C::Resp>
    where
        C: MagmaCommandReply + zerocopy::IntoBytes + zerocopy::Immutable,
    {
        cmd.header_mut().flags |= MAGMA_COMMAND_FLAG_GENERATE_REPLY;
        let reply = self.call_cpu_cmd_raw(cmd.as_bytes())?;
        let mut reader = Reader::new(&reply);
        let msg = decode(&mut reader).ok_or(Error::InternalError)?;
        C::try_from_protocol(msg).ok_or(Error::InternalError)
    }

    pub fn call_cpu_cmd_encoded<C>(&self, encoded: &[u8]) -> Result<C::Resp>
    where
        C: MagmaCommandReply,
    {
        let reply = self.call_cpu_cmd_raw(encoded)?;
        let mut reader = Reader::new(&reply);
        let msg = decode(&mut reader).ok_or(Error::InternalError)?;
        C::try_from_protocol(msg).ok_or(Error::InternalError)
    }

    pub fn submit_cpu_cmd<C, F>(&self, mut cmd: C, deps: &RingDeps, encode: F) -> Result<()>
    where
        C: MagmaAsyncCommand + MagmaExtensibleCommand,
        MagmaVirtioSeqnoInfo: MagmaExtends<C>,
        F: FnOnce(&mut Encoder<Vec<u8>>, &C) -> std::io::Result<()>,
    {
        let mut seqno_exts = deps.to_seqno_exts(0);
        if let Some(first) = seqno_exts.first_mut() {
            // SAFETY: `seqno_exts` remains alive and unmoved until `encode` finishes.
            unsafe {
                cmd.push_next(first);
            }
        }

        let mut encoder = Encoder::new(Vec::with_capacity(
            std::mem::size_of::<C>()
                + seqno_exts.len() * std::mem::size_of::<MagmaVirtioSeqnoInfo>(),
        ));
        encode(&mut encoder, &cmd)?;
        let _ = &seqno_exts;
        let buf = encoder.into_inner();
        self.submit_encoded_cpu_cmd(&buf)
    }

    pub fn notify_semaphore_change(&self) {
        if let Ok(mut epoch) = self.semaphore_notify.0.lock() {
            *epoch = epoch.wrapping_add(1);
            self.semaphore_notify.1.notify_all();
        }
    }
}

impl<T: VirtioGpuTransport> PlatformDevice for VirtioGpu<T> {}
impl<T: VirtioGpuTransport> BackendDevice for VirtioGpu<T> {}

impl<T: VirtioGpuTransport> GenericDevice for VirtioGpu<T> {
    fn get_memory_budget(&self, heap_idx: u32) -> Result<MagmaHeapBudget> {
        let req = DeviceGetMemoryBudget {
            header: MagmaCommandHeader::new(
                MAGMA_OPCODE_DEVICE_GET_MEMORY_BUDGET,
                std::mem::size_of::<DeviceGetMemoryBudget>() as u32,
            ),
            device: self.object_id,
            heap_idx,
        };
        let resp = self.call_cpu_cmd(req)?;
        Error::from_status(resp.status)?;
        Ok(resp.budget)
    }

    fn create_address_space(self: Arc<VirtioGpu<T>>) -> Result<Arc<dyn BackendAddressSpace>> {
        let object_id = self.transport.next_object_id();
        let req = DeviceCreateAddressSpace {
            header: MagmaCommandHeader::new(
                MAGMA_OPCODE_DEVICE_CREATE_ADDRESS_SPACE,
                std::mem::size_of::<DeviceCreateAddressSpace>() as u32,
            ),
            device: self.object_id,
            address_space: object_id,
        };
        let resp = self.call_cpu_cmd(req)?;
        Error::from_status(resp.status)?;
        Ok(Arc::new(VirtioGpuAddressSpace {
            device: self,
            object_id,
        }))
    }

    fn create_queue(
        self: Arc<VirtioGpu<T>>,
        address_space: &Arc<dyn BackendAddressSpace>,
        info: &MagmaCreateQueueInfo,
    ) -> Result<Arc<dyn BackendQueue>> {
        let object_id = self.transport.next_object_id();
        let as_id = address_space.as_vm_id().ok_or(Error::InvalidArgs)?;
        let req = DeviceCreateQueue {
            header: MagmaCommandHeader::new(
                MAGMA_OPCODE_DEVICE_CREATE_QUEUE,
                std::mem::size_of::<DeviceCreateQueue>() as u32,
            ),
            device: self.object_id,
            address_space: as_id,
            info: *info,
            queue: object_id,
            _padding: 0,
        };
        let resp = self.call_cpu_cmd(req)?;
        Error::from_status(resp.status)?;

        let ring_size = validate_ring_buffer_len(&self.caps)?;
        let (bo_handle, res_handle) = self.transport.create_blob(0, ring_size)?;
        let mapping = self.transport.map_blob(bo_handle, ring_size)?;
        let ring = unsafe { MagmaRingBuffer::from_raw_parts(mapping.as_ptr(), ring_size, 0)? };

        let ring_idx =
            (self.ring_counter.fetch_add(1, Ordering::Relaxed) % (MAGMA_MAX_RINGS as u32 - 1)) + 1;

        self.create_ring(ring_idx, res_handle)?;

        Ok(Arc::new(VirtioGpuQueue {
            device: self,
            object_id,
            ring_idx,
            ring,
            _bo_handle: bo_handle,
            _mapping: mapping,
        }))
    }

    fn supports_dedicated_image_alloc(&self) -> bool {
        true
    }

    fn create_buffer(
        self: Arc<VirtioGpu<T>>,
        create_info: &MagmaCreateBufferInfo,
    ) -> Result<Arc<dyn BackendBuffer>> {
        let object_id = self.transport.next_object_id();
        let mut buffer_size = create_info.size as usize;
        let mut map_info = create_info.cache_mode.map_info();

        let dedicated_opt = create_info.dedicated_create_info().copied();
        let mut layout_out_ptr: Option<*mut MagmaDedicatedLayoutInfo> = None;
        let mut curr = create_info.header.p_next as usize;
        while curr != 0 {
            // SAFETY: Caller-supplied `p_next` chain consists of valid `MagmaStructureTypeHeader` nodes.
            let header = unsafe { &*(curr as *const MagmaStructureTypeHeader) };
            if header.stype == MAGMA_STRUCTURE_TYPE_DEDICATED_LAYOUT_INFO {
                layout_out_ptr = Some(curr as *mut MagmaDedicatedLayoutInfo);
                break;
            }
            curr = header.p_next as usize;
        }

        let mut wire_info = *create_info;
        wire_info.header.p_next = 0;

        let reply_bytes = if let Some(mut wire_dedicated) = dedicated_opt {
            wire_dedicated.header.p_next = 0;
            wire_info.header.p_next = &wire_dedicated as *const MagmaDedicatedCreateInfo as u64;
            let cmd = DeviceCreateBuffer {
                header: MagmaCommandHeader::with_flags(
                    MAGMA_OPCODE_DEVICE_CREATE_BUFFER,
                    MAGMA_COMMAND_FLAG_GENERATE_REPLY,
                    std::mem::size_of::<DeviceCreateBuffer>() as u32,
                ),
                device: self.object_id,
                _pad0: 0,
                info: wire_info,
                buffer_out: object_id,
                _padding: 0,
            };
            let mut encoder = Encoder::new(Vec::with_capacity(
                std::mem::size_of::<DeviceCreateBuffer>()
                    + std::mem::size_of::<MagmaDedicatedCreateInfo>(),
            ));
            encoder.encode_device_create_buffer(&cmd)?;
            let _ = &wire_dedicated;
            let buf = encoder.into_inner();
            self.call_cpu_cmd_raw(&buf)?
        } else {
            let cmd = DeviceCreateBuffer {
                header: MagmaCommandHeader::with_flags(
                    MAGMA_OPCODE_DEVICE_CREATE_BUFFER,
                    MAGMA_COMMAND_FLAG_GENERATE_REPLY,
                    std::mem::size_of::<DeviceCreateBuffer>() as u32,
                ),
                device: self.object_id,
                _pad0: 0,
                info: wire_info,
                buffer_out: object_id,
                _padding: 0,
            };
            let mut buf = [0u8; std::mem::size_of::<DeviceCreateBuffer>()];
            let mut encoder = Encoder::from_slice(&mut buf);
            encoder.encode_device_create_buffer(&cmd)?;
            let written = encoder.bytes_written();
            self.call_cpu_cmd_raw(&buf[..written])?
        };

        let mut reader = Reader::new(&reply_bytes);
        let msg = decode(&mut reader).ok_or(Error::InternalError)?;
        let resp = DeviceCreateBuffer::try_from_protocol(msg).ok_or(Error::InternalError)?;
        Error::from_status(resp.status)?;
        let mut next = resp.header.p_next;
        while next != 0 {
            match decode_extensible_struct(&mut reader).ok_or(Error::InternalError)? {
                MagmaExtensibleStruct::DedicatedLayoutInfo(layout) => {
                    next = layout.header.p_next;
                    buffer_size = layout.size.try_into()?;
                    map_info = layout.cache_mode.map_info();
                    if let Some(out_ptr) = layout_out_ptr {
                        // SAFETY: Caller chained a writable `MagmaDedicatedLayoutInfo` for reply output.
                        let out = unsafe { &mut *out_ptr };
                        let saved_header = out.header;
                        *out = layout;
                        out.header = saved_header;
                    }
                }
                _ => return Err(Error::InternalError),
            }
        }

        Ok(Arc::new_cyclic(|weak| VirtioGpuBuffer {
            device: self,
            object_id,
            bo_handle: AtomicU32::new(0),
            _res_handle: AtomicU32::new(0),
            blob_lock: Mutex::new(()),
            size: buffer_size,
            map_info,
            used_rings: Mutex::new(RingDeps::new()),
            weak_self: weak.clone(),
        }))
    }

    fn import(
        self: Arc<VirtioGpu<T>>,
        info: MagmaImportBufferInfo,
    ) -> Result<Arc<dyn BackendBuffer>> {
        let (bo_handle, res_handle, _imported_size) = self.transport.import_blob(info.handle)?;
        if let Some(existing) = self.transport.find_buffer(bo_handle) {
            return Ok(existing);
        }
        let size: usize = info.create_info.size.try_into()?;
        let object_id = self.transport.next_object_id();
        let map_info = info.create_info.cache_mode.map_info();

        let req = VirtioImportBuffer {
            header: MagmaCommandHeader::new(
                MAGMA_OPCODE_VIRTIO_IMPORT_BUFFER,
                std::mem::size_of::<VirtioImportBuffer>() as u32,
            ),
            res_handle,
            buffer_out: object_id,
            size: size as u64,
            cache_mode: info.create_info.cache_mode,
            _padding: 0,
        };

        // The host registers `object_id` while processing this execbuffer on the virtio-gpu
        // control queue, but later commands on this buffer (MapBuffer, QueueSubmit, ...)
        // travel on the shared-memory rings. Wait on the blob's fence so that the ring
        // workers never race ahead of control-queue import completion.
        let res = self
            .submit_encoded_cmd(req.as_bytes(), 0, &[bo_handle], &[])
            .and_then(|_| self.transport.wait_blob(bo_handle));
        if let Err(e) = res {
            self.transport.close_blob(bo_handle);
            return Err(e);
        }

        let buf: Arc<dyn BackendBuffer> = Arc::new_cyclic(|weak| VirtioGpuBuffer {
            device: self.clone(),
            object_id,
            bo_handle: AtomicU32::new(bo_handle),
            _res_handle: AtomicU32::new(res_handle),
            blob_lock: Mutex::new(()),
            size,
            map_info,
            used_rings: Mutex::new(RingDeps::new()),
            weak_self: weak.clone(),
        });
        self.transport.register_buffer(&buf);
        Ok(buf)
    }

    fn create_semaphore(
        self: Arc<VirtioGpu<T>>,
        info: &MagmaCreateSemaphoreInfo,
    ) -> Result<Arc<dyn BackendSemaphore>> {
        let object_id = self.transport.next_object_id();
        let cmd = DeviceCreateSemaphore {
            header: MagmaCommandHeader::with_flags(
                MAGMA_OPCODE_DEVICE_CREATE_SEMAPHORE,
                MAGMA_COMMAND_FLAG_GENERATE_REPLY,
                std::mem::size_of::<DeviceCreateSemaphore>() as u32,
            ),
            device: self.object_id,
            _pad0: 0,
            info: *info,
            semaphore: object_id,
            _padding: 0,
        };
        let mut buf = [0u8; std::mem::size_of::<DeviceCreateSemaphore>()];
        let mut encoder = Encoder::from_slice(&mut buf);
        encoder.encode_device_create_semaphore(&cmd)?;
        let written = encoder.bytes_written();
        let resp = self.call_cpu_cmd_encoded::<DeviceCreateSemaphore>(&buf[..written])?;
        Error::from_status(resp.status)?;

        let sync_type = MagmaSemaphoreType::from(info.semaphore_type);
        let guest_syncobj_handle = self.transport.syncobj_create(info.initial_point > 0)?;

        Ok(Arc::new(VirtioGpuSemaphore {
            device: self,
            object_id,
            guest_syncobj_handle,
            use_flags: info.use_flags,
            sync_type,
            tracker: SemaphoreTracker::new(info.initial_point),
        }))
    }
}

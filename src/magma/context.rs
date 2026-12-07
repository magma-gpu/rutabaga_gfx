// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::collections::BTreeMap as Map;
use std::sync::Arc;
use std::sync::Mutex;

use magma_gpu::magma::decoder::decode;
use magma_gpu::magma::protocol::*;
use magma_gpu::magma::ring::MagmaRingBuffer;
use magma_gpu::magma::ring::RingSeqno;
use magma_gpu::magma::MagmaImportBufferInfo;
use magma_gpu::magma::PhysicalDevice;
use magma_gpu::util::AtomicMemorySentinel;
use magma_gpu::util::Error as MagmaGpuError;
use magma_gpu::util::Handle as MagmaGpuHandle;
use magma_gpu::util::MemoryMapping;
use magma_gpu::util::Reader;
use magma_gpu::util::SharedMemory;
use magma_gpu::util::MAGMA_GPU_HANDLE_TYPE_MEM_SHM;

use crate::context_common::ContextResource;
use crate::context_common::ContextResources;
use crate::handle::RutabagaHandle;
use crate::magma::component::ring_buffer_len;
use crate::magma::device_state::HostBuffer;
use crate::magma::device_state::MagmaDeviceState;
use crate::magma::sync_thread::MagmaVirtioGpuSyncThread;
use crate::magma::thread::MagmaRingChannel;
use crate::magma::thread::MagmaVirtioGpuThreadPool;
use crate::resource::RutabagaResource;
use crate::rutabaga_core::RutabagaContext;
use crate::rutabaga_gralloc::RutabagaGralloc;
use crate::rutabaga_utils::ResourceCreateBlob;
use crate::rutabaga_utils::RutabagaComponentType;
use crate::rutabaga_utils::RutabagaError;
use crate::rutabaga_utils::RutabagaFence;
use crate::rutabaga_utils::RutabagaFenceHandler;
use crate::rutabaga_utils::RutabagaResult;
use crate::rutabaga_utils::RUTABAGA_FLAG_FENCE_HOST_SHAREABLE;
use crate::rutabaga_utils::RUTABAGA_MAP_ACCESS_RW;
use crate::rutabaga_utils::RUTABAGA_MAP_CACHE_CACHED;
use crate::RutabagaIovec;

pub struct MagmaVirtioGpuContext {
    _context_name: Option<String>,
    context_resources: ContextResources,
    fence_handler: RutabagaFenceHandler,
    device_state: Arc<MagmaDeviceState>,
    rings: Mutex<Map<u32, Arc<MagmaRingChannel>>>,
    pool: Arc<MagmaVirtioGpuThreadPool>,
    sync_thread: Arc<MagmaVirtioGpuSyncThread>,
}

impl MagmaVirtioGpuContext {
    pub fn new(
        context_name: Option<&str>,
        fence_handler: RutabagaFenceHandler,
        physical_devices: Vec<PhysicalDevice>,
        gralloc: Option<Arc<Mutex<RutabagaGralloc>>>,
        pool: Arc<MagmaVirtioGpuThreadPool>,
        sync_thread: Arc<MagmaVirtioGpuSyncThread>,
    ) -> MagmaVirtioGpuContext {
        MagmaVirtioGpuContext {
            _context_name: context_name.map(String::from),
            context_resources: Arc::new(Mutex::new(Default::default())),
            fence_handler,
            device_state: Arc::new(MagmaDeviceState::new(
                physical_devices,
                gralloc,
                Arc::downgrade(&pool),
            )),
            rings: Mutex::new(Map::new()),
            pool,
            sync_thread,
        }
    }

    fn drain_ring(&self, ring_idx: u32) {
        let target = self
            .rings
            .lock()
            .unwrap()
            .get(&ring_idx)
            .map_or(0, |ring| ring.ring.submitted_seqno());
        self.device_state
            .wait_ring_seqno(RingSeqno::new(ring_idx, target));
    }
}

impl Drop for MagmaVirtioGpuContext {
    fn drop(&mut self) {
        let targets: Vec<RingSeqno> = self
            .rings
            .lock()
            .unwrap()
            .iter()
            .map(|(&ring_idx, ch)| RingSeqno::new(ring_idx, ch.ring.submitted_seqno()))
            .collect();
        for target in targets {
            self.device_state.wait_ring_seqno(target);
        }
    }
}

impl RutabagaContext for MagmaVirtioGpuContext {
    fn context_create_blob(
        &mut self,
        resource_id: u32,
        resource_create_blob: ResourceCreateBlob,
        iovec_opt: Option<Vec<RutabagaIovec>>,
        handle_opt: Option<RutabagaHandle>,
    ) -> RutabagaResult<RutabagaResource> {
        let (handle, map_info) = match handle_opt {
            Some(handle) => (Arc::new(handle), None),
            None => {
                self.drain_ring(0);
                if resource_create_blob.blob_id != 0 {
                    let blob_id = resource_create_blob.blob_id as u32;
                    let entry = self.device_state.buffers.get(&blob_id);
                    if let Some(entry) = entry {
                        let handle = if let Some(gralloc) = &entry.gralloc {
                            Arc::new(gralloc.handle.try_clone()?)
                        } else {
                            let magma_handle = entry
                                .buffer
                                .export()
                                .map_err(|_| RutabagaError::InvalidResourceId)?;
                            Arc::new(RutabagaHandle::from(magma_handle))
                        };
                        (handle, entry.buffer.get_map_info())
                    } else {
                        return Err(RutabagaError::InvalidResourceId);
                    }
                } else {
                    let shm = SharedMemory::new("magma_blob", resource_create_blob.size)?;
                    let magma_handle = MagmaGpuHandle {
                        os_handle: shm.into(),
                        handle_type: MAGMA_GPU_HANDLE_TYPE_MEM_SHM,
                    };
                    (
                        Arc::new(RutabagaHandle::from(magma_handle)),
                        Some(RUTABAGA_MAP_CACHE_CACHED | RUTABAGA_MAP_ACCESS_RW),
                    )
                }
            }
        };

        self.context_resources.lock().unwrap().insert(
            resource_id,
            ContextResource {
                handle: Some(handle.clone()),
                backing_iovecs: iovec_opt.clone(),
                _mapping: None,
            },
        );

        Ok(RutabagaResource {
            resource_id,
            handle: Some(handle),
            blob: true,
            blob_mem: resource_create_blob.blob_mem,
            blob_flags: resource_create_blob.blob_flags,
            map_info,
            info_2d: None,
            info_3d: None,
            vulkan_info: None,
            backing_iovecs: iovec_opt,
            component_mask: 1 << (RutabagaComponentType::Magma as u8),
            size: resource_create_blob.size,
            mapping: None,
        })
    }

    fn submit_cmd(
        &mut self,
        commands: &mut [u8],
        fence_ids: &[u64],
        shareable_fences: Vec<MagmaGpuHandle>,
    ) -> RutabagaResult<()> {
        if !fence_ids.is_empty() || !shareable_fences.is_empty() {
            return Err(MagmaGpuError::Unsupported.into());
        }

        let mut reader = Reader::new(commands);
        while let Some(msg) = decode(&mut reader) {
            match msg {
                MagmaProtocol::VirtioCreateRing(create_ring) => {
                    let ring_idx = create_ring.ring_idx;
                    let ring_blob_id = create_ring.ring_blob_id;

                    let handle = {
                        let resources = self.context_resources.lock().unwrap();
                        let res = resources
                            .get(&ring_blob_id)
                            .ok_or(RutabagaError::InvalidResourceId)?;
                        res.handle.clone().ok_or(RutabagaError::InvalidResourceId)?
                    };

                    let mesa_handle = handle
                        .as_mesa_handle()
                        .ok_or(RutabagaError::InvalidResourceId)?;

                    let desc1 = mesa_handle
                        .os_handle
                        .try_clone()
                        .map_err(|_| RutabagaError::InvalidResourceId)?;
                    let desc2 = mesa_handle
                        .os_handle
                        .try_clone()
                        .map_err(|_| RutabagaError::InvalidResourceId)?;

                    // Map ring buffer and sentinel word
                    let ring_mapping = MemoryMapping::from_safe_descriptor(
                        desc1,
                        ring_buffer_len() as usize,
                        RUTABAGA_MAP_ACCESS_RW | RUTABAGA_MAP_CACHE_CACHED,
                    )?;
                    let sentinel_mapping = MemoryMapping::from_safe_descriptor(
                        desc2,
                        std::mem::size_of::<u32>(),
                        RUTABAGA_MAP_ACCESS_RW | RUTABAGA_MAP_CACHE_CACHED,
                    )?;

                    let ring = MagmaRingBuffer::new(ring_mapping)
                        .map_err(|_| RutabagaError::InvalidResourceId)?;
                    let sentinel = Arc::new(AtomicMemorySentinel::new(sentinel_mapping)?);

                    let channel = Arc::new(MagmaRingChannel::new(
                        ring_idx,
                        ring,
                        sentinel,
                        self.device_state.clone(),
                    ));

                    self.device_state.register_ring_channel(ring_idx, &channel);
                    self.rings.lock().unwrap().insert(ring_idx, channel.clone());
                    self.pool.schedule(channel);
                }
                MagmaProtocol::VirtioPing(ping) => {
                    let rings = self.rings.lock().unwrap();
                    if let Some(channel) = rings.get(&ping.ring_idx) {
                        channel.ping();
                        self.pool.schedule(channel.clone());
                    } else if ping.ring_idx == 0 {
                        for channel in rings.values() {
                            channel.ping();
                            self.pool.schedule(channel.clone());
                        }
                    }
                }
                MagmaProtocol::VirtioCreateFence(create_fence) => {
                    let ring_idx = create_fence.ring_idx;
                    if self.rings.lock().unwrap().contains_key(&ring_idx) {
                        self.device_state
                            .wait_ring_seqno(RingSeqno::new(ring_idx, create_fence.wait_seqno));
                    }

                    let semaphore = self
                        .device_state
                        .semaphores
                        .get(&create_fence.guest_sync_id)
                        .ok_or(RutabagaError::InvalidResourceId)?;
                    let handle = semaphore
                        .export_fence()
                        .map_err(|_| RutabagaError::InvalidResourceId)?;

                    self.device_state
                        .pending_queue_fences
                        .lock()
                        .unwrap()
                        .entry(ring_idx)
                        .or_default()
                        .push_back(handle);
                }
                MagmaProtocol::VirtioImportBuffer(import_cmd) => {
                    self.drain_ring(0);
                    let handle = {
                        let resources = self.context_resources.lock().unwrap();
                        let res = resources
                            .get(&import_cmd.res_handle)
                            .ok_or(RutabagaError::InvalidResourceId)?;
                        res.handle.clone().ok_or(RutabagaError::InvalidResourceId)?
                    };
                    let dmabuf_handle = handle.try_clone_magma_handle()?;
                    let dev = self
                        .device_state
                        .get_device()
                        .ok_or(RutabagaError::InvalidResourceId)?;
                    let create_info = MagmaCreateBufferInfo {
                        header: MagmaStructureTypeHeader {
                            stype: MAGMA_STRUCTURE_TYPE_CREATE_BUFFER_INFO,
                            size: std::mem::size_of::<MagmaCreateBufferInfo>() as u32,
                            p_next: 0,
                        },
                        size: import_cmd.size,
                        alignment: 0,
                        heap_mask: 0,
                        cache_mode: import_cmd.cache_mode,
                        flags: MagmaBufferFlag::External,
                        vendor_flags: 0,
                        _padding: 0,
                    };
                    let buffer = dev
                        .import(MagmaImportBufferInfo {
                            handle: dmabuf_handle,
                            create_info,
                        })
                        .map_err(|_| RutabagaError::InvalidResourceId)?;
                    self.device_state
                        .buffers
                        .insert(import_cmd.buffer_out, HostBuffer::new(buffer));
                }
                _ => return Err(RutabagaError::InvalidCommandBuffer),
            }
        }
        Ok(())
    }

    fn attach(&mut self, resource: &mut RutabagaResource) {
        self.context_resources.lock().unwrap().insert(
            resource.resource_id,
            ContextResource {
                handle: resource.handle.clone(),
                backing_iovecs: resource.backing_iovecs.take(),
                _mapping: resource.mapping.clone(),
            },
        );
    }

    fn detach(&mut self, resource: &RutabagaResource) {
        self.context_resources
            .lock()
            .unwrap()
            .remove(&resource.resource_id);
    }

    fn context_create_fence(
        &mut self,
        fence: RutabagaFence,
    ) -> RutabagaResult<Option<MagmaGpuHandle>> {
        let ring_idx = fence.ring_idx as u32;

        if ring_idx == 0 {
            self.drain_ring(0);

            self.fence_handler.call(fence);
            return Ok(None);
        }

        let handle_opt = self
            .device_state
            .pending_queue_fences
            .lock()
            .unwrap()
            .get_mut(&ring_idx)
            .and_then(|queue| queue.pop_front());

        if let Some(handle) = handle_opt {
            if fence.flags & RUTABAGA_FLAG_FENCE_HOST_SHAREABLE != 0 {
                let cloned_handle = handle
                    .try_clone()
                    .map_err(|_| RutabagaError::InvalidResourceId)?;
                self.sync_thread.add_fence(fence, handle)?;
                Ok(Some(cloned_handle))
            } else {
                self.sync_thread.add_fence(fence, handle)?;
                Ok(None)
            }
        } else {
            self.fence_handler.call(fence);
            Ok(None)
        }
    }

    fn component_type(&self) -> RutabagaComponentType {
        RutabagaComponentType::Magma
    }
}

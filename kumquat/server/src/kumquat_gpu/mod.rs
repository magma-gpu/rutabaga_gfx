// Copyright 2024 The ChromiumOS Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use std::collections::btree_map::Entry;
use std::collections::BTreeMap as Map;
use std::os::raw::c_void;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::Mutex;

use log::error;
use magma_gpu::protocols::ipc::Message;
use magma_gpu::protocols::ipc::Stream;
use magma_gpu::protocols::kumquat_gpu_protocol::*;
use magma_gpu::util::create_event_pair;
use magma_gpu::util::AsBorrowedDescriptor;
use magma_gpu::util::AsRawDescriptor;
use magma_gpu::util::Error as MagmaGpuError;
use magma_gpu::util::EventSignaler;
use magma_gpu::util::Handle as MagmaGpuHandle;
use magma_gpu::util::MemoryMapping;
use magma_gpu::util::OwnedDescriptor;
use magma_gpu::util::SharedMemory;
use magma_gpu::util::Tube;
use magma_gpu::util::MAGMA_GPU_HANDLE_TYPE_MEM_SHM;
use remain::sorted;
use rutabaga_gfx::calculate_capset_mask;
use rutabaga_gfx::ResourceCreate3D;
use rutabaga_gfx::ResourceCreateBlob;
use rutabaga_gfx::Rutabaga;
use rutabaga_gfx::RutabagaBuilder;
use rutabaga_gfx::RutabagaError;
use rutabaga_gfx::RutabagaFence;
use rutabaga_gfx::RutabagaFenceHandler;
use rutabaga_gfx::RutabagaIovec;
use rutabaga_gfx::RutabagaWsi;
use rutabaga_gfx::Transfer3D;
use rutabaga_gfx::VulkanInfo as RutabagaVulkanInfo;
use rutabaga_gfx::RUTABAGA_FLAG_FENCE;
use rutabaga_gfx::RUTABAGA_FLAG_FENCE_HOST_SHAREABLE;
use rutabaga_gfx::RUTABAGA_MAP_ACCESS_RW;
use rutabaga_gfx::RUTABAGA_MAP_CACHE_CACHED;
use thiserror::Error;

const SNAPSHOT_DIR: &str = "/tmp/";

#[sorted]
#[non_exhaustive]
#[derive(Error, Debug)]
pub enum KumquatGpuError {
    #[error("failed to launch broccolini: {0}")]
    FailedToLaunchBroccolini(std::io::Error),
    #[error("invalid --pipe-descriptor value {0}: {1}")]
    InvalidPipeDescriptor(i64, #[source] std::io::Error),
    #[error("Mesa Error {0}")]
    MagmaGpuError(MagmaGpuError),
    #[error("Rutabaga Error {0}")]
    RutabagaError(RutabagaError),
}

impl From<MagmaGpuError> for KumquatGpuError {
    fn from(e: MagmaGpuError) -> KumquatGpuError {
        KumquatGpuError::MagmaGpuError(e)
    }
}

impl From<RutabagaError> for KumquatGpuError {
    fn from(e: RutabagaError) -> KumquatGpuError {
        KumquatGpuError::RutabagaError(e)
    }
}

pub type KumquatGpuResult<T> = std::result::Result<T, KumquatGpuError>;

#[allow(clippy::unnecessary_cast)]
fn launch_broccolini(
    broccolini_path: &str,
    remote_capset_names: &str,
    renderer_features: &str,
) -> KumquatGpuResult<OwnedDescriptor> {
    let (child_tube, parent_fd) = Tube::pair()?;
    let child_raw_fd = child_tube.as_borrowed_descriptor().as_raw_descriptor();

    #[cfg(unix)]
    // SAFETY: `child_raw_fd` is a valid open file descriptor owned by `child_tube`.
    // Clear FD_CLOEXEC so the descriptor is inherited across `Command::spawn`.
    unsafe {
        let fd = child_raw_fd as libc::c_int;
        let flags = libc::fcntl(fd, libc::F_GETFD);
        if flags < 0 || libc::fcntl(fd, libc::F_SETFD, flags & !libc::FD_CLOEXEC) < 0 {
            return Err(KumquatGpuError::FailedToLaunchBroccolini(
                std::io::Error::last_os_error(),
            ));
        }
    }

    let mut cmd = Command::new(broccolini_path);
    cmd.arg("--socket-fd")
        .arg((child_raw_fd as i64).to_string());
    if !remote_capset_names.is_empty() {
        cmd.arg("--context-types").arg(remote_capset_names);
    }
    if !renderer_features.is_empty() {
        cmd.arg("--renderer-features").arg(renderer_features);
    }

    cmd.spawn()
        .map_err(KumquatGpuError::FailedToLaunchBroccolini)?;

    drop(child_tube);
    Ok(parent_fd)
}

pub struct KumquatGpuResource {
    resource_id: u32,
    rutabaga: Arc<Mutex<Rutabaga>>,
    mapping: Option<MemoryMapping>,
}

impl Drop for KumquatGpuResource {
    fn drop(&mut self) {
        if let Ok(mut rutabaga) = self.rutabaga.lock() {
            if self.mapping.is_some() {
                let _ = rutabaga.detach_backing(self.resource_id);
            }
            let _ = rutabaga.unref_resource(self.resource_id);
        }
    }
}

pub struct KumquatGpuContext {
    ctx_id: u32,
    rutabaga: Arc<Mutex<Rutabaga>>,
    resources: Map<u32, Arc<KumquatGpuResource>>,
}

impl Drop for KumquatGpuContext {
    fn drop(&mut self) {
        if let Ok(mut rutabaga) = self.rutabaga.lock() {
            for &resource_id in self.resources.keys() {
                let _ = rutabaga.context_detach_resource(self.ctx_id, resource_id);
            }
            let _ = rutabaga.destroy_context(self.ctx_id);
        }
    }
}

pub struct KumquatGpuConnection {
    stream: Stream<KumquatGpuProtocol>,
    contexts: Map<u32, KumquatGpuContext>,
}

pub struct FenceData {
    pub pending_fences: Map<u64, EventSignaler>,
}

pub type FenceState = Arc<Mutex<FenceData>>;

pub fn create_fence_handler(fence_state: FenceState) -> RutabagaFenceHandler {
    RutabagaFenceHandler::new(move |completed_fence: RutabagaFence| {
        let mut state = fence_state.lock().unwrap();
        match state.pending_fences.entry(completed_fence.fence_id) {
            Entry::Occupied(o) => {
                let (_, event) = o.remove_entry();
                event.signal().unwrap();
            }
            Entry::Vacant(_) => {
                // This is fine, since an actual fence doesn't create emulated sync
                // entry
            }
        }
    })
}

pub struct KumquatGpu {
    rutabaga: Arc<Mutex<Rutabaga>>,
    fence_state: FenceState,
    id_allocator: u32,
}

impl KumquatGpu {
    pub fn new(
        capset_names: String,
        remote_capset_names: String,
        broccolini_path_opt: Option<String>,
        renderer_features: String,
    ) -> KumquatGpuResult<KumquatGpu> {
        let remote_capset_mask = if remote_capset_names.is_empty() {
            0
        } else {
            calculate_capset_mask(remote_capset_names.as_str().split(':'))
        };
        let capset_mask =
            calculate_capset_mask(capset_names.as_str().split(':')) & !remote_capset_mask;
        if (capset_mask | remote_capset_mask) == 0 {
            return Err(MagmaGpuError::Unsupported.into());
        }

        let server_descriptor = if let Some(ref broccolini_path) = broccolini_path_opt {
            Some(launch_broccolini(
                broccolini_path,
                &remote_capset_names,
                &renderer_features,
            )?)
        } else {
            None
        };

        let fence_state = Arc::new(Mutex::new(FenceData {
            pending_fences: Default::default(),
        }));

        let fence_handler = create_fence_handler(fence_state.clone());

        let set_use_system_blob =
            renderer_features.contains("SystemBlob:enabled") || cfg!(target_vendor = "apple");
        let renderer_features_opt = if renderer_features.is_empty() {
            None
        } else {
            Some(renderer_features)
        };

        let rutabaga = RutabagaBuilder::new(capset_mask, fence_handler)
            .set_remote_capset_mask(remote_capset_mask)
            .set_server_descriptor(server_descriptor)
            .set_use_external_blob(true)
            // Metal cannot export device memory, so host visible memory is
            // shared memory the host imports as a host pointer instead.
            .set_use_system_blob(set_use_system_blob)
            .set_use_egl(true)
            .set_wsi(RutabagaWsi::Surfaceless)
            .set_renderer_features(renderer_features_opt)
            .build()?;

        Ok(KumquatGpu {
            rutabaga: Arc::new(Mutex::new(rutabaga)),
            fence_state,
            id_allocator: 0,
        })
    }

    pub fn allocate_id(&mut self) -> u32 {
        self.id_allocator += 1;
        self.id_allocator
    }
}

impl KumquatGpuConnection {
    pub fn new(connection: Tube) -> KumquatGpuConnection {
        KumquatGpuConnection {
            stream: Stream::new(connection),
            contexts: Default::default(),
        }
    }

    pub fn process_command(&mut self, kumquat_gpu: &mut KumquatGpu) -> KumquatGpuResult<bool> {
        let mut hung_up = false;
        let protocols = self.stream.read()?;

        for protocol in protocols {
            match protocol {
                KumquatGpuProtocol::GetNumCapsets => {
                    let resp = kumquat_gpu_protocol_ctrl_hdr {
                        type_: KUMQUAT_GPU_PROTOCOL_RESP_NUM_CAPSETS,
                        payload: kumquat_gpu.rutabaga.lock().unwrap().get_num_capsets(),
                    };

                    self.stream.write(Message::Cmd(resp))?;
                }
                KumquatGpuProtocol::GetCapsetInfo(capset_index) => {
                    let (capset_id, version, size) = kumquat_gpu
                        .rutabaga
                        .lock()
                        .unwrap()
                        .get_capset_info(capset_index)?;

                    let resp = kumquat_gpu_protocol_resp_capset_info {
                        hdr: kumquat_gpu_protocol_ctrl_hdr {
                            type_: KUMQUAT_GPU_PROTOCOL_RESP_CAPSET_INFO,
                            ..Default::default()
                        },
                        capset_id,
                        version,
                        size,
                        ..Default::default()
                    };

                    self.stream.write(Message::Cmd(resp))?;
                }
                KumquatGpuProtocol::GetCapset(cmd) => {
                    let capset = kumquat_gpu
                        .rutabaga
                        .lock()
                        .unwrap()
                        .get_capset(cmd.capset_id, cmd.capset_version)?;

                    let resp = kumquat_gpu_protocol_ctrl_hdr {
                        type_: KUMQUAT_GPU_PROTOCOL_RESP_CAPSET,
                        payload: capset
                            .len()
                            .try_into()
                            .map_err(MagmaGpuError::TryFromIntError)?,
                    };

                    self.stream.write(Message::CmdWithData(resp, &capset))?;
                }
                KumquatGpuProtocol::CtxCreate(cmd) => {
                    let context_id = kumquat_gpu.allocate_id();
                    let context_name: Option<String> =
                        String::from_utf8(cmd.debug_name.to_vec()).ok();

                    kumquat_gpu.rutabaga.lock().unwrap().create_context(
                        context_id,
                        cmd.context_init,
                        context_name.as_deref(),
                    )?;

                    self.contexts.insert(
                        context_id,
                        KumquatGpuContext {
                            ctx_id: context_id,
                            rutabaga: kumquat_gpu.rutabaga.clone(),
                            resources: Default::default(),
                        },
                    );

                    let resp = kumquat_gpu_protocol_ctrl_hdr {
                        type_: KUMQUAT_GPU_PROTOCOL_RESP_CONTEXT_CREATE,
                        payload: context_id,
                    };

                    self.stream.write(Message::Cmd(resp))?;
                }
                KumquatGpuProtocol::CtxDestroy(ctx_id) => {
                    let _ = self
                        .contexts
                        .remove(&ctx_id)
                        .ok_or(RutabagaError::InvalidContextId)?;
                }
                KumquatGpuProtocol::CtxAttachResource(cmd) => {
                    kumquat_gpu
                        .rutabaga
                        .lock()
                        .unwrap()
                        .context_attach_resource(cmd.ctx_id, cmd.resource_id)?;

                    let resource = self
                        .contexts
                        .values()
                        .find_map(|ctx| ctx.resources.get(&cmd.resource_id).cloned());
                    if let Some(res) = resource {
                        if let Some(target_ctx) = self.contexts.get_mut(&cmd.ctx_id) {
                            target_ctx.resources.insert(cmd.resource_id, res);
                        }
                    }
                }
                KumquatGpuProtocol::CtxDetachResource(cmd) => {
                    let ctx = self
                        .contexts
                        .get_mut(&cmd.ctx_id)
                        .ok_or(RutabagaError::InvalidContextId)?;

                    if !ctx.resources.contains_key(&cmd.resource_id) {
                        return Err(RutabagaError::InvalidResourceId.into());
                    }

                    kumquat_gpu
                        .rutabaga
                        .lock()
                        .unwrap()
                        .context_detach_resource(cmd.ctx_id, cmd.resource_id)?;

                    ctx.resources.remove(&cmd.resource_id);
                }
                KumquatGpuProtocol::ResourceCreate3d(cmd) => {
                    let ctx = self
                        .contexts
                        .get_mut(&cmd.ctx_id)
                        .ok_or(RutabagaError::InvalidContextId)?;

                    let resource_create_3d = ResourceCreate3D {
                        target: cmd.target,
                        format: cmd.format,
                        bind: cmd.bind,
                        width: cmd.width,
                        height: cmd.height,
                        depth: cmd.depth,
                        array_size: cmd.array_size,
                        last_level: cmd.last_level,
                        nr_samples: cmd.nr_samples,
                        flags: cmd.flags,
                    };

                    let size = cmd.size as usize;
                    let descriptor: OwnedDescriptor =
                        SharedMemory::new("rutabaga_server", size as u64)?.into();

                    let clone = descriptor.try_clone().map_err(MagmaGpuError::IoError)?;
                    let mut vecs: Vec<RutabagaIovec> = Vec::new();

                    let mapping = MemoryMapping::from_safe_descriptor(
                        clone,
                        size,
                        RUTABAGA_MAP_CACHE_CACHED | RUTABAGA_MAP_ACCESS_RW,
                    )?;
                    let rutabaga_mapping = mapping.as_raw_mapping();

                    vecs.push(RutabagaIovec {
                        base: rutabaga_mapping.ptr as *mut c_void,
                        len: size,
                    });

                    let resource_id = kumquat_gpu.allocate_id();

                    kumquat_gpu
                        .rutabaga
                        .lock()
                        .unwrap()
                        .resource_create_3d(resource_id, resource_create_3d)?;

                    kumquat_gpu
                        .rutabaga
                        .lock()
                        .unwrap()
                        .attach_backing(resource_id, vecs)?;

                    let resource = Arc::new(KumquatGpuResource {
                        resource_id,
                        rutabaga: kumquat_gpu.rutabaga.clone(),
                        mapping: Some(mapping),
                    });
                    ctx.resources.insert(resource_id, resource);

                    kumquat_gpu
                        .rutabaga
                        .lock()
                        .unwrap()
                        .context_attach_resource(cmd.ctx_id, resource_id)?;

                    let resp = kumquat_gpu_protocol_resp_resource_create {
                        hdr: kumquat_gpu_protocol_ctrl_hdr {
                            type_: KUMQUAT_GPU_PROTOCOL_RESP_RESOURCE_CREATE,
                            ..Default::default()
                        },
                        resource_id,
                        ..Default::default()
                    };

                    self.stream.write(Message::CmdWithHandle(
                        resp,
                        MagmaGpuHandle {
                            os_handle: descriptor,
                            handle_type: MAGMA_GPU_HANDLE_TYPE_MEM_SHM,
                        },
                    ))?;
                }
                KumquatGpuProtocol::TransferToHost3d(cmd, emulated_fence) => {
                    let resource_id = cmd.resource_id;

                    let transfer = Transfer3D {
                        x: cmd.box_.x,
                        y: cmd.box_.y,
                        z: cmd.box_.z,
                        w: cmd.box_.w,
                        h: cmd.box_.h,
                        d: cmd.box_.d,
                        level: cmd.level,
                        stride: cmd.stride,
                        layer_stride: cmd.layer_stride,
                        offset: cmd.offset,
                    };

                    kumquat_gpu.rutabaga.lock().unwrap().transfer_write(
                        cmd.ctx_id,
                        resource_id,
                        transfer,
                        None,
                    )?;

                    let signaler: EventSignaler = emulated_fence.try_into()?;
                    signaler.signal()?;
                }
                KumquatGpuProtocol::TransferFromHost3d(cmd, emulated_fence) => {
                    let resource_id = cmd.resource_id;

                    let transfer = Transfer3D {
                        x: cmd.box_.x,
                        y: cmd.box_.y,
                        z: cmd.box_.z,
                        w: cmd.box_.w,
                        h: cmd.box_.h,
                        d: cmd.box_.d,
                        level: cmd.level,
                        stride: cmd.stride,
                        layer_stride: cmd.layer_stride,
                        offset: cmd.offset,
                    };

                    kumquat_gpu.rutabaga.lock().unwrap().transfer_read(
                        cmd.ctx_id,
                        resource_id,
                        transfer,
                        None,
                    )?;

                    let signaler: EventSignaler = emulated_fence.try_into()?;
                    signaler.signal()?;
                }
                KumquatGpuProtocol::CmdSubmit3d(cmd, mut cmd_buf, fence_ids) => {
                    kumquat_gpu.rutabaga.lock().unwrap().submit_command(
                        cmd.ctx_id,
                        &mut cmd_buf[..],
                        &fence_ids[..],
                    )?;

                    if cmd.flags & RUTABAGA_FLAG_FENCE != 0 {
                        let fence_id = kumquat_gpu.allocate_id() as u64;
                        let fence = RutabagaFence {
                            flags: cmd.flags,
                            fence_id,
                            ctx_id: cmd.ctx_id,
                            ring_idx: cmd.ring_idx,
                        };

                        let mut fence_descriptor_opt: Option<MagmaGpuHandle> = None;
                        let actual_fence = cmd.flags & RUTABAGA_FLAG_FENCE_HOST_SHAREABLE != 0;
                        if !actual_fence {
                            // This end signals when the fence retires; the
                            // guest waits, so it gets the other half.
                            let (signaler, waiter) = create_event_pair()?;
                            let emulated_fence: MagmaGpuHandle = waiter.into();

                            fence_descriptor_opt = Some(emulated_fence);
                            let mut fence_state = kumquat_gpu.fence_state.lock().unwrap();
                            fence_state.pending_fences.insert(fence_id, signaler);
                        }

                        kumquat_gpu.rutabaga.lock().unwrap().create_fence(fence)?;

                        if actual_fence {
                            fence_descriptor_opt = Some(
                                kumquat_gpu
                                    .rutabaga
                                    .lock()
                                    .unwrap()
                                    .export_fence(fence_id)?,
                            );
                            kumquat_gpu
                                .rutabaga
                                .lock()
                                .unwrap()
                                .destroy_fences(&[fence_id])?;
                        }

                        let fence_descriptor = fence_descriptor_opt
                            .ok_or(MagmaGpuError::WithContext("No fence descriptor"))?;

                        let resp = kumquat_gpu_protocol_resp_cmd_submit_3d {
                            hdr: kumquat_gpu_protocol_ctrl_hdr {
                                type_: KUMQUAT_GPU_PROTOCOL_RESP_CMD_SUBMIT_3D,
                                ..Default::default()
                            },
                            fence_id,
                            handle_type: fence_descriptor.handle_type,
                            ..Default::default()
                        };

                        self.stream
                            .write(Message::CmdWithHandle(resp, fence_descriptor))?;
                    }
                }
                KumquatGpuProtocol::ResourceCreateBlob(cmd) => {
                    let ctx = self
                        .contexts
                        .get_mut(&cmd.ctx_id)
                        .ok_or(RutabagaError::InvalidContextId)?;

                    let resource_id = kumquat_gpu.allocate_id();

                    let resource_create_blob = ResourceCreateBlob {
                        blob_mem: cmd.blob_mem,
                        blob_flags: cmd.blob_flags,
                        blob_id: cmd.blob_id,
                        size: cmd.size,
                    };

                    kumquat_gpu.rutabaga.lock().unwrap().resource_create_blob(
                        cmd.ctx_id,
                        resource_id,
                        resource_create_blob,
                        None,
                        None,
                    )?;

                    let handle = kumquat_gpu
                        .rutabaga
                        .lock()
                        .unwrap()
                        .export_blob(resource_id)?;
                    let handle = MagmaGpuHandle::try_from(handle)?;
                    let mut vk_info: RutabagaVulkanInfo = Default::default();
                    if let Ok(vulkan_info) = kumquat_gpu
                        .rutabaga
                        .lock()
                        .unwrap()
                        .vulkan_info(resource_id)
                    {
                        vk_info = vulkan_info;
                    }

                    let resource = Arc::new(KumquatGpuResource {
                        resource_id,
                        rutabaga: kumquat_gpu.rutabaga.clone(),
                        mapping: None,
                    });
                    ctx.resources.insert(resource_id, resource);

                    let resp = kumquat_gpu_protocol_resp_resource_create {
                        hdr: kumquat_gpu_protocol_ctrl_hdr {
                            type_: KUMQUAT_GPU_PROTOCOL_RESP_RESOURCE_CREATE,
                            ..Default::default()
                        },
                        resource_id,
                        handle_type: handle.handle_type,
                        vulkan_info: VulkanInfo {
                            memory_idx: vk_info.memory_idx,
                            device_id: DeviceId {
                                device_uuid: vk_info.device_id.device_uuid,
                                driver_uuid: vk_info.device_id.driver_uuid,
                            },
                        },
                    };

                    self.stream.write(Message::CmdWithHandle(resp, handle))?;

                    kumquat_gpu
                        .rutabaga
                        .lock()
                        .unwrap()
                        .context_attach_resource(cmd.ctx_id, resource_id)?;
                }
                KumquatGpuProtocol::SnapshotSave => {
                    kumquat_gpu
                        .rutabaga
                        .lock()
                        .unwrap()
                        .snapshot(Path::new(SNAPSHOT_DIR))?;

                    let resp = kumquat_gpu_protocol_ctrl_hdr {
                        type_: KUMQUAT_GPU_PROTOCOL_RESP_OK_SNAPSHOT,
                        payload: 0,
                    };

                    self.stream.write(Message::Cmd(resp))?;
                }
                KumquatGpuProtocol::SnapshotRestore => {
                    kumquat_gpu
                        .rutabaga
                        .lock()
                        .unwrap()
                        .restore(Path::new(SNAPSHOT_DIR))?;

                    let resp = kumquat_gpu_protocol_ctrl_hdr {
                        type_: KUMQUAT_GPU_PROTOCOL_RESP_OK_SNAPSHOT,
                        payload: 0,
                    };

                    self.stream.write(Message::Cmd(resp))?;
                }
                KumquatGpuProtocol::OkNoData => {
                    hung_up = true;
                }
                _ => {
                    error!("Unsupported protocol {protocol:?}");
                    return Err(MagmaGpuError::Unsupported.into());
                }
            };
        }

        Ok(hung_up)
    }
}

impl AsBorrowedDescriptor for KumquatGpuConnection {
    fn as_borrowed_descriptor(&self) -> &OwnedDescriptor {
        self.stream.as_borrowed_descriptor()
    }
}

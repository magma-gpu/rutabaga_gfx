// Copyright (C) 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::marker::PhantomData;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use magma_gpu::protocols::broccolini_protocol::*;
use magma_gpu::protocols::ipc::Message;
use magma_gpu::protocols::ipc::Stream;
use magma_gpu::util::Handle as MagmaGpuHandle;
use magma_gpu::util::OwnedDescriptor;
use magma_gpu::util::Tube;
use rutabaga_gfx::RutabagaFenceHandler;

use crate::context_worker::build_rutabaga;
use crate::context_worker::run_context_worker_loop;
use crate::sys::WorkerProcess;
use crate::utils::send_ok_nodata;
use crate::utils::BroccoliniError;
use crate::utils::BroccoliniResult;

static ZYGOTE_INITIALIZED: AtomicBool = AtomicBool::new(false);

pub struct CachedCapset {
    pub capset_id: u32,
    pub version: u32,
    pub data: Vec<u8>,
}

/// Capability token encapsulating the single-threaded Zygote lifecycle.
///
/// # Safety invariant
///
/// While a `Zygote` instance exists, the current process must remain single-threaded;
/// GPU driver initialization and worker threads only run inside forked child processes.
pub struct Zygote {
    capset_mask: u64,
    renderer_features: String,
    // Keep `Zygote` bound to the single main thread (`!Send + !Sync`).
    _not_send_sync: PhantomData<*const ()>,
}

impl Zygote {
    /// Constructs the single-threaded `Zygote` capability once at process startup.
    ///
    /// # Safety
    ///
    /// The caller must ensure that the current process is single-threaded when calling this
    /// function and remains single-threaded for the lifetime of the returned `Zygote`.
    pub unsafe fn new(capset_mask: u64, renderer_features: String) -> BroccoliniResult<Self> {
        if ZYGOTE_INITIALIZED.swap(true, Ordering::AcqRel) {
            return Err(BroccoliniError::ZygoteAlreadyInitialized);
        }
        Ok(Self {
            capset_mask,
            renderer_features,
            _not_send_sync: PhantomData,
        })
    }

    /// Forks a short-lived probe child to query the configured Rutabaga capsets without
    /// initializing GPU drivers in the Zygote process.
    pub fn probe_capsets(&self) -> BroccoliniResult<Vec<CachedCapset>> {
        let capset_mask = self.capset_mask;
        let renderer_features = self.renderer_features.as_str();
        // SAFETY: By `Zygote`'s safety invariant (established in `Zygote::new`), the Zygote
        // process is single-threaded and never spawns threads itself.
        let worker = unsafe {
            WorkerProcess::new(move |mut stream| {
                let noop_handler = RutabagaFenceHandler::new(|_| {});
                let rutabaga = build_rutabaga(capset_mask, renderer_features, noop_handler)?;
                let num_capsets = rutabaga.get_num_capsets();
                for i in 0..num_capsets {
                    if let Ok((capset_id, version, size)) = rutabaga.get_capset_info(i) {
                        let data = if size > 0 {
                            rutabaga.get_capset(capset_id, version).unwrap_or_default()
                        } else {
                            Vec::new()
                        };
                        stream.write(Message::Cmd(broccolini_resp_capset_info {
                            hdr: broccolini_ctrl_hdr {
                                type_: BROCCOLINI_RESP_CAPSET_INFO,
                                payload: 0,
                            },
                            capset_id,
                            version,
                            size: data.len() as u32,
                            padding: 0,
                        }))?;
                        stream.write(Message::CmdWithData(
                            broccolini_ctrl_hdr {
                                type_: BROCCOLINI_RESP_CAPSET,
                                payload: data.len() as u32,
                            },
                            &data,
                        ))?;
                    }
                }
                std::mem::forget(rutabaga);
                Ok(())
            })
        }?;

        let mut stream = Stream::new(Tube::try_from(worker.into_client_descriptor())?);
        let mut capsets = Vec::new();
        let mut pending_info: Option<broccolini_resp_capset_info> = None;
        let mut done = false;
        while !done {
            for msg in stream.read()? {
                match msg {
                    BroccoliniProtocol::RespCapsetInfo(info) => {
                        pending_info = Some(info);
                    }
                    BroccoliniProtocol::RespCapset(data) => {
                        if let Some(info) = pending_info.take() {
                            capsets.push(CachedCapset {
                                capset_id: info.capset_id,
                                version: info.version,
                                data,
                            });
                        }
                    }
                    BroccoliniProtocol::Terminate => {
                        done = true;
                        break;
                    }
                    _ => {}
                }
            }
        }

        if capsets.is_empty() {
            return Err(BroccoliniError::EmptyCapsetsFromProbeChild);
        }

        Ok(capsets)
    }

    fn spawn_context_worker(
        &self,
        req: broccolini_ctx_create,
        fence_write_pipe: OwnedDescriptor,
    ) -> BroccoliniResult<OwnedDescriptor> {
        let capset_mask = self.capset_mask;
        let renderer_features = self.renderer_features.as_str();
        // SAFETY: By `Zygote`'s safety invariant (established in `Zygote::new`), the Zygote
        // process is single-threaded and never spawns threads itself.
        let worker = unsafe {
            WorkerProcess::new(move |stream| {
                run_context_worker_loop(
                    stream,
                    req,
                    fence_write_pipe,
                    capset_mask,
                    renderer_features,
                )
            })
        }?;
        Ok(worker.into_client_descriptor())
    }

    pub fn run(
        self,
        mut broccolini_control_stream: Stream<BroccoliniProtocol>,
        cached_capsets: &[CachedCapset],
    ) -> BroccoliniResult<()> {
        loop {
            let messages = broccolini_control_stream.read()?;

            let mut disconnected = false;
            for msg in messages {
                match msg {
                    BroccoliniProtocol::Terminate => {
                        disconnected = true;
                        break;
                    }
                    BroccoliniProtocol::GetCapsetInfo(capset_id) => {
                        let entry = cached_capsets.iter().find(|c| c.capset_id == capset_id);
                        let (capset_id, version, size) = match entry {
                            Some(c) => (c.capset_id, c.version, c.data.len() as u32),
                            None => (0, 0, 0),
                        };
                        broccolini_control_stream.write(Message::Cmd(
                            broccolini_resp_capset_info {
                                hdr: broccolini_ctrl_hdr {
                                    type_: BROCCOLINI_RESP_CAPSET_INFO,
                                    payload: 0,
                                },
                                capset_id,
                                version,
                                size,
                                padding: 0,
                            },
                        ))?;
                    }
                    BroccoliniProtocol::GetCapset(req) => {
                        let data = cached_capsets
                            .iter()
                            .find(|c| c.capset_id == req.capset_id)
                            .map(|c| c.data.as_slice())
                            .unwrap_or(&[]);
                        broccolini_control_stream.write(Message::CmdWithData(
                            broccolini_ctrl_hdr {
                                type_: BROCCOLINI_RESP_CAPSET,
                                payload: data.len() as u32,
                            },
                            data,
                        ))?;
                    }
                    BroccoliniProtocol::CtxCreate(req, fence_write_pipe) => {
                        let ctx_id = req.hdr.payload;
                        let client_desc = self.spawn_context_worker(req, fence_write_pipe)?;

                        broccolini_control_stream.write(Message::CmdWithHandle(
                            broccolini_ctrl_hdr {
                                type_: BROCCOLINI_RESP_CTX_CREATE_HANDLE,
                                payload: ctx_id,
                            },
                            MagmaGpuHandle {
                                os_handle: client_desc,
                                handle_type: 0,
                            },
                        ))?;
                    }
                    _ => {
                        send_ok_nodata(&mut broccolini_control_stream)?;
                    }
                }
            }

            if disconnected {
                break;
            }
        }
        Ok(())
    }
}

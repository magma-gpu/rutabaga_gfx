// Copyright (C) 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use magma_gpu::protocols::broccolini_protocol::BroccoliniProtocol;
use magma_gpu::protocols::ipc::Stream;
use magma_gpu::util::OwnedDescriptor;

use crate::utils::BroccoliniError;
use crate::utils::BroccoliniResult;

pub struct WorkerProcess {
    client_desc: OwnedDescriptor,
}

impl WorkerProcess {
    /// Forks a worker process and executes `f` in the child.
    ///
    /// # Safety
    ///
    /// The caller must ensure that the current process is single-threaded when calling this
    /// function.
    pub unsafe fn new<F>(_f: F) -> BroccoliniResult<Self>
    where
        F: FnOnce(Stream<BroccoliniProtocol>) -> BroccoliniResult<()>,
    {
        Err(BroccoliniError::Unimplemented)
    }

    pub fn into_client_descriptor(self) -> OwnedDescriptor {
        self.client_desc
    }

    pub fn set_current_name(_name: &str) {}
}

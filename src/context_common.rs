// Copyright 2025 The ChromiumOS Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use std::collections::BTreeMap as Map;
use std::sync::Arc;
use std::sync::Mutex;

use magma_gpu::util::MemoryMapping;

use crate::handle::RutabagaHandle;
use crate::rutabaga_utils::RutabagaIovec;

pub struct ContextResource {
    pub handle: Option<Arc<RutabagaHandle>>,
    pub backing_iovecs: Option<Vec<RutabagaIovec>>,
    // Keeps host SHM ring mappings alive for as long as `backing_iovecs` points into them.
    pub _mapping: Option<Arc<MemoryMapping>>,
}

pub type ContextResources = Arc<Mutex<Map<u32, ContextResource>>>;

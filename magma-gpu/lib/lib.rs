// Copyright 2026 Google
// SPDX-License-Identifier: MIT

#[cfg(feature = "magma")]
#[path = "../magma/mod.rs"]
pub mod magma;
pub mod protocols;
pub mod util;
pub mod virtgpu_kumquat;

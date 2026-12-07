// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

mod component;
mod context;
mod device_state;
mod dispatcher;
mod image;
mod object_table;
mod submit;
mod sync_thread;
mod thread;

pub use component::MagmaVirtioGpu;

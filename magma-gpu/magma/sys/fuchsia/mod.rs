// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

mod device;
mod fidl;
mod memory;
mod queue;
mod semaphore;

pub trait PlatformDevice {}
pub trait PlatformPhysicalDevice {}

pub use device::count_devices;
pub use device::enumerate_devices;

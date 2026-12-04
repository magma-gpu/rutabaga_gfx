// Copyright (C) 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

//! Single-threaded Zygote render server (`broccolini`) for Rutabaga multi-process context isolation.

mod context_worker;
mod sys;
mod utils;
mod zygote;

use clap::Parser;
use magma_gpu::protocols::broccolini_protocol::BroccoliniProtocol;
use magma_gpu::protocols::ipc::Stream;
use magma_gpu::util::OwnedDescriptor;
use magma_gpu::util::Tube;
use rutabaga_gfx::calculate_capset_mask;

use crate::utils::BroccoliniError;
use crate::utils::BroccoliniResult;
use crate::zygote::Zygote;

#[derive(Parser, Debug)]
#[command(version = "0.1.90", about = None, long_about = None)]
struct Args {
    /// The inherited socket file descriptor for the "main"/"parent" render server.
    #[arg(long)]
    socket_fd: i64,

    /// Colon-separated list of virtio-gpu context types (e.g. "gfxstream-vulkan").
    #[arg(long, default_value = "")]
    context_types: String,

    /// The comma-separated list of renderer features.
    #[arg(long, default_value = "")]
    renderer_features: String,
}

fn main() -> BroccoliniResult<()> {
    let args = Args::parse();

    // SAFETY: The parent process opened and transferred exclusive ownership of this
    // inherited control socket descriptor, and nothing else in this process aliases
    // or closes it.
    let desc = unsafe { OwnedDescriptor::try_from_inherited(args.socket_fd) }
        .map_err(|e| BroccoliniError::InvalidSocketFd(args.socket_fd, e))?;
    let tube = Tube::try_from(desc)?;

    let capset_mask = calculate_capset_mask(args.context_types.split(':'));
    if capset_mask == 0 {
        return Err(BroccoliniError::InvalidContextTypes(args.context_types));
    }

    // SAFETY: `broccolini` is single-threaded at startup and never spawns threads
    // in the Zygote process; GPU driver initialization and worker threads only
    // run inside forked child processes.
    let zygote = unsafe { Zygote::new(capset_mask, args.renderer_features) }?;
    let cached_capsets = zygote.probe_capsets()?;

    let broccolini_control_stream = Stream::<BroccoliniProtocol>::new(tube);
    zygote.run(broccolini_control_stream, &cached_capsets)?;

    Ok(())
}

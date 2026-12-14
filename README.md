<div align="center">
  <img src="https://github.com/magma-gpu/rutabaga_gfx/raw/main/images/rutabaga_gfx_logo.png" alt="" width=320>
  <p><strong>The Rutabaga Virtual Graphics Interface (VGI): Cross-platform, Rust-based GPU paravirtualization</strong></p>

[![License](https://img.shields.io/github/license/magma-gpu/rutabaga_gfx)](https://github.com/magma-gpu/rutabaga_gfx/blob/main/LICENSE)
[![Crates.io](https://img.shields.io/crates/d/rutabaga_gfx.svg)](https://crates.io/crates/rutabaga_gfx)
[![rustc 1.81.0](https://img.shields.io/badge/rust-1.81%2B-orange.svg)](https://img.shields.io/badge/rust-1.81%2B-orange.svg)
[![Documentation](https://docs.rs/rutabaga_gfx/badge.svg)](https://docs.rs/rutabaga_gfx)

</div>

The Rutabaga Virtual Graphics Interface (VGI) is a cross-platform abstraction for GPU and display
virtualization. The virtio-gpu
[context type](https://www.phoronix.com/news/VirtIO-Linux-5.16-Ctx-Type) feature is used to dispatch
commands between various Rust, C++, and C implementations. The diagram below does not exhaustively
depict all available context types.

![rutabaga diagram](https://github.com/magma-gpu/rutabaga_gfx/raw/main/images/rutabaga_gfx.png)

## Rust API

The Rutabaga VGI is designed to be portable across VMM implementations. The Rust API is available on
[crates.io](https://crates.io/crates/rutabaga_gfx).

## Rutabaga C API

The following documentation shows how to build Rutabaga's C API with gfxstream enabled, which is the
common use case.

### Build dependencies

```sh
sudo apt install libdrm libglm-dev libstb-dev
```

### Install gfxstream host

```sh
git clone https://github.com/google/gfxstream
cd gfxstream/
meson setup host-build/
meson install -C host-build/
```

### Install FFI bindings to Rutabaga

```sh
cd $(rutabaga_gfx_dir)
meson setup rutabaga-ffi-build/ -Dfeatures="gfxstream" -Dffi=true
meson install -C rutabaga-ffi-build/
```

### Install virglrenderer host

Rutabaga's C API can also be built with virglrenderer enabled. To use virglrenderer feature first
install virglrenderer on the host.

```sh
git clone https://gitlab.freedesktop.org/virgl/virglrenderer.git
cd virglrenderer/
git checkout virglrenderer-1.0.1
meson setup build/
meson install -C build/
```

### Latest releases for potential packaging

- [Rutabaga FFI v0.1.2](https://crates.io/crates/rutabaga_gfx_ffi)
- [gfxstream v0.1.2](https://android.googlesource.com/platform/hardware/google/gfxstream/+/refs/tags/v0.1.2-gfxstream-release)
- [AEMU v0.1.2](https://android.googlesource.com/platform/hardware/google/aemu/+/refs/tags/v0.1.2-aemu-release)
- [virglrenderer v1.0.1](https://gitlab.freedesktop.org/virgl/virglrenderer/-/tree/virglrenderer-1.0.1)

# Kumquat Media Server

The Kumquat Media server provides a way to test virtio multi-media protocols without a virtual
machine. The following example shows how to run GL and Vulkan apps with `virtio-gpu` +
`gfxstream-vulkan`. Full windowing will only work on platforms that support `dma_buf` and
`dma_fence`.

Only headless apps are likely to work on Nvidia, and requires
[this change](https://crrev.com/c/5698371).

## Build GPU-enabled server

First, install the [gfxstream-host](#install-gfxstream-host).

Then:

```sh
cd $(rutabaga_gfx_dir)/broccolini/
cargo build --features=gfxstream
```

Then:

```sh
cd $(rutabaga_gfx_dir)/kumquat/server/
cargo build --features=gfxstream
```

## Build gfxstream guest

Mesa provides gfxstream vulkan guest libraries.

```sh
git clone https://gitlab.freedesktop.org/mesa/mesa.git
cd mesa
meson setup guest-build -Dvulkan-drivers="gfxstream" -Dgallium-drivers="" -Dvirtgpu_kumquat=true -Dopengl=false -Drust_std=2021
ninja -C guest-build/
```

## Run apps

In one terminal:

```sh
cd $(rutabaga_gfx_dir)/kumquat/server/
./target/debug/kumquat \
  --broccolini_path=$(rutabaga_gfx_dir)/broccolini/target/debug/broccolini
```

In another terminal, run:

```sh
export MESA_LOADER_DRIVER_OVERRIDE=zink
export VIRTGPU_KUMQUAT=1
export VK_ICD_FILENAMES=$(mesa_dir)/guest-build/src/gfxstream/guest/vulkan/gfxstream_vk_devenv_icd.x86_64.json
vkcube
```

# Linux guests

To test gfxstream with Debian guests, make sure your display environment is headless.

```
systemctl set-default multi-user.target
```

Build gfxstream guest as previously and start the compositor. The `VIRTGPU_KUMQUAT` variable is no
longer needed:

```sh
export MESA_LOADER_DRIVER_OVERRIDE=zink
export VK_DRIVER_FILES=$(mesa_dir)/guest-build/src/gfxstream/guest/vulkan/gfxstream_vk_devenv_icd.x86_64.json
weston --backend=drm
```

# Magma

Magma is an effort to standardize GPU system call interfaces, in a way that is optimized for
remoting and microkernels. This takes direct inspiration from the
[Fuchsia Magma interface](https://fuchsia.dev/fuchsia-src/development/graphics/magma): in that
design, the library interface and protocol are OS-agnostic. An OS-specific virtgpu implementation
handles paravirtualization.

Follow along with the [Mesa MR](https://gitlab.freedesktop.org/mesa/mesa/-/merge_requests/33190) to
see if it works or we fall flat on our face.

<!-- Image from Mesa MR -->

![magma diagram](https://github.com/magma-gpu/rutabaga_gfx/raw/main/images/magma.png)

## Testing patches

The section documents instructions to To test `rutabaga_gfx` and `magma-gpu` changes against the
[`magma-in-mesa`](https://github.com/magma-gpu/mesa/commits/magma-in-mesa) Mesa tree.

We recommend using seamess Wayland windowing if testing in a VM.

### Build `magma-in-mesa` with your local `rutabaga_gfx`

Clone the `magma-in-mesa` branch and symlink your local `magma-gpu` / `magma-ffi` crates over the
Meson wrap directories:

```sh
git clone -b magma-in-mesa https://github.com/magma-gpu/mesa.git
cd mesa
rm -rf subprojects/magma-gpu-0.1.91 subprojects/magma-ffi-0.1.90
ln -sfn $(rutabaga_gfx_dir)/magma-gpu subprojects/magma-gpu-0.1.91
ln -sfn $(rutabaga_gfx_dir)/magma-gpu/ffi/magma_ffi subprojects/magma-ffi-0.1.90
```

Build Intel ANV with the Magma KMD:

```sh
meson setup magma-build \
  -Dvulkan-drivers="intel" \
  -Dintel-kmds=magma \
  -Dgallium-drivers="" \
  -Dopengl=false \
  -Drust_std=2021
ninja -C magma-build
```

Or Freedreno Turnip with the Magma KMD:

```sh
meson setup magma-tu-build \
  -Dvulkan-drivers="freedreno" \
  -Dfreedreno-kmds=magma \
  -Dgallium-drivers="" \
  -Dopengl=false \
  -Drust_std=2021
ninja -C magma-tu-build
```

### Run Vulkan apps

Direct host GPU (native Magma):

```sh
export VK_DRIVER_FILES=$(mesa_dir)/magma-build/src/intel/vulkan/intel_devenv_icd.x86_64.json
vkcube
```

Over Kumquat (with `kumquat_virtio --capset-names=magma` running in another terminal):

```sh
export VIRTGPU_KUMQUAT=1
export VK_DRIVER_FILES=$(mesa_dir)/magma-build/src/intel/vulkan/intel_devenv_icd.x86_64.json
vkcube
```

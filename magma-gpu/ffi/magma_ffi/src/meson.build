# Copyright 2026 The Magma GPU Project
# SPDX-License-Identifier: MIT

if not is_variable('dep_magma_gpu')
  dep_magma_gpu = dependency('magma-gpu',
    version : '>= 0.1.90',
    fallback : ['magma-gpu-0.1-rs', 'dep_magma_gpu'],
    default_options : ['magma=true'],
    required : true,
  )
endif

dep_rust_log = dependency('rust-log',
  version : '>= 0.4.22',
  fallback : ['log-0.4-rs', 'dep_log'],
  required : true,
)

dep_rust_libc = dependency('rust-libc',
  version : '>= 0.2.168',
  fallback : ['libc-0.2-rs', 'dep_libc'],
  required : true,
)

libmagma_ffi = static_library(
  'magma_ffi',
  'lib.rs',
  gnu_symbol_visibility : 'hidden',
  rust_abi : 'c',
  override_options : ['rust_std=2021', 'build.rust_std=2021'],
  dependencies : [dep_magma_gpu, dep_rust_log, dep_rust_libc],
)

inc_magma_ffi = include_directories('../include')

dep_magma_ffi_extra = []
if host_machine.system() == 'fuchsia'
  if not is_variable('dep_magma_gpu_native')
    dep_magma_gpu_native = dependency('magma-gpu-native',
      version : '>= 0.1.90',
      fallback : ['magma-gpu-0.1-rs', 'dep_magma_gpu_native'],
      required : true,
    )
  endif
  dep_magma_ffi_extra += [dep_magma_gpu_native]
endif

dep_magma_ffi = declare_dependency(
  link_with : libmagma_ffi,
  dependencies : dep_magma_ffi_extra,
  include_directories : inc_magma_ffi,
)

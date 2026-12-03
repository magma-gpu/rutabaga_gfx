# Copyright © 2026 Google
# SPDX-License-Identifier: MIT

dep_log = dependency('rust-log',
  version: '>= 0.4.22',
  fallback: ['log-0.4-rs', 'dep_log'],
  required: true,
)

dep_cfg_if = dependency('cfg-if',
  version: '>= 1.0.0',
  fallback: ['cfg-if-1-rs', 'dep_cfg_if'],
  required: true,
)

dep_thiserror = dependency('thiserror',
  version: '>= 2.0.11',
  fallback: ['thiserror-2-rs', 'dep_thiserror'],
  required: true,
)

dep_remain = dependency('remain',
  version: '>= 0.2.12',
  fallback: ['remain-0.2-rs', 'dep_remain'],
  required: true,
)

dep_zerocopy = dependency('zerocopy',
  version: '>= 0.8.13',
  fallback: ['zerocopy-0.8-rs', 'dep_zerocopy'],
  required: true,
)

dep_magma_gpu_rs = [dep_cfg_if, dep_thiserror, dep_remain, dep_zerocopy,
                 dep_log]

supported_systems = ['android', 'linux', 'windows', 'darwin', 'macos']
supported_host_machine = host_machine.system() in supported_systems

if supported_host_machine
  dep_rustix = dependency('rustix',
    version: '>= 0.38.31',
    fallback: ['rustix-1-rs', 'dep_rustix'],
    required: true,
  )

  dep_magma_gpu_rs += [dep_rustix]
endif

if host_machine.system() == 'darwin' or host_machine.system() == 'macos'
  dep_mach2 = dependency('mach2',
    version: '>= 0.7.0',
    fallback: ['mach2-0.7-rs', 'dep_mach2'],
    required: true,
  )

  dep_magma_gpu_rs += [dep_mach2]
endif

magma_gpu_args = is_variable('rust_global_args') ? rust_global_args : []
magma_gpu_link_with = []
dep_magma_gpu_native = null_dep

if is_variable('with_magma') and with_magma
  magma_gpu_args += ['--cfg', 'feature="magma"', '--cfg', 'avoid_cargo']
  magma_gpu_link_with += magma_generated_libs
  dep_magma_gpu_rs += dep_magma_extra
  if magma_native_libs.length() > 0 or dep_magma_native.length() > 0
    dep_magma_gpu_native = declare_dependency(
      link_with : magma_native_libs,
      dependencies : dep_magma_native,
    )
  endif
endif

libmagma_gpu_rs = static_library(
  'magma_gpu',
  'lib.rs',
  gnu_symbol_visibility : 'hidden',
  rust_abi : 'rust',
  override_options : ['rust_std=2021', 'build.rust_std=2021'],
  rust_args : magma_gpu_args,
  link_with : magma_gpu_link_with,
  dependencies: dep_magma_gpu_rs,
)

dep_magma_gpu = declare_dependency(
  link_with : [libmagma_gpu_rs] + magma_gpu_link_with,
  dependencies : dep_magma_gpu_rs,
)

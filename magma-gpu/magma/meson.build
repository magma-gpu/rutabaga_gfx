# Copyright 2026 The Magma GPU Project
# SPDX-License-Identifier: MIT

magma_generated_libs = []
magma_native_libs = []
dep_magma_native = []

dep_windows_sys = null_dep
dep_libc_rs = null_dep
if host_machine.system() == 'linux' or host_machine.system() == 'android'
  xe_zerocopy_types = [
    'drm_xe_gt',
    'drm_xe_mem_region',
    'drm_xe_query_mem_regions',
    'drm_xe_query_config',
    'drm_xe_query_engines',
    'drm_xe_query_gt_list',
    'drm_xe_query_topology_mask',
    'drm_xe_oa_unit',
    'drm_xe_query_oa_units',
    'drm_xe_query_eu_stall',
  ]
  xe_extra_args = ['--flexarray-dst']
  foreach t : xe_zerocopy_types
    xe_extra_args += ['--with-derive-custom', t + '=zerocopy::FromBytes,zerocopy::Immutable,zerocopy::KnownLayout']
  endforeach

  bindgen_configs = [
    ['drm',     drm_h,        ['DRM_.+', 'drm_.+'],               ['drm_.+'],         []],
    ['amdgpu',  amdgpu_drm_h, ['DRM_AMDGPU_.+', 'AMDGPU_.+'],     ['drm_amdgpu_.+'],  []],
    ['virtgpu', virtgpu_drm_h,['DRM_VIRTGPU_.+', 'VIRTGPU_.+'],   ['drm_virtgpu_.+'], []],
    ['xe',      xe_drm_h,     ['DRM_XE_.+', 'XE_.+'],             ['drm_xe_.+'],      xe_extra_args],
    ['panthor', panthor_drm_h,['DRM_PANTHOR_.+', 'PANTHOR_.+'],   ['drm_panthor_.+'], []],
    ['kgsl',    msm_kgsl_h,   ['KGSL_.+', 'IOCTL_KGSL_.+'],       ['kgsl_.+'],        []]
  ]

  foreach config : bindgen_configs
    name = config[0]
    header = config[1]

    bindgen_args = [
      '--with-derive-default',
      '--no-prepend-enum-name',
      '--no-doc-comments',
      '--no-layout-tests'
    ]

    if config[4].length() > 0
      bindgen_args += config[4]
      dep_zerocopy_bindgen = dependency('zerocopy',
        version: '>= 0.8.13',
        fallback: ['zerocopy-0.8-rs', 'dep_zerocopy'],
        required: true,
      )
    else
      dep_zerocopy_bindgen = null_dep
    endif

    foreach var_pattern : config[2]
      bindgen_args += ['--allowlist-var', var_pattern]
    endforeach

    foreach type_pattern : config[3]
      bindgen_args += ['--allowlist-type', type_pattern]
    endforeach

    generated_rs = rust.bindgen(
      input : header,
      output : 'magma_gpu_' + name + '_bindgen.rs',
      include_directories : [inc_include],
      args : bindgen_args,
      c_args : ['-D__user='],
      dependencies: [dep_zerocopy_bindgen],
    )

    magma_generated_libs += static_library(
      'magma_gpu_' + name + '_bindgen',
      generated_rs,
      gnu_symbol_visibility : 'hidden',
      rust_abi : 'rust',
      dependencies: [dep_zerocopy_bindgen],
    )
  endforeach

  dep_libc_rs = dependency('rust-libc',
    version: '>= 0.2.185',
    fallback: ['libc-0.2-rs', 'dep_libc'],
    required: true,
  )
elif host_machine.system() == 'windows'
  dep_windows_sys = dependency('windows-sys-rs',
    version: '>= 0.61.1',
    fallback: ['windows-sys-0.6-rs', 'dep_windows_sys'],
    required: true,
  )
elif host_machine.system() == 'fuchsia'
  dep_fuchsia_magma_fidl = [
    dependency('fuchsia.gpu.magma'),
    dependency('fuchsia.io'),
    dependency('zircon'),
  ]
  lib_fuchsia_fidl_shim = static_library(
    'magma_gpu_fuchsia_fidl_shim',
    'sys/fuchsia/fidl_shim.cc',
    gnu_symbol_visibility : 'hidden',
    override_options : ['cpp_std=c++20'],
    dependencies : dep_fuchsia_magma_fidl,
  )
  magma_native_libs += [lib_fuchsia_fidl_shim]
  dep_magma_native += dep_fuchsia_magma_fidl
endif

dep_bitflags = dependency('bitflags',
  version: '>= 2.4',
  fallback: ['bitflags-2-rs', 'dep_bitflags'],
  required: true,
)

dep_magma_extra = [dep_windows_sys, dep_libc_rs, dep_bitflags]

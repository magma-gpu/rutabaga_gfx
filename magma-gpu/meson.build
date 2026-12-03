# Copyright 2025 Magma-GPU
# SPDX-License-Identifier: MIT

project(
  'magma-gpu',
  ['rust', 'c'],
  version : '0.1.91',
  license : 'MIT',
  meson_version : '>= 1.7.0',
  default_options : [
    'rust_std=2021',
    'build.rust_std=2021',
  ],
)

rust = import('rust')
null_dep = dependency('', required : false)
with_magma = get_option('magma')

if host_machine.system() == 'fuchsia'
  add_languages('cpp', native : false)
endif

if with_magma
  subdir('magma/headers')
  subdir('magma')
endif

subdir('lib')

meson.override_dependency('magma-gpu', dep_magma_gpu)
meson.override_dependency('magma-gpu-native', dep_magma_gpu_native)

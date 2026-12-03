# Copyright 2025 Magma-GPU
# SPDX-License-Identifier: MIT

project(
  'magma-gpu',
  'rust',
  version : '0.1.91',
  license : 'MIT',
  meson_version : '>= 1.7.0',
  default_options : [
    'rust_std=2021',
    'build.rust_std=2021',
  ],
)

subdir('lib')

meson.override_dependency('magma-gpu', dep_magma_gpu)

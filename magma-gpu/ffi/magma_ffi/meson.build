# Copyright 2026 The Magma GPU Project
# SPDX-License-Identifier: MIT

project(
  'magma-ffi',
  ['rust', 'c'],
  version : '0.1.90',
  license : 'MIT',
  meson_version : '>= 1.7.0',
  default_options : [
    'rust_std=2021',
    'build.rust_std=2021',
  ],
)

subdir('src')

if get_option('build-tests')
  add_languages('cpp', native : false)
  subdir('tests')
endif

meson.override_dependency('magma-ffi', dep_magma_ffi)

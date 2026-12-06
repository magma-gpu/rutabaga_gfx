# Copyright 2025 Magma-GPU
# SPDX-License-Identifier: MIT

project(
  'rutabaga_gfx',
  ['rust', 'c'],
  license : 'BSD-3-Clause AND MIT',
  version: '0.1.90',
  meson_version: '>=1.3.0',
  default_options : [
    'rust_std=2021',
    'build.rust_std=2021',
  ],
)

rust = import('rust')
null_dep = dependency('', required : false)

features = get_option('features')
with_ffi = get_option('ffi')
with_kumquat = get_option('kumquat')
with_broccolini = get_option('broccolini')
with_tests = get_option('build-tests')

with_gbm = features.contains('gbm')
with_magma = features.contains('magma')
with_gfxstream = features.contains('gfxstream')
with_virgl_renderer = features.contains('virgl_renderer')

rutabaga_args = []
dep_rutabaga_gfx = []
dep_link_args = []

rust_global_args = [
  '-Aclippy::collapsible_else_if',
  '-Aclippy::needless_lifetimes',
  '-Aclippy::question_mark',
  '-C',
  'panic=unwind',
]

if with_magma
  rutabaga_args += ['--cfg', 'feature="magma"']
endif

if with_gbm
  error('rutabaga_gfx does not work with upstream gbm yet')
  dep_gbm = dependency('gbm', version: '>= 21.1.1')
  rutabaga_args += ['--cfg', 'feature="gbm"']
  dep_rutabaga_gfx += dep_gbm
endif

if with_gfxstream
  dep_gfxstream = dependency('gfxstream_backend', version: '>= 0.1.2')
  rutabaga_args += ['--cfg', 'feature="gfxstream"']
  rutabaga_args += ['--cfg', 'gfxstream_unstable']
  libdir_gfxstream = dep_gfxstream.get_variable('libdir')
  if libdir_gfxstream != ''
    dep_link_args += ['-L', libdir_gfxstream]
  endif
  dep_rutabaga_gfx += dep_gfxstream
  dep_rutabaga_gfx += dependency('libc++', required: false)
endif

if with_virgl_renderer
  dep_virgl = dependency('virglrenderer', version: '>= 1.0.0')
  libdir_virgl = dep_virgl.get_variable('libdir')
  if libdir_virgl != ''
    dep_link_args += ['-L', libdir_virgl]
  endif
  rutabaga_args += ['--cfg', 'feature="virgl_renderer"']
  rutabaga_args += ['--cfg', 'virgl_renderer_unstable']
  dep_rutabaga_gfx += dep_virgl
endif

if host_machine.system() == 'fuchsia' or (with_magma and with_ffi and with_tests)
  add_languages('cpp', native: false)
endif
if with_magma
  subdir('magma-gpu/magma/headers')
  subdir('magma-gpu/magma')
endif
subdir('magma-gpu/lib')
if with_magma and with_ffi
  subdir('magma-gpu/ffi/magma_ffi/src')
  if with_tests
    subdir('magma-gpu/ffi/magma_ffi/tests')
  endif
endif
subdir('src')

if with_ffi
  subdir('ffi')
endif

if with_kumquat
  subdir('kumquat')
endif

if with_broccolini
  subdir('broccolini')
endif

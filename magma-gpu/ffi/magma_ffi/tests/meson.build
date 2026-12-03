# Copyright 2026 The Magma GPU Project
# SPDX-License-Identifier: MIT

cpp = meson.get_compiler('cpp')
dep_gtest = dependency(
  'gtest',
  main : true,
  required : host_machine.system() != 'fuchsia',
)
dep_thread = dependency('threads')
dep_dl = cpp.find_library('dl', required : false)
dep_m = cpp.find_library('m', required : false)

if dep_gtest.found()
  magma_ffi_test_sources = files(
    'magma_ffi_test_fixture.cc',
    'enumerate_test.cc',
    'memory_test.cc',
    'sync_test.cc',
    'queue_test.cc',
  )

  magma_ffi_test = executable(
    'magma_ffi_test',
    magma_ffi_test_sources,
    cpp_args : host_machine.system() != 'windows' ? ['-D_GNU_SOURCE'] : [],
    override_options : ['cpp_std=c++17'],
    dependencies : [dep_magma_ffi, dep_gtest, dep_thread, dep_dl, dep_m],
  )

  test(
    'magma_ffi_test',
    magma_ffi_test,
    suite : ['magma'],
    protocol : 'gtest',
  )
endif

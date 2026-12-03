# Copyright 2026 The Magma GPU Project
# SPDX-License-Identifier: MIT

project('fuchsia-sdk', ['c', 'cpp'],
  version : '34.20261202.3.1',
  default_options : ['cpp_std=c++20'],
)

fuchsia_api_level = '33'
fuchsia_api_arg = '-ffuchsia-api-level=' + fuchsia_api_level

sdk_arch_map = {
  'x86_64' : 'x64',
  'aarch64' : 'arm64',
  'riscv64' : 'riscv64',
}
fuchsia_arch = sdk_arch_map[host_machine.cpu_family()]

host_arch_map = {
  'x86_64' : 'x64',
  'aarch64' : 'arm64',
}
fuchsia_tools_arch = host_arch_map[build_machine.cpu_family()]

sdk_dir = meson.current_source_dir()
tools_dir = sdk_dir / 'tools' / fuchsia_tools_arch
fidlc = tools_dir / 'fidlc'
fidlgen_cpp = tools_dir / 'fidlgen_cpp'
# Python's zipfile extractor (used by Meson wraps) does not preserve +x bits.
run_command(
  'sh', '-c', 'for f in "$@"; do [ -x "$f" ] || chmod +x "$f"; done', '--',
  fidlc, fidlgen_cpp,
  check : true,
)

zircon_dep = declare_dependency(
  link_args : ['-lzircon'],
)
meson.override_dependency('zircon', zircon_dep)

fidl_wire_inc = include_directories(
  '.',
  'pkg/stdcompat/include',
  'pkg/fit/include',
  'pkg/async/include',
  'pkg/zx/include',
  'pkg/async-cpp/include',
  'pkg/utf-utils/include',
  'pkg/fidl_base/include',
  'pkg/fidl/include',
  'pkg/sync/include',
  'pkg/fidl_cpp_wire/include',
)

# Minimal C/C++ FIDL wire runtime subset required by magma's Fuchsia FIDL shim.
lib_fidl_wire_runtime = static_library(
  'fuchsia_fidl_wire_runtime',
  files(
    'pkg/async/ops.c',
    'pkg/async-cpp/sequence_checker.cc',
    'pkg/fidl/epitaph.c',
    'pkg/fidl_base/handle_close_many.cc',
    'pkg/fidl_base/internal.c',
    'pkg/fidl_base/wire_format_metadata.cc',
    'pkg/fidl_cpp_wire/arena.cc',
    'pkg/fidl_cpp_wire/async_binding.cc',
    'pkg/fidl_cpp_wire/async_transaction.cc',
    'pkg/fidl_cpp_wire/client_base.cc',
    'pkg/fidl_cpp_wire/client_details.cc',
    'pkg/fidl_cpp_wire/coding_errors.cc',
    'pkg/fidl_cpp_wire/incoming_message.cc',
    'pkg/fidl_cpp_wire/message_storage.cc',
    'pkg/fidl_cpp_wire/outgoing_message.cc',
    'pkg/fidl_cpp_wire/server.cc',
    'pkg/fidl_cpp_wire/status.cc',
    'pkg/fidl_cpp_wire/thenable.cc',
    'pkg/fidl_cpp_wire/transaction.cc',
    'pkg/fidl_cpp_wire/transport.cc',
    'pkg/fidl_cpp_wire/transport_channel.cc',
    'pkg/fidl_cpp_wire/unknown_interactions.cc',
    'pkg/fidl_cpp_wire/wire_coding_traits.cc',
    'pkg/fidl_cpp_wire/wire_decoder.cc',
    'pkg/fidl_cpp_wire/wire_encoder.cc',
    'pkg/fidl_cpp_wire/wire_messaging.cc',
    'pkg/utf-utils/internal/scalar.cc',
    'pkg/utf-utils/utf-utils.cc',
    'pkg/zx/channel.cc',
  ),
  pic : true,
  build_by_default : false,
  c_args : [fuchsia_api_arg],
  cpp_args : [fuchsia_api_arg],
  include_directories : fidl_wire_inc,
)

fidl_wire_runtime_dep = declare_dependency(
  link_with : lib_fidl_wire_runtime,
  compile_args : [fuchsia_api_arg],
  link_args : [sdk_dir / 'arch' / fuchsia_arch / 'lib' / 'libsync.a'],
  include_directories : fidl_wire_inc,
  dependencies : [zircon_dep],
)

zx_fidl_sources = [
  'fidl/zx/overview.fidl',
  'fidl/zx/rights.fidl',
  'fidl/zx/zx_common.fidl',
]
fuchsia_memorypressure_sources = [
  'fidl/fuchsia.memorypressure/memorypressure.fidl',
]
fuchsia_url_sources = [
  'fidl/fuchsia.url/url.fidl',
]
fuchsia_unknown_sources = [
  'fidl/fuchsia.unknown/unknown.fidl',
]
fuchsia_gpu_magma_sources = [
  'fidl/fuchsia.gpu.magma/magma.fidl',
]
fuchsia_io_sources = [
  'fidl/fuchsia.io/directory.fidl',
  'fidl/fuchsia.io/file.fidl',
  'fidl/fuchsia.io/io.fidl',
  'fidl/fuchsia.io/locking.fidl',
  'fidl/fuchsia.io/node-protocols.fidl',
  'fidl/fuchsia.io/node.fidl',
  'fidl/fuchsia.io/openable.fidl',
  'fidl/fuchsia.io/rights-abilities.fidl',
  'fidl/fuchsia.io/symlink.fidl',
]

# Helper command:
#   $1 = fidlc, $2 = fidlgen_cpp, $3 = api_level, $4 = fidl_name, $5 = outdir,
#   $6 = comma-separated generated .cc files to copy (empty for header-only),
#   remaining args = fidlc --files groups.
fidl_gen_sh = '''
set -eu
fidlc="$1"; fidlgen="$2"; api="$3"; name="$4"; outdir="$5"; cc_list="$6"
shift 6
ir="$outdir/$name.fidl.json"
"$fidlc" --name "$name" --available "fuchsia:$api" --json "$ir" "$@"
"$fidlgen" --json "$ir" --root "$outdir"
cp "$outdir/fidl/$name/cpp/wire.h" "$outdir/${name}_wire.h"
if [ -n "$cc_list" ]; then
  OLD_IFS="$IFS"
  IFS=","
  for f in $cc_list; do
    cp "$outdir/fidl/$name/cpp/$f" "$outdir/${name}_${f}"
  done
  IFS="$OLD_IFS"
fi
'''

fidl_specs = [
  ['zx', zx_fidl_sources, [], [], []],
  ['fuchsia.memorypressure', fuchsia_memorypressure_sources, [], [], []],
  ['fuchsia.url', fuchsia_url_sources, [], [], []],
  [
    'fuchsia.unknown',
    fuchsia_unknown_sources,
    [zx_fidl_sources],
    ['zx'],
    ['wire_types.cc'],
  ],
  [
    'fuchsia.gpu.magma',
    fuchsia_gpu_magma_sources,
    [zx_fidl_sources, fuchsia_memorypressure_sources, fuchsia_url_sources],
    ['zx', 'fuchsia.memorypressure', 'fuchsia.url'],
    ['wire_messaging.cc', 'wire_types.cc'],
  ],
  [
    'fuchsia.io',
    fuchsia_io_sources,
    [zx_fidl_sources, fuchsia_unknown_sources],
    ['zx', 'fuchsia.unknown'],
    ['wire_messaging.cc', 'wire_types.cc'],
  ],
]

fidl_deps_map = {}
foreach spec : fidl_specs
  fidl_name = spec[0]
  fidl_srcs = spec[1]
  dep_src_groups = spec[2]
  dep_names = spec[3]
  cc_files = spec[4]
  target_id = fidl_name.underscorify()

  outputs = [fidl_name + '_wire.h']
  foreach f : cc_files
    outputs += [fidl_name + '_' + f]
  endforeach

  cmd = [
    'sh', '-c', fidl_gen_sh, 'sh',
    fidlc, fidlgen_cpp, fuchsia_api_level, fidl_name, '@OUTDIR@',
    ','.join(cc_files),
  ]
  foreach group : dep_src_groups
    cmd += ['--files']
    foreach s : group
      cmd += [sdk_dir / s]
    endforeach
  endforeach
  cmd += ['--files']
  foreach s : fidl_srcs
    cmd += [sdk_dir / s]
  endforeach

  gen_target = custom_target(
    target_id + '_fidl',
    output : outputs,
    depend_files : files(fidl_srcs),
    command : cmd,
  )

  deps = [fidl_wire_runtime_dep]
  foreach dn : dep_names
    deps += [fidl_deps_map[dn]]
  endforeach

  if cc_files.length() == 0
    fidl_dep = declare_dependency(
      sources : [gen_target[0]],
      compile_args : [fuchsia_api_arg],
      include_directories : fidl_wire_inc,
      dependencies : deps,
    )
  else
    fidl_lib = static_library(
      target_id,
      gen_target,
      pic : true,
      build_by_default : false,
      cpp_args : [fuchsia_api_arg],
      include_directories : fidl_wire_inc,
      dependencies : deps,
    )
    fidl_dep = declare_dependency(
      sources : [gen_target[0]],
      link_with : fidl_lib,
      compile_args : [fuchsia_api_arg],
      include_directories : fidl_wire_inc,
      dependencies : deps,
    )
  endif

  fidl_deps_map += {fidl_name : fidl_dep}
  meson.override_dependency(fidl_name, fidl_dep)
endforeach

fuchsia_gpu_magma_dep = fidl_deps_map['fuchsia.gpu.magma']
fuchsia_io_dep = fidl_deps_map['fuchsia.io']

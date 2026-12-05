// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::env;
use std::path::PathBuf;

#[derive(Debug)]
struct ParseDerives<'a> {
    types: &'a [&'a str],
    derives: &'a [&'a str],
}

impl bindgen::callbacks::ParseCallbacks for ParseDerives<'_> {
    fn add_derives(&self, info: &bindgen::callbacks::DeriveInfo<'_>) -> Vec<String> {
        if self.types.contains(&info.name) {
            self.derives.iter().map(|s| s.to_string()).collect()
        } else {
            vec![]
        }
    }
}

fn add_zerocopy_derives(
    builder: bindgen::Builder,
    types: &'static [&'static str],
) -> bindgen::Builder {
    let zerocopy_derives = &[
        "zerocopy::FromBytes",
        "zerocopy::Immutable",
        "zerocopy::KnownLayout",
    ];
    builder.parse_callbacks(Box::new(ParseDerives {
        types,
        derives: zerocopy_derives,
    }))
}

fn generate_linux_bindgen(source_dir: PathBuf, out_dir: PathBuf) {
    println!("cargo::rerun-if-changed=build.rs");

    let drm_header = format!("{}/lib/magma/headers/drm.h", source_dir.display());
    let xe_drm_header = format!("{}/lib/magma/headers/xe_drm.h", source_dir.display());
    let amdgpu_drm_header = format!("{}/lib/magma/headers/amdgpu_drm.h", source_dir.display());
    let virtgpu_drm_header = format!("{}/lib/magma/headers/virtgpu_drm.h", source_dir.display());
    let panthor_drm_header = format!("{}/lib/magma/headers/panthor_drm.h", source_dir.display());
    let kgsl_header = format!("{}/lib/magma/headers/msm_kgsl.h", source_dir.display());

    for header in [
        &drm_header,
        &xe_drm_header,
        &amdgpu_drm_header,
        &virtgpu_drm_header,
        &panthor_drm_header,
        &kgsl_header,
    ] {
        println!("cargo::rerun-if-changed={header}");
    }

    bindgen::Builder::default()
        .header(drm_header)
        .derive_default(true)
        .derive_debug(true)
        .allowlist_var("DRM_.+")
        .allowlist_type("drm_.+")
        .prepend_enum_name(false)
        .generate_comments(false)
        .layout_tests(false)
        .generate()
        .expect("Unable to generate drm bindings")
        .write_to_file(out_dir.join("magma_gpu_drm_bindgen.rs"))
        .expect("Unable to generate bindings");

    let xe_zerocopy_types = &[
        "drm_xe_gt",
        "drm_xe_mem_region",
        "drm_xe_query_mem_regions",
        "drm_xe_query_config",
        "drm_xe_query_engines",
        "drm_xe_query_gt_list",
        "drm_xe_query_topology_mask",
        "drm_xe_oa_unit",
        "drm_xe_query_oa_units",
        "drm_xe_query_eu_stall",
    ];

    let xe_builder = add_zerocopy_derives(
        bindgen::Builder::default()
            .header(xe_drm_header)
            .flexarray_dst(true)
            .derive_default(true)
            .derive_debug(true)
            .allowlist_var("DRM_XE_.+")
            .allowlist_var("XE_.+")
            .allowlist_type("drm_xe_.+")
            .prepend_enum_name(false)
            .generate_comments(false)
            .layout_tests(false),
        xe_zerocopy_types,
    );

    xe_builder
        .generate()
        .expect("Unable to generate xe bindings")
        .write_to_file(out_dir.join("magma_gpu_xe_bindgen.rs"))
        .expect("Unable to generate bindings");

    bindgen::Builder::default()
        .header(amdgpu_drm_header)
        .derive_default(true)
        .derive_debug(true)
        .allowlist_var("DRM_AMDGPU_.+")
        .allowlist_var("AMDGPU_.+")
        .allowlist_type("drm_amdgpu_.+")
        .prepend_enum_name(false)
        .generate_comments(false)
        .layout_tests(false)
        .generate()
        .expect("Unable to generate amdgpu bindings")
        .write_to_file(out_dir.join("magma_gpu_amdgpu_bindgen.rs"))
        .expect("Unable to generate bindings");

    bindgen::Builder::default()
        .header(virtgpu_drm_header)
        .derive_default(true)
        .derive_debug(true)
        .allowlist_var("DRM_VIRTGPU_.+")
        .allowlist_var("VIRTGPU_.+")
        .allowlist_type("drm_virtgpu_.+")
        .prepend_enum_name(false)
        .generate_comments(false)
        .layout_tests(false)
        .generate()
        .expect("Unable to generate virtgpu bindings")
        .write_to_file(out_dir.join("magma_gpu_virtgpu_bindgen.rs"))
        .expect("Unable to generate virtgpu bindings");

    bindgen::Builder::default()
        .header(panthor_drm_header)
        .derive_default(true)
        .derive_debug(true)
        .allowlist_var("DRM_PANTHOR_.+")
        .allowlist_var("PANTHOR_.+")
        .allowlist_type("drm_panthor_.+")
        .prepend_enum_name(false)
        .generate_comments(false)
        .layout_tests(false)
        .generate()
        .expect("Unable to generate panthor bindings")
        .write_to_file(out_dir.join("magma_gpu_panthor_bindgen.rs"))
        .expect("Unable to generate bindings");

    bindgen::Builder::default()
        .header(kgsl_header)
        .clang_arg("-D__user=")
        .derive_default(true)
        .derive_debug(true)
        .allowlist_var("KGSL_.+")
        .allowlist_var("IOCTL_KGSL_.+")
        .allowlist_type("kgsl_.+")
        .prepend_enum_name(false)
        .generate_comments(false)
        .layout_tests(false)
        .generate()
        .expect("Unable to generate kgsl bindings")
        .write_to_file(out_dir.join("magma_gpu_kgsl_bindgen.rs"))
        .expect("Unable to generate bindings");
}

fn main() {
    println!("cargo::rustc-check-cfg=cfg(avoid_cargo)");

    if env::var_os("CARGO_FEATURE_MAGMA").is_none() {
        return;
    }

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let source_dir = PathBuf::from(
        env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR should always be set"),
    );
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR should always be set"));

    if matches!(target_os.as_str(), "linux" | "android") {
        generate_linux_bindgen(source_dir, out_dir)
    }
}

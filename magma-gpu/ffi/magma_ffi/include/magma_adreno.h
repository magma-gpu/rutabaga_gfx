// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT
//
// Generated via:
//   https://github.com/magma-gpu/rutabaga_gfx/tree/main/gorgonzola
//
// Submit patches, do not hand-edit.

#ifndef MAGMA_ADRENO_H
#define MAGMA_ADRENO_H

#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdalign.h>

#ifdef __cplusplus
extern "C" {
#endif

#define MAGMA_ADRENO_QUERY_DEVICE_INFO 0x0000541300000001ULL

struct magma_adreno_device_info {
    uint64_t chip_id;
    uint64_t gmem_size;
    uint64_t gmem_base;
    uint64_t uche_trap_base;
    uint32_t gpu_id;
    uint32_t highest_bank_bit;
    uint32_t ubwc_swizzle;
    uint32_t macrotile_mode;
    uint32_t raytracing;
    uint32_t flags;
};

#ifdef __cplusplus
}
#endif

#endif

// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

#include <cstdint>

#include <gtest/gtest.h>

#include "magma_ffi_test_fixture.h"

namespace magma_test {
namespace {

TEST_F(MagmaFfiTest, MemoryHeapsAndBufferFlagValidation) {
    // 1. heap_mask == 0 (backend default) with CPU-accessible cache_mode.
    auto info = MakeCreateBufferInfo(4096, 0, chosen_cache_mode_);
    {
        ScopedBuffer buf;
        ASSERT_EQ(magma_device_create_buffer(device_, &info, buf.out()), MAGMA_STATUS_SUCCESS);
        ASSERT_NE(buf.get(), nullptr);

        struct magma_mapping mapping = {};
        ASSERT_EQ(magma_buffer_map(buf.get(), &mapping), MAGMA_STATUS_SUCCESS);
        ASSERT_NE(mapping.ptr, nullptr);
        auto* words = static_cast<uint32_t*>(mapping.ptr);
        words[0] = 0xdeadbeefu;
        EXPECT_EQ(words[0], 0xdeadbeefu);
        ASSERT_EQ(magma_buffer_unmap(buf.get()), MAGMA_STATUS_SUCCESS);
        buf.ReleaseAndExpectSuccess();
    }

    // 2. heap_mask == 0 with MAGMA_CACHE_MODE_NONE (GPU-only).
    info.cache_mode = MAGMA_CACHE_MODE_NONE;
    {
        ScopedBuffer buf;
        ASSERT_EQ(magma_device_create_buffer(device_, &info, buf.out()), MAGMA_STATUS_SUCCESS);
        ASSERT_NE(buf.get(), nullptr);
        buf.ReleaseAndExpectSuccess();
    }

    // 3. Per-heap explicit allocation across every advertised cache mode, plus
    //    rejection of unsupported cache modes and unsupported buffer flags.
    constexpr magma_cache_mode_t kAllModes[] = {
        MAGMA_CACHE_MODE_WRITE_COMBINING,
        MAGMA_CACHE_MODE_WRITE_BACK,
        MAGMA_CACHE_MODE_WRITE_BACK_COHERENT,
        MAGMA_CACHE_MODE_UNCACHED,
    };
    uint32_t wc_heaps_mask = 0;
    uint32_t wc_heaps_count = 0;

    for (uint32_t i = 0; i < mem_props_.memory_heap_count; i++) {
        const struct magma_heap& h = mem_props_.memory_heaps[i];
        const uint32_t mask = 1u << i;

        // GPU-only allocation on this heap must succeed.
        info = MakeCreateBufferInfo(4096, mask, MAGMA_CACHE_MODE_NONE, 0);
        {
            ScopedBuffer buf;
            ASSERT_EQ(magma_device_create_buffer(device_, &info, buf.out()), MAGMA_STATUS_SUCCESS);
            buf.ReleaseAndExpectSuccess();
        }

        if ((h.heap_flags & MAGMA_HEAP_FLAG_CPU_VISIBLE_BIT) &&
            (h.supported_cache_modes & MAGMA_CACHE_MODE_WRITE_COMBINING)) {
            wc_heaps_mask |= mask;
            wc_heaps_count++;
        }

        for (magma_cache_mode_t mode : kAllModes) {
            info = MakeCreateBufferInfo(4096, mask, mode, 0);
            magma_buffer_t raw_buf = nullptr;
            const magma_status_t status = magma_device_create_buffer(device_, &info, &raw_buf);
            if ((h.heap_flags & MAGMA_HEAP_FLAG_CPU_VISIBLE_BIT) &&
                (h.supported_cache_modes & mode)) {
                ScopedBuffer buf(raw_buf);
                ASSERT_EQ(status, MAGMA_STATUS_SUCCESS);
                ASSERT_NE(buf.get(), nullptr);

                struct magma_mapping mapping = {};
                ASSERT_EQ(magma_buffer_map(buf.get(), &mapping), MAGMA_STATUS_SUCCESS);
                ASSERT_NE(mapping.ptr, nullptr);
                const uint32_t pattern = 0xcafe0000u | (i << 8) | static_cast<uint32_t>(mode);
                auto* words = static_cast<uint32_t*>(mapping.ptr);
                words[0] = pattern;
                EXPECT_EQ(words[0], pattern);
                ASSERT_EQ(magma_buffer_unmap(buf.get()), MAGMA_STATUS_SUCCESS);
                buf.ReleaseAndExpectSuccess();
            } else {
                EXPECT_EQ(status, MAGMA_STATUS_INVALID_ARGS);
                EXPECT_EQ(raw_buf, nullptr);
            }
        }

        if (!(h.supported_flags & MAGMA_BUFFER_FLAG_PROTECTED)) {
            info = MakeCreateBufferInfo(4096, mask, MAGMA_CACHE_MODE_NONE,
                                        MAGMA_BUFFER_FLAG_PROTECTED);
            magma_buffer_t raw_buf = nullptr;
            EXPECT_EQ(magma_device_create_buffer(device_, &info, &raw_buf),
                      MAGMA_STATUS_INVALID_ARGS);
            EXPECT_EQ(raw_buf, nullptr);
        }
    }

    // 4. Multi-heap placement mask when >= 2 heaps share WriteCombining.
    if (wc_heaps_count >= 2) {
        info = MakeCreateBufferInfo(4096, wc_heaps_mask, MAGMA_CACHE_MODE_WRITE_COMBINING, 0);
        ScopedBuffer buf;
        ASSERT_EQ(magma_device_create_buffer(device_, &info, buf.out()), MAGMA_STATUS_SUCCESS);
        ASSERT_NE(buf.get(), nullptr);

        struct magma_mapping mapping = {};
        ASSERT_EQ(magma_buffer_map(buf.get(), &mapping), MAGMA_STATUS_SUCCESS);
        auto* words = static_cast<uint32_t*>(mapping.ptr);
        words[0] = 0x55aa55aau;
        EXPECT_EQ(words[0], 0x55aa55aau);
        ASSERT_EQ(magma_buffer_unmap(buf.get()), MAGMA_STATUS_SUCCESS);
        buf.ReleaseAndExpectSuccess();
    }

    // 5. Universal invalid-argument rejections.
    {
        info = MakeCreateBufferInfo(0, chosen_heap_mask_, chosen_cache_mode_, 0);
        magma_buffer_t raw_buf = nullptr;
        EXPECT_EQ(magma_device_create_buffer(device_, &info, &raw_buf), MAGMA_STATUS_INVALID_ARGS);
        EXPECT_EQ(raw_buf, nullptr);
    }

    if (mem_props_.memory_heap_count < 32) {
        info = MakeCreateBufferInfo(4096, 1u << mem_props_.memory_heap_count,
                                    MAGMA_CACHE_MODE_NONE, 0);
        magma_buffer_t raw_buf = nullptr;
        EXPECT_EQ(magma_device_create_buffer(device_, &info, &raw_buf), MAGMA_STATUS_INVALID_ARGS);
        EXPECT_EQ(raw_buf, nullptr);
    }

    // Multiple cache mode bits set simultaneously.
    info = MakeCreateBufferInfo(
        4096, 0, MAGMA_CACHE_MODE_WRITE_COMBINING | MAGMA_CACHE_MODE_WRITE_BACK_COHERENT, 0);
    magma_buffer_t raw_buf = nullptr;
    EXPECT_EQ(magma_device_create_buffer(device_, &info, &raw_buf), MAGMA_STATUS_INVALID_ARGS);
    EXPECT_EQ(raw_buf, nullptr);

    // Unknown cache mode bit.
    info.cache_mode = 0x80000000u;
    EXPECT_EQ(magma_device_create_buffer(device_, &info, &raw_buf), MAGMA_STATUS_INVALID_ARGS);
    EXPECT_EQ(raw_buf, nullptr);

    // Unknown buffer flag bit.
    info.cache_mode = MAGMA_CACHE_MODE_NONE;
    info.flags = 0x80000000u;
    EXPECT_EQ(magma_device_create_buffer(device_, &info, &raw_buf), MAGMA_STATUS_INVALID_ARGS);
    EXPECT_EQ(raw_buf, nullptr);

    // PROTECTED / LAZILY_ALLOCATED must not combine with a CPU cache mode.
    info.cache_mode = chosen_cache_mode_;
    info.flags = MAGMA_BUFFER_FLAG_PROTECTED;
    EXPECT_EQ(magma_device_create_buffer(device_, &info, &raw_buf), MAGMA_STATUS_INVALID_ARGS);
    EXPECT_EQ(raw_buf, nullptr);

    info.flags = MAGMA_BUFFER_FLAG_LAZILY_ALLOCATED;
    EXPECT_EQ(magma_device_create_buffer(device_, &info, &raw_buf), MAGMA_STATUS_INVALID_ARGS);
    EXPECT_EQ(raw_buf, nullptr);
}

TEST_F(MagmaFfiTest, CpuBufferMapping) {
    auto info = MakeCreateBufferInfo(cmd_buffer_size_, chosen_heap_mask_, chosen_cache_mode_);
    ScopedBuffer buf;
    ASSERT_EQ(magma_device_create_buffer(device_, &info, buf.out()), MAGMA_STATUS_SUCCESS);
    ASSERT_NE(buf.get(), nullptr);

    struct magma_mapping mapping = {};
    ASSERT_EQ(magma_buffer_map(buf.get(), &mapping), MAGMA_STATUS_SUCCESS);
    ASSERT_NE(mapping.ptr, nullptr);
    ASSERT_GE(mapping.size, cmd_buffer_size_);

    auto* words = static_cast<uint32_t*>(mapping.ptr);
    for (size_t i = 0; i < mapping.size / sizeof(uint32_t); i++) {
        words[i] = static_cast<uint32_t>(0xa5a50000u + i);
    }
    EXPECT_EQ(words[0], 0xa5a50000u);
    EXPECT_EQ(words[mapping.size / sizeof(uint32_t) - 1],
              static_cast<uint32_t>(0xa5a50000u + mapping.size / sizeof(uint32_t) - 1));

    ASSERT_EQ(magma_buffer_unmap(buf.get()), MAGMA_STATUS_SUCCESS);
    buf.ReleaseAndExpectSuccess();
}

TEST_F(MagmaFfiTest, BufferExportAndReimport) {
    if (!HasExternalHeap()) {
        GTEST_SKIP() << "Physical device does not advertise a CPU-visible EXTERNAL heap";
    }

    auto info = MakeCreateBufferInfo(cmd_buffer_size_, external_heap_mask_, external_cache_mode_,
                                     MAGMA_BUFFER_FLAG_EXTERNAL);
    ScopedBuffer buf;
    ASSERT_EQ(magma_device_create_buffer(device_, &info, buf.out()), MAGMA_STATUS_SUCCESS);

    struct magma_handle handle = {};
    magma_status_t status = magma_buffer_export(buf.get(), &handle);
    if (status == MAGMA_STATUS_UNIMPLEMENTED) {
        GTEST_SKIP() << "Buffer export is unimplemented on this backend";
    }
    ASSERT_EQ(status, MAGMA_STATUS_SUCCESS);
    ASSERT_GE(handle.os_handle, 0);

    // Importing with size == 0 must be rejected cleanly (and still consume handle.os_handle).
    struct magma_handle bad_size_handle = {};
    ASSERT_EQ(magma_buffer_export(buf.get(), &bad_size_handle), MAGMA_STATUS_SUCCESS);
    auto bad_import_ext = MakeImportHandleInfo(bad_size_handle);
    auto bad_import_info =
        MakeCreateBufferInfo(0, external_heap_mask_, external_cache_mode_,
                             MAGMA_BUFFER_FLAG_EXTERNAL, 4096, &bad_import_ext);
    magma_buffer_t bad_imported = nullptr;
    EXPECT_EQ(magma_device_create_buffer(device_, &bad_import_info, &bad_imported),
              MAGMA_STATUS_INVALID_ARGS);
    EXPECT_EQ(bad_imported, nullptr);

    // magma_device_create_buffer with magma_import_handle_info takes ownership of
    // handle.os_handle regardless of result.
    auto import_ext = MakeImportHandleInfo(handle);
    auto import_info =
        MakeCreateBufferInfo(cmd_buffer_size_, external_heap_mask_, external_cache_mode_,
                             MAGMA_BUFFER_FLAG_EXTERNAL, 4096, &import_ext);
    ScopedBuffer imported_buf;
    status = magma_device_create_buffer(device_, &import_info, imported_buf.out());
    if (status == MAGMA_STATUS_SUCCESS) {
        ASSERT_NE(imported_buf.get(), nullptr);
        imported_buf.ReleaseAndExpectSuccess();
    } else {
        EXPECT_EQ(status, MAGMA_STATUS_UNIMPLEMENTED);
    }

    // Original buffer must remain usable after releasing the re-imported buffer.
    struct magma_mapping mapping = {};
    ASSERT_EQ(magma_buffer_map(buf.get(), &mapping), MAGMA_STATUS_SUCCESS);
    ASSERT_NE(mapping.ptr, nullptr);
    static_cast<uint32_t*>(mapping.ptr)[0] = 0x13572468u;
    EXPECT_EQ(static_cast<uint32_t*>(mapping.ptr)[0], 0x13572468u);
    ASSERT_EQ(magma_buffer_unmap(buf.get()), MAGMA_STATUS_SUCCESS);
}

TEST_F(MagmaFfiTest, DirectAddressSpaceMapSubmitUnmap) {
    auto info = MakeCreateBufferInfo(cmd_buffer_size_, chosen_heap_mask_, chosen_cache_mode_, 0,
                                     static_cast<uint32_t>(va_alignment_));
    ScopedBuffer direct_buf;
    ASSERT_EQ(magma_device_create_buffer(device_, &info, direct_buf.out()), MAGMA_STATUS_SUCCESS);

    struct magma_mapping mapping = {};
    ASSERT_EQ(magma_buffer_map(direct_buf.get(), &mapping), MAGMA_STATUS_SUCCESS);
    const uint32_t noop_cmd = GetVendorNoopCmd(dev_info_.vendor_id);
    auto* words = static_cast<uint32_t*>(mapping.ptr);
    for (size_t i = 0; i < mapping.size / sizeof(uint32_t); i++) {
        words[i] = noop_cmd;
    }
    ASSERT_EQ(magma_buffer_unmap(direct_buf.get()), MAGMA_STATUS_SUCCESS);

    const uint64_t direct_va = AlignVa(cmd_gpu_va_ + 0x1000000ULL);
    ASSERT_EQ(magma_address_space_map_buffer(
                  address_space_, direct_buf.get(), 0, direct_va, cmd_buffer_size_,
                  MAGMA_GPU_MAP_FLAGS_READ | MAGMA_GPU_MAP_FLAGS_WRITE |
                      MAGMA_GPU_MAP_FLAGS_EXECUTE),
              MAGMA_STATUS_SUCCESS);

    ScopedSemaphore done_sem;
    if (SupportsBinary() && SupportsCpuWait()) {
        ASSERT_EQ(CreateBinarySemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, &done_sem),
                  MAGMA_STATUS_SUCCESS);
    }

    auto addr_info = MakeSubmitAddressSpaceInfo(direct_va, 256);
    auto submit_info = MakeSubmitInfo(&addr_info);
    magma_semaphore_t sig_sem = done_sem.get();
    if (sig_sem != nullptr) {
        submit_info.sync_info.num_signal_semaphores = 1;
        submit_info.sync_info.signal_semaphores = &sig_sem;
    }
    ASSERT_EQ(magma_queue_submit(queue_, &submit_info), MAGMA_STATUS_SUCCESS);

    if (sig_sem != nullptr) {
        ASSERT_EQ(magma_semaphore_wait(sig_sem, MAGMA_TIMEOUT_INFINITE), MAGMA_STATUS_SUCCESS);
    }

    ASSERT_EQ(magma_address_space_unmap_buffer(address_space_, direct_va, cmd_buffer_size_),
              MAGMA_STATUS_SUCCESS);
}

TEST_F(MagmaFfiTest, BufferLifecycleLoop) {
    // Select heap/flags strictly from advertised capabilities.
    uint32_t loop_heap_mask = chosen_heap_mask_;
    magma_cache_mode_t loop_cache_mode = chosen_cache_mode_;
    magma_buffer_flag_t loop_flags = 0;
    bool try_export = false;
    if (HasScanoutHeap()) {
        loop_heap_mask = scanout_heap_mask_;
        loop_cache_mode = scanout_cache_mode_;
        loop_flags = MAGMA_BUFFER_FLAG_EXTERNAL | MAGMA_BUFFER_FLAG_SCANOUT;
        try_export = true;
    } else if (HasExternalHeap()) {
        loop_heap_mask = external_heap_mask_;
        loop_cache_mode = external_cache_mode_;
        loop_flags = MAGMA_BUFFER_FLAG_EXTERNAL;
        try_export = true;
    }

    // Use async bind queue + bind timeline only when both SPARSE_BINDING and TIMELINE
    // are advertised; otherwise use synchronous direct address-space map/unmap.
    struct magma_create_queue_info bind_queue_info = {};
    const bool use_async_bind = FindAsyncBindQueueInfo(&bind_queue_info);
    ScopedQueue bind_queue;
    ScopedSemaphore bind_sem;
    uint64_t bind_point = 0;
    if (use_async_bind) {
        ASSERT_EQ(magma_device_create_queue(device_, address_space_, &bind_queue_info,
                                            bind_queue.out()),
                  MAGMA_STATUS_SUCCESS);
        ASSERT_EQ(CreateTimelineSemaphore(0, 0, &bind_sem), MAGMA_STATUS_SUCCESS);
    }

    const uint64_t buf_size = AlignVa(65536);
    for (int i = 0; i < 50; i++) {
        auto create_info = MakeCreateBufferInfo(buf_size, loop_heap_mask, loop_cache_mode,
                                                loop_flags, static_cast<uint32_t>(va_alignment_));
        ScopedBuffer temp_buf;
        ASSERT_EQ(magma_device_create_buffer(device_, &create_info, temp_buf.out()),
                  MAGMA_STATUS_SUCCESS);

        const uint64_t temp_va = AlignVa(cmd_gpu_va_ + 0x10000000ULL + i * buf_size);
        if (use_async_bind) {
            bind_point++;
            ASSERT_EQ(SubmitMapBuffer(bind_queue.get(), temp_buf.get(), 0, temp_va, buf_size,
                                      MAGMA_GPU_MAP_FLAGS_READ | MAGMA_GPU_MAP_FLAGS_WRITE,
                                      bind_sem.get(), bind_point),
                      MAGMA_STATUS_SUCCESS);
        } else {
            ASSERT_EQ(magma_address_space_map_buffer(
                          address_space_, temp_buf.get(), 0, temp_va, buf_size,
                          MAGMA_GPU_MAP_FLAGS_READ | MAGMA_GPU_MAP_FLAGS_WRITE),
                      MAGMA_STATUS_SUCCESS);
        }

        struct magma_mapping mapping = {};
        ASSERT_EQ(magma_buffer_map(temp_buf.get(), &mapping), MAGMA_STATUS_SUCCESS);
        ASSERT_NE(mapping.ptr, nullptr);
        static_cast<uint32_t*>(mapping.ptr)[0] = 0x12345678u;
        ASSERT_EQ(magma_buffer_unmap(temp_buf.get()), MAGMA_STATUS_SUCCESS);

        if (try_export) {
            struct magma_handle handle = {};
            const magma_status_t exp_status = magma_buffer_export(temp_buf.get(), &handle);
            if (exp_status == MAGMA_STATUS_UNIMPLEMENTED) {
                try_export = false;
            } else {
                ASSERT_EQ(exp_status, MAGMA_STATUS_SUCCESS);
                ASSERT_GE(handle.os_handle, 0);
                CloseOsHandle(handle);
            }
        }

        if (use_async_bind) {
            bind_point++;
            ASSERT_EQ(SubmitUnmapBuffer(bind_queue.get(), temp_va, buf_size, bind_sem.get(),
                                        bind_point),
                      MAGMA_STATUS_SUCCESS);
        } else {
            ASSERT_EQ(magma_address_space_unmap_buffer(address_space_, temp_va, buf_size),
                      MAGMA_STATUS_SUCCESS);
        }

        temp_buf.ReleaseAndExpectSuccess();
    }

    if (use_async_bind && SupportsCpuWait()) {
        ASSERT_EQ(magma_semaphore_timeline_wait(bind_sem.get(), bind_point,
                                                MAGMA_TIMEOUT_INFINITE, 0),
                  MAGMA_STATUS_SUCCESS);
    }
}

TEST_F(MagmaFfiTest, MemoryAllocationReplyAndBudget) {
    uint32_t chosen_heap_idx = 0;
    for (uint32_t i = 0; i < mem_props_.memory_heap_count; i++) {
        struct magma_heap_budget budget = {};
        ASSERT_EQ(magma_device_get_memory_budget(device_, i, &budget), MAGMA_STATUS_SUCCESS);
        EXPECT_GT(budget.budget, 0u);
        if ((chosen_heap_mask_ & (1u << i)) != 0) {
            chosen_heap_idx = i;
        }
    }
    {
        struct magma_heap_budget invalid_budget = {};
        EXPECT_EQ(
            magma_device_get_memory_budget(device_, mem_props_.memory_heap_count, &invalid_budget),
            MAGMA_STATUS_INVALID_ARGS);
    }

    constexpr uint64_t kAllocSize = 16ULL * 1024ULL * 1024ULL;
    auto info = MakeCreateBufferInfo(kAllocSize, chosen_heap_mask_, chosen_cache_mode_);
    {
        ScopedBuffer buf;
        ASSERT_EQ(magma_device_create_buffer(device_, &info, buf.out()), MAGMA_STATUS_SUCCESS);
        ASSERT_NE(buf.get(), nullptr);

        struct magma_mapping mapping = {};
        ASSERT_EQ(magma_buffer_map(buf.get(), &mapping), MAGMA_STATUS_SUCCESS);
        ASSERT_NE(mapping.ptr, nullptr);
        ASSERT_GE(mapping.size, kAllocSize);
        auto* words = static_cast<uint32_t*>(mapping.ptr);
        words[0] = 0x11223344u;
        words[kAllocSize / sizeof(uint32_t) - 1] = 0x55667788u;
        EXPECT_EQ(words[0], 0x11223344u);
        EXPECT_EQ(words[kAllocSize / sizeof(uint32_t) - 1], 0x55667788u);

        struct magma_heap_budget budget = {};
        ASSERT_EQ(magma_device_get_memory_budget(device_, chosen_heap_idx, &budget),
                  MAGMA_STATUS_SUCCESS);
        EXPECT_GT(budget.budget, 0u);
        if (dev_info_.vendor_id == MAGMA_VENDOR_ID_AMD) {
            EXPECT_GT(budget.usage, 0u);
        }

        ASSERT_EQ(magma_buffer_unmap(buf.get()), MAGMA_STATUS_SUCCESS);
        buf.ReleaseAndExpectSuccess();
    }

    auto huge_info =
        MakeCreateBufferInfo(1ULL << 50, chosen_heap_mask_, chosen_cache_mode_, 0, 4096);
    magma_buffer_t huge_buf = nullptr;
    const magma_status_t huge_status = magma_device_create_buffer(device_, &huge_info, &huge_buf);
    EXPECT_TRUE(huge_status == MAGMA_STATUS_MEMORY_ERROR ||
                huge_status == MAGMA_STATUS_INVALID_ARGS)
        << "unexpected status for 1 PiB allocation: " << huge_status;
    EXPECT_EQ(huge_buf, nullptr);
    if (huge_buf != nullptr) {
        magma_buffer_release(&huge_buf);
    }
}

TEST_F(MagmaFfiTest, AddressSpaceGetProperties) {
    struct magma_address_space_properties props = {};
    if ((dev_info_.flags & MAGMA_PHYSICAL_DEVICE_FLAGS_DYNAMIC_ADDRESS_SPACE) != 0) {
        ASSERT_EQ(magma_address_space_get_properties(address_space_, &props), MAGMA_STATUS_SUCCESS);
        EXPECT_EQ(props.header.s_type, MAGMA_STRUCTURE_TYPE_ADDRESS_SPACE_PROPERTIES);
        EXPECT_EQ(props.header.size, sizeof(props));
        EXPECT_GT(props.va_size, 0u);
        EXPECT_GE(props.mem_alignment, 4096u);
        EXPECT_GE(cmd_gpu_va_, props.va_start);
        EXPECT_LE(cmd_gpu_va_ - props.va_start + cmd_buffer_size_, props.va_size);
    } else {
        EXPECT_EQ(magma_address_space_get_properties(address_space_, &props),
                  MAGMA_STATUS_UNIMPLEMENTED);
    }
}

TEST_F(MagmaFfiTest, BufferGetProperties) {
    constexpr uint64_t kSize = 16384;
    auto create_info = MakeCreateBufferInfo(kSize, chosen_heap_mask_, chosen_cache_mode_, 0, 4096);
    magma_buffer_t raw_buf = nullptr;
    ASSERT_EQ(magma_device_create_buffer(device_, &create_info, &raw_buf), MAGMA_STATUS_SUCCESS);
    ScopedBuffer buf(raw_buf);

    auto make_props = [](void* p_next = nullptr) {
        struct magma_buffer_properties props = {};
        props.header.s_type = MAGMA_STRUCTURE_TYPE_BUFFER_PROPERTIES;
        props.header.size = sizeof(props);
        props.header.p_next = p_next;
        return props;
    };

    auto make_image_props = [](const void* p_next = nullptr) {
        struct magma_image_properties img_props = {};
        img_props.header.s_type = MAGMA_STRUCTURE_TYPE_IMAGE_PROPERTIES;
        img_props.header.size = sizeof(img_props);
        img_props.header.p_next = p_next;
        return img_props;
    };

    {
        auto props = make_props();
        ASSERT_EQ(magma_buffer_get_properties(buf.get(), &props), MAGMA_STATUS_SUCCESS);
        EXPECT_EQ(props.header.s_type, MAGMA_STRUCTURE_TYPE_BUFFER_PROPERTIES);
        EXPECT_EQ(props.header.size, sizeof(props));
        EXPECT_EQ(props.header.p_next, nullptr);
        EXPECT_EQ(props.size, kSize);
        EXPECT_EQ(props.cache_mode, chosen_cache_mode_);
    }

    EXPECT_EQ(magma_buffer_get_properties(buf.get(), nullptr), MAGMA_STATUS_INVALID_ARGS);

    {
        auto bad_stype = make_props();
        bad_stype.header.s_type = MAGMA_STRUCTURE_TYPE_CREATE_BUFFER_INFO;
        EXPECT_EQ(magma_buffer_get_properties(buf.get(), &bad_stype), MAGMA_STATUS_INVALID_ARGS);
    }
    {
        auto bad_size = make_props();
        bad_size.header.size -= 4;
        EXPECT_EQ(magma_buffer_get_properties(buf.get(), &bad_size), MAGMA_STATUS_INVALID_ARGS);
    }
    {
        struct magma_structure_type_header unknown = {};
        unknown.s_type = static_cast<magma_structure_type_t>(0xdeadbeefu);
        unknown.size = sizeof(unknown);
        auto props = make_props(&unknown);
        EXPECT_EQ(magma_buffer_get_properties(buf.get(), &props), MAGMA_STATUS_INVALID_ARGS);
    }
    {
        auto bad_img = make_image_props();
        bad_img.header.size -= 4;
        auto props = make_props(&bad_img);
        EXPECT_EQ(magma_buffer_get_properties(buf.get(), &props), MAGMA_STATUS_INVALID_ARGS);
    }
    {
        auto second = make_image_props();
        auto first = make_image_props(&second);
        auto props = make_props(&first);
        EXPECT_EQ(magma_buffer_get_properties(buf.get(), &props), MAGMA_STATUS_INVALID_ARGS);
    }
    {
        auto img_props = make_image_props();
        auto props = make_props(&img_props);
        EXPECT_EQ(magma_buffer_get_properties(buf.get(), &props), MAGMA_STATUS_INVALID_ARGS);
    }

    buf.ReleaseAndExpectSuccess();
}

TEST_F(MagmaFfiTest, ImageBuffer) {
    constexpr uint32_t kDrmFormatAbgr8888 =
        static_cast<uint32_t>('A') | (static_cast<uint32_t>('B') << 8) |
        (static_cast<uint32_t>('2') << 16) | (static_cast<uint32_t>('4') << 24);

    auto make_image_create = [](uint32_t width, uint32_t height, uint32_t layers,
                                uint32_t drm_format, magma_image_usage_flags_t usage,
                                const void* p_next = nullptr) {
        struct magma_image_create_info info = {};
        info.header.s_type = MAGMA_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
        info.header.size = sizeof(info);
        info.header.p_next = p_next;
        info.width = width;
        info.height = height;
        info.layers = layers;
        info.drm_format = drm_format;
        info.usage = usage;
        info.modifier = 0;
        return info;
    };

    auto make_image_props = [](const void* p_next = nullptr) {
        struct magma_image_properties info = {};
        info.header.s_type = MAGMA_STRUCTURE_TYPE_IMAGE_PROPERTIES;
        info.header.size = sizeof(info);
        info.header.p_next = p_next;
        return info;
    };

    {
        auto img_props = make_image_props();
        auto info = MakeCreateBufferInfo(4096, 0, MAGMA_CACHE_MODE_NONE, 0, 4096, &img_props);
        magma_buffer_t raw_buf = nullptr;
        EXPECT_EQ(magma_device_create_buffer(device_, &info, &raw_buf), MAGMA_STATUS_INVALID_ARGS);
        EXPECT_EQ(raw_buf, nullptr);
    }
    {
        auto img_props = make_image_props();
        auto img_create = make_image_create(256, 256, 1, kDrmFormatAbgr8888,
                                            MAGMA_IMAGE_USAGE_FLAGS_LINEAR, &img_props);
        auto info = MakeCreateBufferInfo(0, 0, MAGMA_CACHE_MODE_NONE, 0, 4096, &img_create);
        magma_buffer_t raw_buf = nullptr;
        EXPECT_EQ(magma_device_create_buffer(device_, &info, &raw_buf), MAGMA_STATUS_INVALID_ARGS);
        EXPECT_EQ(raw_buf, nullptr);
    }

    {
        auto img_create =
            make_image_create(256, 256, 1, kDrmFormatAbgr8888, MAGMA_IMAGE_USAGE_FLAGS_LINEAR);
        img_create.header.size -= 4;
        auto info = MakeCreateBufferInfo(0, 0, MAGMA_CACHE_MODE_NONE, 0, 4096, &img_create);
        magma_buffer_t raw_buf = nullptr;
        EXPECT_EQ(magma_device_create_buffer(device_, &info, &raw_buf), MAGMA_STATUS_INVALID_ARGS);
        EXPECT_EQ(raw_buf, nullptr);
    }

    {
        auto second =
            make_image_create(256, 256, 1, kDrmFormatAbgr8888, MAGMA_IMAGE_USAGE_FLAGS_LINEAR);
        auto first = make_image_create(256, 256, 1, kDrmFormatAbgr8888,
                                       MAGMA_IMAGE_USAGE_FLAGS_LINEAR, &second);
        auto info = MakeCreateBufferInfo(0, 0, MAGMA_CACHE_MODE_NONE, 0, 4096, &first);
        magma_buffer_t raw_buf = nullptr;
        EXPECT_EQ(magma_device_create_buffer(device_, &info, &raw_buf), MAGMA_STATUS_INVALID_ARGS);
        EXPECT_EQ(raw_buf, nullptr);
    }
    {
        struct magma_handle dummy_handle = {-1, MAGMA_HANDLE_TYPE_MEM_DMABUF};
        auto img_create =
            make_image_create(256, 256, 1, kDrmFormatAbgr8888, MAGMA_IMAGE_USAGE_FLAGS_LINEAR);
        auto import_ext = MakeImportHandleInfo(dummy_handle, &img_create);
        auto info = MakeCreateBufferInfo(4096, 0, MAGMA_CACHE_MODE_NONE,
                                         MAGMA_BUFFER_FLAG_EXTERNAL, 4096, &import_ext);
        magma_buffer_t raw_buf = nullptr;
        EXPECT_EQ(magma_device_create_buffer(device_, &info, &raw_buf), MAGMA_STATUS_INVALID_ARGS);
        EXPECT_EQ(raw_buf, nullptr);
    }

    {
        auto bad_width =
            make_image_create(0, 256, 1, kDrmFormatAbgr8888, MAGMA_IMAGE_USAGE_FLAGS_LINEAR);
        auto info = MakeCreateBufferInfo(0, 0, MAGMA_CACHE_MODE_NONE, 0, 4096, &bad_width);
        magma_buffer_t raw_buf = nullptr;
        EXPECT_EQ(magma_device_create_buffer(device_, &info, &raw_buf), MAGMA_STATUS_INVALID_ARGS);
        EXPECT_EQ(raw_buf, nullptr);
    }
    {
        auto bad_usage = make_image_create(256, 256, 1, kDrmFormatAbgr8888, 0x80000000u);
        auto info = MakeCreateBufferInfo(0, 0, MAGMA_CACHE_MODE_NONE, 0, 4096, &bad_usage);
        magma_buffer_t raw_buf = nullptr;
        EXPECT_EQ(magma_device_create_buffer(device_, &info, &raw_buf), MAGMA_STATUS_INVALID_ARGS);
        EXPECT_EQ(raw_buf, nullptr);
    }

    auto img_create = make_image_create(
        256, 256, 1, kDrmFormatAbgr8888,
        MAGMA_IMAGE_USAGE_FLAGS_LINEAR | MAGMA_IMAGE_USAGE_FLAGS_RENDER |
            MAGMA_IMAGE_USAGE_FLAGS_SAMPLED);
    auto info = MakeCreateBufferInfo(0, 0, MAGMA_CACHE_MODE_NONE,
                                     MAGMA_BUFFER_FLAG_EXTERNAL | MAGMA_BUFFER_FLAG_SCANOUT, 4096,
                                     &img_create);
    magma_buffer_t raw_buf = nullptr;
    const magma_status_t status = magma_device_create_buffer(device_, &info, &raw_buf);

    if ((dev_info_.flags & MAGMA_PHYSICAL_DEVICE_FLAGS_IMAGE_ALLOC) != 0) {
        ASSERT_EQ(status, MAGMA_STATUS_SUCCESS);
        ScopedBuffer buf(raw_buf);
        ASSERT_NE(buf.get(), nullptr);

        auto img_props = make_image_props();
        struct magma_buffer_properties props = {};
        props.header.s_type = MAGMA_STRUCTURE_TYPE_BUFFER_PROPERTIES;
        props.header.size = sizeof(props);
        props.header.p_next = &img_props;
        ASSERT_EQ(magma_buffer_get_properties(buf.get(), &props), MAGMA_STATUS_SUCCESS);
        EXPECT_EQ(props.header.s_type, MAGMA_STRUCTURE_TYPE_BUFFER_PROPERTIES);
        EXPECT_EQ(props.header.size, sizeof(props));
        EXPECT_EQ(props.header.p_next, &img_props);
        EXPECT_EQ(img_props.header.s_type, MAGMA_STRUCTURE_TYPE_IMAGE_PROPERTIES);
        EXPECT_EQ(img_props.header.size, sizeof(img_props));
        EXPECT_EQ(img_props.header.p_next, nullptr);
        EXPECT_GE(props.size, 256u * 256u * 4u);
        EXPECT_GE(img_props.num_planes, 1u);
        EXPECT_GE(img_props.strides[0], 256u * 4u);

        if (props.cache_mode != MAGMA_CACHE_MODE_NONE) {
            struct magma_mapping mapping = {};
            ASSERT_EQ(magma_buffer_map(buf.get(), &mapping), MAGMA_STATUS_SUCCESS);
            ASSERT_NE(mapping.ptr, nullptr);
            EXPECT_GE(mapping.size, props.size);
            auto* words = static_cast<uint32_t*>(mapping.ptr);
            words[0] = 0x31415926u;
            EXPECT_EQ(words[0], 0x31415926u);
            ASSERT_EQ(magma_buffer_unmap(buf.get()), MAGMA_STATUS_SUCCESS);
        }
        buf.ReleaseAndExpectSuccess();
    } else {
        EXPECT_EQ(status, MAGMA_STATUS_UNIMPLEMENTED);
        EXPECT_EQ(raw_buf, nullptr);
    }
}

}  // namespace
}  // namespace magma_test

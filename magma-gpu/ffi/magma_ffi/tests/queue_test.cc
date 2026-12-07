// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

#include <atomic>
#include <cstdint>
#include <thread>
#include <vector>

#include <gtest/gtest.h>

#include "magma_ffi_test_fixture.h"

namespace magma_test {
namespace {

TEST_F(MagmaFfiTest, BasicCommandSubmit) {
    auto addr_info = MakeSubmitAddressSpaceInfo(cmd_gpu_va_, 256);
    auto submit_info = MakeSubmitInfo(&addr_info);

    ScopedSemaphore wait_sem;
    ScopedSemaphore out_sem;
    magma_semaphore_t wait_raw = nullptr;
    magma_semaphore_t out_raw = nullptr;

    if (SupportsBinary() && SupportsCpuSignal()) {
        ASSERT_EQ(CreateBinarySemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, &wait_sem),
                  MAGMA_STATUS_SUCCESS);
        ASSERT_EQ(magma_semaphore_signal(wait_sem.get()), MAGMA_STATUS_SUCCESS);
        wait_raw = wait_sem.get();
        submit_info.sync_info.num_wait_semaphores = 1;
        submit_info.sync_info.wait_semaphores = &wait_raw;
    }
    if (SupportsBinary()) {
        ASSERT_EQ(CreateBinarySemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, &out_sem),
                  MAGMA_STATUS_SUCCESS);
        out_raw = out_sem.get();
        submit_info.sync_info.num_signal_semaphores = 1;
        submit_info.sync_info.signal_semaphores = &out_raw;
    }

    ASSERT_EQ(magma_queue_submit(queue_, &submit_info), MAGMA_STATUS_SUCCESS);

    if (out_raw != nullptr && SupportsCpuWait()) {
        ASSERT_EQ(magma_semaphore_wait(out_raw, kDefaultWaitTimeoutNs), MAGMA_STATUS_SUCCESS);
    }

    const magma_status_t check_status = magma_queue_check_status(queue_);
    EXPECT_TRUE(check_status == MAGMA_STATUS_SUCCESS ||
                check_status == MAGMA_STATUS_UNIMPLEMENTED);
}

TEST_F(MagmaFfiTest, MultipleSubmitsWithFreshSemaphores) {
    if (!SupportsBinary() || !SupportsCpuSignal()) {
        GTEST_SKIP() << "Binary semaphores with CPU signal are not supported";
    }

    const magma_semaphore_use_flags_t sem_flags =
        SupportsExportSyncFile()
            ? (MAGMA_SEMAPHORE_USE_FLAGS_FENCE | MAGMA_SEMAPHORE_USE_FLAGS_EXPORTABLE)
            : MAGMA_SEMAPHORE_USE_FLAGS_FENCE;

    auto addr_info = MakeSubmitAddressSpaceInfo(cmd_gpu_va_, 256);
    ScopedSemaphore last_sig_sem;
    for (int i = 0; i < 20; i++) {
        ScopedSemaphore wait_sem;
        ScopedSemaphore sig_sem;
        ASSERT_EQ(CreateBinarySemaphore(sem_flags, &wait_sem), MAGMA_STATUS_SUCCESS);
        ASSERT_EQ(magma_semaphore_signal(wait_sem.get()), MAGMA_STATUS_SUCCESS);
        ASSERT_EQ(CreateBinarySemaphore(sem_flags, &sig_sem), MAGMA_STATUS_SUCCESS);

        auto submit_info = MakeSubmitInfo(&addr_info);
        magma_semaphore_t w = wait_sem.get();
        magma_semaphore_t s = sig_sem.get();
        submit_info.sync_info.num_wait_semaphores = 1;
        submit_info.sync_info.wait_semaphores = &w;
        submit_info.sync_info.num_signal_semaphores = 1;
        submit_info.sync_info.signal_semaphores = &s;
        ASSERT_EQ(magma_queue_submit(queue_, &submit_info), MAGMA_STATUS_SUCCESS);

        wait_sem.ReleaseAndExpectSuccess();
        if (i == 19 && SupportsCpuWait()) {
            last_sig_sem = std::move(sig_sem);
        } else {
            sig_sem.ReleaseAndExpectSuccess();
        }
    }

    if (last_sig_sem.get() != nullptr) {
        ASSERT_EQ(magma_semaphore_wait(last_sig_sem.get(), kDefaultWaitTimeoutNs),
                  MAGMA_STATUS_SUCCESS);
        last_sig_sem.ReleaseAndExpectSuccess();
    }
}

TEST_F(MagmaFfiTest, ManySemaphoresSubmit) {
    constexpr int kNumManySems = 24;
    if (!SupportsCpuSignal() || !SupportsCpuWait()) {
        GTEST_SKIP() << "CPU semaphore signal and wait are required";
    }
    const bool use_timeline = SupportsTimeline();
    if (!use_timeline && !SupportsBinary()) {
        GTEST_SKIP() << "Neither timeline nor binary semaphores are supported";
    }

    std::vector<ScopedSemaphore> wait_holders(kNumManySems);
    std::vector<ScopedSemaphore> signal_holders(kNumManySems);
    std::vector<magma_semaphore_t> wait_sems(kNumManySems, nullptr);
    std::vector<magma_semaphore_t> signal_sems(kNumManySems, nullptr);
    std::vector<uint64_t> wait_pts(kNumManySems, 0);
    std::vector<uint64_t> signal_pts(kNumManySems, 0);

    for (int i = 0; i < kNumManySems; i++) {
        if (use_timeline) {
            wait_pts[i] = static_cast<uint64_t>(i + 1);
            signal_pts[i] = static_cast<uint64_t>(100 + i);
            ASSERT_EQ(CreateTimelineSemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, 0,
                                              &wait_holders[i]),
                      MAGMA_STATUS_SUCCESS);
            ASSERT_EQ(magma_semaphore_timeline_signal(wait_holders[i].get(), wait_pts[i]),
                      MAGMA_STATUS_SUCCESS);
            ASSERT_EQ(CreateTimelineSemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, 0,
                                              &signal_holders[i]),
                      MAGMA_STATUS_SUCCESS);
        } else {
            ASSERT_EQ(CreateBinarySemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, &wait_holders[i]),
                      MAGMA_STATUS_SUCCESS);
            ASSERT_EQ(magma_semaphore_signal(wait_holders[i].get()), MAGMA_STATUS_SUCCESS);
            ASSERT_EQ(CreateBinarySemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, &signal_holders[i]),
                      MAGMA_STATUS_SUCCESS);
        }
        wait_sems[i] = wait_holders[i].get();
        signal_sems[i] = signal_holders[i].get();
    }

    auto addr_info = MakeSubmitAddressSpaceInfo(cmd_gpu_va_, 256);
    auto submit_info = MakeSubmitInfo(&addr_info);
    submit_info.sync_info.num_wait_semaphores = kNumManySems;
    submit_info.sync_info.wait_semaphores = wait_sems.data();
    submit_info.sync_info.num_signal_semaphores = kNumManySems;
    submit_info.sync_info.signal_semaphores = signal_sems.data();
    if (use_timeline) {
        submit_info.sync_info.wait_points = wait_pts.data();
        submit_info.sync_info.signal_points = signal_pts.data();
    }

    ASSERT_EQ(magma_queue_submit(queue_, &submit_info), MAGMA_STATUS_SUCCESS);

    for (int i = 0; i < kNumManySems; i++) {
        if (use_timeline) {
            ASSERT_EQ(magma_semaphore_timeline_wait(signal_sems[i], signal_pts[i],
                                                    MAGMA_TIMEOUT_INFINITE, 0),
                      MAGMA_STATUS_SUCCESS);
        } else {
            ASSERT_EQ(magma_semaphore_wait(signal_sems[i], MAGMA_TIMEOUT_INFINITE),
                      MAGMA_STATUS_SUCCESS);
        }
        wait_holders[i].ReleaseAndExpectSuccess();
        signal_holders[i].ReleaseAndExpectSuccess();
    }
}

TEST_F(MagmaFfiTest, SubmitResourcesInfoExtension) {
    constexpr int kNumRes = 3;
    std::vector<ScopedBuffer> holders(kNumRes);
    std::vector<magma_buffer_t> res_bufs(kNumRes, nullptr);

    auto buf_info = MakeCreateBufferInfo(4096, chosen_heap_mask_, chosen_cache_mode_);
    for (int i = 0; i < kNumRes; i++) {
        ASSERT_EQ(magma_device_create_buffer(device_, &buf_info, holders[i].out()),
                  MAGMA_STATUS_SUCCESS);
        res_bufs[i] = holders[i].get();
    }

    // 1. Submit with res_info -> addr_info.
    // Non-Fuchsia backends do not implement MagmaSubmitResourcesInfo and return UNIMPLEMENTED.
    auto addr_info = MakeSubmitAddressSpaceInfo(cmd_gpu_va_, 256);
    struct magma_submit_resources_info res_info = {};
    res_info.header.s_type = MAGMA_STRUCTURE_TYPE_SUBMIT_RESOURCES_INFO;
    res_info.header.size = sizeof(res_info);
    res_info.header.p_next = &addr_info;
    res_info.num_resources = kNumRes;
    res_info.buffers = res_bufs.data();

    auto submit_info = MakeSubmitInfo(&res_info);
#if defined(__Fuchsia__)
    EXPECT_EQ(magma_queue_submit(queue_, &submit_info), MAGMA_STATUS_SUCCESS);
#else
    EXPECT_EQ(magma_queue_submit(queue_, &submit_info), MAGMA_STATUS_UNIMPLEMENTED);
#endif

    // 2. Reversed chain order (addr_info -> res_info) exercises FFI p_next chain handling.
    res_info.header.p_next = nullptr;
    addr_info.header.p_next = &res_info;
    submit_info.header.p_next = &addr_info;
#if defined(__Fuchsia__)
    EXPECT_EQ(magma_queue_submit(queue_, &submit_info), MAGMA_STATUS_SUCCESS);
#else
    EXPECT_EQ(magma_queue_submit(queue_, &submit_info), MAGMA_STATUS_UNIMPLEMENTED);
#endif

    for (auto& h : holders) {
        h.ReleaseAndExpectSuccess();
    }
}

TEST_F(MagmaFfiTest, CrossRingBinarySemaphoreOrdering) {
    if (!SupportsBinary() || !SupportsCpuWait()) {
        GTEST_SKIP() << "Binary semaphores with CPU wait are not supported";
    }
    struct magma_create_queue_info queue2_info = {};
    if (!FindSecondExecQueueInfo(&queue2_info)) {
        GTEST_SKIP() << "Physical device advertises fewer than 2 execution queues";
    }

    ScopedQueue queue2;
    ASSERT_EQ(magma_device_create_queue(device_, address_space_, &queue2_info, queue2.out()),
              MAGMA_STATUS_SUCCESS);

    const magma_semaphore_use_flags_t bin_flags =
        SupportsExportSyncFile()
            ? (MAGMA_SEMAPHORE_USE_FLAGS_FENCE | MAGMA_SEMAPHORE_USE_FLAGS_EXPORTABLE)
            : MAGMA_SEMAPHORE_USE_FLAGS_FENCE;

    auto addr_info = MakeSubmitAddressSpaceInfo(cmd_gpu_va_, 256);
    auto filler = MakeSubmitInfo(&addr_info);

    // Enqueue extra filler work on queue_ before signaling cross_sem so queue2's host ring
    // worker would race ahead unless cross-ring seqno ordering is enforced.
    for (int i = 0; i < 50; i++) {
        ScopedSemaphore cross_sem;
        ScopedSemaphore done_sem;
        ASSERT_EQ(CreateBinarySemaphore(bin_flags, &cross_sem), MAGMA_STATUS_SUCCESS);
        ASSERT_EQ(CreateBinarySemaphore(bin_flags, &done_sem), MAGMA_STATUS_SUCCESS);

        for (int f = 0; f < 4; f++) {
            ASSERT_EQ(magma_queue_submit(queue_, &filler), MAGMA_STATUS_SUCCESS);
        }

        auto sig_submit = filler;
        magma_semaphore_t cross_raw = cross_sem.get();
        sig_submit.sync_info.num_signal_semaphores = 1;
        sig_submit.sync_info.signal_semaphores = &cross_raw;
        ASSERT_EQ(magma_queue_submit(queue_, &sig_submit), MAGMA_STATUS_SUCCESS);

        auto wait_submit = filler;
        magma_semaphore_t done_raw = done_sem.get();
        wait_submit.sync_info.num_wait_semaphores = 1;
        wait_submit.sync_info.wait_semaphores = &cross_raw;
        wait_submit.sync_info.num_signal_semaphores = 1;
        wait_submit.sync_info.signal_semaphores = &done_raw;
        ASSERT_EQ(magma_queue_submit(queue2.get(), &wait_submit), MAGMA_STATUS_SUCCESS);

        // Immediately reset cross_sem on the last iteration to exercise multi-ring reset ordering.
        if (i == 49) {
            ASSERT_EQ(magma_semaphore_reset(cross_sem.get()), MAGMA_STATUS_SUCCESS);
        }

        ASSERT_EQ(magma_semaphore_wait(done_sem.get(), kDefaultWaitTimeoutNs),
                  MAGMA_STATUS_SUCCESS);
    }
}

TEST_F(MagmaFfiTest, CrossRingTimelineSemaphoreOrdering) {
    if (!SupportsTimeline() || !SupportsBinary() || !SupportsCpuWait()) {
        GTEST_SKIP() << "Timeline and binary semaphores with CPU wait are required";
    }
    struct magma_create_queue_info queue2_info = {};
    if (!FindSecondExecQueueInfo(&queue2_info)) {
        GTEST_SKIP() << "Physical device advertises fewer than 2 execution queues";
    }

    ScopedQueue queue2;
    ASSERT_EQ(magma_device_create_queue(device_, address_space_, &queue2_info, queue2.out()),
              MAGMA_STATUS_SUCCESS);

    ScopedSemaphore cross_tl;
    ASSERT_EQ(CreateTimelineSemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, 0, &cross_tl),
              MAGMA_STATUS_SUCCESS);

    auto addr_info = MakeSubmitAddressSpaceInfo(cmd_gpu_va_, 256);
    auto filler = MakeSubmitInfo(&addr_info);

    uint64_t point = 0;
    for (int i = 0; i < 50; i++) {
        ScopedSemaphore done_sem;
        ASSERT_EQ(CreateBinarySemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, &done_sem),
                  MAGMA_STATUS_SUCCESS);

        for (int f = 0; f < 4; f++) {
            ASSERT_EQ(magma_queue_submit(queue_, &filler), MAGMA_STATUS_SUCCESS);
        }

        point++;
        auto sig_submit = filler;
        magma_semaphore_t tl_raw = cross_tl.get();
        sig_submit.sync_info.num_signal_semaphores = 1;
        sig_submit.sync_info.signal_semaphores = &tl_raw;
        sig_submit.sync_info.signal_points = &point;
        ASSERT_EQ(magma_queue_submit(queue_, &sig_submit), MAGMA_STATUS_SUCCESS);

        auto wait_submit = filler;
        magma_semaphore_t done_raw = done_sem.get();
        wait_submit.sync_info.num_wait_semaphores = 1;
        wait_submit.sync_info.wait_semaphores = &tl_raw;
        wait_submit.sync_info.wait_points = &point;
        wait_submit.sync_info.num_signal_semaphores = 1;
        wait_submit.sync_info.signal_semaphores = &done_raw;
        ASSERT_EQ(magma_queue_submit(queue2.get(), &wait_submit), MAGMA_STATUS_SUCCESS);

        ASSERT_EQ(magma_semaphore_wait(done_sem.get(), kDefaultWaitTimeoutNs),
                  MAGMA_STATUS_SUCCESS);
    }

    ASSERT_EQ(magma_semaphore_timeline_wait(cross_tl.get(), point, kDefaultWaitTimeoutNs, 0),
              MAGMA_STATUS_SUCCESS);
}

TEST_F(MagmaFfiTest, CrossRingAsyncBindTimelineOrdering) {
    if (!SupportsBinary() || !SupportsCpuWait()) {
        GTEST_SKIP() << "Binary semaphores with CPU wait are required";
    }
    struct magma_create_queue_info bind_queue_info = {};
    if (!FindAsyncBindQueueInfo(&bind_queue_info)) {
        GTEST_SKIP()
            << "Physical device does not advertise SPARSE_BINDING queue with timeline semaphores";
    }

    ScopedQueue bind_queue;
    ASSERT_EQ(magma_device_create_queue(device_, address_space_, &bind_queue_info,
                                        bind_queue.out()),
              MAGMA_STATUS_SUCCESS);

    ScopedSemaphore bind_tl;
    ASSERT_EQ(CreateTimelineSemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, 0, &bind_tl),
              MAGMA_STATUS_SUCCESS);

    auto addr_info = MakeSubmitAddressSpaceInfo(cmd_gpu_va_, 256);
    const uint64_t buf_size = AlignVa(65536);

    uint64_t bind_point = 0;
    for (int i = 0; i < 50; i++) {
        auto buf_info = MakeCreateBufferInfo(buf_size, chosen_heap_mask_, chosen_cache_mode_, 0,
                                             static_cast<uint32_t>(va_alignment_));
        ScopedBuffer tmp_buf;
        ASSERT_EQ(magma_device_create_buffer(device_, &buf_info, tmp_buf.out()),
                  MAGMA_STATUS_SUCCESS);

        ScopedSemaphore done_sem;
        ASSERT_EQ(CreateBinarySemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, &done_sem),
                  MAGMA_STATUS_SUCCESS);

        const uint64_t tmp_va = AlignVa(cmd_gpu_va_ + 0x20000000ULL + i * buf_size);
        bind_point++;
        ASSERT_EQ(SubmitMapBuffer(bind_queue.get(), tmp_buf.get(), 0, tmp_va, buf_size,
                                  MAGMA_GPU_MAP_FLAGS_READ | MAGMA_GPU_MAP_FLAGS_WRITE,
                                  bind_tl.get(), bind_point),
                  MAGMA_STATUS_SUCCESS);

        auto exec_submit = MakeSubmitInfo(&addr_info);
        magma_semaphore_t tl_raw = bind_tl.get();
        magma_semaphore_t done_raw = done_sem.get();
        exec_submit.sync_info.num_wait_semaphores = 1;
        exec_submit.sync_info.wait_semaphores = &tl_raw;
        exec_submit.sync_info.wait_points = &bind_point;
        exec_submit.sync_info.num_signal_semaphores = 1;
        exec_submit.sync_info.signal_semaphores = &done_raw;
        ASSERT_EQ(magma_queue_submit(queue_, &exec_submit), MAGMA_STATUS_SUCCESS);

        ASSERT_EQ(magma_semaphore_wait(done_sem.get(), kDefaultWaitTimeoutNs),
                  MAGMA_STATUS_SUCCESS);

        bind_point++;
        ASSERT_EQ(SubmitUnmapBuffer(bind_queue.get(), tmp_va, buf_size, bind_tl.get(), bind_point),
                  MAGMA_STATUS_SUCCESS);
    }

    ASSERT_EQ(magma_semaphore_timeline_wait(bind_tl.get(), bind_point, kDefaultWaitTimeoutNs, 0),
              MAGMA_STATUS_SUCCESS);
}

TEST_F(MagmaFfiTest, ConcurrentObjectLifecycleAndSubmits) {
    if (!SupportsBinary() || !SupportsCpuWait()) {
        GTEST_SKIP() << "Binary semaphores with CPU wait are not supported";
    }

    std::atomic<bool> failed{false};

    auto worker = [this, &failed]() {
        for (int i = 0; i < 20; i++) {
            auto buf_info = MakeCreateBufferInfo(4096, chosen_heap_mask_, chosen_cache_mode_);
            ScopedBuffer buf;
            if (magma_device_create_buffer(device_, &buf_info, buf.out()) !=
                MAGMA_STATUS_SUCCESS) {
                failed.store(true);
                return;
            }
            struct magma_mapping mapping = {};
            if (magma_buffer_map(buf.get(), &mapping) != MAGMA_STATUS_SUCCESS ||
                mapping.ptr == nullptr) {
                failed.store(true);
                return;
            }
            static_cast<uint32_t*>(mapping.ptr)[0] = static_cast<uint32_t>(i);
            if (magma_buffer_unmap(buf.get()) != MAGMA_STATUS_SUCCESS) {
                failed.store(true);
                return;
            }

            ScopedSemaphore sem;
            if (CreateBinarySemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, &sem) !=
                MAGMA_STATUS_SUCCESS) {
                failed.store(true);
                return;
            }
            if (SupportsCpuSignal() &&
                magma_semaphore_signal(sem.get()) != MAGMA_STATUS_SUCCESS) {
                failed.store(true);
                return;
            }
        }
    };

    std::thread t1(worker);
    std::thread t2(worker);

    auto addr_info = MakeSubmitAddressSpaceInfo(cmd_gpu_va_, 256);
    for (int i = 0; i < 20; i++) {
        ScopedSemaphore done_sem;
        ASSERT_EQ(CreateBinarySemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, &done_sem),
                  MAGMA_STATUS_SUCCESS);

        auto submit_info = MakeSubmitInfo(&addr_info);
        magma_semaphore_t done_raw = done_sem.get();
        submit_info.sync_info.num_signal_semaphores = 1;
        submit_info.sync_info.signal_semaphores = &done_raw;
        ASSERT_EQ(magma_queue_submit(queue_, &submit_info), MAGMA_STATUS_SUCCESS);
        ASSERT_EQ(magma_semaphore_wait(done_sem.get(), kDefaultWaitTimeoutNs),
                  MAGMA_STATUS_SUCCESS);
    }

    t1.join();
    t2.join();
    EXPECT_FALSE(failed.load());
}

TEST_F(MagmaFfiTest, QueueCheckStatus) {
    // Check status on an idle healthy queue.
    const magma_status_t idle_status = magma_queue_check_status(queue_);
    if (dev_info_.vendor_id == MAGMA_VENDOR_ID_AMD ||
        dev_info_.vendor_id == MAGMA_VENDOR_ID_INTEL ||
        dev_info_.vendor_id == MAGMA_VENDOR_ID_ARM) {
        EXPECT_EQ(idle_status, MAGMA_STATUS_SUCCESS);
    } else {
        EXPECT_TRUE(idle_status == MAGMA_STATUS_SUCCESS ||
                    idle_status == MAGMA_STATUS_UNIMPLEMENTED);
    }

    // Submit a valid no-op command buffer, wait for completion, and re-check status.
    auto addr_info = MakeSubmitAddressSpaceInfo(cmd_gpu_va_, 256);
    auto submit_info = MakeSubmitInfo(&addr_info);
    ScopedSemaphore done_sem;
    magma_semaphore_t done_raw = nullptr;
    if (SupportsBinary() && SupportsCpuWait()) {
        ASSERT_EQ(CreateBinarySemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, &done_sem),
                  MAGMA_STATUS_SUCCESS);
        done_raw = done_sem.get();
        submit_info.sync_info.num_signal_semaphores = 1;
        submit_info.sync_info.signal_semaphores = &done_raw;
    }

    ASSERT_EQ(magma_queue_submit(queue_, &submit_info), MAGMA_STATUS_SUCCESS);
    if (done_raw != nullptr) {
        ASSERT_EQ(magma_semaphore_wait(done_raw, kDefaultWaitTimeoutNs), MAGMA_STATUS_SUCCESS);
    }

    const magma_status_t post_submit_status = magma_queue_check_status(queue_);
    if (dev_info_.vendor_id == MAGMA_VENDOR_ID_AMD ||
        dev_info_.vendor_id == MAGMA_VENDOR_ID_INTEL ||
        dev_info_.vendor_id == MAGMA_VENDOR_ID_ARM) {
        EXPECT_EQ(post_submit_status, MAGMA_STATUS_SUCCESS);
    } else {
        EXPECT_TRUE(post_submit_status == MAGMA_STATUS_SUCCESS ||
                    post_submit_status == MAGMA_STATUS_UNIMPLEMENTED);
    }
}

}  // namespace
}  // namespace magma_test

// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

#include <chrono>
#include <cstdint>
#include <thread>

#include <gtest/gtest.h>

#include "magma_ffi_test_fixture.h"

namespace magma_test {
namespace {

using SteadyClock = std::chrono::steady_clock;

TEST_F(MagmaFfiTest, BinarySignalWaitAndTimeouts) {
    if (!SupportsBinary() || !SupportsCpuWait()) {
        GTEST_SKIP() << "Binary semaphores with CPU wait are not supported";
    }

    ScopedSemaphore sem;
    ASSERT_EQ(CreateBinarySemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, &sem), MAGMA_STATUS_SUCCESS);

    // Zero-timeout poll on unsignaled binary semaphore must return TIMED_OUT immediately.
    EXPECT_EQ(magma_semaphore_wait(sem.get(), 0), MAGMA_STATUS_TIMED_OUT);
    EXPECT_EQ(magma_semaphore_timeline_wait(sem.get(), 0, 0,
                                            MAGMA_SEMAPHORE_WAIT_FLAGS_WAIT_PENDING),
              MAGMA_STATUS_TIMED_OUT);

    // Finite relative timeout must expire cleanly without stalling.
    auto start = SteadyClock::now();
    EXPECT_EQ(magma_semaphore_wait(sem.get(), 20000000ULL), MAGMA_STATUS_TIMED_OUT);
    EXPECT_LT(SteadyClock::now() - start, std::chrono::seconds(1));

    start = SteadyClock::now();
    EXPECT_EQ(magma_semaphore_timeline_wait(sem.get(), 0, 20000000ULL,
                                            MAGMA_SEMAPHORE_WAIT_FLAGS_WAIT_PENDING),
              MAGMA_STATUS_TIMED_OUT);
    EXPECT_LT(SteadyClock::now() - start, std::chrono::seconds(1));

    if (SupportsCpuSignal()) {
        // Threaded CPU signal wakes finite-timeout wait.
        std::thread signaler([sem_handle = sem.get()]() {
            std::this_thread::sleep_for(std::chrono::milliseconds(15));
            EXPECT_EQ(magma_semaphore_signal(sem_handle), MAGMA_STATUS_SUCCESS);
        });
        EXPECT_EQ(magma_semaphore_wait(sem.get(), 2000000000ULL), MAGMA_STATUS_SUCCESS);
        signaler.join();

        // Repeated poll after signal remains satisfied.
        EXPECT_EQ(magma_semaphore_wait(sem.get(), 0), MAGMA_STATUS_SUCCESS);
    }
}

TEST_F(MagmaFfiTest, ExportAndImportSemaphore) {
    if (!SupportsBinary() || !SupportsExportSyncFile()) {
        GTEST_SKIP() << "Binary semaphore sync file export is not supported";
    }

    ScopedSemaphore wait_sem;
    ScopedSemaphore out_sem;
    ASSERT_EQ(CreateBinarySemaphore(MAGMA_SEMAPHORE_USE_FLAGS_EXPORTABLE, &out_sem),
              MAGMA_STATUS_SUCCESS);

    auto addr_info = MakeSubmitAddressSpaceInfo(cmd_gpu_va_, 256);
    auto submit_info = MakeSubmitInfo(&addr_info);
    magma_semaphore_t wait_raw = nullptr;
    if (SupportsCpuSignal()) {
        ASSERT_EQ(CreateBinarySemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, &wait_sem),
                  MAGMA_STATUS_SUCCESS);
        ASSERT_EQ(magma_semaphore_signal(wait_sem.get()), MAGMA_STATUS_SUCCESS);
        wait_raw = wait_sem.get();
        submit_info.sync_info.num_wait_semaphores = 1;
        submit_info.sync_info.wait_semaphores = &wait_raw;
    }
    magma_semaphore_t out_raw = out_sem.get();
    submit_info.sync_info.num_signal_semaphores = 1;
    submit_info.sync_info.signal_semaphores = &out_raw;
    ASSERT_EQ(magma_queue_submit(queue_, &submit_info), MAGMA_STATUS_SUCCESS);

    struct magma_handle handle = {};
    ASSERT_EQ(magma_semaphore_export(out_sem.get(), &handle), MAGMA_STATUS_SUCCESS);
    EXPECT_GE(handle.os_handle, 0);
    EXPECT_NE(handle.handle_type, 0u);
    CloseOsHandle(handle);

    if (!SupportsImportSyncFile()) {
        if (SupportsCpuWait()) {
            ASSERT_EQ(magma_semaphore_wait(out_sem.get(), kDefaultWaitTimeoutNs),
                      MAGMA_STATUS_SUCCESS);
        }
        return;
    }

    handle = {};
    ASSERT_EQ(magma_semaphore_export(out_sem.get(), &handle), MAGMA_STATUS_SUCCESS);
    ASSERT_GE(handle.os_handle, 0);

    ScopedSemaphore imported_sem;
    ASSERT_EQ(CreateBinarySemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, &imported_sem),
              MAGMA_STATUS_SUCCESS);
    ASSERT_EQ(magma_semaphore_import(imported_sem.get(), &handle), MAGMA_STATUS_SUCCESS);

    ScopedSemaphore done_sem;
    if (SupportsCpuWait()) {
        ASSERT_EQ(CreateBinarySemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, &done_sem),
                  MAGMA_STATUS_SUCCESS);
    }

    auto wait_imported_submit = MakeSubmitInfo(&addr_info);
    magma_semaphore_t imported_raw = imported_sem.get();
    wait_imported_submit.sync_info.num_wait_semaphores = 1;
    wait_imported_submit.sync_info.wait_semaphores = &imported_raw;
    magma_semaphore_t done_raw = done_sem.get();
    if (done_raw != nullptr) {
        wait_imported_submit.sync_info.num_signal_semaphores = 1;
        wait_imported_submit.sync_info.signal_semaphores = &done_raw;
    }
    ASSERT_EQ(magma_queue_submit(queue_, &wait_imported_submit), MAGMA_STATUS_SUCCESS);

    if (done_raw != nullptr) {
        ASSERT_EQ(magma_semaphore_wait(done_raw, kDefaultWaitTimeoutNs), MAGMA_STATUS_SUCCESS);
    }
}

TEST_F(MagmaFfiTest, TimelineSignalQueryWaitAndTimeouts) {
    if (!SupportsTimeline() || !SupportsCpuWait()) {
        GTEST_SKIP() << "Timeline semaphores with CPU wait are not supported";
    }

    ScopedSemaphore timeline_in;
    ScopedSemaphore timeline_out;
    ASSERT_EQ(CreateTimelineSemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, 0, &timeline_in),
              MAGMA_STATUS_SUCCESS);
    ASSERT_EQ(CreateTimelineSemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, 0, &timeline_out),
              MAGMA_STATUS_SUCCESS);

    // Zero-timeout poll on unsignaled point returns TIMED_OUT.
    EXPECT_EQ(magma_semaphore_timeline_wait(timeline_in.get(), 1, 0, 0), MAGMA_STATUS_TIMED_OUT);
    EXPECT_EQ(magma_semaphore_timeline_wait(timeline_in.get(), 1, 0,
                                            MAGMA_SEMAPHORE_WAIT_FLAGS_WAIT_PENDING),
              MAGMA_STATUS_TIMED_OUT);

    // Finite relative timeout expires cleanly.
    auto start = SteadyClock::now();
    EXPECT_EQ(magma_semaphore_timeline_wait(timeline_in.get(), 1, 20000000ULL, 0),
              MAGMA_STATUS_TIMED_OUT);
    EXPECT_LT(SteadyClock::now() - start, std::chrono::seconds(1));

    if (SupportsCpuSignal()) {
        // Threaded CPU timeline signal wakes finite-timeout wait.
        std::thread signaler([sem = timeline_in.get()]() {
            std::this_thread::sleep_for(std::chrono::milliseconds(15));
            EXPECT_EQ(magma_semaphore_timeline_signal(sem, 2), MAGMA_STATUS_SUCCESS);
        });
        EXPECT_EQ(magma_semaphore_timeline_wait(timeline_in.get(), 2, 2000000000ULL, 0),
                  MAGMA_STATUS_SUCCESS);
        signaler.join();

        ASSERT_EQ(magma_semaphore_timeline_signal(timeline_in.get(), 5), MAGMA_STATUS_SUCCESS);
        uint64_t val = 0;
        ASSERT_EQ(magma_semaphore_timeline_query(timeline_in.get(), &val), MAGMA_STATUS_SUCCESS);
        EXPECT_EQ(val, 5u);
        ASSERT_EQ(magma_semaphore_timeline_wait(timeline_in.get(), 5, MAGMA_TIMEOUT_INFINITE, 0),
                  MAGMA_STATUS_SUCCESS);
    }

    // GPU submit waiting on timeline_in(5) (if CPU-signaled) and signaling timeline_out(42).
    auto addr_info = MakeSubmitAddressSpaceInfo(cmd_gpu_va_, 256);
    auto submit_info = MakeSubmitInfo(&addr_info);
    magma_semaphore_t wait_sem = timeline_in.get();
    uint64_t wait_point = 5;
    if (SupportsCpuSignal()) {
        submit_info.sync_info.num_wait_semaphores = 1;
        submit_info.sync_info.wait_semaphores = &wait_sem;
        submit_info.sync_info.wait_points = &wait_point;
    }
    magma_semaphore_t signal_sem = timeline_out.get();
    uint64_t signal_point = 42;
    submit_info.sync_info.num_signal_semaphores = 1;
    submit_info.sync_info.signal_semaphores = &signal_sem;
    submit_info.sync_info.signal_points = &signal_point;
    ASSERT_EQ(magma_queue_submit(queue_, &submit_info), MAGMA_STATUS_SUCCESS);

    ASSERT_EQ(magma_semaphore_timeline_wait(timeline_out.get(), 42, MAGMA_TIMEOUT_INFINITE, 0),
              MAGMA_STATUS_SUCCESS);
    // Repeated poll after completion remains satisfied (exercises cached fence/state).
    EXPECT_EQ(magma_semaphore_timeline_wait(timeline_out.get(), 42, 0, 0), MAGMA_STATUS_SUCCESS);

    uint64_t val = 0;
    ASSERT_EQ(magma_semaphore_timeline_query(timeline_out.get(), &val), MAGMA_STATUS_SUCCESS);
    EXPECT_GE(val, 42u);
}

TEST_F(MagmaFfiTest, ThreadedWaitPendingAndExport) {
    if (!SupportsBinary() || !SupportsCpuWait()) {
        GTEST_SKIP() << "Binary semaphores with CPU wait are not supported";
    }

    const bool test_timeline = SupportsTimeline();
    const magma_semaphore_use_flags_t bin_flags =
        SupportsExportSyncFile()
            ? (MAGMA_SEMAPHORE_USE_FLAGS_FENCE | MAGMA_SEMAPHORE_USE_FLAGS_EXPORTABLE)
            : MAGMA_SEMAPHORE_USE_FLAGS_FENCE;

    ScopedSemaphore binary_sem;
    ASSERT_EQ(CreateBinarySemaphore(bin_flags, &binary_sem), MAGMA_STATUS_SUCCESS);

    ScopedSemaphore timeline_sem;
    if (test_timeline) {
        ASSERT_EQ(CreateTimelineSemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, 0, &timeline_sem),
                  MAGMA_STATUS_SUCCESS);
    }

    std::thread submitter([this, bin = binary_sem.get(), tl = timeline_sem.get(), test_timeline]() {
        // Sleep 25ms so the main thread enters WAIT_PENDING before submit runs.
        std::this_thread::sleep_for(std::chrono::milliseconds(25));

        auto addr_info = MakeSubmitAddressSpaceInfo(cmd_gpu_va_, 256);
        auto submit_info = MakeSubmitInfo(&addr_info);
        magma_semaphore_t signal_sems[2] = {bin, tl};
        uint64_t signal_pts[2] = {0, 100};
        submit_info.sync_info.num_signal_semaphores = test_timeline ? 2u : 1u;
        submit_info.sync_info.signal_semaphores = signal_sems;
        if (test_timeline) {
            submit_info.sync_info.signal_points = signal_pts;
        }
        EXPECT_EQ(magma_queue_submit(queue_, &submit_info), MAGMA_STATUS_SUCCESS);
    });

    ASSERT_EQ(magma_semaphore_timeline_wait(binary_sem.get(), 0, MAGMA_TIMEOUT_INFINITE,
                                            MAGMA_SEMAPHORE_WAIT_FLAGS_WAIT_PENDING),
              MAGMA_STATUS_SUCCESS);
    ASSERT_EQ(magma_semaphore_wait(binary_sem.get(), MAGMA_TIMEOUT_INFINITE),
              MAGMA_STATUS_SUCCESS);

    if (SupportsExportSyncFile()) {
        struct magma_handle handle = {};
        ASSERT_EQ(magma_semaphore_export(binary_sem.get(), &handle), MAGMA_STATUS_SUCCESS);
        EXPECT_GE(handle.os_handle, 0);
        CloseOsHandle(handle);
    }

    if (test_timeline) {
        ASSERT_EQ(magma_semaphore_timeline_wait(timeline_sem.get(), 100, MAGMA_TIMEOUT_INFINITE,
                                                MAGMA_SEMAPHORE_WAIT_FLAGS_WAIT_PENDING),
                  MAGMA_STATUS_SUCCESS);
        ASSERT_EQ(magma_semaphore_timeline_wait(timeline_sem.get(), 100, MAGMA_TIMEOUT_INFINITE, 0),
                  MAGMA_STATUS_SUCCESS);
        uint64_t val = 0;
        ASSERT_EQ(magma_semaphore_timeline_query(timeline_sem.get(), &val), MAGMA_STATUS_SUCCESS);
        EXPECT_GE(val, 100u);
    }

    submitter.join();

    // Also verify threaded GPU submit wakes a finite-timeout wait.
    ScopedSemaphore finite_sem;
    ASSERT_EQ(CreateBinarySemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, &finite_sem),
              MAGMA_STATUS_SUCCESS);
    std::thread finite_submitter([this, sem = finite_sem.get()]() {
        std::this_thread::sleep_for(std::chrono::milliseconds(15));
        auto addr_info = MakeSubmitAddressSpaceInfo(cmd_gpu_va_, 256);
        auto submit_info = MakeSubmitInfo(&addr_info);
        magma_semaphore_t sig = sem;
        submit_info.sync_info.num_signal_semaphores = 1;
        submit_info.sync_info.signal_semaphores = &sig;
        EXPECT_EQ(magma_queue_submit(queue_, &submit_info), MAGMA_STATUS_SUCCESS);
    });
    EXPECT_EQ(magma_semaphore_wait(finite_sem.get(), 2000000000ULL), MAGMA_STATUS_SUCCESS);
    finite_submitter.join();
}

TEST_F(MagmaFfiTest, SemaphoreWaitManyBinary) {
    if (!SupportsBinary() || !SupportsCpuWait()) {
        GTEST_SKIP() << "Binary semaphores with CPU wait are not supported";
    }

    // 1. Edge cases: count == 0 and invalid arguments.
    EXPECT_EQ(magma_semaphore_wait_many(nullptr, nullptr, 0, 0, 0), MAGMA_STATUS_SUCCESS);
    EXPECT_EQ(magma_semaphore_wait_many(nullptr, nullptr, 1, 0, 0), MAGMA_STATUS_INVALID_ARGS);

    ScopedSemaphore sem0;
    ScopedSemaphore sem1;
    ASSERT_EQ(CreateBinarySemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, &sem0), MAGMA_STATUS_SUCCESS);
    ASSERT_EQ(CreateBinarySemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, &sem1), MAGMA_STATUS_SUCCESS);
    magma_semaphore_t bin_sems[2] = {sem0.get(), sem1.get()};

    EXPECT_EQ(magma_semaphore_wait_many(bin_sems, nullptr, 2, 0x80000000u, 0),
              MAGMA_STATUS_INVALID_ARGS);

    // 2. Binary WAIT_ANY timeout + threaded CPU signal wake (when WAIT_ANY is advertised).
    if (SupportsWaitAny()) {
        EXPECT_EQ(magma_semaphore_wait_many(bin_sems, nullptr, 2,
                                            MAGMA_SEMAPHORE_WAIT_FLAGS_WAIT_ANY, 0),
                  MAGMA_STATUS_TIMED_OUT);
        EXPECT_EQ(magma_semaphore_wait_many(bin_sems, nullptr, 2,
                                            MAGMA_SEMAPHORE_WAIT_FLAGS_WAIT_ANY, 20000000ULL),
                  MAGMA_STATUS_TIMED_OUT);

        if (SupportsCpuSignal()) {
            std::thread signaler([sem = bin_sems[1]]() {
                std::this_thread::sleep_for(std::chrono::milliseconds(20));
                EXPECT_EQ(magma_semaphore_signal(sem), MAGMA_STATUS_SUCCESS);
            });
            EXPECT_EQ(magma_semaphore_wait_many(bin_sems, nullptr, 2,
                                                MAGMA_SEMAPHORE_WAIT_FLAGS_WAIT_ANY,
                                                MAGMA_TIMEOUT_INFINITE),
                      MAGMA_STATUS_SUCCESS);
            signaler.join();

            // WAIT_ALL still times out while bin_sems[0] is unsignaled, succeeds once signaled.
            EXPECT_EQ(magma_semaphore_wait_many(bin_sems, nullptr, 2, 0, 0),
                      MAGMA_STATUS_TIMED_OUT);
            ASSERT_EQ(magma_semaphore_signal(bin_sems[0]), MAGMA_STATUS_SUCCESS);
            EXPECT_EQ(magma_semaphore_wait_many(bin_sems, nullptr, 2, 0, MAGMA_TIMEOUT_INFINITE),
                      MAGMA_STATUS_SUCCESS);

            ASSERT_EQ(magma_semaphore_reset(bin_sems[0]), MAGMA_STATUS_SUCCESS);
            ASSERT_EQ(magma_semaphore_reset(bin_sems[1]), MAGMA_STATUS_SUCCESS);
        }
    }

    // 3. Binary GPU-submitted mixed unsubmitted + submitted WAIT_ANY and WAIT_ALL.
    auto addr_info = MakeSubmitAddressSpaceInfo(cmd_gpu_va_, 256);
    auto submit_info = MakeSubmitInfo(&addr_info);
    submit_info.sync_info.num_signal_semaphores = 1;
    submit_info.sync_info.signal_semaphores = &bin_sems[1];
    ASSERT_EQ(magma_queue_submit(queue_, &submit_info), MAGMA_STATUS_SUCCESS);

    if (SupportsWaitAny()) {
        EXPECT_EQ(magma_semaphore_wait_many(bin_sems, nullptr, 2,
                                            MAGMA_SEMAPHORE_WAIT_FLAGS_WAIT_ANY,
                                            MAGMA_TIMEOUT_INFINITE),
                  MAGMA_STATUS_SUCCESS);
    }

    submit_info.sync_info.signal_semaphores = &bin_sems[0];
    ASSERT_EQ(magma_queue_submit(queue_, &submit_info), MAGMA_STATUS_SUCCESS);

    EXPECT_EQ(magma_semaphore_wait_many(bin_sems, nullptr, 2, 0, MAGMA_TIMEOUT_INFINITE),
              MAGMA_STATUS_SUCCESS);
}

TEST_F(MagmaFfiTest, SemaphoreWaitManyTimeline) {
    if (!SupportsTimeline() || !SupportsCpuWait()) {
        GTEST_SKIP() << "Timeline semaphores with CPU wait are not supported";
    }

    ScopedSemaphore tl0;
    ScopedSemaphore tl1;
    ASSERT_EQ(CreateTimelineSemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, 0, &tl0),
              MAGMA_STATUS_SUCCESS);
    ASSERT_EQ(CreateTimelineSemaphore(MAGMA_SEMAPHORE_USE_FLAGS_FENCE, 0, &tl1),
              MAGMA_STATUS_SUCCESS);
    magma_semaphore_t tl_sems[2] = {tl0.get(), tl1.get()};

    uint64_t pts[2] = {10, 20};
    EXPECT_EQ(magma_semaphore_wait_many(tl_sems, pts, 2, 0, 0), MAGMA_STATUS_TIMED_OUT);

    if (SupportsWaitAny()) {
        EXPECT_EQ(magma_semaphore_wait_many(tl_sems, pts, 2, MAGMA_SEMAPHORE_WAIT_FLAGS_WAIT_ANY,
                                            0),
                  MAGMA_STATUS_TIMED_OUT);

        // Timeline point 0 is immediately satisfied under WAIT_ANY.
        uint64_t zero_pts[2] = {0, 20};
        EXPECT_EQ(magma_semaphore_wait_many(tl_sems, zero_pts, 2,
                                            MAGMA_SEMAPHORE_WAIT_FLAGS_WAIT_ANY, 0),
                  MAGMA_STATUS_SUCCESS);
    }

    if (SupportsCpuSignal()) {
        if (SupportsWaitAny()) {
            std::thread signaler([sem = tl_sems[1]]() {
                std::this_thread::sleep_for(std::chrono::milliseconds(20));
                EXPECT_EQ(magma_semaphore_timeline_signal(sem, 20), MAGMA_STATUS_SUCCESS);
            });
            EXPECT_EQ(magma_semaphore_wait_many(tl_sems, pts, 2,
                                                MAGMA_SEMAPHORE_WAIT_FLAGS_WAIT_ANY,
                                                MAGMA_TIMEOUT_INFINITE),
                      MAGMA_STATUS_SUCCESS);
            signaler.join();
        } else {
            ASSERT_EQ(magma_semaphore_timeline_signal(tl_sems[1], 20), MAGMA_STATUS_SUCCESS);
        }
    } else {
        auto addr_info = MakeSubmitAddressSpaceInfo(cmd_gpu_va_, 256);
        auto submit_info = MakeSubmitInfo(&addr_info);
        uint64_t sig_pt = 20;
        submit_info.sync_info.num_signal_semaphores = 1;
        submit_info.sync_info.signal_semaphores = &tl_sems[1];
        submit_info.sync_info.signal_points = &sig_pt;
        ASSERT_EQ(magma_queue_submit(queue_, &submit_info), MAGMA_STATUS_SUCCESS);
        ASSERT_EQ(magma_semaphore_timeline_wait(tl_sems[1], 20, MAGMA_TIMEOUT_INFINITE, 0),
                  MAGMA_STATUS_SUCCESS);
    }

    // WAIT_ALL still times out until tl_sems[0] reaches 10.
    EXPECT_EQ(magma_semaphore_wait_many(tl_sems, pts, 2, 0, 0), MAGMA_STATUS_TIMED_OUT);

    // GPU submit signals tl_sems[0] to 10; WAIT_PENDING | WAIT_ANY and WAIT_ALL succeed.
    auto addr_info = MakeSubmitAddressSpaceInfo(cmd_gpu_va_, 256);
    auto submit_info = MakeSubmitInfo(&addr_info);
    uint64_t sig_pt = 10;
    submit_info.sync_info.num_signal_semaphores = 1;
    submit_info.sync_info.signal_semaphores = &tl_sems[0];
    submit_info.sync_info.signal_points = &sig_pt;
    ASSERT_EQ(magma_queue_submit(queue_, &submit_info), MAGMA_STATUS_SUCCESS);

    if (SupportsWaitAny()) {
        EXPECT_EQ(magma_semaphore_wait_many(
                      tl_sems, pts, 2,
                      MAGMA_SEMAPHORE_WAIT_FLAGS_WAIT_ANY |
                          MAGMA_SEMAPHORE_WAIT_FLAGS_WAIT_PENDING,
                      MAGMA_TIMEOUT_INFINITE),
                  MAGMA_STATUS_SUCCESS);
    }

    EXPECT_EQ(magma_semaphore_wait_many(tl_sems, pts, 2, 0, MAGMA_TIMEOUT_INFINITE),
              MAGMA_STATUS_SUCCESS);
}

TEST_F(MagmaFfiTest, SemaphoreResetLifecycleAndAfterSubmit) {
    if (!SupportsBinary() || !SupportsCpuWait()) {
        GTEST_SKIP() << "Binary semaphores with CPU wait are not supported";
    }

    const magma_semaphore_use_flags_t bin_flags =
        SupportsExportSyncFile()
            ? (MAGMA_SEMAPHORE_USE_FLAGS_FENCE | MAGMA_SEMAPHORE_USE_FLAGS_EXPORTABLE)
            : MAGMA_SEMAPHORE_USE_FLAGS_FENCE;

    ScopedSemaphore wait_sem;
    ScopedSemaphore done_sem;
    ASSERT_EQ(CreateBinarySemaphore(bin_flags, &wait_sem), MAGMA_STATUS_SUCCESS);
    ASSERT_EQ(CreateBinarySemaphore(bin_flags, &done_sem), MAGMA_STATUS_SUCCESS);

    // 1. Resetting a fresh unsubmitted semaphore succeeds and leaves it unsignaled.
    ASSERT_EQ(magma_semaphore_reset(wait_sem.get()), MAGMA_STATUS_SUCCESS);
    EXPECT_EQ(magma_semaphore_wait(wait_sem.get(), 0), MAGMA_STATUS_TIMED_OUT);

    auto addr_info = MakeSubmitAddressSpaceInfo(cmd_gpu_va_, 256);
    auto filler = MakeSubmitInfo(&addr_info);

    // 2. Signal wait_sem, submit queue work waiting on wait_sem, then IMMEDIATELY
    //    reset wait_sem (vk_queue.c pattern). Ring 0's SemaphoreReset must not race
    //    ahead of the queue ring's submit.
    if (SupportsCpuSignal()) {
        for (int i = 0; i < 50; i++) {
            ASSERT_EQ(magma_semaphore_signal(wait_sem.get()), MAGMA_STATUS_SUCCESS);

            for (int f = 0; f < 4; f++) {
                ASSERT_EQ(magma_queue_submit(queue_, &filler), MAGMA_STATUS_SUCCESS);
            }

            auto submit = filler;
            magma_semaphore_t w = wait_sem.get();
            magma_semaphore_t d = done_sem.get();
            submit.sync_info.num_wait_semaphores = 1;
            submit.sync_info.wait_semaphores = &w;
            submit.sync_info.num_signal_semaphores = 1;
            submit.sync_info.signal_semaphores = &d;
            ASSERT_EQ(magma_queue_submit(queue_, &submit), MAGMA_STATUS_SUCCESS);

            ASSERT_EQ(magma_semaphore_reset(wait_sem.get()), MAGMA_STATUS_SUCCESS);
            ASSERT_EQ(magma_semaphore_wait(done_sem.get(), kDefaultWaitTimeoutNs),
                      MAGMA_STATUS_SUCCESS);
            ASSERT_EQ(magma_semaphore_reset(done_sem.get()), MAGMA_STATUS_SUCCESS);
        }
    }

    // 3. Reset a GPU-signaled semaphore that was NEVER waited on CPU, then reuse it.
    {
        auto sig_both = filler;
        magma_semaphore_t both_sems[2] = {wait_sem.get(), done_sem.get()};
        sig_both.sync_info.num_signal_semaphores = 2;
        sig_both.sync_info.signal_semaphores = both_sems;
        ASSERT_EQ(magma_queue_submit(queue_, &sig_both), MAGMA_STATUS_SUCCESS);

        ASSERT_EQ(magma_semaphore_wait(done_sem.get(), kDefaultWaitTimeoutNs),
                  MAGMA_STATUS_SUCCESS);

        ASSERT_EQ(magma_semaphore_reset(wait_sem.get()), MAGMA_STATUS_SUCCESS);
        EXPECT_EQ(magma_semaphore_wait(wait_sem.get(), 0), MAGMA_STATUS_TIMED_OUT);

        // Reuse wait_sem as a signal target after reset.
        auto reuse = filler;
        magma_semaphore_t w = wait_sem.get();
        reuse.sync_info.num_signal_semaphores = 1;
        reuse.sync_info.signal_semaphores = &w;
        ASSERT_EQ(magma_queue_submit(queue_, &reuse), MAGMA_STATUS_SUCCESS);
        ASSERT_EQ(magma_semaphore_wait(wait_sem.get(), kDefaultWaitTimeoutNs),
                  MAGMA_STATUS_SUCCESS);

        // 4. Reset GPU-signaled semaphore AFTER CPU wait (guest syncobj materialized).
        ASSERT_EQ(magma_semaphore_reset(wait_sem.get()), MAGMA_STATUS_SUCCESS);
        EXPECT_EQ(magma_semaphore_wait(wait_sem.get(), 0), MAGMA_STATUS_TIMED_OUT);

        ASSERT_EQ(magma_semaphore_reset(done_sem.get()), MAGMA_STATUS_SUCCESS);
    }
}

}  // namespace
}  // namespace magma_test

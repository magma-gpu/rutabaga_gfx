// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

#ifndef MAGMA_FFI_TEST_FIXTURE_H
#define MAGMA_FFI_TEST_FIXTURE_H

#include <cstdint>
#include <vector>

#include <gtest/gtest.h>

#include "magma.h"
#include "magma_adreno.h"
#include "magma_amdgpu.h"
#include "magma_arm.h"
#include "magma_intel.h"

namespace magma_test {

constexpr uint64_t kDefaultWaitTimeoutNs = 5000000000ULL;

uint32_t GetVendorNoopCmd(magma_vendor_id_t vendor_id);
magma_cache_mode_t PickCacheMode(magma_cache_mode_t supported, bool prefer_uncached);
void CloseOsHandle(const struct magma_handle& handle);

struct magma_enumerate_physical_devices_info MakeEnumerateInfo(
    magma_device_type_t device_types,
    magma_vendor_id_t vendor_id = MAGMA_VENDOR_ID_UNDEFINED);

struct magma_create_buffer_info MakeCreateBufferInfo(
    uint64_t size,
    uint32_t heap_mask,
    magma_cache_mode_t cache_mode,
    magma_buffer_flag_t flags = 0,
    uint32_t alignment = 4096,
    const void* p_next = nullptr);

struct magma_import_handle_info MakeImportHandleInfo(
    const struct magma_handle& handle,
    const void* p_next = nullptr);

struct magma_create_semaphore_info MakeCreateSemaphoreInfo(
    magma_semaphore_type_t type,
    magma_semaphore_use_flags_t use_flags,
    uint64_t initial_point = 0);

struct magma_submit_address_space_info MakeSubmitAddressSpaceInfo(
    uint64_t command_va,
    uint64_t length,
    const void* p_next = nullptr);

struct magma_submit_map_buffer_info MakeSubmitMapBufferInfo(
    magma_buffer_t buffer,
    uint64_t buffer_offset,
    uint64_t gpu_va,
    uint64_t size,
    magma_gpu_map_flags_t flags,
    const void* p_next = nullptr);

struct magma_submit_unmap_buffer_info MakeSubmitUnmapBufferInfo(
    uint64_t gpu_va,
    uint64_t size,
    const void* p_next = nullptr);

struct magma_submit_info MakeSubmitInfo(const void* p_next = nullptr, uint32_t flags = 0);

class ScopedBuffer {
public:
    ScopedBuffer() = default;
    explicit ScopedBuffer(magma_buffer_t handle) : handle_(handle) {}
    ~ScopedBuffer();

    ScopedBuffer(const ScopedBuffer&) = delete;
    ScopedBuffer& operator=(const ScopedBuffer&) = delete;
    ScopedBuffer(ScopedBuffer&& other) noexcept : handle_(other.handle_) {
        other.handle_ = nullptr;
    }
    ScopedBuffer& operator=(ScopedBuffer&& other) noexcept;

    magma_buffer_t get() const { return handle_; }
    magma_buffer_t* out() { return &handle_; }
    void ReleaseAndExpectSuccess();

private:
    magma_buffer_t handle_ = nullptr;
};

class ScopedSemaphore {
public:
    ScopedSemaphore() = default;
    explicit ScopedSemaphore(magma_semaphore_t handle) : handle_(handle) {}
    ~ScopedSemaphore();

    ScopedSemaphore(const ScopedSemaphore&) = delete;
    ScopedSemaphore& operator=(const ScopedSemaphore&) = delete;
    ScopedSemaphore(ScopedSemaphore&& other) noexcept : handle_(other.handle_) {
        other.handle_ = nullptr;
    }
    ScopedSemaphore& operator=(ScopedSemaphore&& other) noexcept;

    magma_semaphore_t get() const { return handle_; }
    magma_semaphore_t* out() { return &handle_; }
    void ReleaseAndExpectSuccess();

private:
    magma_semaphore_t handle_ = nullptr;
};

class ScopedQueue {
public:
    ScopedQueue() = default;
    explicit ScopedQueue(magma_queue_t handle) : handle_(handle) {}
    ~ScopedQueue();

    ScopedQueue(const ScopedQueue&) = delete;
    ScopedQueue& operator=(const ScopedQueue&) = delete;
    ScopedQueue(ScopedQueue&& other) noexcept : handle_(other.handle_) {
        other.handle_ = nullptr;
    }
    ScopedQueue& operator=(ScopedQueue&& other) noexcept;

    magma_queue_t get() const { return handle_; }
    magma_queue_t* out() { return &handle_; }
    void ReleaseAndExpectSuccess();

private:
    magma_queue_t handle_ = nullptr;
};

class MagmaFfiTest : public ::testing::Test {
protected:
    void SetUp() override;
    void TearDown() override;

    bool HasSyncCapability(magma_sync_capability_t cap) const {
        return (sync_props_.capabilities & cap) != 0;
    }
    bool SupportsBinary() const { return HasSyncCapability(MAGMA_SYNC_CAPABILITY_BINARY); }
    bool SupportsTimeline() const { return HasSyncCapability(MAGMA_SYNC_CAPABILITY_TIMELINE); }
    bool SupportsCpuWait() const { return HasSyncCapability(MAGMA_SYNC_CAPABILITY_CPU_WAIT); }
    bool SupportsCpuSignal() const { return HasSyncCapability(MAGMA_SYNC_CAPABILITY_CPU_SIGNAL); }
    bool SupportsExportSyncFile() const {
        return HasSyncCapability(MAGMA_SYNC_CAPABILITY_EXPORT_SYNC_FILE);
    }
    bool SupportsImportSyncFile() const {
        return HasSyncCapability(MAGMA_SYNC_CAPABILITY_IMPORT_SYNC_FILE);
    }
    bool SupportsWaitAny() const { return HasSyncCapability(MAGMA_SYNC_CAPABILITY_WAIT_ANY); }

    bool HasExternalHeap() const { return external_heap_mask_ != 0; }
    bool HasScanoutHeap() const { return scanout_heap_mask_ != 0; }

    // Finds a second execution queue matching advertised queue family counts and flags.
    bool FindSecondExecQueueInfo(struct magma_create_queue_info* out_info) const;

    // Finds an async bind queue (MAGMA_QUEUE_FLAGS_SPARSE_BINDING) when supported alongside
    // timeline semaphores (required for bind timelines).
    bool FindAsyncBindQueueInfo(struct magma_create_queue_info* out_info) const;

    bool SupportsAsyncBind() const {
        struct magma_create_queue_info dummy = {};
        return FindAsyncBindQueueInfo(&dummy);
    }

    uint64_t AlignVa(uint64_t va) const;

    magma_status_t CreateBinarySemaphore(magma_semaphore_use_flags_t use_flags,
                                         ScopedSemaphore* out) const;
    magma_status_t CreateTimelineSemaphore(magma_semaphore_use_flags_t use_flags,
                                           uint64_t initial_point,
                                           ScopedSemaphore* out) const;

    magma_status_t SubmitMapBuffer(magma_queue_t queue,
                                   magma_buffer_t buffer,
                                   uint64_t buffer_offset,
                                   uint64_t gpu_va,
                                   uint64_t size,
                                   magma_gpu_map_flags_t flags,
                                   magma_semaphore_t signal_sem = nullptr,
                                   uint64_t signal_point = 0) const;

    magma_status_t SubmitUnmapBuffer(magma_queue_t queue,
                                     uint64_t gpu_va,
                                     uint64_t size,
                                     magma_semaphore_t signal_sem = nullptr,
                                     uint64_t signal_point = 0) const;

    std::vector<magma_physical_device_t> physical_devices_;
    struct magma_physical_device_info dev_info_ = {};
    struct magma_memory_properties mem_props_ = {};
    struct magma_sync_properties sync_props_ = {};
    struct magma_address_space_properties as_props_ = {};
    struct magma_timestamp_properties ts_props_ = {};

    uint32_t primary_queue_family_ = 0;
    uint32_t chosen_heap_mask_ = 0;
    magma_cache_mode_t chosen_cache_mode_ = MAGMA_CACHE_MODE_NONE;
    uint32_t external_heap_mask_ = 0;
    magma_cache_mode_t external_cache_mode_ = MAGMA_CACHE_MODE_NONE;
    uint32_t scanout_heap_mask_ = 0;
    magma_cache_mode_t scanout_cache_mode_ = MAGMA_CACHE_MODE_NONE;

    magma_device_t device_ = nullptr;
    magma_address_space_t address_space_ = nullptr;
    magma_queue_t queue_ = nullptr;

    magma_buffer_t cmd_buffer_ = nullptr;
    uint64_t cmd_buffer_size_ = 4096;
    uint64_t va_alignment_ = 4096;
    uint64_t cmd_gpu_va_ = 0;
    bool cmd_buffer_mapped_ = false;
};

}  // namespace magma_test

#endif  // MAGMA_FFI_TEST_FIXTURE_H

// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

#include "magma_ffi_test_fixture.h"

#include <algorithm>
#include <cstring>

#if defined(_WIN32)
#include <windows.h>
#else
#include <unistd.h>
#endif

namespace magma_test {

uint32_t GetVendorNoopCmd(magma_vendor_id_t vendor_id) {
    switch (vendor_id) {
    case MAGMA_VENDOR_ID_AMD:
        return 0xffff1000u;  // PKT3_NOP
    case MAGMA_VENDOR_ID_INTEL:
        return 0x05000000u;  // MI_BATCH_BUFFER_END
    default:
        return 0u;
    }
}

magma_cache_mode_t PickCacheMode(magma_cache_mode_t supported, bool prefer_uncached) {
    if (prefer_uncached) {
        if (supported & MAGMA_CACHE_MODE_WRITE_COMBINING)
            return MAGMA_CACHE_MODE_WRITE_COMBINING;
        if (supported & MAGMA_CACHE_MODE_UNCACHED)
            return MAGMA_CACHE_MODE_UNCACHED;
    }
    if (supported & MAGMA_CACHE_MODE_WRITE_BACK_COHERENT)
        return MAGMA_CACHE_MODE_WRITE_BACK_COHERENT;
    if (supported & MAGMA_CACHE_MODE_WRITE_COMBINING)
        return MAGMA_CACHE_MODE_WRITE_COMBINING;
    if (supported & MAGMA_CACHE_MODE_WRITE_BACK)
        return MAGMA_CACHE_MODE_WRITE_BACK;
    if (supported & MAGMA_CACHE_MODE_UNCACHED)
        return MAGMA_CACHE_MODE_UNCACHED;
    return MAGMA_CACHE_MODE_NONE;
}

void CloseOsHandle(const struct magma_handle& handle) {
    if (handle.os_handle < 0) {
        return;
    }
#if defined(_WIN32)
    CloseHandle(reinterpret_cast<HANDLE>(static_cast<intptr_t>(handle.os_handle)));
#else
    close(static_cast<int>(handle.os_handle));
#endif
}

struct magma_enumerate_physical_devices_info MakeEnumerateInfo(
    magma_device_type_t device_types,
    magma_vendor_id_t vendor_id) {
    struct magma_enumerate_physical_devices_info info = {};
    info.header.s_type = MAGMA_STRUCTURE_TYPE_ENUMERATE_PHYSICAL_DEVICES_INFO;
    info.header.size = sizeof(info);
    info.header.p_next = nullptr;
    info.device_types = device_types;
    info.vendor_id = vendor_id;
    return info;
}

struct magma_create_buffer_info MakeCreateBufferInfo(
    uint64_t size,
    uint32_t heap_mask,
    magma_cache_mode_t cache_mode,
    magma_buffer_flag_t flags,
    uint32_t alignment,
    const void* p_next) {
    struct magma_create_buffer_info info = {};
    info.header.s_type = MAGMA_STRUCTURE_TYPE_CREATE_BUFFER_INFO;
    info.header.size = sizeof(info);
    info.header.p_next = p_next;
    info.size = size;
    info.alignment = alignment;
    info.heap_mask = heap_mask;
    info.cache_mode = cache_mode;
    info.flags = flags;
    info.vendor_flags = 0;
    return info;
}

struct magma_import_handle_info MakeImportHandleInfo(
    const struct magma_handle& handle,
    const void* p_next) {
    struct magma_import_handle_info info = {};
    info.header.s_type = MAGMA_STRUCTURE_TYPE_IMPORT_HANDLE_INFO;
    info.header.size = sizeof(info);
    info.header.p_next = p_next;
    info.handle = handle;
    return info;
}

struct magma_create_semaphore_info MakeCreateSemaphoreInfo(
    magma_semaphore_type_t type,
    magma_semaphore_use_flags_t use_flags,
    uint64_t initial_point) {
    struct magma_create_semaphore_info info = {};
    info.header.s_type = MAGMA_STRUCTURE_TYPE_CREATE_SEMAPHORE_INFO;
    info.header.size = sizeof(info);
    info.header.p_next = nullptr;
    info.semaphore_type = type;
    info.use_flags = use_flags;
    info.initial_point = initial_point;
    return info;
}

struct magma_submit_address_space_info MakeSubmitAddressSpaceInfo(
    uint64_t command_va,
    uint64_t length,
    const void* p_next) {
    struct magma_submit_address_space_info info = {};
    info.header.s_type = MAGMA_STRUCTURE_TYPE_SUBMIT_ADDRESS_SPACE_INFO;
    info.header.size = sizeof(info);
    info.header.p_next = p_next;
    info.command_va = command_va;
    info.length = length;
    return info;
}

struct magma_submit_map_buffer_info MakeSubmitMapBufferInfo(
    magma_buffer_t buffer,
    uint64_t buffer_offset,
    uint64_t gpu_va,
    uint64_t size,
    magma_gpu_map_flags_t flags,
    const void* p_next) {
    struct magma_submit_map_buffer_info info = {};
    info.header.s_type = MAGMA_STRUCTURE_TYPE_SUBMIT_MAP_BUFFER_INFO;
    info.header.size = sizeof(info);
    info.header.p_next = p_next;
    info.buffer = buffer;
    info.buffer_offset = buffer_offset;
    info.gpu_va = gpu_va;
    info.size = size;
    info.flags = flags;
    return info;
}

struct magma_submit_unmap_buffer_info MakeSubmitUnmapBufferInfo(
    uint64_t gpu_va,
    uint64_t size,
    const void* p_next) {
    struct magma_submit_unmap_buffer_info info = {};
    info.header.s_type = MAGMA_STRUCTURE_TYPE_SUBMIT_UNMAP_BUFFER_INFO;
    info.header.size = sizeof(info);
    info.header.p_next = p_next;
    info.gpu_va = gpu_va;
    info.size = size;
    return info;
}

struct magma_submit_info MakeSubmitInfo(const void* p_next, uint32_t flags) {
    struct magma_submit_info info = {};
    info.header.s_type = MAGMA_STRUCTURE_TYPE_SUBMIT_INFO;
    info.header.size = sizeof(info);
    info.header.p_next = p_next;
    info.flags = flags;
    info.sync_info.header.s_type = MAGMA_STRUCTURE_TYPE_SUBMIT_SYNC_INFO;
    info.sync_info.header.size = sizeof(info.sync_info);
    info.sync_info.header.p_next = nullptr;
    return info;
}

ScopedBuffer::~ScopedBuffer() {
    if (handle_ != nullptr) {
        EXPECT_EQ(magma_buffer_release(&handle_), MAGMA_STATUS_SUCCESS);
    }
}

ScopedBuffer& ScopedBuffer::operator=(ScopedBuffer&& other) noexcept {
    if (this != &other) {
        if (handle_ != nullptr) {
            EXPECT_EQ(magma_buffer_release(&handle_), MAGMA_STATUS_SUCCESS);
        }
        handle_ = other.handle_;
        other.handle_ = nullptr;
    }
    return *this;
}

void ScopedBuffer::ReleaseAndExpectSuccess() {
    ASSERT_NE(handle_, nullptr);
    EXPECT_EQ(magma_buffer_release(&handle_), MAGMA_STATUS_SUCCESS);
    EXPECT_EQ(handle_, nullptr);
}

ScopedSemaphore::~ScopedSemaphore() {
    if (handle_ != nullptr) {
        EXPECT_EQ(magma_semaphore_release(&handle_), MAGMA_STATUS_SUCCESS);
    }
}

ScopedSemaphore& ScopedSemaphore::operator=(ScopedSemaphore&& other) noexcept {
    if (this != &other) {
        if (handle_ != nullptr) {
            EXPECT_EQ(magma_semaphore_release(&handle_), MAGMA_STATUS_SUCCESS);
        }
        handle_ = other.handle_;
        other.handle_ = nullptr;
    }
    return *this;
}

void ScopedSemaphore::ReleaseAndExpectSuccess() {
    ASSERT_NE(handle_, nullptr);
    EXPECT_EQ(magma_semaphore_release(&handle_), MAGMA_STATUS_SUCCESS);
    EXPECT_EQ(handle_, nullptr);
}

ScopedQueue::~ScopedQueue() {
    if (handle_ != nullptr) {
        EXPECT_EQ(magma_queue_release(&handle_), MAGMA_STATUS_SUCCESS);
    }
}

ScopedQueue& ScopedQueue::operator=(ScopedQueue&& other) noexcept {
    if (this != &other) {
        if (handle_ != nullptr) {
            EXPECT_EQ(magma_queue_release(&handle_), MAGMA_STATUS_SUCCESS);
        }
        handle_ = other.handle_;
        other.handle_ = nullptr;
    }
    return *this;
}

void ScopedQueue::ReleaseAndExpectSuccess() {
    ASSERT_NE(handle_, nullptr);
    EXPECT_EQ(magma_queue_release(&handle_), MAGMA_STATUS_SUCCESS);
    EXPECT_EQ(handle_, nullptr);
}

void MagmaFfiTest::SetUp() {
    auto enum_info = MakeEnumerateInfo(MAGMA_DEVICE_TYPE_GPU);
    uint32_t count = 0;
    ASSERT_EQ(magma_enumerate_physical_devices(&enum_info, &count, nullptr),
              MAGMA_STATUS_SUCCESS);
    ASSERT_GT(count, 0u);

    physical_devices_.assign(count, nullptr);
    ASSERT_EQ(magma_enumerate_physical_devices(&enum_info, &count, physical_devices_.data()),
              MAGMA_STATUS_SUCCESS);
    ASSERT_GT(count, 0u);
    physical_devices_.resize(count);
    ASSERT_NE(physical_devices_[0], nullptr);

    ts_props_ = {};
    ts_props_.header.s_type = MAGMA_STRUCTURE_TYPE_TIMESTAMP_PROPERTIES;
    ts_props_.header.size = sizeof(ts_props_);

    as_props_ = {};
    as_props_.header.s_type = MAGMA_STRUCTURE_TYPE_ADDRESS_SPACE_PROPERTIES;
    as_props_.header.size = sizeof(as_props_);
    as_props_.header.p_next = &ts_props_;

    sync_props_ = {};
    sync_props_.header.s_type = MAGMA_STRUCTURE_TYPE_SYNC_PROPERTIES;
    sync_props_.header.size = sizeof(sync_props_);
    sync_props_.header.p_next = &as_props_;

    mem_props_ = {};
    mem_props_.header.s_type = MAGMA_STRUCTURE_TYPE_MEMORY_PROPERTIES;
    mem_props_.header.size = sizeof(mem_props_);
    mem_props_.header.p_next = &sync_props_;

    dev_info_ = {};
    dev_info_.header.s_type = MAGMA_STRUCTURE_TYPE_PHYSICAL_DEVICE_INFO;
    dev_info_.header.size = sizeof(dev_info_);
    dev_info_.header.p_next = &mem_props_;

    ASSERT_EQ(magma_physical_device_query(physical_devices_[0], &dev_info_),
              MAGMA_STATUS_SUCCESS);
    ASSERT_GT(dev_info_.queue_family_count, 0u);
    ASSERT_LE(dev_info_.queue_family_count, static_cast<uint32_t>(MAGMA_MAX_QUEUES));
    ASSERT_GT(mem_props_.memory_heap_count, 0u);
    ASSERT_LE(mem_props_.memory_heap_count, static_cast<uint32_t>(MAGMA_MAX_MEMORY_HEAPS));
    ASSERT_NE(sync_props_.capabilities, 0u);
    ASSERT_GT(as_props_.va_size, 0u);

    // Pick a primary execution queue family from advertised capabilities.
    bool found_primary_queue = false;
    for (uint32_t i = 0; i < dev_info_.queue_family_count; i++) {
        const auto& qf = dev_info_.queue_families[i];
        if (qf.queue_count > 0 &&
            (qf.queue_flags & (MAGMA_QUEUE_FLAGS_GRAPHICS | MAGMA_QUEUE_FLAGS_COMPUTE)) != 0) {
            primary_queue_family_ = i;
            found_primary_queue = true;
            break;
        }
    }
    if (!found_primary_queue) {
        for (uint32_t i = 0; i < dev_info_.queue_family_count; i++) {
            if (dev_info_.queue_families[i].queue_count > 0) {
                primary_queue_family_ = i;
                found_primary_queue = true;
                break;
            }
        }
    }
    ASSERT_TRUE(found_primary_queue);

    // Discover CPU-visible, external, and scanout heaps without assuming optional ones exist.
    bool chosen_is_device_local = false;
    bool external_is_device_local = false;
    bool scanout_is_device_local = false;
    for (uint32_t i = 0; i < mem_props_.memory_heap_count; i++) {
        const struct magma_heap& h = mem_props_.memory_heaps[i];
        if (!(h.heap_flags & MAGMA_HEAP_FLAG_CPU_VISIBLE_BIT)) {
            continue;
        }
        const uint32_t mask = 1u << i;
        const bool is_device_local = (h.heap_flags & MAGMA_HEAP_FLAG_DEVICE_LOCAL_BIT) != 0;
        if (chosen_heap_mask_ == 0 || (is_device_local && !chosen_is_device_local)) {
            chosen_heap_mask_ = mask;
            chosen_cache_mode_ = PickCacheMode(h.supported_cache_modes, false);
            chosen_is_device_local = is_device_local;
        }
        if ((h.supported_flags & MAGMA_BUFFER_FLAG_EXTERNAL) != 0 &&
            (external_heap_mask_ == 0 || (is_device_local && !external_is_device_local))) {
            external_heap_mask_ = mask;
            external_cache_mode_ = PickCacheMode(h.supported_cache_modes, false);
            external_is_device_local = is_device_local;
        }
        const magma_buffer_flag_t scanout_req =
            MAGMA_BUFFER_FLAG_EXTERNAL | MAGMA_BUFFER_FLAG_SCANOUT;
        if ((h.supported_flags & scanout_req) == scanout_req &&
            (scanout_heap_mask_ == 0 || (is_device_local && !scanout_is_device_local))) {
            scanout_heap_mask_ = mask;
            scanout_cache_mode_ = PickCacheMode(h.supported_cache_modes, true);
            scanout_is_device_local = is_device_local;
        }
    }
    ASSERT_NE(chosen_heap_mask_, 0u);
    ASSERT_NE(chosen_cache_mode_, MAGMA_CACHE_MODE_NONE);

    ASSERT_EQ(magma_physical_device_create_device(physical_devices_[0], &device_),
              MAGMA_STATUS_SUCCESS);
    ASSERT_NE(device_, nullptr);

    ASSERT_EQ(magma_device_create_address_space(device_, &address_space_), MAGMA_STATUS_SUCCESS);
    ASSERT_NE(address_space_, nullptr);

    if ((dev_info_.flags & MAGMA_PHYSICAL_DEVICE_FLAGS_DYNAMIC_ADDRESS_SPACE) != 0) {
        struct magma_address_space_properties live_as_props = {};
        ASSERT_EQ(magma_address_space_get_properties(address_space_, &live_as_props),
                  MAGMA_STATUS_SUCCESS);
        ASSERT_GT(live_as_props.va_size, 0u);
        as_props_ = live_as_props;
    }

    struct magma_create_queue_info queue_info = {};
    queue_info.queue_family_idx = primary_queue_family_;
    queue_info.priority = MAGMA_QUEUE_PRIORITY_MEDIUM;
    queue_info.flags = 0;
    ASSERT_EQ(magma_device_create_queue(device_, address_space_, &queue_info, &queue_),
              MAGMA_STATUS_SUCCESS);
    ASSERT_NE(queue_, nullptr);

    va_alignment_ = std::max<uint64_t>(as_props_.mem_alignment, 4096ULL);
    cmd_buffer_size_ = va_alignment_;
    cmd_gpu_va_ = AlignVa(std::max<uint64_t>(as_props_.va_start, 0x20000000ULL));

    auto buf_info =
        MakeCreateBufferInfo(cmd_buffer_size_, chosen_heap_mask_, chosen_cache_mode_, 0,
                             static_cast<uint32_t>(va_alignment_));
    ASSERT_EQ(magma_device_create_buffer(device_, &buf_info, &cmd_buffer_), MAGMA_STATUS_SUCCESS);
    ASSERT_NE(cmd_buffer_, nullptr);

    struct magma_mapping mapping = {};
    ASSERT_EQ(magma_buffer_map(cmd_buffer_, &mapping), MAGMA_STATUS_SUCCESS);
    ASSERT_NE(mapping.ptr, nullptr);
    ASSERT_GE(mapping.size, cmd_buffer_size_);

    const uint32_t noop_cmd = GetVendorNoopCmd(dev_info_.vendor_id);
    auto* words = static_cast<uint32_t*>(mapping.ptr);
    for (size_t i = 0; i < mapping.size / sizeof(uint32_t); i++) {
        words[i] = noop_cmd;
    }
    ASSERT_EQ(magma_buffer_unmap(cmd_buffer_), MAGMA_STATUS_SUCCESS);

    ASSERT_EQ(magma_address_space_map_buffer(
                  address_space_, cmd_buffer_, 0, cmd_gpu_va_, cmd_buffer_size_,
                  MAGMA_GPU_MAP_FLAGS_READ | MAGMA_GPU_MAP_FLAGS_WRITE |
                      MAGMA_GPU_MAP_FLAGS_EXECUTE),
              MAGMA_STATUS_SUCCESS);
    cmd_buffer_mapped_ = true;
}

void MagmaFfiTest::TearDown() {
    if (cmd_buffer_mapped_ && address_space_ != nullptr) {
        EXPECT_EQ(
            magma_address_space_unmap_buffer(address_space_, cmd_gpu_va_, cmd_buffer_size_),
            MAGMA_STATUS_SUCCESS);
        cmd_buffer_mapped_ = false;
    }
    if (cmd_buffer_ != nullptr) {
        EXPECT_EQ(magma_buffer_release(&cmd_buffer_), MAGMA_STATUS_SUCCESS);
        EXPECT_EQ(cmd_buffer_, nullptr);
    }
    if (queue_ != nullptr) {
        EXPECT_EQ(magma_queue_release(&queue_), MAGMA_STATUS_SUCCESS);
        EXPECT_EQ(queue_, nullptr);
    }
    if (address_space_ != nullptr) {
        EXPECT_EQ(magma_address_space_release(&address_space_), MAGMA_STATUS_SUCCESS);
        EXPECT_EQ(address_space_, nullptr);
    }
    if (device_ != nullptr) {
        EXPECT_EQ(magma_device_release(&device_), MAGMA_STATUS_SUCCESS);
        EXPECT_EQ(device_, nullptr);
    }
    for (auto& phys : physical_devices_) {
        if (phys != nullptr) {
            EXPECT_EQ(magma_physical_device_release(&phys), MAGMA_STATUS_SUCCESS);
            EXPECT_EQ(phys, nullptr);
        }
    }
    physical_devices_.clear();
}

bool MagmaFfiTest::FindSecondExecQueueInfo(struct magma_create_queue_info* out_info) const {
    if (dev_info_.queue_family_count == 0) {
        return false;
    }
    if (dev_info_.queue_families[primary_queue_family_].queue_count >= 2) {
        *out_info = {};
        out_info->queue_family_idx = primary_queue_family_;
        out_info->priority = MAGMA_QUEUE_PRIORITY_MEDIUM;
        out_info->flags = 0;
        return true;
    }
    for (uint32_t i = 0; i < dev_info_.queue_family_count; i++) {
        if (i == primary_queue_family_) {
            continue;
        }
        const auto& qf = dev_info_.queue_families[i];
        if (qf.queue_count >= 1 &&
            (qf.queue_flags & (MAGMA_QUEUE_FLAGS_GRAPHICS | MAGMA_QUEUE_FLAGS_COMPUTE)) != 0) {
            *out_info = {};
            out_info->queue_family_idx = i;
            out_info->priority = MAGMA_QUEUE_PRIORITY_MEDIUM;
            out_info->flags = 0;
            return true;
        }
    }
    return false;
}

bool MagmaFfiTest::FindAsyncBindQueueInfo(struct magma_create_queue_info* out_info) const {
    if (!SupportsTimeline()) {
        return false;
    }
    // Prefer a dedicated SPARSE_BINDING-only family if advertised.
    for (uint32_t i = 0; i < dev_info_.queue_family_count; i++) {
        const auto& qf = dev_info_.queue_families[i];
        if (qf.queue_count >= 1 && qf.queue_flags == MAGMA_QUEUE_FLAGS_SPARSE_BINDING) {
            *out_info = {};
            out_info->queue_family_idx = i;
            out_info->priority = MAGMA_QUEUE_PRIORITY_MEDIUM;
            out_info->flags = MAGMA_QUEUE_FLAGS_SPARSE_BINDING;
            return true;
        }
    }
    for (uint32_t i = 0; i < dev_info_.queue_family_count; i++) {
        const auto& qf = dev_info_.queue_families[i];
        if (qf.queue_count >= 1 && (qf.queue_flags & MAGMA_QUEUE_FLAGS_SPARSE_BINDING) != 0) {
            *out_info = {};
            out_info->queue_family_idx = i;
            out_info->priority = MAGMA_QUEUE_PRIORITY_MEDIUM;
            out_info->flags = MAGMA_QUEUE_FLAGS_SPARSE_BINDING;
            return true;
        }
    }
    return false;
}

uint64_t MagmaFfiTest::AlignVa(uint64_t va) const {
    const uint64_t mask = va_alignment_ - 1;
    return (va + mask) & ~mask;
}

magma_status_t MagmaFfiTest::CreateBinarySemaphore(magma_semaphore_use_flags_t use_flags,
                                                   ScopedSemaphore* out) const {
    auto info = MakeCreateSemaphoreInfo(MAGMA_SEMAPHORE_TYPE_BINARY, use_flags, 0);
    return magma_device_create_semaphore(device_, &info, out->out());
}

magma_status_t MagmaFfiTest::CreateTimelineSemaphore(magma_semaphore_use_flags_t use_flags,
                                                     uint64_t initial_point,
                                                     ScopedSemaphore* out) const {
    auto info = MakeCreateSemaphoreInfo(MAGMA_SEMAPHORE_TYPE_TIMELINE, use_flags, initial_point);
    return magma_device_create_semaphore(device_, &info, out->out());
}

magma_status_t MagmaFfiTest::SubmitMapBuffer(magma_queue_t queue,
                                             magma_buffer_t buffer,
                                             uint64_t buffer_offset,
                                             uint64_t gpu_va,
                                             uint64_t size,
                                             magma_gpu_map_flags_t flags,
                                             magma_semaphore_t signal_sem,
                                             uint64_t signal_point) const {
    auto map_info = MakeSubmitMapBufferInfo(buffer, buffer_offset, gpu_va, size, flags);
    auto submit_info = MakeSubmitInfo(&map_info);
    if (signal_sem != nullptr) {
        submit_info.sync_info.num_signal_semaphores = 1;
        submit_info.sync_info.signal_semaphores = &signal_sem;
        if (signal_point > 0) {
            submit_info.sync_info.signal_points = &signal_point;
        }
    }
    return magma_queue_submit(queue, &submit_info);
}

magma_status_t MagmaFfiTest::SubmitUnmapBuffer(magma_queue_t queue,
                                               uint64_t gpu_va,
                                               uint64_t size,
                                               magma_semaphore_t signal_sem,
                                               uint64_t signal_point) const {
    auto unmap_info = MakeSubmitUnmapBufferInfo(gpu_va, size);
    auto submit_info = MakeSubmitInfo(&unmap_info);
    if (signal_sem != nullptr) {
        submit_info.sync_info.num_signal_semaphores = 1;
        submit_info.sync_info.signal_semaphores = &signal_sem;
        if (signal_point > 0) {
            submit_info.sync_info.signal_points = &signal_point;
        }
    }
    return magma_queue_submit(queue, &submit_info);
}

}  // namespace magma_test

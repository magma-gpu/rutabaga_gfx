// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

#include <cstring>
#include <vector>

#include <gtest/gtest.h>

#include "magma_ffi_test_fixture.h"

namespace magma_test {
namespace {

void ReleasePhysicalDevices(std::vector<magma_physical_device_t>* devices) {
    for (auto& dev : *devices) {
        if (dev != nullptr) {
            EXPECT_EQ(magma_physical_device_release(&dev), MAGMA_STATUS_SUCCESS);
            EXPECT_EQ(dev, nullptr);
        }
    }
    devices->clear();
}

TEST(MagmaEnumerateTest, EnumerateAndIncompleteCapacity) {
    auto enum_info = MakeEnumerateInfo(MAGMA_DEVICE_TYPE_GPU);

    uint32_t count = 0;
    ASSERT_EQ(magma_enumerate_physical_devices(&enum_info, &count, nullptr),
              MAGMA_STATUS_SUCCESS);
    ASSERT_GT(count, 0u);

    // Zero-capacity buffer with non-null output must report INCOMPLETE.
    uint32_t zero_cap = 0;
    magma_physical_device_t dummy = nullptr;
    EXPECT_EQ(magma_enumerate_physical_devices(&enum_info, &zero_cap, &dummy),
              MAGMA_STATUS_INCOMPLETE);
    EXPECT_EQ(zero_cap, 0u);
    EXPECT_EQ(dummy, nullptr);

    std::vector<magma_physical_device_t> devices(count, nullptr);
    uint32_t enumerated = count;
    ASSERT_EQ(magma_enumerate_physical_devices(&enum_info, &enumerated, devices.data()),
              MAGMA_STATUS_SUCCESS);
    ASSERT_EQ(enumerated, count);
    EXPECT_NE(devices[0], nullptr);
    ReleasePhysicalDevices(&devices);

    // NULL info enumerates all available devices without filtering.
    uint32_t unfiltered_count = 0;
    ASSERT_EQ(magma_enumerate_physical_devices(nullptr, &unfiltered_count, nullptr),
              MAGMA_STATUS_SUCCESS);
    EXPECT_GE(unfiltered_count, count);
}

TEST(MagmaEnumerateTest, ValidationRejectsInvalidArgs) {
    auto valid_info = MakeEnumerateInfo(MAGMA_DEVICE_TYPE_GPU);

    EXPECT_EQ(magma_enumerate_physical_devices(&valid_info, nullptr, nullptr),
              MAGMA_STATUS_INVALID_ARGS);

    uint32_t count = 0;
    auto bad_stype = valid_info;
    bad_stype.header.s_type = static_cast<magma_structure_type_t>(0xdeadbeefu);
    EXPECT_EQ(magma_enumerate_physical_devices(&bad_stype, &count, nullptr),
              MAGMA_STATUS_INVALID_ARGS);

    auto bad_flags = valid_info;
    bad_flags.flags = 1;
    EXPECT_EQ(magma_enumerate_physical_devices(&bad_flags, &count, nullptr),
              MAGMA_STATUS_INVALID_ARGS);

    // Invalid MagmaVendorId discriminant must be rejected safely.
    auto bad_vendor = valid_info;
    bad_vendor.vendor_id = static_cast<magma_vendor_id_t>(0xffffu);
    EXPECT_EQ(magma_enumerate_physical_devices(&bad_vendor, &count, nullptr),
              MAGMA_STATUS_INVALID_ARGS);
}

TEST(MagmaEnumerateTest, FilterByDeviceTypeAndVendor) {
    uint32_t count = 0;
    ASSERT_EQ(magma_enumerate_physical_devices(nullptr, &count, nullptr), MAGMA_STATUS_SUCCESS);
    ASSERT_GT(count, 0u);

    std::vector<magma_physical_device_t> devices(count, nullptr);
    ASSERT_EQ(magma_enumerate_physical_devices(nullptr, &count, devices.data()),
              MAGMA_STATUS_SUCCESS);
    ASSERT_GT(count, 0u);

    struct magma_physical_device_info dev_info = {};
    dev_info.header.s_type = MAGMA_STRUCTURE_TYPE_PHYSICAL_DEVICE_INFO;
    dev_info.header.size = sizeof(dev_info);
    ASSERT_EQ(magma_physical_device_query(devices[0], &dev_info), MAGMA_STATUS_SUCCESS);
    const magma_vendor_id_t actual_vendor = dev_info.vendor_id;
    ReleasePhysicalDevices(&devices);

    // Filtering by GPU + actual vendor must return at least one matching device.
    auto matching_info = MakeEnumerateInfo(MAGMA_DEVICE_TYPE_GPU, actual_vendor);
    uint32_t matching_count = 0;
    ASSERT_EQ(magma_enumerate_physical_devices(&matching_info, &matching_count, nullptr),
              MAGMA_STATUS_SUCCESS);
    ASSERT_GT(matching_count, 0u);

    std::vector<magma_physical_device_t> matched(matching_count, nullptr);
    ASSERT_EQ(magma_enumerate_physical_devices(&matching_info, &matching_count, matched.data()),
              MAGMA_STATUS_SUCCESS);
    for (uint32_t i = 0; i < matching_count; i++) {
        struct magma_physical_device_info info = {};
        info.header.s_type = MAGMA_STRUCTURE_TYPE_PHYSICAL_DEVICE_INFO;
        info.header.size = sizeof(info);
        ASSERT_EQ(magma_physical_device_query(matched[i], &info), MAGMA_STATUS_SUCCESS);
        EXPECT_EQ(info.vendor_id, actual_vendor);
    }
    ReleasePhysicalDevices(&matched);

    // Filtering by a different vendor must only return devices from that vendor (typically 0).
    const magma_vendor_id_t other_vendor =
        (actual_vendor == MAGMA_VENDOR_ID_QUALCOMM) ? MAGMA_VENDOR_ID_AMD
                                                    : MAGMA_VENDOR_ID_QUALCOMM;
    auto other_info = MakeEnumerateInfo(MAGMA_DEVICE_TYPE_GPU, other_vendor);
    uint32_t other_count = 0;
    ASSERT_EQ(magma_enumerate_physical_devices(&other_info, &other_count, nullptr),
              MAGMA_STATUS_SUCCESS);
    if (other_count > 0) {
        std::vector<magma_physical_device_t> others(other_count, nullptr);
        ASSERT_EQ(magma_enumerate_physical_devices(&other_info, &other_count, others.data()),
                  MAGMA_STATUS_SUCCESS);
        for (uint32_t i = 0; i < other_count; i++) {
            struct magma_physical_device_info info = {};
            info.header.s_type = MAGMA_STRUCTURE_TYPE_PHYSICAL_DEVICE_INFO;
            info.header.size = sizeof(info);
            ASSERT_EQ(magma_physical_device_query(others[i], &info), MAGMA_STATUS_SUCCESS);
            EXPECT_EQ(info.vendor_id, other_vendor);
        }
        ReleasePhysicalDevices(&others);
    }

    // NPU-only filter returns 0 devices on GPU-only hosts.
    auto npu_info = MakeEnumerateInfo(MAGMA_DEVICE_TYPE_NPU);
    uint32_t npu_count = 0;
    EXPECT_EQ(magma_enumerate_physical_devices(&npu_info, &npu_count, nullptr),
              MAGMA_STATUS_SUCCESS);
    EXPECT_EQ(npu_count, 0u);

#if !defined(__Fuchsia__)
    // Chained fuchsia enumerate info in p_next must parse cleanly on non-Fuchsia hosts.
    struct magma_fuchsia_enumerate_info fuchsia_info = {};
    fuchsia_info.header.s_type = MAGMA_STRUCTURE_TYPE_FUCHSIA_ENUMERATE_INFO;
    fuchsia_info.header.size = sizeof(fuchsia_info);
    fuchsia_info.directory_channel = 0x1234;

    auto chained_info = MakeEnumerateInfo(MAGMA_DEVICE_TYPE_GPU);
    chained_info.header.p_next = &fuchsia_info;
    uint32_t chained_count = 0;
    EXPECT_EQ(magma_enumerate_physical_devices(&chained_info, &chained_count, nullptr),
              MAGMA_STATUS_SUCCESS);
    EXPECT_GT(chained_count, 0u);
#endif
}

TEST_F(MagmaFfiTest, PhysicalDeviceProperties) {
    const bool valid_vendor = dev_info_.vendor_id == MAGMA_VENDOR_ID_AMD ||
                              dev_info_.vendor_id == MAGMA_VENDOR_ID_ARM ||
                              dev_info_.vendor_id == MAGMA_VENDOR_ID_INTEL ||
                              dev_info_.vendor_id == MAGMA_VENDOR_ID_QUALCOMM ||
                              dev_info_.vendor_id == MAGMA_VENDOR_ID_VIRT_GPU;
    EXPECT_TRUE(valid_vendor) << "Unexpected vendor_id: 0x" << std::hex << dev_info_.vendor_id;

    EXPECT_GT(dev_info_.queue_family_count, 0u);
    for (uint32_t i = 0; i < dev_info_.queue_family_count; i++) {
        EXPECT_GT(dev_info_.queue_families[i].queue_count, 0u);
        EXPECT_NE(dev_info_.queue_families[i].queue_flags, 0u);
    }

    EXPECT_GT(mem_props_.memory_heap_count, 0u);
    EXPECT_LE(mem_props_.memory_heap_count, static_cast<uint32_t>(MAGMA_MAX_MEMORY_HEAPS));
    for (uint32_t i = 0; i < mem_props_.memory_heap_count; i++) {
        const struct magma_heap& h = mem_props_.memory_heaps[i];
        EXPECT_GT(h.heap_size, 0u);
        if (h.heap_flags & MAGMA_HEAP_FLAG_CPU_VISIBLE_BIT) {
            EXPECT_NE(h.supported_cache_modes, MAGMA_CACHE_MODE_NONE);
        } else {
            EXPECT_EQ(h.supported_cache_modes, MAGMA_CACHE_MODE_NONE);
        }

        struct magma_heap_budget budget = {};
        EXPECT_EQ(magma_device_get_memory_budget(device_, i, &budget), MAGMA_STATUS_SUCCESS);
    }

    struct magma_heap_budget invalid_budget = {};
    EXPECT_NE(
        magma_device_get_memory_budget(device_, mem_props_.memory_heap_count, &invalid_budget),
        MAGMA_STATUS_SUCCESS);

    EXPECT_NE(sync_props_.capabilities, 0u);
    EXPECT_GT(as_props_.va_size, 0u);

    EXPECT_EQ(magma_physical_device_query(physical_devices_[0], nullptr),
              MAGMA_STATUS_INVALID_ARGS);

    struct magma_structure_type_header bad_query = {};
    bad_query.s_type = static_cast<magma_structure_type_t>(0xdeadbeef);
    bad_query.size = sizeof(bad_query);
    EXPECT_EQ(magma_physical_device_query(physical_devices_[0], &bad_query),
              MAGMA_STATUS_INVALID_ARGS);
}

TEST_F(MagmaFfiTest, VendorQuery) {
    uint64_t query_id = 0;
    uint64_t wrong_vendor_query_id = 0;
    size_t expected_size = 0;
    switch (dev_info_.vendor_id) {
    case MAGMA_VENDOR_ID_AMD:
        query_id = MAGMA_AMDGPU_QUERY_DEVICE_INFO;
        wrong_vendor_query_id = MAGMA_INTEL_QUERY_DEVICE_INFO;
        expected_size = sizeof(struct magma_amdgpu_device_info);
        break;
    case MAGMA_VENDOR_ID_INTEL:
        query_id = MAGMA_INTEL_QUERY_DEVICE_INFO;
        wrong_vendor_query_id = MAGMA_AMDGPU_QUERY_DEVICE_INFO;
        expected_size = sizeof(struct magma_intel_device_info);
        break;
    case MAGMA_VENDOR_ID_QUALCOMM:
        query_id = MAGMA_ADRENO_QUERY_DEVICE_INFO;
        wrong_vendor_query_id = MAGMA_INTEL_QUERY_DEVICE_INFO;
        expected_size = sizeof(struct magma_adreno_device_info);
        break;
    case MAGMA_VENDOR_ID_ARM:
        query_id = MAGMA_ARM_QUERY_DEVICE_INFO;
        wrong_vendor_query_id = MAGMA_INTEL_QUERY_DEVICE_INFO;
        expected_size = sizeof(struct magma_arm_device_info);
        break;
    default:
        break;
    }

    if (query_id != 0) {
        // 1. Size probe (buffer == NULL).
        struct magma_vendor_query probe_query = {};
        probe_query.header.s_type = MAGMA_STRUCTURE_TYPE_VENDOR_QUERY;
        probe_query.header.size = sizeof(probe_query);
        probe_query.query_id = query_id;
        ASSERT_EQ(magma_physical_device_query(physical_devices_[0], &probe_query),
                  MAGMA_STATUS_SUCCESS);
        EXPECT_EQ(probe_query.buffer_size, expected_size);

        // 2. Zero-capacity non-NULL buffer must return INCOMPLETE with required size.
        uint8_t dummy_byte = 0;
        struct magma_vendor_query zero_buf_query = {};
        zero_buf_query.header.s_type = MAGMA_STRUCTURE_TYPE_VENDOR_QUERY;
        zero_buf_query.header.size = sizeof(zero_buf_query);
        zero_buf_query.query_id = query_id;
        zero_buf_query.buffer_size = 0;
        zero_buf_query.buffer = &dummy_byte;
        EXPECT_EQ(magma_physical_device_query(physical_devices_[0], &zero_buf_query),
                  MAGMA_STATUS_INCOMPLETE);
        EXPECT_EQ(zero_buf_query.buffer_size, expected_size);

        // 3. Chained core + vendor query (sync_properties -> vendor_query).
        std::vector<uint8_t> payload(expected_size, 0);
        struct magma_vendor_query full_query = {};
        full_query.header.s_type = MAGMA_STRUCTURE_TYPE_VENDOR_QUERY;
        full_query.header.size = sizeof(full_query);
        full_query.query_id = query_id;
        full_query.buffer_size = expected_size;
        full_query.buffer = payload.data();

        struct magma_sync_properties sync_props = {};
        sync_props.header.s_type = MAGMA_STRUCTURE_TYPE_SYNC_PROPERTIES;
        sync_props.header.size = sizeof(sync_props);
        sync_props.header.p_next = &full_query;

        ASSERT_EQ(magma_physical_device_query(physical_devices_[0], &sync_props),
                  MAGMA_STATUS_SUCCESS);
        EXPECT_EQ(sync_props.capabilities, sync_props_.capabilities);
        EXPECT_EQ(full_query.buffer_size, expected_size);

        if (dev_info_.vendor_id == MAGMA_VENDOR_ID_INTEL) {
            struct magma_intel_device_info intel_info_chained = {};
            struct magma_vendor_query hwconfig_probe = {};
            hwconfig_probe.header.s_type = MAGMA_STRUCTURE_TYPE_VENDOR_QUERY;
            hwconfig_probe.header.size = sizeof(hwconfig_probe);
            hwconfig_probe.query_id = MAGMA_INTEL_QUERY_HWCONFIG;

            struct magma_vendor_query intel_chained = {};
            intel_chained.header.s_type = MAGMA_STRUCTURE_TYPE_VENDOR_QUERY;
            intel_chained.header.size = sizeof(intel_chained);
            intel_chained.header.p_next = &hwconfig_probe;
            intel_chained.query_id = MAGMA_INTEL_QUERY_DEVICE_INFO;
            intel_chained.buffer_size = sizeof(intel_info_chained);
            intel_chained.buffer = &intel_info_chained;

            ASSERT_EQ(magma_physical_device_query(physical_devices_[0], &intel_chained),
                      MAGMA_STATUS_SUCCESS);
            EXPECT_EQ(intel_chained.buffer_size, sizeof(intel_info_chained));
            EXPECT_EQ(std::memcmp(&intel_info_chained, payload.data(), expected_size), 0);

            if (hwconfig_probe.buffer_size > 0) {
                std::vector<uint8_t> hwcfg(static_cast<size_t>(hwconfig_probe.buffer_size), 0);
                struct magma_vendor_query hwconfig_full = {};
                hwconfig_full.header.s_type = MAGMA_STRUCTURE_TYPE_VENDOR_QUERY;
                hwconfig_full.header.size = sizeof(hwconfig_full);
                hwconfig_full.query_id = MAGMA_INTEL_QUERY_HWCONFIG;
                hwconfig_full.buffer_size = hwconfig_probe.buffer_size;
                hwconfig_full.buffer = hwcfg.data();
                ASSERT_EQ(magma_physical_device_query(physical_devices_[0], &hwconfig_full),
                          MAGMA_STATUS_SUCCESS);
                EXPECT_EQ(hwconfig_full.buffer_size, hwconfig_probe.buffer_size);
            }
        }

        // 4. Oversized buffer must report exact payload size.
        std::vector<uint8_t> oversized_buf(expected_size + 64, 0);
        struct magma_vendor_query oversized_query = {};
        oversized_query.header.s_type = MAGMA_STRUCTURE_TYPE_VENDOR_QUERY;
        oversized_query.header.size = sizeof(oversized_query);
        oversized_query.query_id = query_id;
        oversized_query.buffer_size = oversized_buf.size();
        oversized_query.buffer = oversized_buf.data();
        ASSERT_EQ(magma_physical_device_query(physical_devices_[0], &oversized_query),
                  MAGMA_STATUS_SUCCESS);
        EXPECT_EQ(oversized_query.buffer_size, expected_size);
        EXPECT_EQ(std::memcmp(oversized_buf.data(), payload.data(), expected_size), 0);

        // 5. Multi-node p_next chain: short buffer (INCOMPLETE) followed by full query.
        uint8_t short_buf[4] = {};
        std::vector<uint8_t> payload2(expected_size, 0);
        struct magma_vendor_query chained_full = {};
        chained_full.header.s_type = MAGMA_STRUCTURE_TYPE_VENDOR_QUERY;
        chained_full.header.size = sizeof(chained_full);
        chained_full.query_id = query_id;
        chained_full.buffer_size = expected_size;
        chained_full.buffer = payload2.data();

        struct magma_vendor_query chained_short = {};
        chained_short.header.s_type = MAGMA_STRUCTURE_TYPE_VENDOR_QUERY;
        chained_short.header.size = sizeof(chained_short);
        chained_short.header.p_next = &chained_full;
        chained_short.query_id = query_id;
        chained_short.buffer_size = sizeof(short_buf);
        chained_short.buffer = short_buf;

        EXPECT_EQ(magma_physical_device_query(physical_devices_[0], &chained_short),
                  MAGMA_STATUS_INCOMPLETE);
        EXPECT_EQ(chained_short.buffer_size, expected_size);
        EXPECT_EQ(std::memcmp(short_buf, payload.data(), sizeof(short_buf)), 0);
        EXPECT_EQ(chained_full.buffer_size, expected_size);
        EXPECT_EQ(std::memcmp(payload2.data(), payload.data(), expected_size), 0);

        // 6. Wrong-vendor query must return UNIMPLEMENTED.
        struct magma_vendor_query wrong_vendor = {};
        wrong_vendor.header.s_type = MAGMA_STRUCTURE_TYPE_VENDOR_QUERY;
        wrong_vendor.header.size = sizeof(wrong_vendor);
        wrong_vendor.query_id = wrong_vendor_query_id;
        EXPECT_EQ(magma_physical_device_query(physical_devices_[0], &wrong_vendor),
                  MAGMA_STATUS_UNIMPLEMENTED);
    }

    // 7. Unknown vendor query ID must return UNIMPLEMENTED on every device.
    struct magma_vendor_query unknown_vendor = {};
    unknown_vendor.header.s_type = MAGMA_STRUCTURE_TYPE_VENDOR_QUERY;
    unknown_vendor.header.size = sizeof(unknown_vendor);
    unknown_vendor.query_id = 0x0000dead00000001ULL;
    EXPECT_EQ(magma_physical_device_query(physical_devices_[0], &unknown_vendor),
              MAGMA_STATUS_UNIMPLEMENTED);
}

TEST_F(MagmaFfiTest, MultipleDevicesFromSamePhysicalDevice) {
    struct DeviceBundle {
        magma_device_t device = nullptr;
        magma_address_space_t address_space = nullptr;
        magma_queue_t queue = nullptr;
        magma_buffer_t cmd_buffer = nullptr;
        uint64_t mapped_va = 0;
        uint64_t mapped_size = 0;
        bool mapped = false;

        ~DeviceBundle() { Release(); }

        void Release() {
            if (mapped && address_space != nullptr) {
                EXPECT_EQ(magma_address_space_unmap_buffer(address_space, mapped_va, mapped_size),
                          MAGMA_STATUS_SUCCESS);
                mapped = false;
            }
            if (cmd_buffer != nullptr) {
                EXPECT_EQ(magma_buffer_release(&cmd_buffer), MAGMA_STATUS_SUCCESS);
                EXPECT_EQ(cmd_buffer, nullptr);
            }
            if (queue != nullptr) {
                EXPECT_EQ(magma_queue_release(&queue), MAGMA_STATUS_SUCCESS);
                EXPECT_EQ(queue, nullptr);
            }
            if (address_space != nullptr) {
                EXPECT_EQ(magma_address_space_release(&address_space), MAGMA_STATUS_SUCCESS);
                EXPECT_EQ(address_space, nullptr);
            }
            if (device != nullptr) {
                EXPECT_EQ(magma_device_release(&device), MAGMA_STATUS_SUCCESS);
                EXPECT_EQ(device, nullptr);
            }
        }
    };

    auto init_bundle = [&](DeviceBundle* bundle) {
        ASSERT_EQ(magma_physical_device_create_device(physical_devices_[0], &bundle->device),
                  MAGMA_STATUS_SUCCESS);
        ASSERT_NE(bundle->device, nullptr);

        ASSERT_EQ(magma_device_create_address_space(bundle->device, &bundle->address_space),
                  MAGMA_STATUS_SUCCESS);
        ASSERT_NE(bundle->address_space, nullptr);

        struct magma_create_queue_info queue_info = {};
        queue_info.queue_family_idx = primary_queue_family_;
        queue_info.priority = MAGMA_QUEUE_PRIORITY_MEDIUM;
        queue_info.flags = 0;
        ASSERT_EQ(magma_device_create_queue(bundle->device, bundle->address_space, &queue_info,
                                            &bundle->queue),
                  MAGMA_STATUS_SUCCESS);
        ASSERT_NE(bundle->queue, nullptr);

        auto buf_info = MakeCreateBufferInfo(cmd_buffer_size_, chosen_heap_mask_,
                                             chosen_cache_mode_, 0,
                                             static_cast<uint32_t>(va_alignment_));
        ASSERT_EQ(magma_device_create_buffer(bundle->device, &buf_info, &bundle->cmd_buffer),
                  MAGMA_STATUS_SUCCESS);
        ASSERT_NE(bundle->cmd_buffer, nullptr);

        struct magma_mapping mapping = {};
        ASSERT_EQ(magma_buffer_map(bundle->cmd_buffer, &mapping), MAGMA_STATUS_SUCCESS);
        ASSERT_NE(mapping.ptr, nullptr);
        const uint32_t noop_cmd = GetVendorNoopCmd(dev_info_.vendor_id);
        auto* words = static_cast<uint32_t*>(mapping.ptr);
        for (size_t i = 0; i < mapping.size / sizeof(uint32_t); i++) {
            words[i] = noop_cmd;
        }
        ASSERT_EQ(magma_buffer_unmap(bundle->cmd_buffer), MAGMA_STATUS_SUCCESS);

        // Map at the exact same GPU VA as device_'s cmd_buffer_. This requires
        // independent per-device VMs / DRM file descriptions.
        ASSERT_EQ(magma_address_space_map_buffer(
                      bundle->address_space, bundle->cmd_buffer, 0, cmd_gpu_va_, cmd_buffer_size_,
                      MAGMA_GPU_MAP_FLAGS_READ | MAGMA_GPU_MAP_FLAGS_WRITE |
                          MAGMA_GPU_MAP_FLAGS_EXECUTE),
                  MAGMA_STATUS_SUCCESS);
        bundle->mapped_va = cmd_gpu_va_;
        bundle->mapped_size = cmd_buffer_size_;
        bundle->mapped = true;
    };

    auto submit_noop = [&](magma_device_t dev, magma_queue_t q) {
        auto addr_info = MakeSubmitAddressSpaceInfo(cmd_gpu_va_, 256);
        auto submit_info = MakeSubmitInfo(&addr_info);
        ScopedSemaphore out_sem;
        magma_semaphore_t out_raw = nullptr;

        if (SupportsBinary()) {
            auto sem_info = MakeCreateSemaphoreInfo(MAGMA_SEMAPHORE_TYPE_BINARY,
                                                    MAGMA_SEMAPHORE_USE_FLAGS_FENCE);
            ASSERT_EQ(magma_device_create_semaphore(dev, &sem_info, out_sem.out()),
                      MAGMA_STATUS_SUCCESS);
            out_raw = out_sem.get();
            submit_info.sync_info.num_signal_semaphores = 1;
            submit_info.sync_info.signal_semaphores = &out_raw;
        }

        ASSERT_EQ(magma_queue_submit(q, &submit_info), MAGMA_STATUS_SUCCESS);
        if (out_raw != nullptr && SupportsCpuWait()) {
            ASSERT_EQ(magma_semaphore_wait(out_raw, kDefaultWaitTimeoutNs), MAGMA_STATUS_SUCCESS);
        }
    };

    // 1. Physical device queries must still succeed after SetUp() handed out
    //    the initial descriptor/stream to device_.
    struct magma_timestamp_properties ts_after = {};
    ts_after.header.s_type = MAGMA_STRUCTURE_TYPE_TIMESTAMP_PROPERTIES;
    ts_after.header.size = sizeof(ts_after);

    struct magma_address_space_properties as_after = {};
    as_after.header.s_type = MAGMA_STRUCTURE_TYPE_ADDRESS_SPACE_PROPERTIES;
    as_after.header.size = sizeof(as_after);
    as_after.header.p_next = &ts_after;

    struct magma_sync_properties sync_after = {};
    sync_after.header.s_type = MAGMA_STRUCTURE_TYPE_SYNC_PROPERTIES;
    sync_after.header.size = sizeof(sync_after);
    sync_after.header.p_next = &as_after;

    struct magma_memory_properties mem_after = {};
    mem_after.header.s_type = MAGMA_STRUCTURE_TYPE_MEMORY_PROPERTIES;
    mem_after.header.size = sizeof(mem_after);
    mem_after.header.p_next = &sync_after;

    struct magma_physical_device_info dev_after = {};
    dev_after.header.s_type = MAGMA_STRUCTURE_TYPE_PHYSICAL_DEVICE_INFO;
    dev_after.header.size = sizeof(dev_after);
    dev_after.header.p_next = &mem_after;

    ASSERT_EQ(magma_physical_device_query(physical_devices_[0], &dev_after), MAGMA_STATUS_SUCCESS);
    EXPECT_EQ(dev_after.vendor_id, dev_info_.vendor_id);
    EXPECT_EQ(dev_after.device_id, dev_info_.device_id);
    EXPECT_EQ(dev_after.queue_family_count, dev_info_.queue_family_count);
    EXPECT_EQ(mem_after.memory_heap_count, mem_props_.memory_heap_count);
    EXPECT_EQ(sync_after.capabilities, sync_props_.capabilities);
    EXPECT_EQ(as_after.va_start, as_props_.va_start);
    EXPECT_EQ(as_after.va_size, as_props_.va_size);
    EXPECT_EQ(as_after.mem_alignment, as_props_.mem_alignment);
    EXPECT_EQ(ts_after.timestamp_frequency, ts_props_.timestamp_frequency);

    // 2. Create a second device from the same physical device, map a buffer at
    //    the identical GPU VA, and submit on both devices.
    DeviceBundle dev2;
    ASSERT_NO_FATAL_FAILURE(init_bundle(&dev2));
    ASSERT_NO_FATAL_FAILURE(submit_noop(device_, queue_));
    ASSERT_NO_FATAL_FAILURE(submit_noop(dev2.device, dev2.queue));

    // 3. Cross-device export from device_ and import into dev2.
    if (HasExternalHeap()) {
        auto ext_info = MakeCreateBufferInfo(cmd_buffer_size_, external_heap_mask_,
                                             external_cache_mode_, MAGMA_BUFFER_FLAG_EXTERNAL,
                                             static_cast<uint32_t>(va_alignment_));
        ScopedBuffer ext_buf;
        ASSERT_EQ(magma_device_create_buffer(device_, &ext_info, ext_buf.out()),
                  MAGMA_STATUS_SUCCESS);

        struct magma_mapping ext_map = {};
        ASSERT_EQ(magma_buffer_map(ext_buf.get(), &ext_map), MAGMA_STATUS_SUCCESS);
        static_cast<uint32_t*>(ext_map.ptr)[0] = 0x5a5a5a5au;
        ASSERT_EQ(magma_buffer_unmap(ext_buf.get()), MAGMA_STATUS_SUCCESS);

        struct magma_handle handle = {};
        const magma_status_t export_status = magma_buffer_export(ext_buf.get(), &handle);
        if (export_status == MAGMA_STATUS_SUCCESS) {
            ASSERT_GE(handle.os_handle, 0);
            auto import_ext = MakeImportHandleInfo(handle);
            auto import_info = MakeCreateBufferInfo(cmd_buffer_size_, external_heap_mask_,
                                                    external_cache_mode_,
                                                    MAGMA_BUFFER_FLAG_EXTERNAL,
                                                    static_cast<uint32_t>(va_alignment_),
                                                    &import_ext);
            ScopedBuffer imported;
            const magma_status_t import_status =
                magma_device_create_buffer(dev2.device, &import_info, imported.out());
            if (import_status == MAGMA_STATUS_SUCCESS) {
                ASSERT_NE(imported.get(), nullptr);
                struct magma_mapping imp_map = {};
                ASSERT_EQ(magma_buffer_map(imported.get(), &imp_map), MAGMA_STATUS_SUCCESS);
                EXPECT_EQ(static_cast<uint32_t*>(imp_map.ptr)[0], 0x5a5a5a5au);
                ASSERT_EQ(magma_buffer_unmap(imported.get()), MAGMA_STATUS_SUCCESS);

                const uint64_t second_va = AlignVa(cmd_gpu_va_ + 0x1000000ULL);
                ASSERT_EQ(magma_address_space_map_buffer(
                              dev2.address_space, imported.get(), 0, second_va, cmd_buffer_size_,
                              MAGMA_GPU_MAP_FLAGS_READ | MAGMA_GPU_MAP_FLAGS_WRITE),
                          MAGMA_STATUS_SUCCESS);
                EXPECT_EQ(magma_address_space_unmap_buffer(dev2.address_space, second_va,
                                                           cmd_buffer_size_),
                          MAGMA_STATUS_SUCCESS);
            } else {
                EXPECT_EQ(import_status, MAGMA_STATUS_UNIMPLEMENTED);
            }
        } else {
            EXPECT_EQ(export_status, MAGMA_STATUS_UNIMPLEMENTED);
        }
    }

    // 4. Tear down the first device (closing the initial fd/stream), create a
    //    third device from the same physical device, and verify both dev2 and
    //    dev3 continue to work at the same GPU VA.
    ASSERT_EQ(magma_address_space_unmap_buffer(address_space_, cmd_gpu_va_, cmd_buffer_size_),
              MAGMA_STATUS_SUCCESS);
    cmd_buffer_mapped_ = false;
    ASSERT_EQ(magma_buffer_release(&cmd_buffer_), MAGMA_STATUS_SUCCESS);
    ASSERT_EQ(magma_queue_release(&queue_), MAGMA_STATUS_SUCCESS);
    ASSERT_EQ(magma_address_space_release(&address_space_), MAGMA_STATUS_SUCCESS);
    ASSERT_EQ(magma_device_release(&device_), MAGMA_STATUS_SUCCESS);

    DeviceBundle dev3;
    ASSERT_NO_FATAL_FAILURE(init_bundle(&dev3));
    ASSERT_NO_FATAL_FAILURE(submit_noop(dev2.device, dev2.queue));
    ASSERT_NO_FATAL_FAILURE(submit_noop(dev3.device, dev3.queue));
}

}  // namespace
}  // namespace magma_test

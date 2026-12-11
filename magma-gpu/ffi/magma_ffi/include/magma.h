// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT
//
// Generated via:
//   https://github.com/magma-gpu/rutabaga_gfx/tree/main/gorgonzola
//
// Submit patches, do not hand-edit.

#ifndef MAGMA_H
#define MAGMA_H

#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdalign.h>

#ifdef __cplusplus
extern "C" {
#endif

#define MAGMA_MAX_MEMORY_HEAPS 32
#define MAGMA_MAX_QUEUES 16
#define MAGMA_TIMEOUT_INFINITE 0xFFFFFFFFFFFFFFFFULL

struct magma_queue;
typedef struct magma_queue* magma_queue_t;

struct magma_address_space;
typedef struct magma_address_space* magma_address_space_t;

struct magma_buffer;
typedef struct magma_buffer* magma_buffer_t;

struct magma_semaphore;
typedef struct magma_semaphore* magma_semaphore_t;

struct magma_physical_device;
typedef struct magma_physical_device* magma_physical_device_t;

struct magma_device;
typedef struct magma_device* magma_device_t;

typedef uint16_t magma_vendor_id_t;
enum {
    MAGMA_VENDOR_ID_UNDEFINED = 0x0000,
    MAGMA_VENDOR_ID_AMD = 0x1002,
    MAGMA_VENDOR_ID_ARM = 0x13B5,
    MAGMA_VENDOR_ID_VIRT_GPU = 0x1AF4,
    MAGMA_VENDOR_ID_QUALCOMM = 0x5413,
    MAGMA_VENDOR_ID_INTEL = 0x8086,
};

typedef int32_t magma_status_t;
enum {
    MAGMA_STATUS_SUCCESS = 0x00000000,
    MAGMA_STATUS_INCOMPLETE = 0x00000001,
    MAGMA_STATUS_INTERNAL_ERROR = -1,
    MAGMA_STATUS_INVALID_ARGS = -2,
    MAGMA_STATUS_ACCESS_DENIED = -3,
    MAGMA_STATUS_MEMORY_ERROR = -4,
    MAGMA_STATUS_CONTEXT_KILLED = -5,
    MAGMA_STATUS_TIMED_OUT = -6,
    MAGMA_STATUS_UNIMPLEMENTED = -7,
};

typedef uint32_t magma_queue_priority_t;
enum {
    MAGMA_QUEUE_PRIORITY_MEDIUM = 0x00000000,
    MAGMA_QUEUE_PRIORITY_LOW = 0x00000001,
    MAGMA_QUEUE_PRIORITY_HIGH = 0x00000002,
    MAGMA_QUEUE_PRIORITY_REALTIME = 0x00000003,
};

typedef uint32_t magma_semaphore_type_t;
enum {
    MAGMA_SEMAPHORE_TYPE_BINARY = 0x00000000,
    MAGMA_SEMAPHORE_TYPE_TIMELINE = 0x00000001,
};

typedef uint32_t magma_device_type_t;
enum {
    MAGMA_DEVICE_TYPE_GPU = 0x00000001,
    MAGMA_DEVICE_TYPE_NPU = 0x00000002,
};

typedef uint32_t magma_cache_mode_t;
enum {
    MAGMA_CACHE_MODE_NONE = 0x00000000,
    MAGMA_CACHE_MODE_WRITE_COMBINING = 0x00000001,
    MAGMA_CACHE_MODE_WRITE_BACK = 0x00000002,
    MAGMA_CACHE_MODE_WRITE_BACK_COHERENT = 0x00000004,
    MAGMA_CACHE_MODE_UNCACHED = 0x00000008,
};

typedef uint32_t magma_queue_flags_t;
enum {
    MAGMA_QUEUE_FLAGS_GRAPHICS = 0x00000001,
    MAGMA_QUEUE_FLAGS_COMPUTE = 0x00000002,
    MAGMA_QUEUE_FLAGS_TRANSFER = 0x00000004,
    MAGMA_QUEUE_FLAGS_SPARSE_BINDING = 0x00000008,
    MAGMA_QUEUE_FLAGS_PROTECTED = 0x00000010,
};

typedef uint64_t magma_gpu_map_flags_t;
enum {
    MAGMA_GPU_MAP_FLAGS_READ = 0x0000000000000001,
    MAGMA_GPU_MAP_FLAGS_WRITE = 0x0000000000000002,
    MAGMA_GPU_MAP_FLAGS_EXECUTE = 0x0000000000000004,
    MAGMA_GPU_MAP_FLAGS_GROW_UP = 0x0000000000000008,
    MAGMA_GPU_MAP_FLAGS_GROW_DOWN = 0x0000000000000010,
};

typedef uint32_t magma_buffer_flag_t;
enum {
    MAGMA_BUFFER_FLAG_EXTERNAL = 0x00000001,
    MAGMA_BUFFER_FLAG_SCANOUT = 0x00000002,
    MAGMA_BUFFER_FLAG_PROTECTED = 0x00000004,
    MAGMA_BUFFER_FLAG_LAZILY_ALLOCATED = 0x00000008,
};

typedef uint32_t magma_physical_device_flags_t;
enum {
    MAGMA_PHYSICAL_DEVICE_FLAGS_DYNAMIC_ADDRESS_SPACE = 0x00000001,
    MAGMA_PHYSICAL_DEVICE_FLAGS_IMAGE_ALLOC = 0x00000002,
};

typedef uint32_t magma_image_usage_flags_t;
enum {
    MAGMA_IMAGE_USAGE_FLAGS_RENDER = 0x00000001,
    MAGMA_IMAGE_USAGE_FLAGS_SAMPLED = 0x00000002,
    MAGMA_IMAGE_USAGE_FLAGS_LINEAR = 0x00000004,
    MAGMA_IMAGE_USAGE_FLAGS_CPU_READ = 0x00000008,
    MAGMA_IMAGE_USAGE_FLAGS_CPU_WRITE = 0x00000010,
};

typedef uint32_t magma_sync_capability_t;
enum {
    MAGMA_SYNC_CAPABILITY_BINARY = 0x00000001,
    MAGMA_SYNC_CAPABILITY_TIMELINE = 0x00000002,
    MAGMA_SYNC_CAPABILITY_CPU_WAIT = 0x00000004,
    MAGMA_SYNC_CAPABILITY_CPU_SIGNAL = 0x00000008,
    MAGMA_SYNC_CAPABILITY_EXPORT_SYNC_FILE = 0x00000010,
    MAGMA_SYNC_CAPABILITY_IMPORT_SYNC_FILE = 0x00000020,
    MAGMA_SYNC_CAPABILITY_WAIT_ANY = 0x00000040,
};

typedef uint32_t magma_semaphore_use_flags_t;
enum {
    MAGMA_SEMAPHORE_USE_FLAGS_EXPORTABLE = 0x00000001,
    MAGMA_SEMAPHORE_USE_FLAGS_FENCE = 0x00000002,
};

typedef uint32_t magma_semaphore_wait_flags_t;
enum {
    MAGMA_SEMAPHORE_WAIT_FLAGS_WAIT_PENDING = 0x00000001,
    MAGMA_SEMAPHORE_WAIT_FLAGS_WAIT_ANY = 0x00000002,
};

typedef uint32_t magma_handle_type_t;
enum {
    MAGMA_HANDLE_TYPE_MEM_OPAQUE_FD = 0x00000001,
    MAGMA_HANDLE_TYPE_MEM_DMABUF = 0x00000002,
    MAGMA_HANDLE_TYPE_MEM_OPAQUE_WIN32 = 0x00000003,
    MAGMA_HANDLE_TYPE_MEM_SHM = 0x00000004,
    MAGMA_HANDLE_TYPE_MEM_ZIRCON = 0x00000005,
    MAGMA_HANDLE_TYPE_SIGNAL_OPAQUE_FD = 0x00000010,
    MAGMA_HANDLE_TYPE_SIGNAL_SYNC_FD = 0x00000020,
    MAGMA_HANDLE_TYPE_SIGNAL_OPAQUE_WIN32 = 0x00000030,
    MAGMA_HANDLE_TYPE_SIGNAL_ZIRCON = 0x00000040,
    MAGMA_HANDLE_TYPE_SIGNAL_EVENT_FD = 0x00000050,
};

typedef uint32_t magma_heap_flag_t;
enum {
    MAGMA_HEAP_FLAG_DEVICE_LOCAL_BIT = 0x00000001,
    MAGMA_HEAP_FLAG_CPU_VISIBLE_BIT = 0x00000002,
};

struct magma_heap {
    uint64_t heap_size;
    magma_heap_flag_t heap_flags;
    magma_cache_mode_t supported_cache_modes;
    magma_buffer_flag_t supported_flags;
    uint32_t _padding;
};

struct magma_heap_budget {
    uint64_t budget;
    uint64_t usage;
};

struct magma_pci_bus_info {
    uint16_t domain;
    uint16_t subvendor_id;
    uint16_t subdevice_id;
    uint8_t revision_id;
    uint8_t bus;
    uint8_t device;
    uint8_t function;
    uint8_t _padding[6];
};

struct magma_create_queue_info {
    uint32_t queue_family_idx;
    magma_queue_priority_t priority;
    uint32_t flags;
    uint32_t _padding;
};

struct magma_queue_family_properties {
    magma_queue_flags_t queue_flags;
    uint32_t queue_count;
};

struct magma_mapping {
    void* ptr;
    uint64_t size;
};

struct magma_handle {
    int64_t os_handle;
    magma_handle_type_t handle_type;
};

typedef enum {
    MAGMA_STRUCTURE_TYPE_CREATE_BUFFER_INFO = 0x00000001,
    MAGMA_STRUCTURE_TYPE_IMPORT_HANDLE_INFO = 0x00000016,
    MAGMA_STRUCTURE_TYPE_IMAGE_CREATE_INFO = 0x00000017,
    MAGMA_STRUCTURE_TYPE_BUFFER_PROPERTIES = 0x00000018,
    MAGMA_STRUCTURE_TYPE_IMAGE_PROPERTIES = 0x00000019,
    MAGMA_STRUCTURE_TYPE_DEVICE_CREATE_INFO = 0x00000002,
    MAGMA_STRUCTURE_TYPE_SUBMIT_SYNC_INFO = 0x00000003,
    MAGMA_STRUCTURE_TYPE_SUBMIT_INFO = 0x00000004,
    MAGMA_STRUCTURE_TYPE_SUBMIT_ADDRESS_SPACE_INFO = 0x00000005,
    MAGMA_STRUCTURE_TYPE_SUBMIT_BUFFER_INFO = 0x00000006,
    MAGMA_STRUCTURE_TYPE_SUBMIT_MAP_BUFFER_INFO = 0x00000009,
    MAGMA_STRUCTURE_TYPE_SUBMIT_UNMAP_BUFFER_INFO = 0x0000000A,
    MAGMA_STRUCTURE_TYPE_SUBMIT_RESOURCES_INFO = 0x00000012,
    MAGMA_STRUCTURE_TYPE_CREATE_SEMAPHORE_INFO = 0x00000007,
    MAGMA_STRUCTURE_TYPE_SYNC_PROPERTIES = 0x00000008,
    MAGMA_STRUCTURE_TYPE_MEMORY_PROPERTIES = 0x0000000B,
    MAGMA_STRUCTURE_TYPE_PHYSICAL_DEVICE_INFO = 0x00010002,
    MAGMA_STRUCTURE_TYPE_ADDRESS_SPACE_PROPERTIES = 0x0000000C,
    MAGMA_STRUCTURE_TYPE_TIMESTAMP_PROPERTIES = 0x0000000D,
    MAGMA_STRUCTURE_TYPE_VENDOR_QUERY = 0x00000015,
    MAGMA_STRUCTURE_TYPE_ENUMERATE_PHYSICAL_DEVICES_INFO = 0x00000013,
    MAGMA_STRUCTURE_TYPE_FUCHSIA_ENUMERATE_INFO = 0x00000014,
} magma_structure_type_t;

struct magma_structure_type_header {
    magma_structure_type_t s_type;
    uint32_t size;
    alignas(8) const void* p_next;
};

struct magma_create_buffer_info {
    struct magma_structure_type_header header;
    uint64_t size;
    uint32_t alignment;
    uint32_t heap_mask;
    magma_cache_mode_t cache_mode;
    magma_buffer_flag_t flags;
    uint32_t vendor_flags;
    uint32_t _padding;
};

struct magma_import_handle_info {
    struct magma_structure_type_header header;
    struct magma_handle handle;
};

struct magma_image_create_info {
    struct magma_structure_type_header header;
    uint32_t width;
    uint32_t height;
    uint32_t layers;
    uint32_t drm_format;
    magma_image_usage_flags_t usage;
    uint32_t _pad0;
    uint64_t modifier;
};

struct magma_buffer_properties {
    struct magma_structure_type_header header;
    uint64_t size;
    magma_cache_mode_t cache_mode;
    uint32_t _padding;
};

struct magma_image_properties {
    struct magma_structure_type_header header;
    uint64_t modifier;
    uint32_t num_planes;
    uint32_t strides[4];
    uint32_t offsets[4];
    uint32_t _padding;
};

struct magma_device_create_info {
    struct magma_structure_type_header header;
    uint32_t flags;
    uint32_t _padding;
};

struct magma_submit_sync_info {
    struct magma_structure_type_header header;
    uint32_t num_wait_semaphores;
    uint32_t num_signal_semaphores;
    magma_semaphore_t* wait_semaphores;
    magma_semaphore_t* signal_semaphores;
    uint64_t* wait_points;
    uint64_t* signal_points;
};

struct magma_submit_info {
    struct magma_structure_type_header header;
    uint32_t flags;
    struct magma_submit_sync_info sync_info;
};

struct magma_submit_address_space_info {
    struct magma_structure_type_header header;
    uint64_t command_va;
    uint64_t length;
};

struct magma_submit_buffer_info {
    struct magma_structure_type_header header;
    magma_buffer_t command_buffer;
    uint64_t start_offset;
    uint64_t length;
};

struct magma_submit_map_buffer_info {
    struct magma_structure_type_header header;
    magma_buffer_t buffer;
    uint64_t buffer_offset;
    uint64_t gpu_va;
    uint64_t size;
    magma_gpu_map_flags_t flags;
};

struct magma_submit_unmap_buffer_info {
    struct magma_structure_type_header header;
    uint64_t gpu_va;
    uint64_t size;
};

struct magma_submit_resources_info {
    struct magma_structure_type_header header;
    uint32_t num_resources;
    magma_buffer_t* buffers;
};

struct magma_create_semaphore_info {
    struct magma_structure_type_header header;
    uint32_t semaphore_type;
    magma_semaphore_use_flags_t use_flags;
    uint64_t initial_point;
};

struct magma_sync_properties {
    struct magma_structure_type_header header;
    uint32_t capabilities;
    uint32_t _pad0;
    uint64_t max_timeline_value_difference;
};

struct magma_memory_properties {
    struct magma_structure_type_header header;
    uint32_t memory_heap_count;
    uint32_t _pad0;
    struct magma_heap memory_heaps[MAGMA_MAX_MEMORY_HEAPS];
};

struct magma_physical_device_info {
    struct magma_structure_type_header header;
    uint32_t bus_type;
    magma_vendor_id_t vendor_id;
    uint16_t device_id;
    magma_physical_device_flags_t flags;
    struct magma_pci_bus_info pci_bus_info;
    uint32_t queue_family_count;
    struct magma_queue_family_properties queue_families[MAGMA_MAX_QUEUES];
};

struct magma_address_space_properties {
    struct magma_structure_type_header header;
    uint64_t va_start;
    uint64_t va_size;
    uint64_t mem_alignment;
};

struct magma_timestamp_properties {
    struct magma_structure_type_header header;
    uint64_t timestamp_frequency;
};

struct magma_vendor_query {
    struct magma_structure_type_header header;
    uint64_t query_id;
    uint64_t result;
    uint64_t buffer_size;
    void* buffer;
};

struct magma_enumerate_physical_devices_info {
    struct magma_structure_type_header header;
    uint32_t api_version;
    uint32_t flags;
    magma_device_type_t device_types;
    magma_vendor_id_t vendor_id;
    uint16_t _padding;
};

struct magma_fuchsia_enumerate_info {
    struct magma_structure_type_header header;
    uint32_t directory_channel;
    uint32_t _padding;
};

magma_status_t magma_enumerate_physical_devices(const struct magma_enumerate_physical_devices_info* info,
                                                uint32_t* num_devices,
                                                magma_physical_device_t* physical_devices);

magma_status_t magma_physical_device_create_device(magma_physical_device_t physical_device,
                                                   magma_device_t* device);

magma_status_t magma_device_get_memory_budget(magma_device_t device, uint32_t heap_idx,
                                              struct magma_heap_budget* budget);

magma_status_t magma_device_create_buffer(magma_device_t device,
                                          const struct magma_create_buffer_info* info,
                                          magma_buffer_t* buffer_out);

magma_status_t magma_device_create_address_space(magma_device_t device,
                                                 magma_address_space_t* address_space);

magma_status_t magma_device_create_queue(magma_device_t device,
                                         magma_address_space_t address_space,
                                         const struct magma_create_queue_info* info,
                                         magma_queue_t* queue);

magma_status_t magma_device_release(magma_device_t* device);

magma_status_t magma_physical_device_release(magma_physical_device_t* physical_device);

magma_status_t magma_buffer_release(magma_buffer_t* buffer);

magma_status_t magma_queue_release(magma_queue_t* queue);

magma_status_t magma_address_space_release(magma_address_space_t* address_space);

magma_status_t magma_queue_submit(magma_queue_t queue, const struct magma_submit_info* submit_info);

magma_status_t magma_device_create_semaphore(magma_device_t device,
                                             const struct magma_create_semaphore_info* info,
                                             magma_semaphore_t* semaphore);

magma_status_t magma_semaphore_release(magma_semaphore_t* semaphore);

magma_status_t magma_semaphore_wait(magma_semaphore_t semaphore, uint64_t rel_timeout_ns);

magma_status_t magma_semaphore_wait_many(const magma_semaphore_t* semaphores,
                                         const uint64_t* points, uint32_t count,
                                         magma_semaphore_wait_flags_t flags,
                                         uint64_t rel_timeout_ns);

magma_status_t magma_semaphore_signal(magma_semaphore_t semaphore);

magma_status_t magma_semaphore_timeline_wait(magma_semaphore_t semaphore, uint64_t point,
                                             uint64_t rel_timeout_ns, uint32_t flags);

magma_status_t magma_semaphore_timeline_signal(magma_semaphore_t semaphore, uint64_t point);

magma_status_t magma_semaphore_timeline_query(magma_semaphore_t semaphore, uint64_t* point_out);

magma_status_t magma_physical_device_query(magma_physical_device_t physical_device, void* query);

magma_status_t magma_queue_check_status(magma_queue_t queue);

magma_status_t magma_buffer_map(magma_buffer_t buffer, struct magma_mapping* mapping_out);

magma_status_t magma_buffer_unmap(magma_buffer_t buffer);

magma_status_t magma_semaphore_export(magma_semaphore_t semaphore, struct magma_handle* handle_out);

magma_status_t magma_semaphore_import(magma_semaphore_t semaphore,
                                      const struct magma_handle* handle);

magma_status_t magma_buffer_export(magma_buffer_t buffer, struct magma_handle* handle_out);

magma_status_t magma_semaphore_reset(magma_semaphore_t semaphore);

magma_status_t magma_address_space_map_buffer(magma_address_space_t address_space,
                                              magma_buffer_t buffer, uint64_t buffer_offset,
                                              uint64_t gpu_va, uint64_t size,
                                              magma_gpu_map_flags_t flags);

magma_status_t magma_address_space_unmap_buffer(magma_address_space_t address_space,
                                                uint64_t gpu_va, uint64_t size);

magma_status_t magma_address_space_get_properties(magma_address_space_t address_space,
                                                  struct magma_address_space_properties* properties);

magma_status_t magma_buffer_get_properties(magma_buffer_t buffer,
                                           struct magma_buffer_properties* properties);

#ifdef __cplusplus
}
#endif

#endif

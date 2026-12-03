// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

#include <fidl/fuchsia.gpu.magma/cpp/wire.h>
#include <fidl/fuchsia.io/cpp/wire.h>
#include <lib/zx/channel.h>
#include <lib/zx/event.h>
#include <lib/zx/vmo.h>
#include <zircon/syscalls.h>
#include <zircon/syscalls/object.h>
#include <zircon/threads.h>
#include <zircon/types.h>

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>
#include <vector>

namespace {

struct __attribute__((packed)) fuchsia_io_dirent {
  uint64_t ino;
  uint8_t size;
  uint8_t type;
  char name[0];
};

constexpr size_t kSizeofDirentBeforeName = offsetof(fuchsia_io_dirent, name);

class PrimaryEventHandler : public fidl::WireSyncEventHandler<fuchsia_gpu_magma::Primary> {
 public:
  PrimaryEventHandler(uint64_t* messages_consumed, uint64_t* memory_imported)
      : messages_consumed_(messages_consumed), memory_imported_(memory_imported) {}

  void OnNotifyMessagesConsumed(
      fidl::WireEvent<fuchsia_gpu_magma::Primary::OnNotifyMessagesConsumed>* event) override {
    if (messages_consumed_) {
      *messages_consumed_ += event->count;
    }
  }

  void OnNotifyMemoryImported(
      fidl::WireEvent<fuchsia_gpu_magma::Primary::OnNotifyMemoryImported>* event) override {
    if (memory_imported_) {
      *memory_imported_ += event->bytes;
    }
  }

 private:
  uint64_t* messages_consumed_;
  uint64_t* memory_imported_;
};

}  // namespace

extern "C" {

zx_status_t magma_fidl_open_devices_in_dir(
    uint32_t dir_channel,
    void (*callback)(uint32_t device_channel, void* ctx),
    void* ctx) {
  if (dir_channel == ZX_HANDLE_INVALID || !callback) {
    return ZX_ERR_INVALID_ARGS;
  }

  fidl::UnownedClientEnd<fuchsia_io::Directory> dir(dir_channel);

  // Reset the directory seek offset so repeated / two-call enumeration on the
  // same borrowed directory handle always sees all entries.
  auto rewind_result = fidl::WireCall(dir)->Rewind();
  if (!rewind_result.ok()) {
    return rewind_result.status();
  }

  while (true) {
    auto result = fidl::WireCall(dir)->ReadDirents(fuchsia_io::wire::kMaxBuf);
    if (!result.ok()) {
      return result.status();
    }

    auto& response = result.value();
    if (response.s != ZX_OK) {
      return response.s;
    }

    fidl::VectorView<uint8_t> dirents_buffer = response.dirents;
    if (dirents_buffer.size() == 0) {
      return ZX_OK;
    }

    for (size_t offset = 0;;) {
      if (offset + kSizeofDirentBeforeName > dirents_buffer.size()) {
        break;
      }

      auto entry = reinterpret_cast<const fuchsia_io_dirent*>(&dirents_buffer.data()[offset]);
      size_t entry_size = kSizeofDirentBeforeName + entry->size;
      if (offset + entry_size > dirents_buffer.size()) {
        break;
      }
      offset += entry_size;

      std::string entry_name(entry->name, entry->size);
      if (entry_name == "." || entry_name == "..") {
        continue;
      }

      std::string rel_path = entry_name;
      if (entry->type == static_cast<uint8_t>(fuchsia_io::wire::DirentType::kDirectory)) {
        rel_path += "/device";
      }

      zx::channel client_end, server_end;
      if (zx::channel::create(0, &client_end, &server_end) != ZX_OK) {
        continue;
      }

      auto open_result = fidl::WireCall(dir)->Open(
          fidl::StringView::FromExternal(rel_path),
          fuchsia_io::wire::Flags::kProtocolService,
          fuchsia_io::wire::Options{},
          std::move(server_end));
      if (!open_result.ok()) {
        continue;
      }

      callback(client_end.release(), ctx);
    }
  }
}

uint64_t magma_fidl_get_current_thread_koid() {
  zx_handle_t thrd_handle = thrd_get_zx_handle(thrd_current());
  zx_info_handle_basic_t info{};
  zx_status_t status =
      zx_object_get_info(thrd_handle, ZX_INFO_HANDLE_BASIC, &info, sizeof(info), nullptr, nullptr);
  return (status == ZX_OK) ? info.koid : 0;
}

zx_status_t magma_fidl_device_query(uint32_t device_channel,
                                    uint64_t query_id,
                                    uint32_t* result_buffer_out,
                                    uint64_t* result_out) {
  fidl::UnownedClientEnd<fuchsia_gpu_magma::Device> client_end(device_channel);
  auto result = fidl::WireCall(client_end)->Query(fuchsia_gpu_magma::wire::QueryId(query_id));
  if (!result.ok()) {
    return result.status();
  }
  if (result->is_error()) {
    return result->error_value();
  }

  if (result->value()->is_buffer_result()) {
    if (!result_buffer_out) {
      return ZX_ERR_INVALID_ARGS;
    }
    *result_buffer_out = result->value()->buffer_result().release();
    if (result_out) {
      *result_out = 0;
    }
    return ZX_OK;
  }

  if (result->value()->is_simple_result()) {
    if (!result_out) {
      return ZX_ERR_INVALID_ARGS;
    }
    *result_out = result->value()->simple_result();
    if (result_buffer_out) {
      *result_buffer_out = ZX_HANDLE_INVALID;
    }
    return ZX_OK;
  }

  return ZX_ERR_INTERNAL;
}

zx_status_t magma_fidl_device_connect2(uint32_t device_channel,
                                       uint64_t client_id,
                                       uint32_t* primary_channel_out) {
  if (!primary_channel_out) {
    return ZX_ERR_INVALID_ARGS;
  }

  auto primary_endpoints = fidl::CreateEndpoints<fuchsia_gpu_magma::Primary>();
  if (!primary_endpoints.is_ok()) {
    return primary_endpoints.status_value();
  }

  auto notification_endpoints = fidl::CreateEndpoints<fuchsia_gpu_magma::Notification>();
  if (!notification_endpoints.is_ok()) {
    return notification_endpoints.status_value();
  }

  fidl::UnownedClientEnd<fuchsia_gpu_magma::Device> client_end(device_channel);
  auto result = fidl::WireCall(client_end)
                    ->Connect2(client_id,
                               std::move(primary_endpoints->server),
                               std::move(notification_endpoints->server));
  if (!result.ok()) {
    return result.status();
  }

  // Close the client end of the unused notification channel so MSDs that write
  // completion notifications (e.g. msd-intel-gen) receive ZX_ERR_PEER_CLOSED
  // instead of hitting Zircon's CHANNEL_FULL_WRITE limit during large bursts.
  *primary_channel_out = primary_endpoints->client.TakeChannel().release();
  return ZX_OK;
}

zx_status_t magma_fidl_primary_enable_flow_control(uint32_t primary_channel) {
  fidl::UnownedClientEnd<fuchsia_gpu_magma::Primary> client_end(primary_channel);
  return fidl::WireCall(client_end)->EnableFlowControl().status();
}

zx_status_t magma_fidl_primary_flush(uint32_t primary_channel) {
  fidl::UnownedClientEnd<fuchsia_gpu_magma::Primary> client_end(primary_channel);
  return fidl::WireCall(client_end)->Flush().status();
}

zx_status_t magma_fidl_primary_handle_one_event(uint32_t primary_channel,
                                                uint64_t* messages_consumed_out,
                                                uint64_t* memory_imported_out) {
  if (messages_consumed_out) {
    *messages_consumed_out = 0;
  }
  if (memory_imported_out) {
    *memory_imported_out = 0;
  }
  PrimaryEventHandler handler(messages_consumed_out, memory_imported_out);
  fidl::UnownedClientEnd<fuchsia_gpu_magma::Primary> client_end(primary_channel);
  fidl::Status status = handler.HandleOneEvent(client_end);
  if (!status.ok() && status.reason() == fidl::Reason::kUnexpectedMessage) {
    return ZX_ERR_INTERNAL;
  }
  return status.status();
}

zx_status_t magma_fidl_primary_map_buffer(uint32_t primary_channel,
                                          uint64_t hw_va,
                                          uint64_t buffer_id,
                                          uint64_t offset,
                                          uint64_t size,
                                          uint64_t flags) {
  fidl::Arena arena;
  fuchsia_gpu_magma::wire::BufferRange range = {
      .buffer_id = buffer_id,
      .offset = offset,
      .size = size,
  };
  auto builder = fuchsia_gpu_magma::wire::PrimaryMapBufferRequest::Builder(arena);
  builder.hw_va(hw_va).range(range).flags(fuchsia_gpu_magma::wire::MapFlags(flags));
  fidl::UnownedClientEnd<fuchsia_gpu_magma::Primary> client_end(primary_channel);
  return fidl::WireCall(client_end)->MapBuffer(builder.Build()).status();
}

zx_status_t magma_fidl_primary_unmap_buffer(uint32_t primary_channel,
                                            uint64_t hw_va,
                                            uint64_t buffer_id) {
  fidl::Arena arena;
  auto builder = fuchsia_gpu_magma::wire::PrimaryUnmapBufferRequest::Builder(arena);
  builder.hw_va(hw_va).buffer_id(buffer_id);
  fidl::UnownedClientEnd<fuchsia_gpu_magma::Primary> client_end(primary_channel);
  return fidl::WireCall(client_end)->UnmapBuffer(builder.Build()).status();
}

zx_status_t magma_fidl_primary_import_object(uint32_t primary_channel,
                                             uint32_t handle,
                                             uint32_t object_type,
                                             uint64_t object_id,
                                             uint64_t flags) {
  auto wire_type = fuchsia_gpu_magma::wire::ObjectType(object_type);
  fuchsia_gpu_magma::wire::Object wire_object;
  if (wire_type == fuchsia_gpu_magma::wire::ObjectType::kBuffer) {
    wire_object = fuchsia_gpu_magma::wire::Object::WithBuffer(zx::vmo(handle));
  } else if (wire_type == fuchsia_gpu_magma::wire::ObjectType::kSemaphore) {
    wire_object = fuchsia_gpu_magma::wire::Object::WithSemaphore(zx::event(handle));
  } else {
    if (handle != ZX_HANDLE_INVALID) {
      zx_handle_close(handle);
    }
    return ZX_ERR_INVALID_ARGS;
  }

  fidl::Arena arena;
  auto builder = fuchsia_gpu_magma::wire::PrimaryImportObjectRequest::Builder(arena);
  builder.object(std::move(wire_object))
      .object_type(wire_type)
      .object_id(object_id)
      .flags(fuchsia_gpu_magma::wire::ImportFlags(flags));
  fidl::UnownedClientEnd<fuchsia_gpu_magma::Primary> client_end(primary_channel);
  return fidl::WireCall(client_end)->ImportObject(builder.Build()).status();
}

zx_status_t magma_fidl_primary_release_object(uint32_t primary_channel,
                                              uint64_t object_id,
                                              uint32_t object_type) {
  fidl::UnownedClientEnd<fuchsia_gpu_magma::Primary> client_end(primary_channel);
  return fidl::WireCall(client_end)
      ->ReleaseObject(object_id, fuchsia_gpu_magma::wire::ObjectType(object_type))
      .status();
}

zx_status_t magma_fidl_primary_create_context2(uint32_t primary_channel,
                                               uint32_t context_id,
                                               uint64_t priority) {
  fidl::UnownedClientEnd<fuchsia_gpu_magma::Primary> client_end(primary_channel);
#if defined(FUCHSIA_API_LEVEL_AT_LEAST) && FUCHSIA_API_LEVEL_AT_LEAST(28)
  return fidl::WireCall(client_end)
      ->CreateContext2(context_id, fuchsia_gpu_magma::wire::Priority(priority))
      .status();
#else
  (void)priority;
  return fidl::WireCall(client_end)->CreateContext(context_id).status();
#endif
}

zx_status_t magma_fidl_primary_destroy_context(uint32_t primary_channel, uint32_t context_id) {
  fidl::UnownedClientEnd<fuchsia_gpu_magma::Primary> client_end(primary_channel);
  return fidl::WireCall(client_end)->DestroyContext(context_id).status();
}

struct magma_fidl_buffer_range {
  uint64_t buffer_id;
  uint64_t offset;
  uint64_t size;
};

struct magma_fidl_command_buffer {
  uint32_t resource_index;
  uint32_t _pad;
  uint64_t start_offset;
};

zx_status_t magma_fidl_primary_execute_command(uint32_t primary_channel,
                                               uint32_t context_id,
                                               const magma_fidl_buffer_range* resources,
                                               uint32_t resource_count,
                                               const magma_fidl_command_buffer* command_buffers,
                                               uint32_t command_buffer_count,
                                               const uint64_t* wait_semaphores,
                                               uint32_t wait_semaphore_count,
                                               const uint64_t* signal_semaphores,
                                               uint32_t signal_semaphore_count,
                                               uint64_t flags) {
  std::vector<fuchsia_gpu_magma::wire::BufferRange> wire_resources;
  wire_resources.reserve(resource_count);
  for (uint32_t i = 0; i < resource_count; i++) {
    wire_resources.push_back(fuchsia_gpu_magma::wire::BufferRange{
        .buffer_id = resources[i].buffer_id,
        .offset = resources[i].offset,
        .size = resources[i].size,
    });
  }

  std::vector<fuchsia_gpu_magma::wire::CommandBuffer> wire_cbs;
  wire_cbs.reserve(command_buffer_count);
  for (uint32_t i = 0; i < command_buffer_count; i++) {
    wire_cbs.push_back(fuchsia_gpu_magma::wire::CommandBuffer{
        .resource_index = command_buffers[i].resource_index,
        .start_offset = command_buffers[i].start_offset,
    });
  }

  std::vector<uint64_t> wire_waits(wait_semaphores, wait_semaphores + wait_semaphore_count);
  std::vector<uint64_t> wire_signals(signal_semaphores, signal_semaphores + signal_semaphore_count);

  fidl::UnownedClientEnd<fuchsia_gpu_magma::Primary> client_end(primary_channel);
  return fidl::WireCall(client_end)
      ->ExecuteCommand(
          context_id,
          fidl::VectorView<fuchsia_gpu_magma::wire::BufferRange>::FromExternal(wire_resources),
          fidl::VectorView<fuchsia_gpu_magma::wire::CommandBuffer>::FromExternal(wire_cbs),
          fidl::VectorView<uint64_t>::FromExternal(wire_waits),
          fidl::VectorView<uint64_t>::FromExternal(wire_signals),
          fuchsia_gpu_magma::wire::CommandBufferFlags(flags))
      .status();
}

}  // extern "C"

// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

use std::sync::atomic::AtomicU32;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::Weak;

use crate::util::Handle as MagmaGpuHandle;
use crate::util::MappedRegion;
use crate::util::Reader;
use zerocopy::IntoBytes;

use crate::magma::decoder::decode_extensible_struct;
use crate::magma::defines::MagmaAddressSpaceProperties;
use crate::magma::defines::MagmaBufferProperties;
use crate::magma::defines::MagmaImageProperties;
use crate::magma::defines::MagmaMappedMemoryRange;
use crate::magma::encoder::Encoder;
use crate::magma::error::Error;
use crate::magma::error::Result;
use crate::magma::protocol::AddressSpaceGetProperties;
use crate::magma::protocol::AddressSpaceMapBuffer;
use crate::magma::protocol::AddressSpaceUnmapBuffer;
use crate::magma::protocol::BufferGetProperties;
use crate::magma::protocol::BufferRelease;
use crate::magma::protocol::MagmaCommandHeader;
use crate::magma::protocol::MagmaExtensibleStruct;
use crate::magma::protocol::MagmaGpuMapFlags;
use crate::magma::protocol::MAGMA_COMMAND_FLAG_GENERATE_REPLY;
use crate::magma::protocol::MAGMA_OPCODE_ADDRESS_SPACE_GET_PROPERTIES;
use crate::magma::protocol::MAGMA_OPCODE_ADDRESS_SPACE_MAP_BUFFER;
use crate::magma::protocol::MAGMA_OPCODE_ADDRESS_SPACE_UNMAP_BUFFER;
use crate::magma::protocol::MAGMA_OPCODE_BUFFER_GET_PROPERTIES;
use crate::magma::protocol::MAGMA_OPCODE_BUFFER_RELEASE;
use crate::magma::ring::RingDeps;
use crate::magma::ring::RingSeqno;
use crate::magma::traits::BackendAddressSpace;
use crate::magma::traits::BackendBuffer;
use crate::magma::traits::GenericAddressSpace;
use crate::magma::traits::GenericBuffer;
use crate::magma::virtgpu_shared::device::decode_reply;
use crate::magma::virtgpu_shared::device::VirtioGpu;
use crate::magma::virtgpu_shared::effective_page_size;
use crate::magma::virtgpu_shared::VirtioGpuTransport;

pub struct VirtioGpuAddressSpace<T: VirtioGpuTransport> {
    pub device: Arc<VirtioGpu<T>>,
    pub object_id: u32,
}

pub struct VirtioGpuBuffer<T: VirtioGpuTransport> {
    pub device: Arc<VirtioGpu<T>>,
    pub object_id: u32,
    pub bo_handle: AtomicU32,
    pub _res_handle: AtomicU32,
    pub blob_lock: Mutex<()>,
    pub size: AtomicUsize,
    pub map_info: Mutex<Option<u32>>,
    pub used_rings: Mutex<RingDeps>,
    pub weak_self: Weak<VirtioGpuBuffer<T>>,
}

impl<T: VirtioGpuTransport> GenericAddressSpace for VirtioGpuAddressSpace<T> {
    fn as_vm_id(&self) -> Option<u32> {
        Some(self.object_id)
    }

    fn get_properties(&self) -> Result<MagmaAddressSpaceProperties> {
        let req = AddressSpaceGetProperties {
            header: MagmaCommandHeader::new(
                MAGMA_OPCODE_ADDRESS_SPACE_GET_PROPERTIES,
                std::mem::size_of::<AddressSpaceGetProperties>() as u32,
            ),
            address_space: self.object_id,
            _padding: 0,
        };
        let resp = self.device.call_cpu_cmd(req)?;
        Error::from_status(resp.status)?;
        let mut props = resp.properties;
        props.mem_alignment = props
            .mem_alignment
            .max(effective_page_size(&self.device.caps)?);
        Ok(props)
    }

    fn map_buffer_gpu(
        &self,
        buffer: &Arc<dyn BackendBuffer>,
        buffer_offset: u64,
        gpu_va: u64,
        size: u64,
        flags: MagmaGpuMapFlags,
    ) -> Result<()> {
        let buffer_id = buffer.id().ok_or(Error::InvalidArgs)?;
        let req = AddressSpaceMapBuffer {
            header: MagmaCommandHeader::new(
                MAGMA_OPCODE_ADDRESS_SPACE_MAP_BUFFER,
                std::mem::size_of::<AddressSpaceMapBuffer>() as u32,
            ),
            address_space: self.object_id,
            buffer: buffer_id,
            buffer_offset,
            gpu_va,
            size,
            flags,
        };
        self.device.submit_async_cpu_cmd(&req)
    }

    fn unmap_buffer_gpu(&self, gpu_va: u64, size: u64) -> Result<()> {
        let req = AddressSpaceUnmapBuffer {
            header: MagmaCommandHeader::new(
                MAGMA_OPCODE_ADDRESS_SPACE_UNMAP_BUFFER,
                std::mem::size_of::<AddressSpaceUnmapBuffer>() as u32,
            ),
            address_space: self.object_id,
            _pad0: 0,
            gpu_va,
            size,
        };
        self.device.submit_async_cpu_cmd(&req)
    }
}

impl<T: VirtioGpuTransport> BackendAddressSpace for VirtioGpuAddressSpace<T> {}

impl<T: VirtioGpuTransport> VirtioGpuBuffer<T> {
    fn ensure_size(&self) -> Result<usize> {
        let size = self.size.load(Ordering::Acquire);
        if size != 0 {
            return Ok(size);
        }
        let Some((props, _)) = self.get_properties()? else {
            return Err(Error::InternalError);
        };
        usize::try_from(props.size).map_err(|_| Error::InternalError)
    }

    fn ensure_blob(&self) -> Result<u32> {
        let handle = self.bo_handle.load(Ordering::Acquire);
        if handle != 0 {
            return Ok(handle);
        }
        let size = self.ensure_size()?;
        let _guard = self.blob_lock.lock().map_err(|_| Error::InternalError)?;
        let handle = self.bo_handle.load(Ordering::Acquire);
        if handle != 0 {
            return Ok(handle);
        }
        let (bo_handle, res_handle) = self
            .device
            .transport
            .create_blob(self.object_id as u64, size)?;
        self.bo_handle.store(bo_handle, Ordering::Release);
        self._res_handle.store(res_handle, Ordering::Release);
        if let Some(arc) = self.weak_self.upgrade() {
            let buf: Arc<dyn BackendBuffer> = arc;
            self.device.transport.register_buffer(&buf);
        }
        Ok(bo_handle)
    }
}

impl<T: VirtioGpuTransport> GenericBuffer for VirtioGpuBuffer<T> {
    fn map(self: Arc<VirtioGpuBuffer<T>>) -> Result<Arc<dyn MappedRegion>> {
        let bo_handle = self.ensure_blob()?;
        let size = self.ensure_size()?;
        self.device.transport.map_blob(bo_handle, size)
    }

    fn export(&self) -> Result<MagmaGpuHandle> {
        let bo_handle = self.ensure_blob()?;
        self.device.transport.export_blob(bo_handle)
    }

    fn invalidate(&self, _sync_flags: u64, _ranges: &[MagmaMappedMemoryRange]) -> Result<()> {
        Ok(())
    }

    fn flush(&self, _sync_flags: u64, _ranges: &[MagmaMappedMemoryRange]) -> Result<()> {
        Ok(())
    }

    fn as_gem_handle(&self) -> Option<u32> {
        let bo_handle = self.bo_handle.load(Ordering::Acquire);
        if bo_handle != 0 {
            Some(bo_handle)
        } else {
            None
        }
    }

    fn id(&self) -> Option<u32> {
        Some(self.object_id)
    }

    fn get_map_info(&self) -> Option<u32> {
        self.map_info.lock().ok().and_then(|g| *g)
    }

    fn get_properties(
        &self,
    ) -> Result<Option<(MagmaBufferProperties, Option<MagmaImageProperties>)>> {
        let req = BufferGetProperties {
            header: MagmaCommandHeader::with_flags(
                MAGMA_OPCODE_BUFFER_GET_PROPERTIES,
                MAGMA_COMMAND_FLAG_GENERATE_REPLY,
                std::mem::size_of::<BufferGetProperties>() as u32,
            ),
            buffer: self.object_id,
            _padding: 0,
        };
        let reply_bytes = self.device.call_cpu_cmd_raw(req.as_bytes())?;
        let mut reader = Reader::new(&reply_bytes);
        let resp = decode_reply::<BufferGetProperties>(&mut reader)?;
        Error::from_status(resp.status)?;

        let mut props = resp.properties;
        let mut next = props.header.p_next;
        props.header.p_next = 0;
        let mut image_props = None;
        while next != 0 {
            match decode_extensible_struct(&mut reader).ok_or(Error::InternalError)? {
                MagmaExtensibleStruct::ImageProperties(mut info) => {
                    next = info.header.p_next;
                    info.header.p_next = 0;
                    image_props = Some(info);
                }
                _ => return Err(Error::InternalError),
            }
        }

        let size: usize = props.size.try_into()?;
        self.size.store(size, Ordering::Release);
        if let Ok(mut map_info) = self.map_info.lock() {
            *map_info = props.cache_mode.map_info();
        }
        Ok(Some((props, image_props)))
    }

    fn record_submission(&self, sync: RingSeqno) {
        if let Ok(mut rings) = self.used_rings.lock() {
            rings.record_queue(sync);
        }
    }
}

impl<T: VirtioGpuTransport> Drop for VirtioGpuBuffer<T> {
    fn drop(&mut self) {
        let bo_handle = self.bo_handle.load(Ordering::Acquire);
        if bo_handle != 0 {
            self.device.transport.close_blob(bo_handle);
        }
        let used_rings = self
            .used_rings
            .lock()
            .map(|mut rings| std::mem::take(&mut *rings))
            .unwrap_or_default();
        let req = BufferRelease {
            header: MagmaCommandHeader::new(
                MAGMA_OPCODE_BUFFER_RELEASE,
                std::mem::size_of::<BufferRelease>() as u32,
            ),
            buffer: self.object_id,
            _padding: 0,
        };
        let _ = self
            .device
            .submit_cpu_cmd(req, &used_rings, Encoder::encode_buffer_release);
    }
}

impl<T: VirtioGpuTransport> BackendBuffer for VirtioGpuBuffer<T> {}

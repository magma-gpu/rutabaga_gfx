// Copyright 2026 The Magma GPU Project
// SPDX-License-Identifier: MIT

pub mod d3dkmt;
pub mod device;
pub mod memory;
pub mod queue;
pub mod semaphore;

use std::sync::Arc;

use windows_sys::Wdk::Graphics::Direct3D::D3DKMT_SEGMENTGROUPSIZEINFO;

use crate::magma::defines::MagmaCreateBufferInfo;
use crate::magma::defines::MagmaHeap;
use crate::magma::device::PhysicalDevice;
use crate::magma::error::Result;
use crate::magma::sys::windows::wddm::d3dkmt::D3dkmtHandle;
use crate::magma::traits::BackendPhysicalDevice;

pub trait VendorPrivateData: Send + Sync {
    fn createallocation_pdata(&self) -> Vec<u32> {
        Vec::new()
    }

    fn allocationinfo2_pdata(
        &self,
        _create_info: &MagmaCreateBufferInfo,
        _mem_heaps: &[MagmaHeap],
    ) -> Vec<u32> {
        Vec::new()
    }
}

pub trait WindowsDevice {
    fn as_wddm_handle(&self) -> D3dkmtHandle {
        0
    }

    fn vendor_private_data(&self) -> Option<&dyn VendorPrivateData> {
        None
    }
}

pub trait WindowsPhysicalDevice {
    fn as_wddm_handle(&self) -> D3dkmtHandle {
        0
    }

    #[allow(dead_code)]
    fn segment_group_size(&self) -> D3DKMT_SEGMENTGROUPSIZEINFO {
        Default::default()
    }
}

pub fn enumerate_devices(
    _info: Option<&crate::magma::defines::MagmaEnumeratePhysicalDevicesInfo>,
) -> Result<Vec<PhysicalDevice>> {
    let mut devices: Vec<PhysicalDevice> = Vec::new();
    let adapters = device::enumerate_adapters()?;

    for (adapter, mut info) in adapters {
        let physical_device: Arc<dyn BackendPhysicalDevice> = Arc::new(adapter);
        if let Ok(queue_families) = physical_device.get_queue_family_properties() {
            info.set_queue_families(&queue_families);
        }
        devices.push(PhysicalDevice::new(physical_device, info));
    }

    Ok(devices)
}

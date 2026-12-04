//! Enumerates the graphics adapters ONNX Runtime's DirectML execution
//! provider can target.
//!
//! Both the `get_available_compute_devices` command (settings UI) and the
//! Parakeet loader use [`enumerate_dxgi_adapters`] so the DXGI index shown in
//! the UI is the same index passed to `DirectMLExecutionProvider::with_device_id`.

use serde::{Deserialize, Serialize};

pub const NVIDIA_VENDOR_ID: u32 = 0x10DE;
pub const INTEL_VENDOR_ID: u32 = 0x8086;
/// Microsoft Basic Render Driver (software fallback), never a real device.
pub const DXGI_SOFTWARE_VENDOR_ID: u32 = 0x1414;

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct DxgiAdapterInfo {
    /// DXGI adapter index. This is the DirectML device id.
    pub index: i32,
    pub name: String,
    pub vendor_id: u32,
    pub dedicated_vram_mb: u64,
}

impl DxgiAdapterInfo {
    pub fn selection_value(&self) -> String {
        format!("dml:{}", self.index)
    }
}

#[cfg(target_os = "windows")]
pub fn enumerate_dxgi_adapters() -> Vec<DxgiAdapterInfo> {
    #[repr(C)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[repr(C)]
    struct Luid {
        low: u32,
        high: i32,
    }

    #[repr(C)]
    struct AdapterDesc {
        description: [u16; 128],
        vendor_id: u32,
        device_id: u32,
        sub_sys_id: u32,
        revision: u32,
        dedicated_video_memory: usize,
        dedicated_system_memory: usize,
        shared_system_memory: usize,
        adapter_luid: Luid,
    }

    #[link(name = "dxgi")]
    extern "system" {
        fn CreateDXGIFactory(riid: *const Guid, pp_factory: *mut *mut std::ffi::c_void) -> i32;
    }

    let iid = Guid {
        data1: 0x7b71_66ec,
        data2: 0x21c7,
        data3: 0x44ae,
        data4: [0xb2, 0x1a, 0xc9, 0xae, 0x32, 0x1a, 0xe3, 0x69],
    };

    unsafe {
        let mut factory: *mut std::ffi::c_void = std::ptr::null_mut();
        if CreateDXGIFactory(&iid, &mut factory) < 0 || factory.is_null() {
            log::warn!("Failed to create DXGIFactory");
            return Vec::new();
        }

        let vtable = *(factory as *const *const usize);
        type EnumAdapters =
            unsafe extern "system" fn(*mut std::ffi::c_void, u32, *mut *mut std::ffi::c_void) -> i32;
        type GetDesc = unsafe extern "system" fn(*mut std::ffi::c_void, *mut AdapterDesc) -> i32;
        type Release = unsafe extern "system" fn(*mut std::ffi::c_void) -> u32;

        let enum_adapters: EnumAdapters = std::mem::transmute(*vtable.add(7));
        let release_factory: Release = std::mem::transmute(*vtable.add(2));
        let mut adapters = Vec::new();

        for index in 0..16 {
            let mut adapter: *mut std::ffi::c_void = std::ptr::null_mut();
            if enum_adapters(factory, index, &mut adapter) < 0 || adapter.is_null() {
                break;
            }
            let adapter_vtable = *(adapter as *const *const usize);
            let get_desc: GetDesc = std::mem::transmute(*adapter_vtable.add(8));
            let release: Release = std::mem::transmute(*adapter_vtable.add(2));
            let mut desc = std::mem::zeroed::<AdapterDesc>();
            if get_desc(adapter, &mut desc) >= 0 {
                // DXGI_ADAPTER_DESC::Description is UTF-16; decode it properly
                // so localized/adapter names with non-ASCII chars are not mangled.
                let len = desc
                    .description
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(desc.description.len());
                let description = String::from_utf16_lossy(&desc.description[..len])
                    .trim()
                    .to_string();

                let vendor_name = match desc.vendor_id {
                    NVIDIA_VENDOR_ID => "NVIDIA",
                    INTEL_VENDOR_ID => "Intel",
                    0x1002 | 0x1022 => "AMD",
                    _ => "",
                };

                let name = if vendor_name.is_empty() || description.contains(vendor_name) {
                    description
                } else {
                    format!("{} ({})", description, vendor_name)
                };

                let dedicated_vram_mb =
                    (desc.dedicated_video_memory as u64) / (1024 * 1024);

                log::debug!(
                    "DXGI adapter {}: {} (vendor 0x{:X}) - {} MB dedicated VRAM",
                    index,
                    name,
                    desc.vendor_id,
                    dedicated_vram_mb
                );

                // Skip Microsoft Basic Render Driver
                if desc.vendor_id == DXGI_SOFTWARE_VENDOR_ID {
                    release(adapter);
                    continue;
                }

                adapters.push(DxgiAdapterInfo {
                    index: index as i32,
                    name,
                    vendor_id: desc.vendor_id,
                    dedicated_vram_mb,
                });
            }
            release(adapter);
        }

        release_factory(factory);

        if adapters.is_empty() {
            log::warn!("No DXGI adapters found");
        } else {
            log::info!("Found {} DXGI adapters", adapters.len());
        }

        adapters
    }
}

#[cfg(not(target_os = "windows"))]
pub fn enumerate_dxgi_adapters() -> Vec<DxgiAdapterInfo> {
    Vec::new()
}

/// Adapter ids to try for DirectML, best first: NVIDIA adapters, then the
/// remaining hardware adapters. Ordering only matters when the user has not
/// picked a device explicitly.
pub fn preferred_dml_device_ids(adapters: &[DxgiAdapterInfo]) -> Vec<i32> {
    let mut ids: Vec<i32> = adapters
        .iter()
        .filter(|adapter| adapter.vendor_id == NVIDIA_VENDOR_ID)
        .map(|adapter| adapter.index)
        .collect();
    ids.extend(
        adapters
            .iter()
            .filter(|adapter| adapter.vendor_id != NVIDIA_VENDOR_ID)
            .map(|adapter| adapter.index),
    );
    ids
}

#[cfg(test)]
mod tests {
    use super::{preferred_dml_device_ids, DxgiAdapterInfo, DXGI_SOFTWARE_VENDOR_ID, NVIDIA_VENDOR_ID};

    fn adapter(index: i32, vendor_id: u32) -> DxgiAdapterInfo {
        DxgiAdapterInfo {
            index,
            name: format!("adapter {index}"),
            vendor_id,
            dedicated_vram_mb: 1024,
        }
    }

    #[test]
    fn prefers_nvidia_when_intel_is_enumerated_first() {
        let adapters = [
            adapter(0, 0x8086),
            adapter(1, 0x8086),
            adapter(2, NVIDIA_VENDOR_ID),
        ];
        assert_eq!(preferred_dml_device_ids(&adapters), vec![2, 0, 1]);
    }

    #[test]
    fn keeps_nvidia_first_when_it_is_adapter_zero() {
        let adapters = [
            adapter(0, NVIDIA_VENDOR_ID),
            adapter(1, 0x8086),
            adapter(2, DXGI_SOFTWARE_VENDOR_ID),
        ];
        assert_eq!(preferred_dml_device_ids(&adapters), vec![0, 1, 2]);
    }

    #[test]
    fn selection_value_uses_dxgi_index() {
        assert_eq!(adapter(3, 0x8086).selection_value(), "dml:3");
    }
}

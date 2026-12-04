//! Compute device (ONNX execution provider target) selection.
//!
//! The settings UI stores the user's choice in localStorage (`meetilyComputeDevice`)
//! and mirrors it here through [`set_compute_device`]. The choice is also persisted
//! to `$APPDATA/com.meetily.ai/compute_device.json` so the Parakeet loader picks it
//! up on the next app start even before the webview sends anything.
//!
//! Resolution order used by the loader:
//!   1. `MEETILY_DML_DEVICE` env var (explicit adapter index) — always wins
//!   2. the stored selection (`cpu` or `dml:<index>`)
//!   3. auto: NVIDIA adapters first, then other hardware adapters, then CPU

use crate::device_enum::{enumerate_dxgi_adapters, preferred_dml_device_ids, DxgiAdapterInfo};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, Runtime};

pub const SELECTION_FILE: &str = "compute_device.json";
pub const CPU_SELECTION: &str = "cpu";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComputeDevice {
    Cpu,
    /// DirectML device id, which is the DXGI adapter index.
    Dml(i32),
}

impl ComputeDevice {
    pub fn selection_value(&self) -> String {
        match self {
            ComputeDevice::Cpu => CPU_SELECTION.to_string(),
            ComputeDevice::Dml(index) => format!("dml:{index}"),
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        if value.eq_ignore_ascii_case(CPU_SELECTION) {
            return Some(ComputeDevice::Cpu);
        }
        value
            .strip_prefix("dml:")
            .and_then(|index| index.trim().parse::<i32>().ok())
            .map(ComputeDevice::Dml)
    }
}

/// One row in the settings selector.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ComputeDeviceOption {
    /// Persisted value: `cpu` or `dml:<index>`.
    pub value: String,
    /// Human readable label, e.g. `NVIDIA GeForce RTX 5070 (NVIDIA) — 12288 MB VRAM`.
    pub label: String,
    /// `cpu` or `dml`.
    pub kind: String,
    pub index: Option<i32>,
    pub dedicated_vram_mb: Option<u64>,
    pub vendor_id: Option<u32>,
}

impl ComputeDeviceOption {
    fn cpu() -> Self {
        Self {
            value: CPU_SELECTION.to_string(),
            label: "CPU (sem aceleração DirectML)".to_string(),
            kind: "cpu".to_string(),
            index: None,
            dedicated_vram_mb: None,
            vendor_id: None,
        }
    }

    fn from_adapter(adapter: &DxgiAdapterInfo) -> Self {
        Self {
            value: adapter.selection_value(),
            label: format!(
                "{} — {} MB de VRAM dedicada",
                adapter.name, adapter.dedicated_vram_mb
            ),
            kind: "dml".to_string(),
            index: Some(adapter.index),
            dedicated_vram_mb: Some(adapter.dedicated_vram_mb),
            vendor_id: Some(adapter.vendor_id),
        }
    }
}

/// CPU first, then every DXGI adapter DirectML can address.
pub fn list_compute_devices() -> Vec<ComputeDeviceOption> {
    let mut options = vec![ComputeDeviceOption::cpu()];
    options.extend(
        enumerate_dxgi_adapters()
            .iter()
            .map(ComputeDeviceOption::from_adapter),
    );
    options
}

/// Explicit user selection mirrored from the webview, if one was set this session.
static ACTIVE_SELECTION: Mutex<Option<ComputeDevice>> = Mutex::new(None);

fn selection_path<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|dir| dir.join(SELECTION_FILE))
}

#[derive(Serialize, Deserialize)]
struct StoredSelection {
    device: String,
}

/// Persist the choice and update the in-memory selection used by the loader.
pub fn apply_selection<R: Runtime>(
    app: &AppHandle<R>,
    device: ComputeDevice,
) -> Result<(), String> {
    if let Some(path) = selection_path(app) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("failed to create app data dir: {error}"))?;
        }
        let payload = StoredSelection {
            device: device.selection_value(),
        };
        let json = serde_json::to_vec_pretty(&payload)
            .map_err(|error| format!("failed to serialize compute device: {error}"))?;
        std::fs::write(&path, json)
            .map_err(|error| format!("failed to write {}: {error}", path.display()))?;
    }

    let mut guard = ACTIVE_SELECTION
        .lock()
        .map_err(|_| "compute device lock poisoned".to_string())?;
    *guard = Some(device);
    log::info!("Compute device selection set to {}", device.selection_value());
    Ok(())
}

/// Load the choice written by a previous session during app startup.
pub fn initialize_from_app<R: Runtime>(app: &AppHandle<R>) {
    let stored = selection_path(app)
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|raw| serde_json::from_str::<StoredSelection>(&raw).ok())
        .and_then(|stored| ComputeDevice::parse(&stored.device));

    match stored {
        Some(device) => {
            log::info!(
                "Loaded stored compute device selection: {}",
                device.selection_value()
            );
            if let Ok(mut guard) = ACTIVE_SELECTION.lock() {
                *guard = Some(device);
            }
        }
        None => log::info!("No stored compute device selection; using automatic order"),
    }
}

/// Env override, then stored selection. `None` means automatic ordering.
pub fn explicit_selection() -> Option<ComputeDevice> {
    if let Ok(value) = std::env::var("MEETILY_DML_DEVICE") {
        if let Some(device) = ComputeDevice::parse(&value) {
            log::info!(
                "MEETILY_DML_DEVICE overrides compute device selection: {}",
                device.selection_value()
            );
            return Some(device);
        }
    }

    ACTIVE_SELECTION.lock().ok().and_then(|guard| *guard)
}

/// Resolves the DirectML ids for an explicit selection. `None` means "use the
/// automatic NVIDIA-first order".
fn resolve_dml_order(
    selection: Option<ComputeDevice>,
    adapters: &[DxgiAdapterInfo],
) -> Option<Vec<i32>> {
    match selection {
        Some(ComputeDevice::Cpu) => {
            log::info!("Compute device selection is CPU; skipping DirectML");
            Some(Vec::new())
        }
        Some(ComputeDevice::Dml(index)) => Some(vec![index]),
        None => {
            let preferred = preferred_dml_device_ids(adapters);
            if preferred.is_empty() {
                None
            } else {
                Some(preferred)
            }
        }
    }
}

/// DirectML device ids to try, in order. Empty when the user selected CPU.
pub fn dml_device_order(adapters: &[DxgiAdapterInfo]) -> Vec<i32> {
    resolve_dml_order(explicit_selection(), adapters).unwrap_or_else(|| vec![0])
}

#[tauri::command]
pub fn get_available_compute_devices() -> Vec<ComputeDeviceOption> {
    list_compute_devices()
}

/// Returns the selection the loader will actually use: stored choice, or the
/// first adapter in the automatic order, or CPU when no adapter exists.
#[tauri::command]
pub fn get_compute_device_selection() -> String {
    if let Some(device) = explicit_selection() {
        return device.selection_value();
    }

    match preferred_dml_device_ids(&enumerate_dxgi_adapters()).first() {
        Some(index) => ComputeDevice::Dml(*index).selection_value(),
        None => CPU_SELECTION.to_string(),
    }
}

/// Mirror the localStorage choice into Rust on app startup, without touching a
/// model that may already be loading. The stored `compute_device.json` is read
/// first at startup; this only catches a localStorage that changed while the
/// app was closed (or a first run where the file does not exist yet).
#[tauri::command]
pub fn sync_compute_device<R: Runtime>(app: AppHandle<R>, device: String) -> Result<(), String> {
    let parsed = ComputeDevice::parse(&device)
        .ok_or_else(|| format!("invalid compute device '{device}', expected 'cpu' or 'dml:<index>'"))?;

    if explicit_selection() == Some(parsed) && std::env::var("MEETILY_DML_DEVICE").is_err() {
        return Ok(());
    }

    apply_selection(&app, parsed)
}

#[tauri::command]
pub async fn set_compute_device<R: Runtime>(
    app: AppHandle<R>,
    device: String,
) -> Result<(), String> {
    let parsed = ComputeDevice::parse(&device)
        .ok_or_else(|| format!("invalid compute device '{device}', expected 'cpu' or 'dml:<index>'"))?;

    apply_selection(&app, parsed)?;
    crate::parakeet_engine::commands::reload_loaded_model(&app).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{resolve_dml_order, ComputeDevice};
    use crate::device_enum::{DxgiAdapterInfo, NVIDIA_VENDOR_ID};

    fn adapter(index: i32, vendor_id: u32) -> DxgiAdapterInfo {
        DxgiAdapterInfo {
            index,
            name: format!("adapter {index}"),
            vendor_id,
            dedicated_vram_mb: 4096,
        }
    }

    #[test]
    fn parses_cpu_and_dml_values() {
        assert_eq!(ComputeDevice::parse("cpu"), Some(ComputeDevice::Cpu));
        assert_eq!(ComputeDevice::parse("CPU"), Some(ComputeDevice::Cpu));
        assert_eq!(ComputeDevice::parse("dml:2"), Some(ComputeDevice::Dml(2)));
        assert_eq!(ComputeDevice::parse("dml: 1"), Some(ComputeDevice::Dml(1)));
        assert_eq!(ComputeDevice::parse("gpu:1"), None);
        assert_eq!(ComputeDevice::parse("dml:x"), None);
    }

    #[test]
    fn selection_values_round_trip() {
        for device in [ComputeDevice::Cpu, ComputeDevice::Dml(0), ComputeDevice::Dml(3)] {
            assert_eq!(ComputeDevice::parse(&device.selection_value()), Some(device));
        }
    }

    #[test]
    fn explicit_selection_skips_or_pins_directml() {
        let adapters = [
            adapter(0, 0x8086),
            adapter(1, NVIDIA_VENDOR_ID),
        ];

        // Stored "CPU" -> no DirectML attempt at all.
        assert_eq!(
            resolve_dml_order(Some(ComputeDevice::Cpu), &adapters),
            Some(Vec::new())
        );
        // Stored "dml:0" -> exactly that adapter, even though NVIDIA is preferred.
        assert_eq!(
            resolve_dml_order(Some(ComputeDevice::Dml(0)), &adapters),
            Some(vec![0])
        );
        // No stored choice -> automatic NVIDIA-first order.
        assert_eq!(resolve_dml_order(None, &adapters), Some(vec![1, 0]));
        // No adapters at all -> fall back to the loader's default id.
        assert_eq!(resolve_dml_order(None, &[]), None);
    }
}
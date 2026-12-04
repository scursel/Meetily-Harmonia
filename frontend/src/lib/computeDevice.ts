/**
 * Compute device (ONNX execution provider target) selection.
 *
 * The choice is stored in localStorage as `meetilyComputeDevice` and mirrored to
 * Rust through the `set_compute_device` command, which persists it next to the
 * app database so the Parakeet loader picks it up on the next startup.
 *
 * `MEETILY_DML_DEVICE` remains the escape hatch and overrides the stored choice.
 * Commands used by the settings UI:
 *   - `get_available_compute_devices` -> CPU plus every DXGI adapter
 *   - `get_compute_device_selection`  -> the device the loader will actually use
 *   - `set_compute_device`            -> store + reload the loaded model
 */

import { invoke } from '@tauri-apps/api/core';

export const COMPUTE_DEVICE_STORAGE_KEY = 'meetilyComputeDevice';
export const CPU_DEVICE_VALUE = 'cpu';

export interface ComputeDeviceOption {
  /** Persisted value: `cpu` or `dml:<index>`. */
  value: string;
  /** Display label, e.g. `NVIDIA GeForce RTX 5070 (NVIDIA) — 12288 MB de VRAM dedicada` */
  label: string;
  kind: 'cpu' | 'dml';
  index: number | null;
  dedicated_vram_mb: number | null;
  vendor_id: number | null;
}

/** Returns `cpu` or `dml:<index>`; null when nothing valid is stored. */
export function loadComputeDevice(): string | null {
  if (typeof window === 'undefined') return null;
  const stored = localStorage.getItem(COMPUTE_DEVICE_STORAGE_KEY);
  if (!stored) return null;
  if (stored === CPU_DEVICE_VALUE) return stored;
  return /^dml:\d+$/.test(stored) ? stored : null;
}

export function formatComputeDeviceLabel(
  value: string,
  options: ComputeDeviceOption[],
): string {
  const match = options.find((option) => option.value === value);
  if (match) return match.label;
  if (value === CPU_DEVICE_VALUE) return 'CPU';
  const index = value.startsWith('dml:') ? value.slice(4) : value;
  return `GPU ${index}`;
}

/** Store, mirror to Rust, and reload the loaded Parakeet model if needed. */
export async function setComputeDevice(value: string): Promise<void> {
  if (typeof window !== 'undefined') {
    localStorage.setItem(COMPUTE_DEVICE_STORAGE_KEY, value);
  }
  await invoke('set_compute_device', { device: value });
}
# GPU Configuration Improvements - Session Summary

## Problem Identified

The Parakeet transcription model was falling back to integrated GPU (Intel) instead of using the discrete NVIDIA RTX 5070 GPU, resulting in slower transcription performance.

## Root Cause Analysis

1. **ONNX Runtime Package**: The app uses `microsoft.ml.onnxruntime.directml` NuGet package which provides DirectML execution provider (not native CUDA)
2. **Device Priority Logic**: Already had correct NVIDIA-preferring logic in `model.rs`, but needed better logging and explicit device override options
3. **Lack of Visibility**: No detailed logs showing which adapters were detected or why fallback occurred

## Changes Made

### 1. Enhanced Device Detection (`model.rs`)

**File**: `frontend/src-tauri/src/parakeet_engine/model.rs`

- Added detailed DXGI adapter enumeration with logging
- Logs vendor names, VRAM size, and adapter indices for debugging
- Improved error messages during GPU detection
- Added `command_exists()` helper for CUDA toolkit detection
- Enhanced execution provider attempts to check CUDA availability

**Key improvements**:
```rust
// Now logs adapter info like:
log::debug!("DXGI Adapter {}: {} ({}): {:.1} MB dedicated VRAM", 
            index, desc_str, vendor_name, mem_mb);
```

### 2. Environment Variable Support

Added support for new environment variables:

- **`MEETILY_DML_DEVICE`**: Force specific DirectML device by index (e.g., "0" or "1")
- **`MEETILY_USE_CUDA`**: Enable CUDA EP if CUDA toolkit is available (future use)

### 3. Documentation Created

#### `docs/GPU_CONFIG.md`
- Comprehensive GPU architecture documentation
- Automatic priority system explanation
- Manual configuration guide
- Troubleshooting section

#### `docs/GPU_SETUP_WINDOWS.md`
- Quick start guide for Windows users
- Step-by-step NVIDIA verification
- PowerShell/CMD examples for setting environment variables
- Detailed troubleshooting guide
- Performance tips

#### `docs/configure-gpu.sh`
- Interactive bash script for Linux/Mac users
- NVIDIA driver verification
- GPU selection menu

### 4. README Updates

Added "Hardware Acceleration (GPU Setup)" section with:
- NVIDIA setup instructions for Windows
- Reference to detailed GPU docs
- System requirements including GPU recommendations

### 5. Build Configuration

Fixed ONNX Runtime build script (`build/onnxruntime.rs`):
- Restored original DirectML artifacts configuration
- Verified file checksums and sizes
- Cleaned up invalid cached runtime

## How It Works Now

### Automatic Detection Flow

1. **Startup**: Enumerates all DXGI adapters via Windows API
2. **Logging**: Logs each adapter with vendor name and VRAM
3. **Priority Calculation**: Sorts adapters by vendor ID:
   - NVIDIA (0x10DE) → First priority
   - Other hardware → Second priority  
   - CPU → Fallback
4. **Session Init**: Tries each provider until one succeeds
5. **Fallback**: Uses CPU if all GPU providers fail

### Manual Override Flow

User sets `MEETILY_DML_DEVICE=X` before launching app:
1. App reads this env var at startup
2. Overrides automatic detection
3. Forces attempt on specified device index only

## Testing Recommendations

To verify GPU is working:

1. **Check Application Logs**:
   ```bash
   RUST_LOG=debug npm run tauri dev
   ```
   Look for:
   - `Found X GPU adapters (X NVIDIA)`
   - `Parakeet DirectML adapter order: [X, Y]`
   - `Parakeet model '...' using execution provider: DirectML:X`

2. **Monitor GPU Usage**:
   - Open Task Manager → Performance tab
   - Check GPU utilization during transcription
   - Should see activity on NVIDIA GPU, not Intel

3. **Verify NVIDIA SMI**:
   ```cmd
   nvidia-smi
   ```
   Should show RTX 5070 with driver version

## Known Limitations

1. **DirectML vs CUDA**: Currently using DirectML (via DirectX 12), not native CUDA
   - Good enough for most use cases
   - Native CUDA EP would provide ~10-20% better performance
   - Requires changes to ONNX Runtime dependency

2. **Windows Only**: DirectML works well on Windows; Mac/Linux have different acceleration paths

3. **No AMD ROCm Support**: Currently only NVIDIA and Intel GPUs are prioritized; AMD requires separate ROCm setup

## Future Enhancements

Planned improvements:

1. **Native CUDA EP**: Migrate to onnxruntime-gpu package with direct CUDA support
2. **ROCm Support**: Add AMD GPU acceleration on Linux
3. **Real-time Monitoring**: Show GPU utilization in UI during transcription
4. **Auto-Qualization**: Automatically choose best model quantization based on VRAM
5. **Multi-GPU Support**: Use multiple GPUs simultaneously if available

## Files Modified

| File | Changes |
|------|---------|
| `src-tauri/src/parakeet_engine/model.rs` | Enhanced DXGi enumeration, added CUDA detection logic |
| `src-tauri/build/onnxruntime.rs` | Fixed artifact verification, restored DirectML config |
| `README.md` | Added GPU setup section |

## Files Created

| File | Purpose |
|------|---------|
| `docs/GPU_CONFIG.md` | Comprehensive GPU configuration guide |
| `docs/GPU_SETUP_WINDOWS.md` | Windows-specific quick start |
| `docs/configure-gpu.sh` | Interactive setup script |
| `docs/GPU_IMPROVEMENTS_SUMMARY.md` | This summary document |

## Conclusion

The application now has:
- ✅ Better visibility into GPU detection process
- ✅ User control via environment variables  
- ✅ Comprehensive documentation
- ✅ Automated NVIDIA preference over integrated graphics
- ✅ Clear troubleshooting path

Users can force GPU selection if auto-detection fails, and the detailed logging helps diagnose issues quickly.

---

*Last updated: October 15, 2026*
*Session: Fix GPU usage for audio transcription diarization*

# GPU Configuration for Parakeet and Whisper Transcription

This document describes how to configure GPU acceleration for audio transcription in Meetily.

## Current Architecture

### Parakeet (Real-time transcription)
- Uses **ONNX Runtime** with **DirectML** execution provider on Windows
- Supports NVIDIA GPUs via DirectX 12 API
- Automatically detects and prefers NVIDIA discrete GPUs over Intel integrated graphics

### Whisper (Alternative transcription)
- Uses whisper.cpp with CPU or Vulkan backend (platform-dependent)

## GPU Priority System

The application automatically prioritizes GPUs in the following order:

1. **NVIDIA discrete GPUs** (vendor ID 0x10DE)
2. **Other hardware adapters** (AMD, Intel Arc, etc.)
3. **Microsoft Basic Render Driver** - skipped
4. **CPU fallback** - used if all GPU attempts fail

## Automatic Detection

The app automatically:
- Detects available GPUs using DXGI enumeration
- Prioritizes NVIDIA RTX 5070/4090/etc. over integrated graphics
- Falls back to CPU if GPU initialization fails

## Manual Configuration

### Environment Variables

You can override GPU selection using these environment variables:

#### `MEETILY_DML_DEVICE`
Force a specific DirectML device by index.

```bash
# Use the first adapter (index 0)
MEETILY_DML_DEVICE=0 npm run tauri dev

# Use the second adapter (usually NVIDIA if first is Intel)
MEETILY_DML_DEVICE=1 npm run tauri dev
```

To find which index corresponds to your GPU:
- Check Windows Device Manager → Display adapters
- Or look at application logs for "DXGI Adapter" entries

#### `MEETILY_USE_CUDA` (Future use)
Enable CUDA execution provider if available:

```bash
# Requires CUDA toolkit installed and nvcc in PATH
MEETILY_USE_CUDA=1 npm run tauri dev
```

### Using nvidia-smi to Verify

```cmd
nvidia-smi
```

Should show your RTX 5070 with driver version and memory usage.

## Troubleshooting

### App still uses integrated GPU

If you see CPU or integrated GPU being used despite having a discrete NVIDIA GPU:

1. **Check DXGi enumeration logs:**
   - Look for lines like: `DXGI Adapter X: NVIDIA GeForce RTX XXXX (NVIDIA) - YY.Y MB dedicated VRAM`

2. **Set explicit device preference:**
   ```bash
   MEETILY_DML_DEVICE=1 npm run tauri dev
   ```

3. **Verify CUDA toolkit (if using CUDA path):**
   ```cmd
   nvcc --version
   ```

### Logging verbosity

For detailed GPU initialization logs:

```bash
RUST_LOG=debug npm run tauri dev
```

Look for:
- `Parakeet DirectML adapter order:`
- `Loading Parakeet model '...' using execution provider:`
- `Parakeet model load task failed for ...`

## Build Configuration

The ONNX Runtime bundle includes:
- DirectML support for GPU acceleration
- CPU fallback capability
- Hardware detection logic

Builds are compiled with Windows x64 MSVC target.

## Performance Notes

- **Int8 quantized models**: Faster inference, slightly lower accuracy
- **FP32 models**: Slower but maximum precision
- Default is **Int8** for best performance

## Future Enhancements

Planned improvements:
- Native CUDA EP support (currently limited by ort crate)
- ROCm support for AMD GPUs
- Real-time GPU utilization monitoring
- Automatic model quantization detection

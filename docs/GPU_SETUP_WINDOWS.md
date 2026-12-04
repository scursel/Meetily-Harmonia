# GPU Setup Guide for Windows

## Quick Start

### 1. Verify NVIDIA Installation

Open PowerShell and run:

```powershell
nvidia-smi
```

You should see output like:

```
+-----------------------------------------------------------------------------+
| NVIDIA-SMI 560.94         Driver Version: 560.94         CUDA Version: 12.6  |
|-------------------------------+----------------------+----------------------+
| GPU  Name        Persistence-M| Bus-Id        Disp.A | Volatile Uncorr. ECC |
| Fan  Temp  Perf  Pwr:Usage/Cap|         Memory-Usage | GPU-Util  Compute M. |
|===============================+======================+======================|
|   0  NVIDIA GeForce...   Off | 00000000:01:00.0  On |                  N/A |
| N/A   38C    P8    18W /  N/A |    204MiB /  12288MiB |     10%      Default |
+-------------------------------+----------------------+----------------------+
```

If you don't see NVIDIA, you need to install drivers from:  
https://www.nvidia.com/Download/index.aspx

### 2. Install the App

Run the installer or build from source.

### 3. Configure GPU (Optional)

By default, Meetily automatically detects GPUs and prioritizes NVIDIA RTX over integrated graphics.

To force a specific GPU device:

**PowerShell:**
```powershell
$env:MEETILY_DML_DEVICE="1"
npm run tauri dev
```

**CMD:**
```cmd
set MEETILY_DML_DEVICE=1
npm run tauri dev
```

## Troubleshooting

### App still uses Intel integrated graphics

Check DXGI adapter order in application logs:

1. Enable debug logging:
   ```bash
   $env:RUST_LOG="debug"
   npm run tauri dev
   ```

2. Look for lines like:
   ```
   DXGI Adapter 0: Intel UHD Graphics (Intel) - 1024 MB dedicated VRAM
   DXGI Adapter 1: NVIDIA GeForce RTX 5070 (NVIDIA) - 12288 MB dedicated VRAM
   Parakeet DirectML adapter order: [1, 0]
   ```

3. If order is wrong, set explicit device:
   ```powershell
   $env:MEETILY_DML_DEVICE="0"
   ```

### ONNX Runtime fails to initialize

This can happen if:
- DirectX 12 is not updated
- GPU drivers are too old
- System doesn't support DirectML

**Solution:** Update Windows to latest version and update GPU drivers.

### Transcription is slow

Check if GPU is being used:

1. Open Task Manager → Performance tab
2. Look for GPU activity during transcription
3. Check application logs for "using execution provider: DirectML:X"

## Advanced Configuration

### CUDA Support (Future)

Currently using DirectML as primary GPU acceleration on Windows. CUDA support is planned but requires additional configuration:

1. Install CUDA Toolkit from https://developer.nvidia.com/cuda-toolkit
2. Set environment variable: `MEETILY_USE_CUDA=1`
3. Rebuild with CUDA features enabled

See [docs/GPU_CONFIG.md](GPU_CONFIG.md) for more details.

### Performance Tips

- **Int8 quantized models**: Fastest inference (~30% faster than FP32)
- **Close other GPU-intensive applications**: Free up VRAM for better performance
- **Keep GPU drivers updated**: Latest drivers have best DX12/DirectML support
- **Use discrete GPU only**: Avoid using integrated graphics when possible

## Environment Variables Reference

| Variable | Description | Example Value |
|----------|-------------|---------------|
| `MEETILY_DML_DEVICE` | Force specific DirectML device index | `0`, `1`, `2` |
| `MEETILY_USE_CUDA` | Enable CUDA EP (if available) | `1` |
| `RUST_LOG` | Logging verbosity | `debug`, `info`, `warn` |

Device indices correspond to Windows Display adapters order:
- Index 0: Usually first adapter listed in Device Manager
- Index 1: Second adapter
- etc.

## Need Help?

If you're experiencing GPU issues:

1. Run the setup guide: [`./docs/setup-gpu.ps1`](./docs/setup-gpu.ps1)
2. Check logs: Look for `Parakeet model*` entries
3. Create an issue on GitHub with log output

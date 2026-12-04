#!/bin/bash
# configure-gpu.sh - Help script for setting up GPU acceleration on Meetily

echo "🔧 Meetily GPU Configuration Helper"
echo "===================================="
echo ""

# Check NVIDIA drivers
echo "Checking NVIDIA drivers..."
if command -v nvidia-smi &> /dev/null; then
    echo "✅ NVIDIA drivers found!"
    nvidia-smi --query-gpu=name,memory.total,driver_version --format=csv,noheader,nounits
else
    echo "⚠️  NVIDIA drivers not detected"
    echo "   Please install NVIDIA drivers from: https://www.nvidia.com/Download/index.aspx"
fi
echo ""

# Check CUDA installation
echo "Checking CUDA toolkit..."
if command -v nvcc &> /dev/null; then
    echo "✅ CUDA toolkit installed:"
    nvcc --version | head -1
else
    echo "⚠️  CUDA toolkit not installed (DirectML will be used instead)"
fi
echo ""

# Show current environment variables
echo "Current GPU-related environment variables:"
echo "- MEETILY_DML_DEVICE: ${MEETILY_DML_DEVICE:-Not set (auto-detect)}"
echo "- MEETILY_USE_CUDA: ${MEETILY_USE_CUDA:-Not set}"
echo ""

# Offer to configure environment
echo "How would you like to run the app?"
echo ""
echo "1) Auto-detect GPU (recommended - tries NVIDIA first)"
echo "2) Force specific DirectML device (set MEETILY_DML_DEVICE)"
echo "3) Try CUDA if available (requires CUDA toolkit)"
echo "4) Use CPU only (fastest startup, slowest transcription)"
echo ""
read -p "Enter choice [1-4]: " choice

case $choice in
    1)
        echo "✓ Auto-detect mode selected"
        echo ""
        echo "To run with auto-detect GPU:"
        echo ""
        echo "  npm run tauri dev"
        ;;
    2)
        read -p "Enter device index (e.g., 0 or 1): " device_index
        export MEETILY_DML_DEVICE=$device_index
        echo "✓ Using DirectML device: $device_index"
        echo ""
        echo "Run with:"
        echo ""
        echo "  export MEETILY_DML_DEVICE=$device_index"
        echo "  npm run tauri dev"
        ;;
    3)
        export MEETILY_USE_CUDA=1
        echo "✓ CUDA mode enabled (if CUDA toolkit is available)"
        echo ""
        echo "Run with:"
        echo ""
        echo "  export MEETILY_USE_CUDA=1"
        echo "  npm run tauri dev"
        ;;
    4)
        echo "✓ CPU-only mode"
        echo ""
        echo "Run with:"
        echo ""
        echo "  npm run tauri dev"
        echo ""
        echo "(CPU is the fallback anyway if GPUs fail)"
        ;;
    *)
        echo "Invalid choice, using auto-detect"
        ;;
esac

echo ""
echo "📝 For more information, see: docs/GPU_CONFIG.md"
echo ""

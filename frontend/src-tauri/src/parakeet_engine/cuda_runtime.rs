//! Probe for the ONNX Runtime CUDA execution provider on disk.

use std::path::Path;

const CUDA_PROVIDER_DLL: &str = "onnxruntime_providers_cuda.dll";

/// In-tree bundle locations, used when the app runs from a build directory
/// rather than from an installed layout.
const BUNDLE_DIRS: [&str; 2] = [
    r"D:\Transcriber\meetily-repo\frontend\src-tauri\binaries\onnxruntime",
    r"D:\Transcriber\meetily-repo\frontend\src-tauri\binaries\onnxruntime-cuda",
];

/// True when the CUDA provider DLL sits next to the executable, in the
/// executable's `onnxruntime` subdirectory, or in one of the bundled runtime
/// directories. Directories that do not exist are treated as absent.
pub fn cuda_provider_dll_present() -> bool {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if contains_provider(dir) || contains_provider(&dir.join("onnxruntime")) {
                return true;
            }
        }
    }

    BUNDLE_DIRS
        .iter()
        .any(|dir| contains_provider(Path::new(dir)))
}

fn contains_provider(dir: &Path) -> bool {
    dir.join(CUDA_PROVIDER_DLL).is_file()
}

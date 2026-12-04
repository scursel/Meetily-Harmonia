//! Execution-provider ordering for the Parakeet engine.
//!
//! The loader tries providers in a fixed preference order: CUDA first when it
//! is available, then each DirectML adapter in the given order, and finally
//! CPU as the always-available fallback.
//!
//! This module is pure label construction: it never touches ONNX Runtime, a
//! GPU, or any device enumeration, so the ordering can be unit tested without
//! hardware.

/// Build the ordered list of execution-provider labels to try.
///
/// - `cuda_present`: when true, `"CUDA:0"` is the first label.
/// - `dml_device_ids`: DirectML device ids, tried in slice order as
///   `"DirectML:{id}"`.
///
/// The result always ends with `"CPU"`.
pub fn execution_provider_labels(cuda_present: bool, dml_device_ids: &[i32]) -> Vec<String> {
    let mut labels = Vec::with_capacity(dml_device_ids.len() + 2);

    if cuda_present {
        labels.push("CUDA:0".to_string());
    }

    for device_id in dml_device_ids {
        labels.push(format!("DirectML:{device_id}"));
    }

    labels.push("CPU".to_string());

    labels
}

#[cfg(test)]
mod tests {
    use super::execution_provider_labels;

    #[test]
    fn cuda_comes_first_then_dml_then_cpu() {
        let labels = execution_provider_labels(true, &[0, 2]);
        assert_eq!(labels, vec!["CUDA:0", "DirectML:0", "DirectML:2", "CPU"]);
    }

    #[test]
    fn without_cuda_starts_with_dml() {
        let labels = execution_provider_labels(false, &[1]);
        assert_eq!(labels, vec!["DirectML:1", "CPU"]);
    }

    #[test]
    fn empty_dml_slice_falls_back_to_cpu() {
        let labels = execution_provider_labels(false, &[]);
        assert_eq!(labels, vec!["CPU"]);
    }
}

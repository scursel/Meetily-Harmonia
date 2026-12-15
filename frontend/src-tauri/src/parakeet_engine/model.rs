use ndarray::{Array, Array1, Array2, Array3, ArrayD, ArrayViewD, IxDyn};
use once_cell::sync::Lazy;
use ort::execution_providers::{
    CPUExecutionProvider, CUDAExecutionProvider, ExecutionProviderDispatch,
};
#[cfg(target_os = "windows")]
use ort::execution_providers::DirectMLExecutionProvider;
use ort::inputs;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::TensorRef;
use regex::Regex;

use std::fs;
use std::path::Path;

pub type DecoderState = (Array3<f32>, Array3<f32>);

// DXGI enumeration lives in `crate::device_enum` so the adapter index the
// settings UI shows is exactly the DirectML device id used here.
use crate::device_enum::enumerate_dxgi_adapters;

const SUBSAMPLING_FACTOR: usize = 8;
const WINDOW_SIZE: f32 = 0.01;
const MAX_TOKENS_PER_STEP: usize = 3;
const TDT_DURATIONS: [usize; 5] = [0, 1, 2, 3, 4];

static DECODE_SPACE_RE: Lazy<Result<Regex, regex::Error>> =
    Lazy::new(|| Regex::new(r"\A\s|\s\B|(\s)\b"));

#[derive(Debug, Clone)]
pub struct TimestampedResult {
    pub text: String,
    pub timestamps: Vec<f32>,
    pub tokens: Vec<String>,
    /// Language id emitted by a v3 prompt, such as "pt". Absent on v2 models.
    pub detected_language: Option<String>,
}

/// `pt-BR` and `pt_BR` become `pt`. `auto` and `auto-translate` stay unset
/// so the decoder may detect the language once and then keep it.
pub fn primary_language_code(language: &str) -> Option<String> {
    let code = language.trim().to_ascii_lowercase();
    if code.is_empty() || code == "auto" || code == "auto-translate" {
        return None;
    }
    code.split(['-', '_']).next().map(|part| part.to_string())
}

/// Two- or three-letter language tags from the v3 vocabulary, such as `<|pt|>`.
pub fn language_id_token(token: &str) -> Option<&str> {
    let token = token.trim();
    let inner = token.strip_prefix("<|")?.strip_suffix("|>")?;
    if (2..=3).contains(&inner.len()) && inner.chars().all(|c| c.is_ascii_lowercase()) {
        Some(inner)
    } else {
        None
    }
}

#[derive(thiserror::Error, Debug)]
pub enum ParakeetError {
    #[error("ORT error")]
    Ort(#[from] ort::Error),
    #[error("I/O error")]
    Io(#[from] std::io::Error),
    #[error("ndarray shape error")]
    Shape(#[from] ndarray::ShapeError),
    #[error("Model input not found: {0}")]
    InputNotFound(String),
    #[error("Model output not found: {0}")]
    OutputNotFound(String),
    #[error("Failed to get tensor shape for input: {0}")]
    TensorShape(String),
    #[error("ONNX Runtime unavailable: {0}")]
    RuntimeUnavailable(String),
}

pub struct ParakeetModel {
    encoder: Session,
    decoder_joint: Session,
    preprocessor: Session,
    vocab: Vec<String>,
    blank_idx: i32,
    vocab_size: usize,
}

impl Drop for ParakeetModel {
    fn drop(&mut self) {
        log::debug!("Dropping ParakeetModel with {} vocab tokens", self.vocab.len());
    }
}

impl ParakeetModel {
    pub fn new<P: AsRef<Path>>(model_dir: P, quantized: bool) -> Result<Self, ParakeetError> {
        let encoder = Self::init_session(&model_dir, "encoder-model", None, quantized)?;
        let decoder_joint = Self::init_session(&model_dir, "decoder_joint-model", None, quantized)?;
        let preprocessor = Self::init_session(&model_dir, "nemo128", None, false)?;

        let (vocab, blank_idx) = Self::load_vocab(&model_dir)?;
        let vocab_size = vocab.len();

        log::info!(
            "Loaded Parakeet vocabulary with {} tokens, blank_idx={}",
            vocab_size,
            blank_idx
        );

        Ok(Self {
            encoder,
            decoder_joint,
            preprocessor,
            vocab,
            blank_idx,
            vocab_size,
        })
    }

    fn init_session<P: AsRef<Path>>(
        model_dir: P,
        model_name: &str,
        intra_threads: Option<usize>,
        try_quantized: bool,
    ) -> Result<Session, ParakeetError> {
        crate::ensure_onnx_runtime_available()
            .map_err(|error| ParakeetError::RuntimeUnavailable(error.to_string()))?;

        // Try quantized version first if requested, fallback to regular version
        let model_filename = if try_quantized {
            let quantized_name = format!("{}.int8.onnx", model_name);
            let quantized_path = model_dir.as_ref().join(&quantized_name);
            if quantized_path.exists() {
                log::info!("Loading quantized Parakeet model from {}...", quantized_name);
                quantized_name
            } else {
                let regular_name = format!("{}.onnx", model_name);
                log::info!(
                    "Quantized model not found, loading regular Parakeet model from {}...",
                    regular_name
                );
                regular_name
            }
        } else {
            let regular_name = format!("{}.onnx", model_name);
            log::info!("Loading Parakeet model from {}...", regular_name);
            regular_name
        };

        let model_path = model_dir.as_ref().join(&model_filename);
        let mut last_error: Option<ParakeetError> = None;

        for (label, providers) in Self::execution_provider_attempts() {
            // DirectML is pinned to a single thread. CUDA/CPU sessions are capped
            // (default 8, `MEETILY_PARKEET_THREADS` overrides) instead of ORT's
            // unbounded default (= all cores), which saturates the machine and
            // freezes the desktop during long imports.
            let threads = if label.starts_with("DirectML") {
                Some(1)
            } else {
                let cap = std::env::var("MEETILY_PARKEET_THREADS")
                    .ok()
                    .and_then(|value| value.trim().parse::<usize>().ok())
                    .unwrap_or(8)
                    .clamp(1, 32);
                Some(intra_threads.unwrap_or(cap).clamp(1, 32))
            };
            match Self::commit_session(&model_path, providers, threads) {
                Ok(session) => {
                    log::info!(
                        "Parakeet model '{}' using execution provider: {}",
                        model_filename,
                        label
                    );
                    for input in &session.inputs {
                        log::info!(
                            "Parakeet Model '{}' input: name={}, type={:?}",
                            model_filename,
                            input.name,
                            input.input_type
                        );
                    }
                    return Ok(session);
                }
                Err(error) => {
                    log::warn!(
                        "Parakeet EP '{}' failed for '{}': {}",
                        label,
                        model_filename,
                        error
                    );
                    last_error = Some(error);
                }
            }
        }

        Err(last_error.unwrap_or_else(|| {
            ParakeetError::RuntimeUnavailable("no ONNX execution provider worked".into())
        }))
    }

    /// CUDA (when the CUDA provider DLL is available), then the DirectML adapters
    /// chosen by the stored compute-device selection (or the automatic
    /// NVIDIA-first order when none was stored), then CPU as fallback.
    /// Selecting "CPU" in settings skips DirectML entirely; CUDA is still probed
    /// first because a failed CUDA session falls through to DirectML and CPU.
    fn execution_provider_attempts() -> Vec<(String, Vec<ExecutionProviderDispatch>)> {
        let cuda_present = crate::parakeet_engine::cuda_runtime::cuda_provider_dll_present();

        #[cfg(target_os = "windows")]
        let dml_ids = crate::compute_device::dml_device_order(&enumerate_dxgi_adapters());
        #[cfg(not(target_os = "windows"))]
        let dml_ids: Vec<i32> = Vec::new();

        let mut attempts: Vec<(String, Vec<ExecutionProviderDispatch>)> = Vec::new();

        // CUDA device 0 is the CUDA device itself (the RTX 5070), not the DXGI
        // adapter index DirectML uses.
        if cuda_present {
            log::info!("Parakeet CUDA execution provider available; trying CUDA:0 first");
            attempts.push((
                "CUDA:0".to_string(),
                vec![CUDAExecutionProvider::default()
                    .with_device_id(0)
                    .build()
                    .error_on_failure()],
            ));
        }

        #[cfg(target_os = "windows")]
        {
            log::info!("Parakeet DirectML adapter order: {dml_ids:?}");

            for &device_id in &dml_ids {
                attempts.push((
                    format!("DirectML:{device_id}"),
                    vec![DirectMLExecutionProvider::default()
                        .with_device_id(device_id)
                        .build()
                        .error_on_failure()],
                ));
            }
        }

        attempts.push((
            "CPU".to_string(),
            vec![CPUExecutionProvider::default().build().error_on_failure()],
        ));

        // `provider_order` owns the naming; both lists are built from the same
        // `cuda_present` / `dml_ids`, so they always have the same length.
        for (attempt, label) in attempts
            .iter_mut()
            .zip(crate::parakeet_engine::provider_order::execution_provider_labels(
                cuda_present,
                &dml_ids,
            ))
        {
            attempt.0 = label;
        }

        attempts
    }

    fn commit_session(
        model_path: &Path,
        providers: Vec<ExecutionProviderDispatch>,
        intra_threads: Option<usize>,
    ) -> Result<Session, ParakeetError> {
        let parallel = intra_threads.is_none();
        let mut builder = Session::builder()?
            .with_optimization_level(GraphOptimizationLevel::Level3)?
            .with_execution_providers(providers)?
            .with_parallel_execution(parallel)?;

        if let Some(threads) = intra_threads {
            builder = builder
                .with_intra_threads(threads)?
                .with_inter_threads(threads)?;
        }

        Ok(builder.commit_from_file(model_path)?)
    }

    fn load_vocab<P: AsRef<Path>>(model_dir: P) -> Result<(Vec<String>, i32), ParakeetError> {
        let vocab_path = model_dir.as_ref().join("vocab.txt");
        let content = fs::read_to_string(vocab_path)?;

        let mut max_id = 0;
        let mut tokens_with_ids: Vec<(String, usize)> = Vec::new();
        let mut blank_idx: Option<usize> = None;

        for line in content.lines() {
            let parts: Vec<&str> = line.trim_end().split(' ').collect();
            if parts.len() >= 2 {
                let token = parts[0].to_string();
                if let Ok(id) = parts[1].parse::<usize>() {
                    if token == "<blk>" {
                        blank_idx = Some(id);
                    }
                    tokens_with_ids.push((token, id));
                    max_id = max_id.max(id);
                }
            }
        }

        // Create vocab vector with \u2581 replaced with space
        let mut vocab = vec![String::new(); max_id + 1];
        for (token, id) in tokens_with_ids {
            vocab[id] = token.replace('\u{2581}', " ");
        }

        let blank_idx = blank_idx.ok_or_else(|| {
            ParakeetError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Missing <blk> token in vocabulary",
            ))
        })? as i32;

        Ok((vocab, blank_idx))
    }

    pub fn preprocess(
        &mut self,
        waveforms: &ArrayViewD<f32>,
        waveforms_lens: &ArrayViewD<i64>,
    ) -> Result<(ArrayD<f32>, ArrayD<i64>), ParakeetError> {
        log::trace!("Running Parakeet preprocessor inference...");
        let inputs = inputs![
            "waveforms" => TensorRef::from_array_view(waveforms.view())?,
            "waveforms_lens" => TensorRef::from_array_view(waveforms_lens.view())?,
        ];
        let outputs = self.preprocessor.run(inputs)?;

        let features = outputs
            .get("features")
            .ok_or_else(|| ParakeetError::OutputNotFound("features".to_string()))?
            .try_extract_array()?;
        let features_lens = outputs
            .get("features_lens")
            .ok_or_else(|| ParakeetError::OutputNotFound("features_lens".to_string()))?
            .try_extract_array()?;

        Ok((features.to_owned(), features_lens.to_owned()))
    }

    pub fn encode(
        &mut self,
        audio_signal: &ArrayViewD<f32>,
        length: &ArrayViewD<i64>,
    ) -> Result<(ArrayD<f32>, ArrayD<i64>), ParakeetError> {
        log::trace!("Running Parakeet encoder inference...");
        let inputs = inputs![
            "audio_signal" => TensorRef::from_array_view(audio_signal.view())?,
            "length" => TensorRef::from_array_view(length.view())?,
        ];
        let outputs = self.encoder.run(inputs)?;

        let encoder_output = outputs
            .get("outputs")
            .ok_or_else(|| ParakeetError::OutputNotFound("outputs".to_string()))?
            .try_extract_array()?;
        let encoded_lengths = outputs
            .get("encoded_lengths")
            .ok_or_else(|| ParakeetError::OutputNotFound("encoded_lengths".to_string()))?
            .try_extract_array()?;

        let encoder_output = encoder_output.permuted_axes(IxDyn(&[0, 2, 1]));

        Ok((encoder_output.to_owned(), encoded_lengths.to_owned()))
    }

    pub fn create_decoder_state(&self) -> Result<DecoderState, ParakeetError> {
        // Get input shapes from decoder model
        let inputs = &self.decoder_joint.inputs;

        let state1_shape = inputs
            .iter()
            .find(|input| input.name == "input_states_1")
            .ok_or_else(|| ParakeetError::InputNotFound("input_states_1".to_string()))?
            .input_type
            .tensor_shape()
            .ok_or_else(|| ParakeetError::TensorShape("input_states_1".to_string()))?;

        let state2_shape = inputs
            .iter()
            .find(|input| input.name == "input_states_2")
            .ok_or_else(|| ParakeetError::InputNotFound("input_states_2".to_string()))?
            .input_type
            .tensor_shape()
            .ok_or_else(|| ParakeetError::TensorShape("input_states_2".to_string()))?;

        // Create zero states with batch_size=1
        // Shape is [2, -1, 640] so we use [2, 1, 640] for batch_size=1
        let state1 = Array::zeros((
            state1_shape[0] as usize,
            1, // batch_size = 1
            state1_shape[2] as usize,
        ));

        let state2 = Array::zeros((
            state2_shape[0] as usize,
            1, // batch_size = 1
            state2_shape[2] as usize,
        ));

        Ok((state1, state2))
    }

    pub fn decode_step(
        &mut self,
        prev_tokens: &[i32],
        prev_state: &DecoderState,
        encoder_out: &ArrayViewD<f32>, // [time_steps, 1024]
    ) -> Result<(ArrayD<f32>, DecoderState), ParakeetError> {
        log::trace!("Running Parakeet decoder inference...");

        // Get last token or blank_idx if empty
        let target_token = prev_tokens.last().copied().unwrap_or(self.blank_idx);

        // Prepare inputs matching Python: encoder_out[None, :, None] -> [1, time_steps, 1]
        let encoder_outputs = encoder_out
            .to_owned()
            .insert_axis(ndarray::Axis(0))
            .insert_axis(ndarray::Axis(2));
        let targets = Array2::from_shape_vec((1, 1), vec![target_token])?;
        let target_length = Array1::from_vec(vec![1]);

        let inputs = inputs![
            "encoder_outputs" => TensorRef::from_array_view(encoder_outputs.view())?,
            "targets" => TensorRef::from_array_view(targets.view())?,
            "target_length" => TensorRef::from_array_view(target_length.view())?,
            "input_states_1" => TensorRef::from_array_view(prev_state.0.view())?,
            "input_states_2" => TensorRef::from_array_view(prev_state.1.view())?,
        ];

        let outputs = self.decoder_joint.run(inputs)?;

        let logits = outputs
            .get("outputs")
            .ok_or_else(|| ParakeetError::OutputNotFound("outputs".to_string()))?
            .try_extract_array()?;
        log::trace!(
            "Parakeet Logits shape: {:?}, vocab_size: {}",
            logits.shape(),
            self.vocab_size
        );
        let state1 = outputs
            .get("output_states_1")
            .ok_or_else(|| ParakeetError::OutputNotFound("output_states_1".to_string()))?
            .try_extract_array()?;
        let state2 = outputs
            .get("output_states_2")
            .ok_or_else(|| ParakeetError::OutputNotFound("output_states_2".to_string()))?
            .try_extract_array()?;

        // Squeeze outputs like Python (remove batch dimension)
        let logits = logits.remove_axis(ndarray::Axis(0));

        // Convert ArrayD back to Array3 to match expected return type
        let state1_3d = state1.to_owned().into_dimensionality::<ndarray::Ix3>()?;
        let state2_3d = state2.to_owned().into_dimensionality::<ndarray::Ix3>()?;

        Ok((logits.to_owned(), (state1_3d, state2_3d)))
    }

    pub fn recognize_batch(
        &mut self,
        waveforms: &ArrayViewD<f32>,
        waveforms_len: &ArrayViewD<i64>,
        language: Option<&str>,
    ) -> Result<Vec<TimestampedResult>, ParakeetError> {
        self.recognize_batch_with_language(waveforms, waveforms_len, language)
    }

    fn recognize_batch_with_language(
        &mut self,
        waveforms: &ArrayViewD<f32>,
        waveforms_len: &ArrayViewD<i64>,
        language: Option<&str>,
    ) -> Result<Vec<TimestampedResult>, ParakeetError> {
        // Preprocess and encode
        let (features, features_lens) = self.preprocess(waveforms, waveforms_len)?;
        let (encoder_out, encoder_out_lens) =
            self.encode(&features.view(), &features_lens.view())?;

        // Decode for each batch item
        let mut results = Vec::new();
        for (encodings, &encodings_len) in encoder_out.outer_iter().zip(encoder_out_lens.iter()) {
            let (tokens, timestamps) =
                self.decode_sequence(&encodings.view(), encodings_len as usize, language)?;
            let result = self.decode_tokens(tokens, timestamps);
            results.push(result);
        }

        Ok(results)
    }

    fn token_id(&self, token: &str) -> Option<i32> {
        self.vocab
            .iter()
            .position(|entry| entry == token)
            .map(|index| index as i32)
    }

    /// v3 models code-switch unless the decoder is primed. v2 has no prompt
    /// tokens, so this stays empty and decoding is unchanged.
    fn language_prompt(&self, language: Option<&str>) -> Vec<i32> {
        let Some(start) = self.token_id("<|startoftranscript|>") else {
            return Vec::new();
        };
        let mut prompt = vec![start];
        let forced = language.and_then(|code| self.token_id(&format!("<|{code}|>")));
        if let Some(language_id) = forced {
            prompt.push(language_id);
            if let Some(keep) = self.token_id("<|nopredict_lang|>") {
                prompt.push(keep);
            }
        } else if let Some(predict) = self.token_id("<|predict_lang|>") {
            prompt.push(predict);
        }
        for token in ["<|pnc|>", "<|notimestamp|>", "<|nodiarize|>"] {
            if let Some(id) = self.token_id(token) {
                prompt.push(id);
            }
        }
        prompt
    }

    fn decode_sequence(
        &mut self,
        encodings: &ArrayViewD<f32>, // [time_steps, 1024]
        encodings_len: usize,
        language: Option<&str>,
    ) -> Result<(Vec<i32>, Vec<usize>), ParakeetError> {
        let mut prev_state = self.create_decoder_state()?;
        let mut history = Vec::new();
        let mut tokens = Vec::new();
        let mut timestamps = Vec::new();

        // Fold the language prompt into the decoder state on the first frame
        // without emitting those control tokens into the transcript.
        if encodings_len > 0 {
            let frame0 = encodings.slice(ndarray::s![0, ..]).to_owned().into_dyn();
            for token in self.language_prompt(language) {
                history.push(token);
                let (_probs, new_state) =
                    self.decode_step(&history, &prev_state, &frame0.view())?;
                prev_state = new_state;
            }
        }

        let mut t = 0;
        let mut emitted_tokens = 0;

        while t < encodings_len {
            let encoder_step = encodings.slice(ndarray::s![t, ..]);
            // Convert to dynamic dimension to match decode_step parameter type
            let encoder_step_dyn = encoder_step.to_owned().into_dyn();
            let (probs, new_state) =
                self.decode_step(&history, &prev_state, &encoder_step_dyn.view())?;

            // For TDT models, split output into vocab logits and duration logits
            // output[:vocab_size] = vocabulary logits
            // output[vocab_size:] = duration logits
            let vocab_logits_slice = probs.as_slice().ok_or_else(|| {
                ParakeetError::Shape(ndarray::ShapeError::from_kind(
                    ndarray::ErrorKind::IncompatibleShape,
                ))
            })?;

            let is_tdt = probs.len() > self.vocab_size;
            let (vocab_logits, duration_logits) = if is_tdt {
                let (v, d) = vocab_logits_slice.split_at(self.vocab_size);
                (v, Some(d))
            } else {
                (vocab_logits_slice, None)
            };

            // Get argmax token from vocabulary logits only
            let token = vocab_logits
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
                .map(|(idx, _)| idx as i32)
                .unwrap_or(self.blank_idx);

            if token != self.blank_idx {
                prev_state = new_state;
                history.push(token);
                tokens.push(token);
                timestamps.push(t);
                emitted_tokens += 1;
            }

            if let Some(duration_logits) = duration_logits {
                // TDT: advance by the model's predicted duration (frames to skip).
                let dur_idx = duration_logits
                    .iter()
                    .enumerate()
                    .max_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
                    .map(|(idx, _)| idx)
                    .unwrap_or(0);
                let mut skip = TDT_DURATIONS.get(dur_idx).copied().unwrap_or(1);

                // Ensure forward progress on blank-with-zero-duration, and cap
                // same-frame emissions to avoid runaway repetition.
                if skip == 0 && (token == self.blank_idx || emitted_tokens >= MAX_TOKENS_PER_STEP) {
                    skip = 1;
                }
                if skip > 0 {
                    t += skip;
                    emitted_tokens = 0;
                }
            } else {
                // RNN-T greedy: advance one frame on blank or after emission cap.
                if token == self.blank_idx || emitted_tokens >= MAX_TOKENS_PER_STEP {
                    t += 1;
                    emitted_tokens = 0;
                }
            }
        }

        // NEW: Log if no tokens were decoded (helps debugging empty transcriptions)
        if tokens.is_empty() {
            log::debug!(
                "Parakeet decoded zero tokens (all blank) for audio with {} encoding timesteps - audio may be too short or low energy",
                encodings_len
            );
        }

        Ok((tokens, timestamps))
    }

    fn decode_tokens(&self, ids: Vec<i32>, timestamps: Vec<usize>) -> TimestampedResult {
        let tokens: Vec<String> = ids
            .iter()
            .filter_map(|&id| {
                let idx = id as usize;
                if idx < self.vocab.len() {
                    Some(self.vocab[idx].clone())
                } else {
                    None
                }
            })
            .collect();

        let mut detected_language = None;
        let mut spoken = Vec::new();
        let mut spoken_timestamps = Vec::new();
        for (token, timestamp) in tokens.into_iter().zip(timestamps) {
            if let Some(language) = language_id_token(&token) {
                if detected_language.is_none() {
                    detected_language = Some(language.to_string());
                }
                continue;
            }
            if token.starts_with("<|") && token.ends_with("|>") {
                continue;
            }
            spoken.push(token);
            spoken_timestamps.push(timestamp);
        }

        let text = match &*DECODE_SPACE_RE {
            Ok(regex) => regex
                .replace_all(&spoken.join(""), |caps: &regex::Captures| {
                    if caps.get(1).is_some() {
                        " "
                    } else {
                        ""
                    }
                })
                .to_string(),
            Err(_) => spoken.join(""), // Fallback if regex failed to compile
        };

        let float_timestamps: Vec<f32> = spoken_timestamps
            .iter()
            .map(|&t| WINDOW_SIZE * SUBSAMPLING_FACTOR as f32 * t as f32)
            .collect();

        TimestampedResult {
            text,
            timestamps: float_timestamps,
            tokens: spoken,
            detected_language,
        }
    }

    pub fn transcribe_samples(
        &mut self,
        samples: Vec<f32>,
        language: Option<&str>,
    ) -> Result<TimestampedResult, ParakeetError> {
        let batch_size = 1;
        let samples_len = samples.len();

        // Create waveforms array [batch_size, samples_len]
        let waveforms = Array2::from_shape_vec((batch_size, samples_len), samples)?.into_dyn();

        // Create waveforms_lens array [batch_size] with the actual length
        let waveforms_lens = Array1::from_vec(vec![samples_len as i64]).into_dyn();

        // Run recognition to get detailed results
        let results =
            self.recognize_batch(&waveforms.view(), &waveforms_lens.view(), language)?;

        // Extract the first (and only) result
        let timestamped_result = results.into_iter().next().ok_or_else(|| {
            ParakeetError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "No transcription result returned",
            ))
        })?;

        Ok(timestamped_result)
    }
}

#[cfg(test)]
mod execution_provider_attempt_tests {
    use super::ParakeetModel;

    #[test]
    fn every_attempt_refuses_silent_cpu_fallback() {
        let attempts = ParakeetModel::execution_provider_attempts();
        assert!(!attempts.is_empty());
        assert_eq!(attempts.last().map(|(label, _)| label.as_str()), Some("CPU"));
        for (label, providers) in &attempts {
            assert_eq!(providers.len(), 1, "{label}");
            let rendered = format!("{:?}", providers[0]);
            assert!(
                rendered.contains("error_on_failure: true"),
                "{label} dispatch was {rendered}"
            );
        }
    }
}

#[cfg(test)]
mod language_prompt_tests {
    use super::{language_id_token, primary_language_code};

    #[test]
    fn language_codes_collapse_to_the_vocabulary_tag() {
        assert_eq!(primary_language_code("pt-BR").as_deref(), Some("pt"));
        assert_eq!(primary_language_code("EN").as_deref(), Some("en"));
        assert_eq!(primary_language_code("auto"), None);
        assert_eq!(primary_language_code("auto-translate"), None);
        assert_eq!(primary_language_code("  "), None);
    }

    #[test]
    fn only_short_language_tags_are_detected() {
        assert_eq!(language_id_token("<|pt|>"), Some("pt"));
        assert_eq!(language_id_token("<|en|>"), Some("en"));
        assert_eq!(language_id_token("<|startoftranscript|>"), None);
        assert_eq!(language_id_token("<|nopredict_lang|>"), None);
        assert_eq!(language_id_token("olá"), None);
    }
}

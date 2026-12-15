use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use tokio::process::Command;

use crate::diarization::alignment::SpeakerTurn;

#[derive(Debug, Deserialize)]
struct NemoSpeechFileResult {
    #[allow(dead_code)]
    file: Option<String>,
    segments: Vec<NemoSpeechRawSegment>,
}

#[derive(Debug, Deserialize)]
struct NemoSpeechRawSegment {
    start: f64,
    end: f64,
    speaker: serde_json::Value,
}

/// Tempo máximo padrão de execução da diarização (30 minutos).
const DEFAULT_TIMEOUT_SECS: u64 = 1800;

static BUNDLED_MODEL_INDEX: std::sync::LazyLock<std::sync::RwLock<Option<PathBuf>>> =
    std::sync::LazyLock::new(|| std::sync::RwLock::new(None));

/// Define o caminho do `model-index.json` embutido nos recursos do app
/// (chamado uma vez no startup, mesmo padrão de `templates::set_bundled_templates_dir`).
pub fn set_bundled_model_index(path: PathBuf) {
    log::info!("Bundled nemo-speech model-index set to: {:?}", path);
    if let Ok(mut idx) = BUNDLED_MODEL_INDEX.write() {
        *idx = Some(path);
    }
}

/// Resolve o `model-index.json` a passar ao binário: recurso embutido primeiro,
/// depois `share/nemo-speech` ao lado do executável. O binário sozinho procura
/// `../share`, que não existe quando o exe está em `Meetily-App`.
fn resolve_model_index() -> Option<PathBuf> {
    if let Ok(idx) = BUNDLED_MODEL_INDEX.read() {
        if let Some(path) = idx.clone() {
            if path.exists() {
                return Some(path);
            }
            log::warn!("Bundled nemo-speech model-index não existe mais: {:?}", path);
        }
    }

    model_index_candidates()
        .into_iter()
        .find(|path| path.is_file())
}

fn model_index_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(current_exe) = std::env::current_exe() {
        if let Some(exe_dir) = current_exe.parent() {
            candidates.push(exe_dir.join("share").join("nemo-speech").join("model-index.json"));
            if let Some(parent) = exe_dir.parent() {
                candidates.push(parent.join("share").join("nemo-speech").join("model-index.json"));
            }
        }
    }
    candidates
}

fn diarization_devices(configured: &str, nvidia_present: bool) -> Vec<String> {
    if configured.eq_ignore_ascii_case("cpu") {
        return vec!["cpu".to_string()];
    }
    if !configured.eq_ignore_ascii_case("auto") {
        let mut devices = vec![configured.to_string()];
        devices.push("cpu".to_string());
        return devices;
    }
    if nvidia_present {
        vec!["cuda".to_string(), "cpu".to_string()]
    } else {
        vec!["auto".to_string(), "cpu".to_string()]
    }
}

fn nvidia_gpu_present() -> bool {
    let mut command = std::process::Command::new("nvidia-smi");
    command.arg("-L");

    // Hide console window on Windows
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    command
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Converte a saída JSON do NeMo-Speech em uma lista de turnos de fala padronizados.
pub fn parse_nemo_speech_json(raw_json: &str) -> Result<Vec<SpeakerTurn>> {
    let parsed: NemoSpeechFileResult = serde_json::from_str(raw_json)
        .context("Falha ao desserializar JSON de saída do NeMo-Speech")?;

    let turns = parsed
        .segments
        .into_iter()
        .map(|seg| {
            let speaker_label = match seg.speaker {
                serde_json::Value::Number(n) => format!("speaker_{}", n),
                serde_json::Value::String(s) => {
                    if s.starts_with("speaker_") {
                        s
                    } else {
                        format!("speaker_{}", s)
                    }
                }
                other => format!("speaker_{}", other),
            };

            SpeakerTurn {
                speaker: speaker_label,
                start: seg.start,
                end: seg.end,
            }
        })
        .collect();

    Ok(turns)
}

/// Triple do alvo de compilação (mesmo nome usado pelo Tauri nos sidecars).
fn target_triple() -> &'static str {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        "x86_64-pc-windows-msvc"
    } else if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
        "aarch64-pc-windows-msvc"
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        "x86_64-apple-darwin"
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "aarch64-apple-darwin"
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        "aarch64-unknown-linux-gnu"
    } else {
        "x86_64-unknown-linux-gnu"
    }
}

/// Nomes possíveis do executável (o Tauri empacota o sidecar com o sufixo do target triple).
fn binary_names() -> Vec<String> {
    let triple = target_triple();
    if cfg!(windows) {
        vec![
            format!("nemo-speech-{}.exe", triple),
            "nemo-speech.exe".to_string(),
        ]
    } else {
        vec![
            format!("nemo-speech-{}", triple),
            "nemo-speech".to_string(),
        ]
    }
}

/// Resolve o caminho do binário nemo-speech.
///
/// Mesma estratégia do sidecar do llama-helper (`summary/summary_engine/sidecar.rs`):
/// 1. override pela variável de ambiente `MEETILY_NEMO_SPEECH`;
/// 2. ao lado do executável atual (com e sem sufixo de target triple e em `binaries/`);
/// 3. `binaries/` do crate (execução via `cargo`/`tauri dev`);
/// 4. PATH do sistema (fallback final).
pub fn resolve_nemo_speech_binary() -> PathBuf {
    if let Ok(env_path) = std::env::var("MEETILY_NEMO_SPEECH") {
        if !env_path.trim().is_empty() {
            let candidate = PathBuf::from(env_path.trim());
            if candidate.is_file() {
                return candidate;
            }
            log::warn!(
                "MEETILY_NEMO_SPEECH aponta para '{}', que não existe; continuando a busca",
                candidate.display()
            );
        }
    }

    let names = binary_names();
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Ok(current_exe) = std::env::current_exe() {
        if let Some(exe_dir) = current_exe.parent() {
            for name in &names {
                candidates.push(exe_dir.join(name));
                candidates.push(exe_dir.join("binaries").join(name));
            }
        }
    }

    if let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR") {
        let manifest_dir = PathBuf::from(manifest_dir);
        for name in &names {
            candidates.push(manifest_dir.join("binaries").join(name));
        }
    }

    for candidate in &candidates {
        if candidate.is_file() {
            return candidate.clone();
        }
    }

    // Último recurso: deixa o sistema operacional resolver pelo PATH.
    PathBuf::from(
        names
            .last()
            .cloned()
            .unwrap_or_else(|| "nemo-speech".to_string()),
    )
}

/// --- Diarização paralela ---
///
/// O binário processa o áudio inteiro sequencialmente (embeddings janela a janela
/// + clustering). Para arquivos longos, dividimos o WAV em `workers` pedaços com
/// overlap, diarizamos os pedaços em processos nemo-speech concorrentes
/// (modelo de ~102MB: vários cabem na VRAM) e costuramos os turnos mapeando os
/// falantes de cada pedaço aos globais pela sobreposição no trecho duplicado
/// e, para quem não aparece no overlap, por timbre (Gaussianas MFCC).
/// Qualquer falha no caminho paralelo cai de volta para a execução única.
/// Desligar com `MEETILY_DIARIZATION_PARALLEL=0` (ou 1).
/// Default 2: cada processo nemo-speech usa ~2GB de RAM; mais workers
/// aumentam o pico de memória/paginação e travam o sistema em máquinas já
/// carregadas. `MEETILY_DIARIZATION_PARALLEL` sobrescreve (0/1 = modo único).
const DEFAULT_PARALLEL_WORKERS: usize = 2;
const PARALLEL_OVERLAP_SECS: f64 = 120.0;
const MIN_CHUNK_SECS: f64 = 45.0;
const BOUNDARY_SEARCH_SECS: f64 = 20.0;

fn parallel_workers() -> usize {
    match std::env::var("MEETILY_DIARIZATION_PARALLEL") {
        Ok(value) => value
            .trim()
            .parse::<usize>()
            .map(|n| n.clamp(1, 8))
            .unwrap_or(DEFAULT_PARALLEL_WORKERS),
        Err(_) => DEFAULT_PARALLEL_WORKERS,
    }
}

/// Lê apenas o cabeçalho RIFF>WAVE (fmt/data): (sample_rate, canais, offset_dados, bytes_dados).
fn wav_header_info(path: &Path) -> Result<(u32, u16, u64, u64)> {
    use std::io::{Read, Seek, SeekFrom};

    let mut file = std::fs::File::open(path)
        .with_context(|| format!("Falha ao abrir WAV '{}'", path.display()))?;
    let mut riff = [0u8; 12];
    file.read_exact(&mut riff)
        .context("WAV temporário truncado (sem cabeçalho RIFF)")?;
    if &riff[0..4] != b"RIFF" || &riff[8..12] != b"WAVE" {
        return Err(anyhow!("Arquivo WAV inválido: {}", path.display()));
    }

    let (mut sample_rate, mut channels) = (0u32, 0u16);
    loop {
        let mut chunk_head = [0u8; 8];
        if file.read_exact(&mut chunk_head).is_err() {
            break;
        }
        let size = u32::from_le_bytes(chunk_head[4..8].try_into().unwrap()) as u64;
        match &chunk_head[0..4] {
            b"fmt " => {
                let mut fmt = [0u8; 16];
                file.read_exact(&mut fmt)
                    .context("WAV temporário truncado (chunk fmt)")?;
                channels = u16::from_le_bytes(fmt[2..4].try_into().unwrap());
                sample_rate = u32::from_le_bytes(fmt[4..8].try_into().unwrap());
                if size > 16 {
                    file.seek(SeekFrom::Current((size - 16) as i64 + (size % 2) as i64))?;
                }
            }
            b"data" => {
                let data_offset = file.stream_position()?;
                return Ok((sample_rate, channels, data_offset, size));
            }
            _ => {
                file.seek(SeekFrom::Current((size + (size % 2)) as i64))?;
            }
        }
    }
    Err(anyhow!("Chunk data não encontrado no WAV '{}'", path.display()))
}

fn wav_duration_secs(path: &Path) -> Result<f64> {
    let (rate, channels, _offset, data_len) = wav_header_info(path)?;
    if rate == 0 || channels == 0 {
        return Err(anyhow!("WAV sem fmt válido: {}", path.display()));
    }
    Ok(data_len as f64 / (rate as f64 * channels as f64 * 2.0))
}

/// Lê o PCM16 do WAV temporário como mono i16 (canais extras são descartados).
fn read_wav_pcm16_mono(path: &Path) -> Result<(Vec<i16>, u32)> {
    use std::io::{Read, Seek, SeekFrom};

    let (rate, channels, offset, data_len) = wav_header_info(path)?;
    if rate == 0 || channels == 0 {
        return Err(anyhow!("WAV sem fmt válido: {}", path.display()));
    }
    let mut file = std::fs::File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = vec![0u8; data_len as usize];
    file.read_exact(&mut bytes)
        .context("WAV temporário truncado (chunk data)")?;

    let stride = channels as usize;
    let mut samples = Vec::with_capacity(bytes.len() / 2 / stride.max(1));
    for frame in bytes.chunks_exact(2 * stride) {
        samples.push(i16::from_le_bytes(frame[0..2].try_into().unwrap()));
    }
    Ok((samples, rate))
}

/// Escreve PCM16 mono com o mesmo cabeçalho canônico de `save_wav_16k_mono`.
fn write_wav_pcm16_mono(samples: &[i16], sample_rate: u32, path: &Path) -> Result<()> {
    use std::io::{BufWriter, Write};

    let data_len = (samples.len() * 2) as u32;
    let mut writer = BufWriter::with_capacity(256 * 1024, std::fs::File::create(path)?);
    writer.write_all(b"RIFF")?;
    writer.write_all(&(36u32 + data_len).to_le_bytes())?;
    writer.write_all(b"WAVEfmt ")?;
    writer.write_all(&16u32.to_le_bytes())?;
    writer.write_all(&1u16.to_le_bytes())?;
    writer.write_all(&1u16.to_le_bytes())?;
    writer.write_all(&sample_rate.to_le_bytes())?;
    writer.write_all(&(sample_rate * 2).to_le_bytes())?;
    writer.write_all(&2u16.to_le_bytes())?;
    writer.write_all(&16u16.to_le_bytes())?;
    writer.write_all(b"data")?;
    writer.write_all(&data_len.to_le_bytes())?;
    for chunk in samples.chunks(16_384) {
        let mut buf = Vec::with_capacity(chunk.len() * 2);
        for &sample in chunk {
            buf.extend_from_slice(&sample.to_le_bytes());
        }
        writer.write_all(&buf)?;
    }
    writer.flush()?;
    Ok(())
}

/// Fronteiras internas equidistantes; vazio se o áudio é curto demais para dividir.
fn plan_boundaries(total_secs: f64, workers: usize) -> Vec<f64> {
    if workers < 2 || total_secs < workers as f64 * MIN_CHUNK_SECS {
        return Vec::new();
    }
    (1..workers)
        .map(|i| total_secs * i as f64 / workers as f64)
        .collect()
}

/// Refina um corte procurando a janela de 0,5s mais silenciosa ao redor do alvo.
fn quietest_boundary(samples: &[i16], sample_rate: f64, target_secs: f64, total_secs: f64) -> f64 {
    let window = (sample_rate * 0.5) as usize;
    let step = ((sample_rate * 0.25) as usize).max(1);
    let lo = (((target_secs - BOUNDARY_SEARCH_SECS).max(0.0)) * sample_rate) as usize;
    let hi = (((target_secs + BOUNDARY_SEARCH_SECS).min(total_secs)) * sample_rate) as usize;
    let limit = hi.min(samples.len());

    let mut best = target_secs;
    let mut best_energy = f64::MAX;
    let mut start = lo;
    while start + window <= limit {
        let energy: f64 = samples[start..start + window]
            .iter()
            .map(|&x| {
                let v = x as f64;
                v * v
            })
            .sum();
        if energy < best_energy {
            best_energy = energy;
            best = start as f64 / sample_rate;
        }
        start += step;
    }
    best
}

fn next_speaker_id(turns: &[SpeakerTurn]) -> i64 {
    turns
        .iter()
        .filter_map(|t| t.speaker.strip_prefix("speaker_"))
        .filter_map(|s| s.parse::<i64>().ok())
        .max()
        .map(|max| max + 1)
        .unwrap_or(1)
}

/// Mapeia falantes locais→globais pela sobreposição temporal no trecho
/// duplicado `[audio_start, keep_from)`. Só entram no mapa os locais com
/// sobreposição > 0,25s com algum turno global (os demais precisam de matching
/// por timbre ou id novo, decididos pelo chamador).
fn overlap_mapping(
    global: &[SpeakerTurn],
    shifted: &[SpeakerTurn],
    audio_start: f64,
    keep_from: f64,
) -> std::collections::HashMap<String, String> {
    use std::collections::HashMap;

    let mut locals: Vec<String> = Vec::new();
    for turn in shifted {
        if !locals.contains(&turn.speaker) {
            locals.push(turn.speaker.clone());
        }
    }

    let mut mapping: HashMap<String, String> = HashMap::new();
    if keep_from <= audio_start {
        for local in locals {
            mapping.insert(local.clone(), local);
        }
        return mapping;
    }

    for local in &locals {
        let mut best_label: Option<String> = None;
        let mut best_overlap = 0.0f64;
        for global_turn in global.iter() {
            let mut overlap = 0.0f64;
            for local_turn in shifted.iter().filter(|t| &t.speaker == local) {
                let lo = local_turn.start.max(global_turn.start).max(audio_start);
                let hi = local_turn.end.min(global_turn.end).min(keep_from);
                overlap += (hi - lo).max(0.0);
            }
            if overlap > best_overlap {
                best_overlap = overlap;
                best_label = Some(global_turn.speaker.clone());
            }
        }
        if best_overlap > 0.25 {
            mapping.insert(local.clone(), best_label.unwrap());
        }
    }
    mapping
}

/// Acrescenta os turnos (já deslocados) de um pedaço à lista global, aplicando
/// o mapeamento local→global e cortando tudo que termina antes de `keep_from`.
fn append_chunk_turns(
    global: &mut Vec<SpeakerTurn>,
    shifted: Vec<SpeakerTurn>,
    mapping: &std::collections::HashMap<String, String>,
    keep_from: f64,
) {
    for turn in shifted {
        if turn.end <= keep_from {
            continue;
        }
        let speaker = mapping
            .get(&turn.speaker)
            .cloned()
            .unwrap_or_else(|| turn.speaker.clone());
        global.push(SpeakerTurn {
            speaker,
            start: turn.start.max(keep_from),
            end: turn.end,
        });
    }
}

// --- Matching de falantes por timbre (Gaussianas diagonais sobre MFCC) ---
//
// Falantes fora da janela de overlap não têm evidência temporal; nesses casos
// comparamos os quadros MFCC do falante local contra modelos Gaussianos
// (média+variância diagonal) acumulados dos falantes globais já costurados.
// Só atribuímos ao melhor modelo se a margem sobre o segundo for clara;
// caso contrário o falante vira um id novo (duplicata recuperável na UI é
// preferível a uma fusão errada de duas pessoas).

const MFCC_NFFT: usize = 512;
const MFCC_WIN: usize = 400;
const MFCC_HOP: usize = 160;
const MFCC_NMEL: usize = 26;
const MFCC_DIM: usize = 12;
const GMM_MARGIN_THRESHOLD: f64 = 0.30;
const MAX_MODEL_FRAMES: usize = 8000;
const SCORE_SAMPLE_CAP: usize = 2000;

#[derive(Default)]
struct SpeakerModel {
    frames: Vec<[f32; MFCC_DIM]>,
}

impl SpeakerModel {
    fn add_frames(&mut self, frames: &[[f32; MFCC_DIM]]) {
        for frame in frames {
            if self.frames.len() >= MAX_MODEL_FRAMES {
                break;
            }
            self.frames.push(*frame);
        }
    }

    fn gaussian(&self) -> Option<([f32; MFCC_DIM], [f32; MFCC_DIM])> {
        if self.frames.is_empty() {
            return None;
        }
        let n = self.frames.len() as f64;
        let mut mean = [0f32; MFCC_DIM];
        for frame in &self.frames {
            for (m, v) in mean.iter_mut().zip(frame.iter()) {
                *m += *v;
            }
        }
        for m in &mut mean {
            *m /= n as f32;
        }
        let mut var = [0f64; MFCC_DIM];
        for frame in &self.frames {
            for d in 0..MFCC_DIM {
                let diff = frame[d] as f64 - mean[d] as f64;
                var[d] += diff * diff;
            }
        }
        let mut var_out = [0f32; MFCC_DIM];
        for d in 0..MFCC_DIM {
            var_out[d] = (var[d] / n + 1e-6) as f32;
        }
        Some((mean, var_out))
    }
}

fn avg_loglik(frames: &[[f32; MFCC_DIM]], mean: &[f32; MFCC_DIM], var: &[f32; MFCC_DIM]) -> f64 {
    if frames.is_empty() {
        return f64::NEG_INFINITY;
    }
    let mut total = 0.0f64;
    for frame in frames {
        let mut ll = 0.0f64;
        for d in 0..MFCC_DIM {
            let diff = frame[d] as f64 - mean[d] as f64;
            ll += -0.5 * ((2.0 * std::f64::consts::PI * var[d] as f64).ln()
                + diff * diff / var[d] as f64);
        }
        total += ll;
    }
    total / frames.len() as f64
}

/// Melhor modelo global para os quadros do falante local, se a margem sobre o
/// segundo melhor superar o limiar (ou se houver um único modelo global).
fn gmm_best_match(
    frames: &[[f32; MFCC_DIM]],
    models: &std::collections::HashMap<String, SpeakerModel>,
) -> Option<String> {
    if frames.is_empty() || models.is_empty() {
        return None;
    }
    let step = (frames.len() / SCORE_SAMPLE_CAP).max(1);
    let sample: Vec<[f32; MFCC_DIM]> = frames.iter().step_by(step).take(SCORE_SAMPLE_CAP).cloned().collect();

    let mut scores: Vec<(String, f64)> = Vec::new();
    for (label, model) in models.iter() {
        if let Some((mean, var)) = model.gaussian() {
            scores.push((label.clone(), avg_loglik(&sample, &mean, &var)));
        }
    }
    scores.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let (best_label, best_score) = scores.first()?;
    let margin = if scores.len() > 1 {
        best_score - scores[1].1
    } else {
        f64::INFINITY
    };
    (margin > GMM_MARGIN_THRESHOLD).then(|| best_label.clone())
}

const GMM_MERGE_GAP_THRESHOLD: f64 = 0.20;

/// Funde rótulos que são a mesma voz fragmentada entre pedaços: dois rótulos
/// são a mesma pessoa quando, mutuamente, são o melhor modelo um para o outro
/// (maior verossimilhança cruzada média) e a log-verossimilhança cruzada fica
/// perto da auto-verossimilhança (gap abaixo do limiar).
fn merge_similar_speakers(turns: &mut [SpeakerTurn], samples: &[i16], rate: u32) {
    use std::collections::HashMap;

    let frames_by_label = speaker_mfcc_frames(samples, rate, turns);
    let mut gaussians: HashMap<String, ([f32; MFCC_DIM], [f32; MFCC_DIM])> = HashMap::new();
    for (label, frames) in &frames_by_label {
        let mut model = SpeakerModel::default();
        model.add_frames(frames);
        if let Some(gaussian) = model.gaussian() {
            gaussians.insert(label.clone(), gaussian);
        }
    }
    let mut labels: Vec<String> = gaussians.keys().cloned().collect();
    labels.sort();
    if labels.len() < 2 {
        return;
    }

    let samples_by_label: HashMap<String, Vec<[f32; MFCC_DIM]>> = labels
        .iter()
        .map(|label| {
            let frames = &frames_by_label[label];
            let step = (frames.len() / SCORE_SAMPLE_CAP).max(1);
            (
                label.clone(),
                frames.iter().step_by(step).take(SCORE_SAMPLE_CAP).cloned().collect(),
            )
        })
        .collect();
    let self_score = |label: &str| -> f64 {
        let (mean, var) = &gaussians[label];
        avg_loglik(&samples_by_label[label], mean, var)
    };

    // Matriz simétrica de verossimilhança cruzada e gap para todo par.
    let mut cross: HashMap<(String, String), f64> = HashMap::new();
    let mut pair_gap: HashMap<(String, String), f64> = HashMap::new();
    for (i, a) in labels.iter().enumerate() {
        for b in labels.iter().skip(i + 1) {
            let (mean_a, var_a) = &gaussians[a];
            let (mean_b, var_b) = &gaussians[b];
            let cross_ab = (avg_loglik(&samples_by_label[a], mean_b, var_b)
                + avg_loglik(&samples_by_label[b], mean_a, var_a))
                / 2.0;
            let gap = (self_score(a) + self_score(b)) / 2.0 - cross_ab;
            cross.insert((a.clone(), b.clone()), cross_ab);
            pair_gap.insert((a.clone(), b.clone()), gap);
        }
    }
    let cross_of = |x: &str, y: &str| -> f64 {
        let key = if x < y {
            (x.to_string(), y.to_string())
        } else {
            (y.to_string(), x.to_string())
        };
        cross[&key]
    };

    // Melhor parceiro por rótulo (argmax da verossimilhança cruzada).
    let mut best_partner: HashMap<String, String> = HashMap::new();
    for label in &labels {
        let mut best: Option<(&String, f64)> = None;
        for other in &labels {
            if other == label {
                continue;
            }
            let score = cross_of(label, other);
            if best.map(|(_, s)| score > s).unwrap_or(true) {
                best = Some((other, score));
            }
        }
        if let Some((partner, _)) = best {
            best_partner.insert(label.clone(), partner.clone());
        }
    }

    // Union-find sobre os pares mutuamente melhores com gap abaixo do limiar.
    let mut parent: HashMap<String, String> =
        labels.iter().map(|l| (l.clone(), l.clone())).collect();
    fn find(parent: &mut HashMap<String, String>, x: &str) -> String {
        let p = parent[x].clone();
        if p == x {
            x.to_string()
        } else {
            let root = find(parent, &p);
            parent.insert(x.to_string(), root.clone());
            root
        }
    }
    let mut merges = 0;
    for label in &labels {
        let Some(partner) = best_partner.get(label) else { continue };
        if best_partner.get(partner).map(|p| p == label).unwrap_or(false) {
            let key = if label < partner {
                (label.clone(), partner.clone())
            } else {
                (partner.clone(), label.clone())
            };
            if pair_gap[&key] < GMM_MERGE_GAP_THRESHOLD {
                let ra = find(&mut parent, label);
                let rb = find(&mut parent, partner);
                if ra != rb {
                    parent.insert(rb, ra);
                    merges += 1;
                }
            }
        }
    }
    if merges == 0 {
        return;
    }

    // Rótulo canônico de cada grupo: o de maior duração total de turnos.
    let root_of: HashMap<String, String> = labels
        .iter()
        .map(|l| (l.clone(), find(&mut parent, l)))
        .collect();
    let mut duration: HashMap<String, f64> = HashMap::new();
    for turn in turns.iter() {
        *duration.entry(turn.speaker.clone()).or_default() += turn.end - turn.start;
    }
    let mut canonical: HashMap<String, String> = HashMap::new();
    for label in &labels {
        let root = &root_of[label];
        let replace = match canonical.get(root) {
            None => true,
            Some(current) => duration[label] > duration[current],
        };
        if replace {
            canonical.insert(root.clone(), label.clone());
        }
    }
    for turn in turns.iter_mut() {
        if let Some(root) = root_of.get(&turn.speaker) {
            if let Some(canon) = canonical.get(root) {
                turn.speaker = canon.clone();
            }
        }
    }
    log::info!("Diarization merge: {} pares de rótulos fundidos por timbre", merges);
}

fn mel_filterbank(sample_rate: f64) -> Vec<Vec<f32>> {
    let hz_to_mel = |h: f64| 2595.0 * (1.0 + h / 700.0).log10();
    let mel_to_hz = |m: f64| 700.0 * (10f64.powf(m / 2595.0) - 1.0);
    let lo = hz_to_mel(20.0);
    let hi = hz_to_mel(sample_rate / 2.0);
    let points: Vec<f64> = (0..=MFCC_NMEL + 1)
        .map(|i| mel_to_hz(lo + (hi - lo) * i as f64 / (MFCC_NMEL + 1) as f64))
        .collect();
    let bins: Vec<usize> = points
        .iter()
        .map(|&p| ((p / sample_rate) * MFCC_NFFT as f64).floor() as usize)
        .collect();

    let nbins = MFCC_NFFT / 2 + 1;
    let mut fb = vec![vec![0f32; nbins]; MFCC_NMEL];
    for i in 0..MFCC_NMEL {
        for j in bins[i]..bins[i + 1].min(nbins) {
            fb[i][j] = (j - bins[i]) as f32 / (bins[i + 1] - bins[i]).max(1) as f32;
        }
        for j in bins[i + 1]..bins[i + 2].min(nbins) {
            fb[i][j] = (bins[i + 2] - j) as f32 / (bins[i + 2] - bins[i + 1]).max(1) as f32;
        }
    }
    fb
}

/// Extrai quadros MFCC (dims 1..13) por falante a partir dos turnos relativos
/// ao áudio fornecido (`samples` = áudio daquele pedaço, canal mono).
fn speaker_mfcc_frames(
    samples: &[i16],
    sample_rate: u32,
    turns: &[SpeakerTurn],
) -> std::collections::HashMap<String, Vec<[f32; MFCC_DIM]>> {
    use realfft::RealFftPlanner;
    use std::collections::HashMap;

    let rate = sample_rate as f64;
    let fb = mel_filterbank(rate);
    let mut planner = RealFftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(MFCC_NFFT);
    let mut output = fft.make_output_vec();
    let hann: Vec<f32> = (0..MFCC_WIN)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (MFCC_WIN - 1) as f32).cos())
        .collect();

    let mut by_speaker: HashMap<String, Vec<[f32; MFCC_DIM]>> = HashMap::new();
    let mut input = vec![0f32; MFCC_NFFT];
    for turn in turns {
        let entry = by_speaker.entry(turn.speaker.clone()).or_default();
        let start_idx = (turn.start * rate) as usize;
        let end_idx = ((turn.end * rate) as usize).min(samples.len());
        let mut pos = start_idx;
        while pos + MFCC_WIN <= end_idx {
            if entry.len() >= MAX_MODEL_FRAMES {
                break;
            }
            for (i, &sample) in samples[pos..pos + MFCC_WIN].iter().enumerate() {
                input[i] = sample as f32 / 32768.0 * hann[i];
            }
            for slot in &mut input[MFCC_WIN..] {
                *slot = 0.0;
            }
            if fft.process(&mut input, &mut output).is_err() {
                break;
            }
            let mut log_mel = [0f32; MFCC_NMEL];
            let mut max_mel = 0f32;
            for (band, weights) in fb.iter().enumerate() {
                let mut energy = 0f32;
                for (j, &w) in weights.iter().enumerate() {
                    if w > 0.0 {
                        energy += w * output[j].norm_sqr() / MFCC_NFFT as f32;
                    }
                }
                log_mel[band] = (energy + 1e-10).ln();
                max_mel = max_mel.max(energy);
            }
            if max_mel > 1e-10 {
                let mut frame = [0f32; MFCC_DIM];
                for (k, coeff) in frame.iter_mut().enumerate() {
                    let k = k + 1;
                    let mut sum = 0f32;
                    for (n, &value) in log_mel.iter().enumerate() {
                        sum += value * (std::f32::consts::PI * k as f32 * (n as f32 + 0.5) / MFCC_NMEL as f32).cos();
                    }
                    *coeff = sum;
                }
                entry.push(frame);
            }
            pos += MFCC_HOP;
        }
    }
    by_speaker
}

/// Executa a diarização usando o binário nemo-speech.
///
/// - dispositivo configurável por `MEETILY_DIARIZATION_DEVICE` (padrão `auto`, que deixa o
///   binário escolher GPU ou CPU);
/// - se a execução falhar no dispositivo configurado, tenta uma vez em `cpu`;
/// - respeita `MEETILY_DIARIZATION_TIMEOUT_SECS` (padrão 30 min) para nunca travar a importação;
/// - remove o arquivo temporário de saída em todos os caminhos.
pub async fn run_diarization(wav_path: &Path) -> Result<Vec<SpeakerTurn>> {
    let bin_path = resolve_nemo_speech_binary();

    let configured_device = std::env::var("MEETILY_DIARIZATION_DEVICE")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "auto".to_string());

    let timeout_secs = std::env::var("MEETILY_DIARIZATION_TIMEOUT_SECS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(DEFAULT_TIMEOUT_SECS);

    let devices = diarization_devices(&configured_device, nvidia_gpu_present());

    log::info!(
        "Diarization: binary='{}', device='{}', timeout={}s",
        bin_path.display(),
        configured_device,
        timeout_secs
    );

    let workers = parallel_workers();
    if workers > 1 {
        match wav_duration_secs(wav_path) {
            Ok(duration) if !plan_boundaries(duration, workers).is_empty() => {
                match run_diarization_parallel(
                    &bin_path,
                    wav_path,
                    &devices,
                    timeout_secs,
                    workers,
                )
                .await
                {
                    Ok(turns) => return Ok(turns),
                    Err(error) => {
                        log::warn!(
                            "Diarização paralela falhou ({}); caindo para execução única",
                            error
                        );
                    }
                }
            }
            Ok(_) => {}
            Err(error) => {
                log::warn!(
                    "Não foi possível medir o WAV para paralelizar ({}); execução única",
                    error
                );
            }
        }
    }

    run_diarization_single(&bin_path, wav_path, &devices, timeout_secs).await
}

/// Execução única (comportamento original): tenta cada dispositivo em sequência.
async fn run_diarization_single(
    bin_path: &Path,
    wav_path: &Path,
    devices: &[String],
    timeout_secs: u64,
) -> Result<Vec<SpeakerTurn>> {
    let mut last_error: Option<anyhow::Error> = None;
    for (index, device) in devices.iter().enumerate() {
        if index > 0 {
            log::warn!(
                "Diarization failed on device '{}'; retrying on '{}'",
                devices[0], device
            );
        }

        match run_diarization_with_device(bin_path, wav_path, device, timeout_secs).await {
            Ok(turns) => return Ok(turns),
            Err(error) => last_error = Some(error),
        }
    }

    Err(last_error.unwrap_or_else(|| anyhow!("Falha desconhecida na diarização")))
}

/// Diariza pedaços do mesmo WAV em processos concorrentes e costura os turnos.
/// Qualquer erro de preparação ou de um pedaço aborta o todo (o chamador cai
/// para a execução única).
async fn run_diarization_parallel(
    bin_path: &Path,
    wav_path: &Path,
    devices: &[String],
    timeout_secs: u64,
    workers: usize,
) -> Result<Vec<SpeakerTurn>> {
    let started = Instant::now();

    // Leitura, refinamento de fronteiras e escrita dos pedaços fora do runtime async.
    // As amostras ficam vivas para o matching de timbre durante a costura.
    let (samples, rate, chunk_specs): (Vec<i16>, u32, Vec<(PathBuf, f64, f64, f64)>) = {
        let wav_path = wav_path.to_path_buf();
        tokio::task::spawn_blocking(move || -> Result<(Vec<i16>, u32, Vec<(PathBuf, f64, f64, f64)>)> {
            let (samples, rate) = read_wav_pcm16_mono(&wav_path)?;
            let rate_f = rate as f64;
            let total = samples.len() as f64 / rate_f;

            let mut boundaries: Vec<f64> = plan_boundaries(total, workers)
                .iter()
                .map(|&target| quietest_boundary(&samples, rate_f, target, total))
                .collect();
            boundaries.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            boundaries.dedup_by(|a, b| (*a - *b).abs() < 1.0);
            if boundaries.is_empty() {
                return Err(anyhow!("sem fronteiras internas após refinamento"));
            }

            let chunk_dir = std::env::temp_dir()
                .join(format!("diarization_chunks_{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&chunk_dir)
                .with_context(|| format!("Falha ao criar '{}'", chunk_dir.display()))?;

            let mut edges: Vec<f64> = vec![0.0];
            edges.extend_from_slice(&boundaries);
            edges.push(total);

            let mut specs = Vec::new();
            for i in 0..edges.len() - 1 {
                let keep_from = edges[i];
                let audio_start = if i == 0 {
                    0.0
                } else {
                    (keep_from - PARALLEL_OVERLAP_SECS).max(0.0)
                };
                let audio_end = edges[i + 1];
                let start_idx = (audio_start * rate_f) as usize;
                let end_idx = ((audio_end * rate_f) as usize).min(samples.len());
                if end_idx <= start_idx {
                    continue;
                }
                let chunk_path = chunk_dir.join(format!("chunk_{}.wav", i));
                write_wav_pcm16_mono(&samples[start_idx..end_idx], rate, &chunk_path)
                    .with_context(|| format!("Falha ao gravar '{}'", chunk_path.display()))?;
                specs.push((chunk_path, audio_start, keep_from, audio_end));
            }
            if specs.len() < 2 {
                let _ = std::fs::remove_dir_all(&chunk_dir);
                return Err(anyhow!("pedaços insuficientes para paralelizar"));
            }
            Ok((samples, rate, specs))
        })
        .await
        .context("Tarefa de preparação dos pedaços de diarização falhou")??
    };

    log::info!(
        "Diarization parallel: {} chunks, workers={}",
        chunk_specs.len(),
        workers
    );

    let chunk_dir_cleanup = chunk_specs
        .first()
        .and_then(|(path, _, _, _)| path.parent().map(|p| p.to_path_buf()));

    let collect = async {
        let mut set = tokio::task::JoinSet::new();
        for (index, (chunk_path, _, _, _)) in chunk_specs.iter().enumerate() {
            let bin = bin_path.to_path_buf();
            let chunk_path = chunk_path.clone();
            let devices = devices.to_vec();
            set.spawn(async move {
                let chunk_started = Instant::now();
                let result = run_diarization_single(&bin, &chunk_path, &devices, timeout_secs).await;
                (index, chunk_started.elapsed(), result)
            });
        }

        let mut results: Vec<Option<Vec<SpeakerTurn>>> = (0..chunk_specs.len()).map(|_| None).collect();
        while let Some(joined) = set.join_next().await {
            let (index, elapsed, result) =
                joined.context("Tarefa de diarização paralela falhou")?;
            let turns = result.with_context(|| format!("Pedaço {} da diarização falhou", index))?;
            log::info!(
                "Diarization chunk {} done: {} turns in {:.1}s",
                index,
                turns.len(),
                elapsed.as_secs_f64()
            );
            results[index] = Some(turns);
        }
        Ok::<Vec<Vec<SpeakerTurn>>, anyhow::Error>(
            results
                .into_iter()
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| anyhow!("Pedaço de diarização não concluído"))?,
        )
    }
    .await;

    if let Some(dir) = &chunk_dir_cleanup {
        tokio::fs::remove_dir_all(dir).await.ok();
    }

    let chunk_turns = collect?;

    // Costura com identidade: overlap primeiro; quem não tiver evidência
    // temporal é casado por timbre (Gaussianas MFCC) com gate de margem, ou
    // vira um falante global novo.
    let mut global: Vec<SpeakerTurn> = Vec::new();
    let mut models: std::collections::HashMap<String, SpeakerModel> = std::collections::HashMap::new();
    let mut next_id: i64 = 1;
    let rate_f = rate as f64;
    for (turns, (_, audio_start, keep_from, audio_end)) in
        chunk_turns.into_iter().zip(chunk_specs.iter())
    {
        let shifted: Vec<SpeakerTurn> = turns
            .iter()
            .map(|turn| SpeakerTurn {
                speaker: turn.speaker.clone(),
                start: turn.start + *audio_start,
                end: turn.end + *audio_start,
            })
            .collect();
        let mut mapping = overlap_mapping(&global, &shifted, *audio_start, *keep_from);

        let s_idx = (*audio_start * rate_f) as usize;
        let e_idx = ((*audio_end * rate_f) as usize).min(samples.len());
        let chunk_samples: &[i16] = samples.get(s_idx..e_idx).unwrap_or(&[]);
        let local_frames = speaker_mfcc_frames(chunk_samples, rate, &turns);

        let mut locals: Vec<String> = Vec::new();
        for turn in &shifted {
            if !locals.contains(&turn.speaker) {
                locals.push(turn.speaker.clone());
            }
        }

        for local in &locals {
            let frames: &[[f32; MFCC_DIM]] = local_frames
                .get(local)
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            if let Some(mapped) = mapping.get(local).cloned() {
                models.entry(mapped.clone()).or_default().add_frames(frames);
                if *keep_from <= *audio_start {
                    if let Some(n) = mapped
                        .strip_prefix("speaker_")
                        .and_then(|s| s.parse::<i64>().ok())
                    {
                        next_id = next_id.max(n + 1);
                    }
                }
            } else if let Some(best) = gmm_best_match(frames, &models) {
                log::info!("Diarization stitch: {} -> {} (timbre)", local, best);
                mapping.insert(local.clone(), best.clone());
                if let Some(model) = models.get_mut(&best) {
                    model.add_frames(frames);
                }
            } else {
                let fresh = format!("speaker_{}", next_id);
                next_id += 1;
                log::info!("Diarization stitch: {} -> novo {}", local, fresh);
                mapping.insert(local.clone(), fresh.clone());
                let mut model = SpeakerModel::default();
                model.add_frames(frames);
                models.insert(fresh, model);
            }
        }

        append_chunk_turns(&mut global, shifted, &mapping, *keep_from);
    }
    merge_similar_speakers(&mut global, &samples, rate);

    global.sort_by(|a, b| {
        a.start
            .partial_cmp(&b.start)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let speakers: std::collections::HashSet<&str> =
        global.iter().map(|t| t.speaker.as_str()).collect();
    log::info!(
        "Diarization parallel done: {} turns, {} speakers in {:.1}s",
        global.len(),
        speakers.len(),
        started.elapsed().as_secs_f64()
    );
    Ok(global)
}

async fn run_diarization_with_device(
    bin_path: &Path,
    wav_path: &Path,
    device: &str,
    timeout_secs: u64,
) -> Result<Vec<SpeakerTurn>> {
    let temp_out = std::env::temp_dir().join(format!("diarization_{}.json", uuid::Uuid::new_v4()));

    let mut command = Command::new(bin_path);
    command
        .arg("diarize")
        .arg(wav_path)
        .arg("--device")
        .arg(device)
        .arg("--format")
        .arg("json")
        .arg("-o")
        .arg(&temp_out)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Garante que o processo não fique órfão quando o timeout cancela a espera.
        .kill_on_drop(true);

    // No Windows, evita abrir uma janela de console preta ao disparar o sidecar
    // e roda o filho com prioridade abaixo da normal: com vários processos em
    // paralelo, o sistema operacional continua agendando a UI primeiro sob
    // contenção (sem travar o PC durante a diarização).
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x00004000;
        command.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }

    if let Some(exe_dir) = bin_path.parent() {
        command.current_dir(exe_dir);
    }
    if let Ok(cuda_path) = std::env::var("CUDA_PATH") {
        let cuda_bin = PathBuf::from(cuda_path).join("bin");
        if cuda_bin.is_dir() {
            let inherited = std::env::var("PATH").unwrap_or_default();
            let mut path = cuda_bin.into_os_string();
            path.push(";");
            path.push(inherited);
            command.env("PATH", path);
        }
    }

    // O binário resolve o model-index relativo à instalação; em bundle, apontamos
    // explicitamente para o recurso embutido.
    if let Some(model_index) = resolve_model_index() {
        command.env("NEMO_SPEECH_MODEL_INDEX", &model_index);
    }

    let child = command
        .spawn()
        .with_context(|| format!("Falha ao invocar '{}'", bin_path.display()))?;

    let output = match tokio::time::timeout(Duration::from_secs(timeout_secs), child.wait_with_output())
        .await
    {
        Ok(result) => result.context("Falha ao aguardar o processo nemo-speech")?,
        Err(_) => {
            let _ = tokio::fs::remove_file(&temp_out).await;
            return Err(anyhow!(
                "Diarização excedeu o tempo limite de {}s (device '{}')",
                timeout_secs,
                device
            ));
        }
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let _ = tokio::fs::remove_file(&temp_out).await;
        return Err(anyhow!(
            "nemo-speech falhou (código {:?}, device '{}'): {}",
            output.status.code(),
            device,
            stderr.trim()
        ));
    }

    // Alguns builds do CLI imprimem em stdout mesmo com `-o`; aceita os dois formatos.
    let json_content = match tokio::fs::read_to_string(&temp_out).await {
        Ok(content) => content,
        Err(_) => String::from_utf8_lossy(&output.stdout).to_string(),
    };
    let _ = tokio::fs::remove_file(&temp_out).await;

    if json_content.trim().is_empty() {
        return Err(anyhow!(
            "nemo-speech não produziu saída JSON (device '{}')",
            device
        ));
    }

    parse_nemo_speech_json(&json_content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diarization_uses_cuda_before_cpu_when_nvidia_is_present() {
        assert_eq!(
            diarization_devices("auto", true),
            vec!["cuda".to_string(), "cpu".to_string()]
        );
    }

    #[test]
    fn diarization_stays_on_cpu_when_that_device_is_requested() {
        assert_eq!(diarization_devices("cpu", true), vec!["cpu".to_string()]);
    }

    #[test]
    fn test_parse_nemo_speech_sample_fixture() {
        let sample = include_str!("../../tests/fixtures/nemo_speech_sample.json");
        let turns = parse_nemo_speech_json(sample).expect("Deve fazer o parse da fixture com sucesso");

        assert_eq!(turns.len(), 20);
        assert_eq!(turns[0].speaker, "speaker_1");
        assert_eq!(turns[0].start, 0.211);
        assert_eq!(turns[0].end, 2.399);

        // Verifica ordenação cronológica e consistência de cada turno
        for t in &turns {
            assert!(t.start < t.end, "start deve ser menor que end: {:?}", t);
            assert!(t.speaker.starts_with("speaker_"));
        }
    }

    #[test]
    fn test_binary_names_incluem_sufixo_e_nome_simples() {
        let names = binary_names();
        assert!(names.len() >= 2);
        assert!(names.iter().any(|name| name.contains(target_triple())));
        assert!(names.iter().any(|name| name.starts_with("nemo-speech")));
    }

    fn turn(speaker: &str, start: f64, end: f64) -> SpeakerTurn {
        SpeakerTurn {
            speaker: speaker.to_string(),
            start,
            end,
        }
    }

    #[test]
    fn plan_boundaries_splits_evenly_and_skips_short_audio() {
        assert_eq!(plan_boundaries(600.0, 4), vec![150.0, 300.0, 450.0]);
        assert!(plan_boundaries(100.0, 4).is_empty());
        assert!(plan_boundaries(600.0, 1).is_empty());
    }

    #[test]
    fn quietest_boundary_finds_silent_window() {
        // 10 amostras/segundo: "alto" em tudo, exceto o trecho 20s..30s zerado.
        let mut samples = vec![1000i16; 600];
        for sample in &mut samples[200..300] {
            *sample = 0;
        }
        let boundary = quietest_boundary(&samples, 10.0, 25.0, 60.0);
        assert!((boundary - 20.0).abs() < 1.0, "boundary={}", boundary);
    }

    #[test]
    fn overlap_mapping_and_append_clip_at_keep_from() {
        let mut global: Vec<SpeakerTurn> = Vec::new();

        let first = vec![turn("speaker_1", 0.0, 10.0), turn("speaker_2", 10.0, 20.0)];
        let identity = overlap_mapping(&global, &first, 0.0, 0.0);
        append_chunk_turns(&mut global, first, &identity, 0.0);
        assert_eq!(global.len(), 2);

        // Pedaço 2 deslocado: áudio começa em 15s (overlap), mantém de 20s em diante.
        let shifted = vec![
            turn("speaker_7", 16.0, 19.0),
            turn("speaker_7", 19.0, 24.0),
            turn("speaker_9", 21.0, 25.0),
        ];
        let mapping = overlap_mapping(&global, &shifted, 15.0, 20.0);
        assert_eq!(mapping.get("speaker_7").map(|s| s.as_str()), Some("speaker_2"));
        assert!(!mapping.contains_key("speaker_9"), "sem evidência temporal: fica para o timbre/id novo");

        let mut full_mapping = mapping;
        full_mapping.insert("speaker_9".to_string(), "speaker_3".to_string());
        append_chunk_turns(&mut global, shifted, &full_mapping, 20.0);

        assert!(global.iter().any(|t| t.speaker == "speaker_2" && t.start == 20.0 && t.end == 24.0));
        assert!(global.iter().any(|t| t.speaker == "speaker_3" && t.start == 21.0 && t.end == 25.0));
        assert_eq!(global.len(), 4);
    }

    #[test]
    fn gmm_match_distinguishes_pure_tone_speakers() {
        let sine = |freq: f64, secs: f64| -> Vec<i16> {
            let n = (16000.0 * secs) as usize;
            (0..n)
                .map(|i| (10000.0 * (2.0 * std::f64::consts::PI * freq * i as f64 / 16000.0).sin()) as i16)
                .collect()
        };

        // "Chunk 0": speaker_1 = tom 200Hz, speaker_2 = tom 700Hz.
        let mut chunk0 = sine(200.0, 2.0);
        chunk0.extend(sine(700.0, 2.0));
        let turns0 = vec![turn("speaker_1", 0.0, 2.0), turn("speaker_2", 2.0, 4.0)];
        let frames0 = speaker_mfcc_frames(&chunk0, 16000, &turns0);
        let mut models: std::collections::HashMap<String, SpeakerModel> =
            std::collections::HashMap::new();
        for (label, frames) in &frames0 {
            let mut model = SpeakerModel::default();
            model.add_frames(frames);
            models.insert(label.clone(), model);
        }

        // "Chunk 1": tons puros com rótulos locais novos devem casar por timbre.
        let chunk1 = sine(200.0, 2.0);
        let frames_a = speaker_mfcc_frames(&chunk1, 16000, &[turn("speaker_9", 0.0, 2.0)]);
        assert_eq!(
            gmm_best_match(&frames_a["speaker_9"], &models).as_deref(),
            Some("speaker_1")
        );

        let chunk2 = sine(700.0, 2.0);
        let frames_b = speaker_mfcc_frames(&chunk2, 16000, &[turn("speaker_9", 0.0, 2.0)]);
        assert_eq!(
            gmm_best_match(&frames_b["speaker_9"], &models).as_deref(),
            Some("speaker_2")
        );
    }

    #[test]
    fn merge_similar_speakers_unifies_duplicate_labels_of_same_tone() {
        let sine = |freq: f64, secs: f64| -> Vec<i16> {
            let n = (16000.0 * secs) as usize;
            (0..n)
                .map(|i| (10000.0 * (2.0 * std::f64::consts::PI * freq * i as f64 / 16000.0).sin()) as i16)
                .collect()
        };
        let mut samples = sine(200.0, 2.0);
        samples.extend(sine(700.0, 2.0));
        samples.extend(sine(200.0, 2.0));

        let mut turns = vec![
            turn("speaker_1", 0.0, 2.0),
            turn("speaker_2", 2.0, 4.0),
            turn("speaker_7", 4.0, 6.0),
        ];
        merge_similar_speakers(&mut turns, &samples, 16000);

        assert_eq!(turns[0].speaker, "speaker_1");
        assert_eq!(turns[1].speaker, "speaker_2");
        assert_eq!(turns[2].speaker, "speaker_1", "duplicata do tom de 200Hz deve fundir com speaker_1");
    }

    /// Smoke test manual (ignorado por padrão): roda a diarização real completa
    /// (paralela ou única, conforme MEETILY_DIARIZATION_PARALLEL) num WAV de
    /// verdade apontado por DIARIZATION_TEST_WAV.
    #[tokio::test]
    #[ignore = "requer DIARIZATION_TEST_WAV e binário nemo-speech funcionais"]
    async fn diarization_smoke_real_audio() {
        let path = std::env::var("DIARIZATION_TEST_WAV")
            .expect("Defina DIARIZATION_TEST_WAV com o caminho de um WAV 16k mono PCM16");
        let started = Instant::now();
        let turns = run_diarization(Path::new(&path))
            .await
            .expect("diarização do trecho real deve concluir");
        let speakers: std::collections::HashSet<&str> =
            turns.iter().map(|t| t.speaker.as_str()).collect();
        println!(
            "SMOKE turns={} speakers={} elapsed={:.1}s first={:?}",
            turns.len(),
            speakers.len(),
            started.elapsed().as_secs_f64(),
            turns.first()
        );
        if let Ok(out_path) = std::env::var("DIARIZATION_TEST_OUT") {
            let segments: Vec<serde_json::Value> = turns
                .iter()
                .map(|t| serde_json::json!({"start": t.start, "end": t.end, "speaker": t.speaker}))
                .collect();
            std::fs::write(&out_path, serde_json::to_string(&segments).unwrap())
                .expect("escrever dump do smoke");
        }
        assert!(!turns.is_empty(), "esperava turnos no áudio real");
        assert!(
            turns.windows(2).all(|w| w[0].start <= w[1].start),
            "turnos devem vir ordenados"
        );
    }
}
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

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

    let mut last_error: Option<anyhow::Error> = None;
    for (index, device) in devices.iter().enumerate() {
        if index > 0 {
            log::warn!(
                "Diarization failed on device '{}'; retrying on '{}'",
                devices[0], device
            );
        }

        match run_diarization_with_device(&bin_path, wav_path, device, timeout_secs).await {
            Ok(turns) => return Ok(turns),
            Err(error) => last_error = Some(error),
        }
    }

    Err(last_error.unwrap_or_else(|| anyhow!("Falha desconhecida na diarização")))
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

    // No Windows, evita abrir uma janela de console preta ao disparar o sidecar.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        command.creation_flags(CREATE_NO_WINDOW);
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
}
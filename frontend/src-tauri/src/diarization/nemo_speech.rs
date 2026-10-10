use std::path::Path;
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

/// Executa a diarização usando o binário nemo-speech na GPU CUDA.
/// Procura o binário em binaries/ ou no PATH do sistema.
pub async fn run_diarization(wav_path: &Path) -> Result<Vec<SpeakerTurn>> {
    let binary_candidates = [
        // No diretório de ferramentas do projeto
        Path::new("d:\\Transcriber\\tools\\nemo-speech\\nemo-speech-0.2.0-windows-x86_64-cuda\\bin\\nemo-speech.exe").to_path_buf(),
        // No diretório binaries de desenvolvimento
        Path::new("d:\\Transcriber\\meetily-repo\\frontend\\src-tauri\\binaries\\nemo-speech-x86_64-pc-windows-msvc.exe").to_path_buf(),
        // No diretório binaries do Meetily (após empacotamento)
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|dir| dir.join("binaries").join("nemo-speech-x86_64-pc-windows-msvc.exe")))
            .unwrap_or_default(),
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|dir| dir.join("binaries").join("nemo-speech.exe")))
            .unwrap_or_default(),
    ];

    let bin_path = binary_candidates
        .iter()
        .find(|p| p.exists())
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "nemo-speech".to_string());

    let temp_dir = std::env::temp_dir();
    let temp_out = temp_dir.join(format!("diarization_{}.json", uuid::Uuid::new_v4()));

    let output = Command::new(&bin_path)
        .arg("diarize")
        .arg(wav_path)
        .arg("--device")
        .arg("cuda")
        .arg("--format")
        .arg("json")
        .arg("-o")
        .arg(&temp_out)
        .output()
        .await
        .context(format!("Falha ao invocar binário nemo-speech em '{}'", bin_path))?;

    if !output.status.success() {
        let _ = tokio::fs::remove_file(&temp_out).await;
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!(
            "nemo-speech falhou com código {:?}: {}",
            output.status.code(),
            stderr
        ));
    }

    let json_content = tokio::fs::read_to_string(&temp_out)
        .await
        .context("Falha ao ler arquivo de saída da diarização")?;
    let _ = tokio::fs::remove_file(&temp_out).await;

    parse_nemo_speech_json(&json_content)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}

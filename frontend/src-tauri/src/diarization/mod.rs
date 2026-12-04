pub mod alignment;
pub mod nemo_speech;

pub use alignment::{assign_speaker, fill_speaker_by_boundary, SpeakerTurn, MAX_FILL_GAP_SECS};
pub use nemo_speech::{parse_nemo_speech_json, run_diarization};

use crate::api::TranscriptSegment;

use std::path::Path;
use anyhow::{anyhow, Result};

/// Amostras convertidas por bloco ao gravar o WAV (evita materializar o PCM inteiro em memória).
const PCM_CHUNK_SAMPLES: usize = 16_384;

/// Salva amostras de áudio float (-1.0..1.0) em formato WAV PCM 16-bit 16kHz mono.
///
/// Escreve em streaming: para uma reunião de 1h30 (~86M amostras) isto evita ~165 MB de
/// buffer adicional em memória. Também valida o limite de 4 GB do contêiner RIFF em vez de
/// deixar o overflow silencioso acontecer.
pub fn save_wav_16k_mono(samples: &[f32], path: &Path) -> Result<()> {
    use std::io::{BufWriter, Write};

    let num_samples = u32::try_from(samples.len())
        .map_err(|_| anyhow!("Áudio longo demais para WAV PCM 16-bit (mais de 4 GB de amostras)"))?;
    let data_len = num_samples
        .checked_mul(2)
        .ok_or_else(|| anyhow!("Áudio longo demais para WAV PCM 16-bit (mais de 4 GB de dados)"))?;
    let riff_len = 36u32
        .checked_add(data_len)
        .ok_or_else(|| anyhow!("Áudio longo demais para WAV PCM 16-bit"))?;

    let bits_per_sample: u16 = 16;
    let num_channels: u16 = 1;
    let sample_rate: u32 = 16000;
    let byte_rate = sample_rate * (num_channels as u32) * (bits_per_sample as u32 / 8);
    let block_align = num_channels * (bits_per_sample / 8);

    let file = std::fs::File::create(path)?;
    let mut writer = BufWriter::with_capacity(256 * 1024, file);

    writer.write_all(b"RIFF")?;
    writer.write_all(&riff_len.to_le_bytes())?;
    writer.write_all(b"WAVE")?;
    writer.write_all(b"fmt ")?;
    writer.write_all(&16u32.to_le_bytes())?; // Subchunk1Size
    writer.write_all(&1u16.to_le_bytes())?;  // AudioFormat (PCM)
    writer.write_all(&num_channels.to_le_bytes())?;
    writer.write_all(&sample_rate.to_le_bytes())?;
    writer.write_all(&byte_rate.to_le_bytes())?;
    writer.write_all(&block_align.to_le_bytes())?;
    writer.write_all(&bits_per_sample.to_le_bytes())?;
    writer.write_all(b"data")?;
    writer.write_all(&data_len.to_le_bytes())?;

    let mut buf: Vec<u8> = Vec::with_capacity(PCM_CHUNK_SAMPLES * 2);
    for chunk in samples.chunks(PCM_CHUNK_SAMPLES) {
        buf.clear();
        for &sample in chunk {
            let clamped = sample.clamp(-1.0, 1.0);
            let sample_i16 = (clamped * 32767.0).round() as i16;
            buf.extend_from_slice(&sample_i16.to_le_bytes());
        }
        writer.write_all(&buf)?;
    }

    writer.flush()?;
    Ok(())
}

/// Remove o WAV 16 kHz temporário criado apenas para a diarização (best-effort).
///
/// Sem isso cada reunião importada/reprocessada deixaria um áudio duplicado de ~115 MB/hora.
pub fn remove_temp_wav(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => log::debug!("Removed temporary diarization WAV: {}", path.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => log::warn!(
            "Failed to remove temporary diarization WAV {}: {}",
            path.display(),
            e
        ),
    }
}

/// Aplica a diarização aos segmentos de transcrição existentes, preenchendo o campo speaker
/// baseado nas marcas de tempo audio_start_time e audio_end_time.
pub fn apply_speakers(segments: &mut [TranscriptSegment], turns: &[SpeakerTurn]) {
    for seg in segments.iter_mut() {
        if let (Some(start), Some(end)) = (seg.audio_start_time, seg.audio_end_time) {
            seg.speaker = assign_speaker(start, end, turns);
        }
    }
}

/// Duração mínima de um pedaço gerado pelo split por turnos (evita fragmentos
/// minúsculos que a transcrição descartaria de qualquer forma).
const MIN_TURN_SPLIT_MS: f64 = 300.0;

/// Divide o intervalo [start_ms, end_ms] nas fronteiras dos turnos de fala,
/// retornando sub-intervalos (start_ms, end_ms, speaker) em que cada pedaço tem
/// um único falante dominante. Pedaços adjacentes do mesmo falante são mesclados.
///
/// Sem isso, segmentos de VAD de ~25s contêm falas de várias pessoas e o rótulo
/// único por segmento mistura os falantes na transcrição.
pub fn split_by_speaker_turns(
    start_ms: f64,
    end_ms: f64,
    turns: &[SpeakerTurn],
) -> Vec<(f64, f64, String)> {
    if end_ms <= start_ms || turns.is_empty() {
        return Vec::new();
    }

    let start_s = start_ms / 1000.0;
    let end_s = end_ms / 1000.0;

    // Candidatos a corte: início/fim dos turnos que caem estritamente dentro do intervalo.
    let mut boundaries: Vec<f64> = Vec::new();
    for turn in turns {
        for &b in &[turn.start, turn.end] {
            if b > start_s && b < end_s {
                boundaries.push(b);
            }
        }
    }
    boundaries.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    boundaries.dedup_by(|a, b| (*a - *b).abs() < 1e-6);

    // Greedy: só mantém cortes que deixem ambos os lados com >= MIN_TURN_SPLIT_MS.
    let min_s = MIN_TURN_SPLIT_MS / 1000.0;
    let mut cuts: Vec<f64> = Vec::new();
    let mut last = start_s;
    for b in boundaries {
        if b - last >= min_s && end_s - b >= min_s {
            cuts.push(b);
            last = b;
        }
    }

    let mut points = Vec::with_capacity(cuts.len() + 2);
    points.push(start_s);
    points.extend_from_slice(&cuts);
    points.push(end_s);

    let mut pieces: Vec<(f64, f64, String)> = Vec::new();
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        if let Some(speaker) = assign_speaker(a, b, turns) {
            if let Some(last_piece) = pieces.last_mut() {
                if last_piece.2 == speaker {
                    last_piece.1 = b;
                    continue;
                }
            }
            pieces.push((a, b, speaker));
        } else if let Some(last_piece) = pieces.last_mut() {
            // Sem sobreposição (trecho de silêncio entre turnos): estende o pedaço anterior.
            last_piece.1 = b;
        }
    }

    pieces
        .into_iter()
        .map(|(a, b, speaker)| (a * 1000.0, b * 1000.0, speaker))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_apply_speakers_to_segments() {
        let mut segments = vec![
            TranscriptSegment {
                id: "1".into(),
                text: "Boa tarde a todos.".into(),
                timestamp: "18:00".into(),
                audio_start_time: Some(1.0),
                audio_end_time: Some(4.0),
                duration: Some(3.0),
                speaker: None,
                words: None,
            },
            TranscriptSegment {
                id: "2".into(),
                text: "Boa tarde, presidente.".into(),
                timestamp: "18:00".into(),
                audio_start_time: Some(5.0),
                audio_end_time: Some(8.0),
                duration: Some(3.0),
                speaker: None,
                words: None,
            },
        ];

        let turns = vec![
            SpeakerTurn {
                speaker: "speaker_1".into(),
                start: 0.5,
                end: 4.5,
            },
            SpeakerTurn {
                speaker: "speaker_2".into(),
                start: 4.6,
                end: 9.0,
            },
        ];

        apply_speakers(&mut segments, &turns);

        assert_eq!(segments[0].speaker, Some("speaker_1".into()));
        assert_eq!(segments[1].speaker, Some("speaker_2".into()));
    }

    #[test]
    fn test_split_by_speaker_turns_splits_at_boundaries() {
        let turns = vec![
            SpeakerTurn { speaker: "speaker_1".into(), start: 0.0, end: 5.0 },
            SpeakerTurn { speaker: "speaker_2".into(), start: 5.0, end: 10.0 },
        ];
        let pieces = split_by_speaker_turns(0.0, 10_000.0, &turns);
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[0], (0.0, 5_000.0, "speaker_1".to_string()));
        assert_eq!(pieces[1], (5_000.0, 10_000.0, "speaker_2".to_string()));
    }

    #[test]
    fn test_split_by_speaker_turns_merges_adjacent_same_speaker() {
        let turns = vec![
            SpeakerTurn { speaker: "speaker_1".into(), start: 0.0, end: 3.0 },
            SpeakerTurn { speaker: "speaker_2".into(), start: 3.0, end: 4.0 },
            SpeakerTurn { speaker: "speaker_1".into(), start: 4.0, end: 10.0 },
        ];
        let pieces = split_by_speaker_turns(0.0, 10_000.0, &turns);
        assert_eq!(pieces.len(), 3);
        assert_eq!(pieces[0].2, "speaker_1");
        assert_eq!(pieces[1], (3_000.0, 4_000.0, "speaker_2".to_string()));
        assert_eq!(pieces[2], (4_000.0, 10_000.0, "speaker_1".to_string()));
    }

    #[test]
    fn test_split_by_speaker_turns_skips_tiny_pieces() {
        // Um turno de 100ms no meio não deve gerar fragmento (abaixo do mínimo de 300ms)
        let turns = vec![
            SpeakerTurn { speaker: "speaker_1".into(), start: 0.0, end: 5.0 },
            SpeakerTurn { speaker: "speaker_2".into(), start: 5.0, end: 5.1 },
            SpeakerTurn { speaker: "speaker_1".into(), start: 5.1, end: 10.0 },
        ];
        let pieces = split_by_speaker_turns(0.0, 10_000.0, &turns);
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].2, "speaker_1");
        assert_eq!(pieces[0].0, 0.0);
        assert_eq!(pieces[0].1, 10_000.0);
    }

    #[test]
    fn test_split_by_speaker_turns_empty_turns() {
        assert!(split_by_speaker_turns(0.0, 10_000.0, &[]).is_empty());
    }

    #[test]
    fn test_save_wav_16k_mono_header_and_data() {
        let dir = tempfile::tempdir().unwrap();
        let wav_path = dir.path().join("test.wav");
        let samples: Vec<f32> = (0..16000).map(|i| (i as f32 / 16000.0 * 2.0 * std::f32::consts::PI).sin()).collect();

        save_wav_16k_mono(&samples, &wav_path).expect("save_wav_16k_mono deve salvar com sucesso");

        assert!(wav_path.exists());
        let bytes = std::fs::read(&wav_path).unwrap();
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(&bytes[12..16], b"fmt ");
        // channels
        let channels = u16::from_le_bytes([bytes[22], bytes[23]]);
        assert_eq!(channels, 1);
        // sample rate
        let sample_rate = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
        assert_eq!(sample_rate, 16000);
        // bits per sample
        let bits = u16::from_le_bytes([bytes[34], bytes[35]]);
        assert_eq!(bits, 16);
        // data marker and length
        assert_eq!(&bytes[36..40], b"data");
        let data_len = u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]);
        assert_eq!(data_len, 32000);
        assert_eq!(bytes.len(), 44 + 32000);
    }
}

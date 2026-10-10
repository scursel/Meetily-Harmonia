pub mod alignment;
pub mod nemo_speech;

pub use alignment::{assign_speaker, SpeakerTurn};
pub use nemo_speech::{parse_nemo_speech_json, run_diarization};

use crate::api::TranscriptSegment;

use std::path::Path;
use anyhow::Result;

/// Salva amostras de áudio float (-1.0..1.0) em formato WAV PCM 16-bit 16kHz mono.
pub fn save_wav_16k_mono(samples: &[f32], path: &Path) -> Result<()> {
    use std::io::Write;
    let mut file = std::fs::File::create(path)?;
    let num_samples = samples.len() as u32;
    let bits_per_sample: u16 = 16;
    let num_channels: u16 = 1;
    let sample_rate: u32 = 16000;
    let byte_rate = sample_rate * (num_channels as u32) * (bits_per_sample as u32 / 8);
    let block_align = num_channels * (bits_per_sample / 8);
    let data_len = num_samples * 2;
    let riff_len = 36 + data_len;

    file.write_all(b"RIFF")?;
    file.write_all(&riff_len.to_le_bytes())?;
    file.write_all(b"WAVE")?;
    file.write_all(b"fmt ")?;
    file.write_all(&16u32.to_le_bytes())?; // Subchunk1Size
    file.write_all(&1u16.to_le_bytes())?;  // AudioFormat (PCM)
    file.write_all(&num_channels.to_le_bytes())?;
    file.write_all(&sample_rate.to_le_bytes())?;
    file.write_all(&byte_rate.to_le_bytes())?;
    file.write_all(&block_align.to_le_bytes())?;
    file.write_all(&bits_per_sample.to_le_bytes())?;
    file.write_all(b"data")?;
    file.write_all(&data_len.to_le_bytes())?;

    let mut buf = Vec::with_capacity(samples.len() * 2);
    for &sample in samples {
        let clamped = sample.clamp(-1.0, 1.0);
        let sample_i16 = (clamped * 32767.0) as i16;
        buf.extend_from_slice(&sample_i16.to_le_bytes());
    }
    file.write_all(&buf)?;
    file.flush()?;
    Ok(())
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
            },
            TranscriptSegment {
                id: "2".into(),
                text: "Boa tarde, presidente.".into(),
                timestamp: "18:00".into(),
                audio_start_time: Some(5.0),
                audio_end_time: Some(8.0),
                duration: Some(3.0),
                speaker: None,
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

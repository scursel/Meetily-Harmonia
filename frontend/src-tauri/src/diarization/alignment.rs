use std::collections::BTreeMap;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeakerTurn {
    pub speaker: String,
    pub start: f64,
    pub end: f64,
}

/// Atribui o falante com a maior sobreposição temporal com o intervalo [seg_start, seg_end].
/// Utiliza BTreeMap para garantir desempate determinístico.
pub fn assign_speaker(seg_start: f64, seg_end: f64, turns: &[SpeakerTurn]) -> Option<String> {
    if seg_end <= seg_start || turns.is_empty() {
        return None;
    }

    let mut overlap_by_speaker: BTreeMap<&str, f64> = BTreeMap::new();
    for turn in turns {
        let overlap = seg_end.min(turn.end) - seg_start.max(turn.start);
        if overlap > 0.0 {
            *overlap_by_speaker.entry(turn.speaker.as_str()).or_insert(0.0) += overlap;
        }
    }

    overlap_by_speaker
        .into_iter()
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(speaker, _)| speaker.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str, a: f64, b: f64) -> SpeakerTurn {
        SpeakerTurn {
            speaker: s.into(),
            start: a,
            end: b,
        }
    }

    #[test]
    fn turno_unico_cobrindo_segmento() {
        assert_eq!(
            assign_speaker(2.0, 4.0, &[t("speaker_1", 0.0, 10.0)]),
            Some("speaker_1".into())
        );
    }

    #[test]
    fn maior_sobreposicao_vence() {
        let turns = [t("speaker_1", 0.0, 3.0), t("speaker_2", 3.0, 10.0)];
        assert_eq!(
            assign_speaker(2.0, 6.0, &turns),
            Some("speaker_2".into())
        );
    }

    #[test]
    fn turnos_fragmentados_somam() {
        let turns = [
            t("speaker_1", 0.0, 1.5),
            t("speaker_2", 1.5, 3.0),
            t("speaker_1", 3.0, 4.5),
        ];
        // speaker_1 tem 1.5 + 1.5 = 3.0s de sobreposição, speaker_2 tem 1.5s
        assert_eq!(
            assign_speaker(0.0, 4.5, &turns),
            Some("speaker_1".into())
        );
    }

    #[test]
    fn sem_sobreposicao_retorna_none() {
        assert_eq!(
            assign_speaker(20.0, 25.0, &[t("speaker_1", 0.0, 10.0)]),
            None
        );
    }
}

use std::collections::BTreeMap;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeakerTurn {
    pub speaker: String,
    pub start: f64,
    pub end: f64,
}

/// Cap (seconds) for unlabeled-piece boundary fill on batch import/retranscription.
pub const MAX_FILL_GAP_SECS: f64 = 2.0;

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

/// Assign a speaker to an unlabeled interval by nearest turn *boundary* gap.
///
/// Overlapping turns are ignored (caller should use [`assign_speaker`] for those).
/// Gap is `max(0, start_s - turn.end)` when the segment is entirely after the turn,
/// or `max(0, turn.start - end_s)` when entirely before. Fills when `gap <= max_gap_s`
/// (including gap 0). Tie-break: smallest gap, then ascending speaker id.
pub fn fill_speaker_by_boundary(
    start_s: f64,
    end_s: f64,
    turns: &[SpeakerTurn],
    max_gap_s: f64,
) -> Option<String> {
    if end_s <= start_s || turns.is_empty() || max_gap_s < 0.0 {
        return None;
    }

    let mut best: Option<(f64, &str)> = None;
    for turn in turns {
        let overlap = end_s.min(turn.end) - start_s.max(turn.start);
        if overlap > 0.0 {
            continue;
        }

        let gap = if start_s >= turn.end {
            start_s - turn.end
        } else if end_s <= turn.start {
            turn.start - end_s
        } else {
            continue;
        };

        if gap > max_gap_s {
            continue;
        }

        match best {
            None => best = Some((gap, turn.speaker.as_str())),
            Some((best_gap, best_speaker)) => {
                if gap < best_gap
                    || ((gap - best_gap).abs() < f64::EPSILON && turn.speaker.as_str() < best_speaker)
                {
                    best = Some((gap, turn.speaker.as_str()));
                }
            }
        }
    }

    best.map(|(_, speaker)| speaker.to_string())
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

    #[test]
    fn fill_speaker_by_boundary_within_cap() {
        let turns = [t("speaker_1", 0.0, 10.0)];
        assert_eq!(
            fill_speaker_by_boundary(11.5, 12.5, &turns, 2.0),
            Some("speaker_1".into())
        );
    }

    #[test]
    fn fill_speaker_by_boundary_over_cap() {
        let turns = [t("speaker_1", 0.0, 10.0)];
        assert_eq!(fill_speaker_by_boundary(12.5, 13.0, &turns, 2.0), None);
    }

    #[test]
    fn fill_speaker_by_boundary_zero_gap_fills() {
        let turns = [t("speaker_1", 0.0, 10.0)];
        assert_eq!(
            fill_speaker_by_boundary(10.0, 11.0, &turns, 2.0),
            Some("speaker_1".into())
        );
    }

    #[test]
    fn fill_speaker_by_boundary_beats_midpoint() {
        let turns = [t("speaker_1", 0.0, 20.0), t("speaker_2", 30.0, 31.0)];
        assert_eq!(
            fill_speaker_by_boundary(20.5, 21.0, &turns, 2.0),
            Some("speaker_1".into())
        );
    }

    #[test]
    fn fill_speaker_by_boundary_empty_split_window_shape() {
        // Production None shape: whole VAD window with no overlap.
        let near = [t("speaker_1", 0.0, 8.5)];
        assert_eq!(
            fill_speaker_by_boundary(10.0, 20.0, &near, 2.0),
            Some("speaker_1".into())
        );
        let far = [t("speaker_1", 0.0, 8.5)];
        assert_eq!(fill_speaker_by_boundary(26.0, 36.0, &far, 2.0), None);
    }
}

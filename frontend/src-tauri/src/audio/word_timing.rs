use serde::{Deserialize, Serialize};

use crate::parakeet_engine::TimestampedResult;

/// Absolute recording-relative word timing from Parakeet token frames (80 ms quanta).
/// v1 has no per-word speaker field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WordTiming {
    pub word: String,
    pub start: f64,
    pub end: f64,
}

/// Group Parakeet space-prefixed tokens into words with absolute times.
///
/// Algorithm (spec v3):
/// 1. If `tokens.len() != timestamps.len()`, warn and return empty.
/// 2. Zip by index; first token starts a word; leading-space token starts a new word;
///    otherwise append to the current word (punctuation included).
/// 3. Finish grouping, then set ends: next word's strictly later start, else `start + 0.08`.
/// 4. Add `chunk_start_secs` to every start/end.
pub fn words_from_parakeet(
    result: &TimestampedResult,
    chunk_start_secs: f64,
) -> Vec<WordTiming> {
    if result.tokens.len() != result.timestamps.len() {
        log::warn!(
            "Parakeet tokens/timestamps length mismatch ({} vs {}); skipping word timings",
            result.tokens.len(),
            result.timestamps.len()
        );
        return Vec::new();
    }

    let mut grouped: Vec<(String, f64)> = Vec::new();
    for (token, &ts) in result.tokens.iter().zip(result.timestamps.iter()) {
        if token.is_empty() {
            continue;
        }
        let start = chunk_start_secs + f64::from(ts);
        if grouped.is_empty() {
            grouped.push((token.clone(), start));
            continue;
        }

        if token.starts_with(char::is_whitespace) {
            let word = token.trim_start().to_string();
            if word.is_empty() {
                continue;
            }
            grouped.push((word, start));
        } else {
            grouped.last_mut().unwrap().0.push_str(token);
        }
    }

    if grouped.is_empty() {
        return Vec::new();
    }

    let mut words = Vec::with_capacity(grouped.len());
    for i in 0..grouped.len() {
        let (ref word, start) = grouped[i];
        let end = grouped
            .iter()
            .skip(i + 1)
            .find(|(_, next_start)| *next_start > start)
            .map(|(_, next_start)| *next_start)
            .unwrap_or(start + 0.08);
        words.push(WordTiming {
            word: word.clone(),
            start,
            end,
        });
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(tokens: &[&str], timestamps: &[f32]) -> TimestampedResult {
        TimestampedResult {
            text: tokens.join(""),
            tokens: tokens.iter().map(|s| (*s).to_string()).collect(),
            timestamps: timestamps.to_vec(),
            detected_language: None,
        }
    }

    #[test]
    fn words_from_parakeet_groups_space_prefixed_tokens() {
        let r = result(&["Hello", " world"], &[0.0, 0.16]);
        let words = words_from_parakeet(&r, 0.0);
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].word, "Hello");
        assert_eq!(words[1].word, "world");
        assert!((words[0].start - 0.0).abs() < 1e-9);
        assert!((words[1].start - f64::from(0.16f32)).abs() < 1e-9);
    }

    #[test]
    fn words_from_parakeet_shared_frame_uses_plus_0_08() {
        let r = result(&["Hi"], &[1.0]);
        let words = words_from_parakeet(&r, 0.0);
        assert_eq!(words.len(), 1);
        assert!((words[0].end - (words[0].start + 0.08)).abs() < 1e-9);
    }

    #[test]
    fn words_from_parakeet_punctuation_attaches_before_ends() {
        let r = result(&["Hello", ","], &[0.0, 0.0]);
        let words = words_from_parakeet(&r, 0.0);
        assert_eq!(words.len(), 1);
        assert_eq!(words[0].word, "Hello,");
        assert!((words[0].end - 0.08).abs() < 1e-9);
    }

    #[test]
    fn words_from_parakeet_applies_chunk_offset() {
        let r = result(&["Hi"], &[0.16]);
        let words = words_from_parakeet(&r, 10.0);
        assert_eq!(words.len(), 1);
        let expected_start = 10.0 + f64::from(0.16f32);
        assert!((words[0].start - expected_start).abs() < 1e-9);
        assert!((words[0].end - (expected_start + 0.08)).abs() < 1e-9);
    }

    #[test]
    fn words_from_parakeet_len_mismatch_returns_empty() {
        let r = result(&["a", "b"], &[0.0]);
        let words = words_from_parakeet(&r, 0.0);
        assert!(words.is_empty());
    }
}

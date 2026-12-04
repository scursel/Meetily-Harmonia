# WhisperX-inspired timing & speaker assignment

**Status:** draft v3 — v2 rewritten after 2nd adversarial review (`ship-with-fixes`); awaiting approval before implementation  
**Date:** 2026-12-04  
**Audits:** v1 → rewrite-scope; v2 → ship-with-fixes (this v3 applies that patch list)

## Intent

Improve Meetily **batch** import/retranscription speaker gaps and Parakeet word annotations by adopting a few WhisperX *ideas*, without WhisperX, wav2vec2, or changing the live recording path’s `transcribe_audio -> String` contract.

## Why

- Parakeet already returns `TimestampedResult { text, tokens, timestamps }` and `ParakeetEngine::transcribe_audio` discards everything except `text`.
- Batch speakers that reach SQLite come from the `Option<String>` on each piece after `split_by_speaker_turns` in `import.rs` / `retranscription.rs`, then `create_transcript_segments` — **not** from `apply_speakers` (production-dead).
- The UI reads SQLite via `api_get_meeting_transcripts` → `MeetingTranscript`, not `transcripts.json`.

## Goals (v1)

1. **Boundary-capped fill for unlabeled ASR pieces only** — after `split_segment_at_silence`, when a piece still has `speaker: None` and a diarization turn’s boundary gap is ≤ `MAX_FILL_GAP_SECS` (2.0), assign that nearest-boundary speaker. Never change `split_by_speaker_turns` internals; never replace an existing `Some(speaker)`.
2. **Surface Parakeet frame timestamps as optional word annotations** — new engine method; import/retranscription call it; words do **not** override the piece speaker; no per-word speaker labels in v1.
3. **Persist words on the real read path** — nullable SQLite column + DTOs the API already uses (`MeetingTranscript` from both paginated and `get_meeting` mappers); also write them into `transcripts.json` for folder dumps. Virtualized UI rows need not display words in v1.
4. Keep privacy stack: no WhisperX / pyannote HF / PyTorch.

## Non-goals / anti-goals

- Integrating WhisperX or adding wav2vec2 forced alignment.
- Claiming Parakeet times are WhisperX-quality word alignment (they are **80 ms encoder-frame** indices: `0.01 * 8 * t`).
- Second VAD merge in front of speaker split (batch redemption is already 2000 ms).
- Midpoint-to-midpoint fill; unbounded fill; fill inside `assign_speaker` / `split_by_speaker_turns`.
- Filling the pre-split VAD window and cloning that label onto silence-split children (would violate the 2.0 s cap on later chunks).
- Word-duration majority or `assign_word_speakers` overriding / annotating in v1.
- Live word-highlight UI / carrying `words` through `TranscriptSegmentData` / `convertTranscriptsToSegments` in v1.
- `nemo-speech` min/max speaker knobs (out of this plan).
- Changing `recording_saver.rs` writers in v1.
- Making whisper.cpp emit words in v1 (`words` stays absent).

## Constraints

- `assign_speaker(seg_start, seg_end, turns) -> Option<String>` arity **unchanged**.
- `ParakeetEngine::transcribe_audio(...) -> Result<String>` **unchanged** (live worker, commands, provider).
- `transcribe_audio` and `transcribe_audio_timestamped` **must** share one private helper for language pinning; the `String` method returns `result.text` only.
- Unload Parakeet before diarization / 8 GB VRAM order unchanged.
- `SELECT *` + `FromRow` on `Transcript`: any new column and the Rust struct must land together.
- `TranscriptSegment.words` and `MeetingTranscript.words` require `#[serde(default)]` + `skip_serializing_if = "Option::is_none"` so `api_save_transcript` still accepts live JSON that omits `words`.
- Migration filename lexicographically after `20251229000000_add_gemini_api_key.sql`.
- Commits only when the user asks.

## Approaches

| Approach | Decision |
|----------|----------|
| A. WhisperX sidecar | Reject |
| B. wav2vec2 aligner | Reject for now |
| C. Original plan (midpoint fill + pre-diarization merge + majority + JSON SoT) | Reject — audit rewrite-scope |
| D. Boundary-capped unlabeled fill + Parakeet words as annotations on SQLite path | **Pick** (v3 tightens call site + persistence seams) |

## Design (picked: D)

### Phase 1 — Unlabeled speaker fill (post silence-split)

**Facts about today’s split** (`diarization/mod.rs`):

- Overlap → piece with that speaker; adjacent same speaker merged.
- Interior no-overlap gap → **extends previous piece** (not an unlabeled segment; **not** a fill input).
- Leading uncovered audio inside a VAD window with later turns → **dropped** (never transcribed).
- Entire VAD window with zero turn overlap → `speaker_pieces` empty → import transcribes the whole chunk with `speaker: None`. This is the **real** production `None` shape (often up to ~25 s), not a 1 s edge fragment.

**Gap metric:**

- Ignore turns that overlap `[start_s, end_s]`.
- If the segment is entirely after a turn: `gap = max(0, start_s - turn.end)`.
- If entirely before a turn: `gap = max(0, turn.start - end_s)`.
- Fill when `gap <= max_gap_s` (so **gap 0 fills**).
- Tie-break: smallest gap, then ascending speaker id string. Do **not** copy `assign_speaker`’s `BTreeMap` + `max_by` last-key behaviour.

**v1 fill behaviour:**

- Add `fill_speaker_by_boundary(start_s, end_s, turns, max_gap_s) -> Option<String>` in `alignment.rs`.
- Run it only on each **final ASR piece after** `split_segment_at_silence`, and only when that piece’s speaker is still `None`.
- Do **not** fill the pre-split VAD/window piece and then clone the label onto children.
- **Do not** resurrect dropped leading prefixes inside `split_by_speaker_turns` in v1.
- Leave `apply_speakers` alone; it is not the batch production path.

### Phase 2 — Parakeet word annotations

- Add `transcribe_audio_timestamped(...) -> Result<TimestampedResult>` sharing the private language-pinning helper with `transcribe_audio`.
- Import/retranscription Parakeet branch calls the timestamped API; whisper branch unchanged (`words: None`).
- Batch results flow through `PieceTranscript { text, start_ms, end_ms, speaker, words }` in `common.rs` — **not** the old 4-tuple — into `create_transcript_segments`.
- `words_from_parakeet(result, chunk_start_secs) -> Vec<WordTiming>`:
  1. Zip `tokens` with `timestamps` by index; if lengths differ, return empty / fail the helper with a logged error (define in code: prefer empty `Vec` + warn so ASR text still saves).
  2. First token always starts a word; a later token with a leading space starts a new word; a token with no leading space attaches to the previous word (punctuation included).
  3. Attach punctuation **before** computing ends.
  4. Absolute `start = chunk_start_secs + timestamp`; end = next word’s strictly later start, else `start + 0.08`.
  5. Do **not** require joined `word` fields to equal `text` (`DECODE_SPACE_RE` rewrites display text).
- `WordTiming` in v1 is `{ word, start, end }` only (no `speaker` field until a future UI needs it).
- **No** `assign_word_speakers` in v1.
- Segment `speaker` remains the pre-ASR piece label for **both** Parakeet and whisper.

### Phase 3 — Persistence on the real read path

Carry `words` through:

1. sqlx migration after `20251229000000`, e.g. `20261203160000_add_transcript_words.sql`: `ALTER TABLE transcripts ADD COLUMN words TEXT;`
2. `database::models::Transcript` (`Option<String>` JSON text)
3. `INSERT` sites: `import.rs`, `retranscription.rs`, `database/repositories/transcript.rs` (`save_transcript`)
4. `api::MeetingTranscript` + mappers in `api_get_meeting_transcripts` **and** `database/repositories/meeting.rs` `get_meeting`
5. `api::TranscriptSegment` + `write_transcripts_json` (hand-built JSON must include `words` when `Some`)
6. `frontend/src/types/index.ts` optional `words` on paginated `Transcript` — enough for typecheck; `TranscriptSegmentData` intentionally omits words in v1

Out of scope: `recording_saver.rs` second writer.

### Deferred

- VAD merge of same-speaker fragments **after** speaker split, inserting silence samples so `samples.len() == duration_s * 16000`.
- Resurrecting dropped leading uncovered prefixes via fill-inside-split.
- Live UI word highlight / karaoke / `convertTranscriptsToSegments` words.
- whisper.cpp word timings; per-word `speaker`; `assign_word_speakers`.
- `nemo-speech` min/max speakers.
- Cap on unlabeled window duration when filling a whole empty-split VAD chunk (product follow-up if 25 s mislabels hurt).

## Success criteria

- Final ASR piece with nearest turn boundary gap **>** 2.0 s → `speaker` stays `None`.
- Final ASR piece with gap **≤** 2.0 s (including 0) → boundary-nearest speaker; existing `Some` speaker unchanged.
- Interior non-overlap inside `split_by_speaker_turns` still extends the previous speaker (not a fill input).
- Empty-split VAD window (~10 s example) with nearest turn 1.5 s before start → filled; a later window whose own start is >2.0 s from any boundary stays `None`.
- `assign_speaker` signature and existing split tests still pass.
- Parakeet import/retranscription: `words` present on the **API payload** from `api_get_meeting_transcripts` / `get_meeting`, monotonic starts at 80 ms quanta, each word start/end inside parent segment span (allowing +0.08 on last).
- Whisper import: `words` null/absent; segment speakers from split/fill rules above.
- `transcribe_audio` still returns `String`; live worker / `parakeet_transcribe_audio` / `api_save_transcript` still work when JSON omits `words`.
- No new Python runtime.

## Adversarial audit history

- **v1 plan audit (Grok 4.7):** rewrite-scope — dead `apply_speakers`, midpoint test bug, merge timebase, majority override, JSON SoT, provider vs import API.
- **v2 plan audit (Grok 4.7):** ship-with-fixes — fill after silence-split; gap 0; `PieceTranscript`; serde default; `meeting.rs` mapper; test filter names; cut `assign_word_speakers`; shared pinning helper; migration id order.

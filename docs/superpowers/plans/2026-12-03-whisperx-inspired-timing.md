# WhisperX-inspired timing & speaker assignment Implementation Plan (v3)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Cap-fill unlabeled batch speakers by turn boundary distance after silence-split, and persist Parakeet 80 ms token timings as optional word annotations on the SQLite/API path — without WhisperX and without changing live `transcribe_audio -> String`.

**Architecture:** Keep `split_by_speaker_turns` + `assign_speaker` as today. Add `fill_speaker_by_boundary` only on final ASR pieces with `speaker: None` after `split_segment_at_silence`. Add `ParakeetEngine::transcribe_audio_timestamped` sharing a private language-pinning helper. Carry results via `PieceTranscript` (replacing the 4-tuple). Store JSON in `transcripts.words` and surface on `MeetingTranscript` (paginated + `get_meeting`). No per-word speakers in v1.

**Tech Stack:** Rust Tauri (`meetily` crate), sqlx migrations, existing Parakeet ONNX / Silero / nemo-speech, TypeScript transcript types.

**Spec:** `docs/superpowers/specs/2026-12-03-whisperx-inspired-timing-design.md` (v3)

## Global Constraints

- Do not add WhisperX, wav2vec2, PyTorch, or pyannote HF flows.
- Do not change `assign_speaker` arity; do not pass fill into `split_by_speaker_turns`.
- Do not change `ParakeetEngine::transcribe_audio(...) -> Result<String>`.
- Do not merge VAD segments before diarization in this plan (deferred).
- Do not add `assign_word_speakers` or word `speaker` fields in v1.
- Do not fill pre-split windows and clone labels onto silence-split children.
- `recording_saver.rs` out of scope.
- Commits only when the user asks.

## Review Focus

- Cap: gap 2.01 s stays `None`; gap 0 and 1.9 s fill; `Some` speaker untouched.
- Fill runs only after `split_segment_at_silence` on that piece’s own times.
- Boundary metric beats closer midpoint; tie-break ascending speaker id.
- Interior non-overlap in split still extends previous speaker (not fill input).
- Empty-split whole VAD window within 2.0 s of a boundary fills; far window stays `None`.
- Equal Parakeet frame times → non-zero word ends (`+0.08` or next later start).
- `api_get_meeting_transcripts` and `get_meeting` return `words` for Parakeet batch rows; whisper null.
- `api_save_transcript` accepts payloads that omit `words` (`#[serde(default)]`).
- Live path still compiles against `transcribe_audio -> String`.
- `cargo test … fill_speaker_by_boundary` / `words_from_parakeet` report **non-zero** tests.

---

## File map

| File | Role |
|------|------|
| `frontend/src-tauri/src/diarization/alignment.rs` | `fill_speaker_by_boundary` |
| `frontend/src-tauri/src/audio/import.rs` | Fill after silence-split; timestamped Parakeet; `PieceTranscript`; INSERT words; update struct literals/tests |
| `frontend/src-tauri/src/audio/retranscription.rs` | Same |
| `frontend/src-tauri/src/parakeet_engine/parakeet_engine.rs` | Shared pinning helper; `transcribe_audio_timestamped` |
| `frontend/src-tauri/src/audio/word_timing.rs` | Token→word grouping + absolute offset |
| `frontend/src-tauri/src/audio/common.rs` | `PieceTranscript`; `create_transcript_segments`; `write_transcripts_json` |
| `frontend/src-tauri/src/api/api.rs` | `WordTiming`, `TranscriptSegment.words`, `MeetingTranscript.words` (+ serde defaults) |
| `frontend/src-tauri/src/database/models.rs` | `Transcript.words: Option<String>` |
| `frontend/src-tauri/src/database/repositories/transcript.rs` | `save_transcript` INSERT/SELECT |
| `frontend/src-tauri/src/database/repositories/meeting.rs` | `get_meeting` `MeetingTranscript` literal includes `words` |
| `frontend/src-tauri/migrations/20261203160000_add_transcript_words.sql` | nullable `words TEXT` |
| `frontend/src/types/index.ts` | Optional `words` on paginated `Transcript` only |

---

### Task 1: `fill_speaker_by_boundary`

**Files:**
- Modify: `frontend/src-tauri/src/diarization/alignment.rs`
- Modify: `frontend/src-tauri/src/diarization/mod.rs` (re-export only if useful)
- Modify: `frontend/src-tauri/src/audio/import.rs`
- Modify: `frontend/src-tauri/src/audio/retranscription.rs`
- Test: unit tests in `alignment.rs` (names must match the cargo filter below)

**Interfaces:**
- Consumes: existing `SpeakerTurn`, existing `assign_speaker(start, end, turns)` unchanged
- Produces:
  - `pub const MAX_FILL_GAP_SECS: f64 = 2.0;`
  - `pub fn fill_speaker_by_boundary(start_s: f64, end_s: f64, turns: &[SpeakerTurn], max_gap_s: f64) -> Option<String>`
  - Gap rules per spec (ignore overlapping turns; `max(0, …)`; fill when `gap <= max_gap_s`; tie: smallest gap then ascending speaker id)
  - Wire site: **after** `split_segment_at_silence`, for each final `(SpeechSegment, Option<String>)`, if speaker is `None`, assign `fill_speaker_by_boundary(piece.start_ms/1000, piece.end_ms/1000, &turns, MAX_FILL_GAP_SECS)`

- [ ] **Step 1: Write failing tests** (names contain `fill_speaker_by_boundary`)

```rust
#[test]
fn fill_speaker_by_boundary_within_cap() {
    // turn ends at 10; segment [11.5, 12.5] → gap 1.5 ≤ 2.0 → Some("speaker_1")
}

#[test]
fn fill_speaker_by_boundary_over_cap() {
    // turn ends at 10; segment [12.5, 13.0] → gap 2.5 → None
}

#[test]
fn fill_speaker_by_boundary_zero_gap_fills() {
    // turn ends at 10; segment [10.0, 11.0] → gap 0 → Some("speaker_1")
}

#[test]
fn fill_speaker_by_boundary_beats_midpoint() {
    // long [0, 20], short [30, 31]; uncovered [20.5, 21.0] → speaker of [0,20]
}

#[test]
fn fill_speaker_by_boundary_empty_split_window_shape() {
    // Documented production None shape: treat as one window [0, 10] with turn ending at -1.5s
    // relative → gap 1.5 → Some; second window starting 16s after nearest boundary → None
}
```

Also keep existing `assign_speaker` 3-arg tests green (no signature change).

- [ ] **Step 2: Run — expect FAIL with non-zero matched tests**

```bash
cargo test -p meetily --manifest-path frontend/src-tauri/Cargo.toml fill_speaker_by_boundary -- --nocapture
```

If the run reports `0 tests`, the step **fails** — rename tests before continuing.

- [ ] **Step 3: Implement helper + wire import/retranscription after silence-split for `None` only**

Do not call fill when speaker is `Some`. Do not modify `split_by_speaker_turns`. Do not fill pre-split pieces.

- [ ] **Step 4: Run — expect PASS** (filter non-zero + existing `split_by_speaker_turns` / `assign_speaker` tests)

- [ ] **Step 5: Commit only if user requested**

---

### Task 2: Word timing helpers from Parakeet tokens

**Files:**
- Create: `frontend/src-tauri/src/audio/word_timing.rs`
- Modify: `frontend/src-tauri/src/audio/mod.rs` (mod declare)
- Modify: `frontend/src-tauri/src/api/api.rs` or keep `WordTiming` in `word_timing.rs` and re-export for API serde
- Test: `word_timing.rs`

**Interfaces:**
- Consumes: `crate::parakeet_engine::TimestampedResult`
- Produces:
  - `pub struct WordTiming { pub word: String, pub start: f64, pub end: f64 }` — **no** `speaker` in v1
  - `pub fn words_from_parakeet(result: &TimestampedResult, chunk_start_secs: f64) -> Vec<WordTiming>`
  - Algorithm order (required):
    1. If `tokens.len() != timestamps.len()`, log warn and return `vec![]`
    2. Zip by index; first token starts a word; leading-space token starts a new word; otherwise append to current word (punctuation included)
    3. Finish grouping, **then** set ends: next word’s strictly later start, else `start + 0.08`
    4. Add `chunk_start_secs` to every start/end

- [ ] **Step 1: Write failing tests** (names contain `words_from_parakeet`)

```rust
#[test]
fn words_from_parakeet_groups_space_prefixed_tokens() { /* ... */ }

#[test]
fn words_from_parakeet_shared_frame_uses_plus_0_08() { /* same t → end = start + 0.08 */ }

#[test]
fn words_from_parakeet_punctuation_attaches_before_ends() { /* ... */ }

#[test]
fn words_from_parakeet_applies_chunk_offset() { /* chunk_start_secs = 10.0 */ }

#[test]
fn words_from_parakeet_len_mismatch_returns_empty() { /* ... */ }
```

- [ ] **Step 2: Run — expect FAIL with non-zero matched tests**

```bash
cargo test -p meetily --manifest-path frontend/src-tauri/Cargo.toml words_from_parakeet -- --nocapture
```

- [ ] **Step 3: Implement**

- [ ] **Step 4: Run — expect PASS**

- [ ] **Step 5: Commit only if user requested**

---

### Task 3: `PieceTranscript` + timestamped Parakeet batch path

**Files:**
- Modify: `frontend/src-tauri/src/parakeet_engine/parakeet_engine.rs`
- Modify: `frontend/src-tauri/src/audio/common.rs`
- Modify: `frontend/src-tauri/src/audio/import.rs`
- Modify: `frontend/src-tauri/src/audio/retranscription.rs`
- Modify: tests in `import.rs` / `retranscription.rs` that call `create_transcript_segments`

**Interfaces:**
- Consumes: Task 2 `words_from_parakeet`
- Produces:
  - Private shared pinning+transcribe helper used by both public methods
  - `pub async fn transcribe_audio_timestamped(&self, audio_data: Vec<f32>, language: Option<String>) -> Result<TimestampedResult>`
  - `transcribe_audio` calls the helper and returns `Ok(result.text)`
  - `pub(crate) struct PieceTranscript { text: String, start_ms: f64, end_ms: f64, speaker: Option<String>, words: Option<Vec<WordTiming>> }`
  - `create_transcript_segments(pieces: &[PieceTranscript]) -> Vec<TranscriptSegment>` copies `words` through
  - Batch Parakeet loop builds `PieceTranscript` with words; whisper sets `words: None`
  - Piece `speaker` is never changed by words

- [ ] **Step 1: Write failing test**

```rust
#[test]
fn piece_transcript_keeps_speaker_when_words_present() {
    // speaker Some("speaker_1"), words Some([...]) → create_transcript_segments keeps speaker_1
}
```

- [ ] **Step 2: Implement helper, timestamped API, `PieceTranscript`, switch both batch loops**

```bash
cargo check -p meetily --manifest-path frontend/src-tauri/Cargo.toml
```

- [ ] **Step 3: Run unit tests for words + create_transcript_segments — expect PASS**

- [ ] **Step 4: Commit only if user requested**

---

### Task 4: SQLite + API + frontend types for `words`

**Files:**
- Create: `frontend/src-tauri/migrations/20261203160000_add_transcript_words.sql`
- Modify: `frontend/src-tauri/src/database/models.rs`
- Modify: `frontend/src-tauri/src/database/repositories/transcript.rs`
- Modify: `frontend/src-tauri/src/database/repositories/meeting.rs` (`get_meeting` literal)
- Modify: `frontend/src-tauri/src/audio/import.rs` (INSERT + `test_write_transcripts_json`)
- Modify: `frontend/src-tauri/src/audio/retranscription.rs` (INSERT)
- Modify: `frontend/src-tauri/src/api/api.rs` (`MeetingTranscript.words`, `TranscriptSegment.words`, `api_get_meeting_transcripts` mapper)
- Modify: `frontend/src-tauri/src/audio/common.rs` (`write_transcripts_json`)
- Modify: `frontend/src/types/index.ts` (optional `words` on paginated `Transcript`)

**Interfaces:**
- Migration: `ALTER TABLE transcripts ADD COLUMN words TEXT;`
- DB model: `words: Option<String>` (JSON text)
- API: `words: Option<Vec<WordTiming>>` with `#[serde(default)]` and `skip_serializing_if = "Option::is_none"` on both `MeetingTranscript` and `TranscriptSegment`
- Deserialize JSON at API boundary; old rows `NULL` → `None`
- `TranscriptSegmentData` / `convertTranscriptsToSegments` intentionally **do not** carry words in v1
- Success criterion is the **API payload**, not the virtualized row

- [ ] **Step 1: Write migration `20261203160000_add_transcript_words.sql`**

- [ ] **Step 2: Update model + migration together; update all INSERT sites; update both `MeetingTranscript` builders (`api.rs` paginated + `meeting.rs` `get_meeting`)**

- [ ] **Step 3: Update `write_transcripts_json` + `test_write_transcripts_json` to assert `words` when `Some`; update `create_transcript_segments` tests for `PieceTranscript`**

- [ ] **Step 4: TS optional field; typecheck existing frontend transcript constructors**

- [ ] **Step 5: Run**

```bash
cargo test -p meetily --manifest-path frontend/src-tauri/Cargo.toml -- --nocapture
```

- [ ] **Step 6: Commit only if user requested**

---

### Task 5: Verification

**Files:** none new

- [ ] **Step 1: Targeted Rust tests — each filter must match ≥1 test**

```bash
cargo test -p meetily --manifest-path frontend/src-tauri/Cargo.toml fill_speaker_by_boundary -- --nocapture
cargo test -p meetily --manifest-path frontend/src-tauri/Cargo.toml words_from_parakeet -- --nocapture
cargo test -p meetily --manifest-path frontend/src-tauri/Cargo.toml split_by_speaker_turns -- --nocapture
cargo test -p meetily --manifest-path frontend/src-tauri/Cargo.toml assign_speaker -- --nocapture
cargo test -p meetily --manifest-path frontend/src-tauri/Cargo.toml piece_transcript_keeps_speaker -- --nocapture
```

Fail the step if any filter reports `0 tests`.

- [ ] **Step 2: `cargo check -p meetily --manifest-path frontend/src-tauri/Cargo.toml`**

- [ ] **Step 3: Manual smoke optional** — Parakeet import; confirm API/`get_meeting` JSON has `words`; far unlabeled island stays `speaker: null`

- [ ] **Step 4: Confirm deferred list in the spec is unchanged**

---

## Cut from v1 (intentionally absent)

- Pre-diarization VAD merge / `vad_merge.rs`
- Changing `assign_speaker` / `apply_speakers` as the batch path
- Word majority override / `assign_word_speakers` / word `speaker` field
- Standalone frontend task without API DTO
- `nemo-speech` min/max spike
- `recording_saver.rs` words support
- `TranscriptSegmentData` word plumbing

## Self-review

- Spec v3 goals 1–4 → Tasks 1, 2–3, 4.
- 2nd-audit patches 1–12 reflected (fill after silence-split; gap 0; empty-split shape; `PieceTranscript`; serde default; `meeting.rs`; test names + non-zero gate; no word speakers; shared pinning; migration id; JSON/test updates).
- Package name pinned: `meetily`.

# Pitch 01: Trustworthy Timing

> **Status (2026-11-30):** A, B, D, E and the unit-test parts of F have shipped. Still open:
> the guided calibration *modal* (C. Today `=` taps with the metronome and the median of 8
> taps is used, with ±1/±10ms nudges), and the virtual-MIDI "robot drummer" harness (F).
> One deviation from the spec: user hits store only the corrected tick, not `raw_tick`.
> Add `raw_tick` when the journal (02) needs it.

## Pitch

> **If you play it perfectly, Drum Break says "perfect." If it says you're 12ms late,
> you are.**

Drum Break's whole value proposition is honest feedback, but today the numbers come
with noise and unit bugs. Hits are stamped at the next frame (up to 16ms late). Latency
is converted with the wrong factor and calibrated in the wrong units. The grid and Gold
Mode score the same take differently. Extra hits are free. At fast tempos the "Correct"
window is only about 2–3 frames wide, so a perfect drummer can still miss Gold.

This pitch makes timing a measured, tested subsystem. Hits get sub-millisecond-honest
timestamps. There is one latency model in milliseconds with a guided calibration, one
scoring function used everywhere, one-to-one note matching that counts extras, and
explicit timing windows. It ends with an automated "robot drummer" test that proves it.

**Appetite:** 1–2 weeks. **Unlocks:** every other pitch. **Related issues:** #10, #18,
#19, #21, #22, #23, #25.

## Problem details (from the audit)

| # | Problem | Where |
|---|---|---|
| 1 | MIDI hits are timestamped at frame time. `processing_delay` is hard-coded to 0. | `midi_input_handler.rs::process` |
| 2 | `clock.time()` read from the main thread advances in audio-buffer steps. | `audio.rs::current_clock_tick` |
| 3 | Latency is converted seconds → quarter notes, but the grid is 8th-note ticks. | `egui_ui.rs::get_audio_latency_in_beats` |
| 4 | Calibration returns ticks and saves them as seconds. The sign is unclear. | `audio.rs::track_for_calibration`, `game.rs` |
| 5 | Grid scoring applies latency. Loop summary (Gold, metrics) doesn't. | `egui_ui.rs::draw_note_successes` vs `game.rs::process_system_events` |
| 6 | Extra hits are ignored. One hit can satisfy two notes (#21). | `score.rs::compute_loop_performance_for_voice` |
| 7 | Windows are implicit tempo-relative ticks. The dev-tools margins are unused. | `score.rs` consts, `GameState` |

## Solution

### A. Honest hit timestamps

1. In the midir callback, record `arrived_at: web_time::Instant::now()` on each
   `MidiInputDataRaw`. That timestamp is taken on the OS MIDI thread within a fraction
   of a millisecond of arrival.
2. Add a **`ClockEstimator`** (new `src/timebase.rs`) that maps `Instant → clock tick`:
   - Each frame, sample `(Instant::now(), audio.clock.time())`.
   - Maintain `anchor_instant` and `anchor_tick`, plus `ticks_per_sec = bpm × 2 / 60`.
     Re-anchor when the clock's reported tick changes (it moves in buffer steps) or when
     BPM, pause, or resume changes.
   - `tick_at(instant) = anchor_tick + (instant − anchor_instant) × ticks_per_sec`
   - Optionally smooth the anchor with a small exponential filter to reject buffer-step
     jitter.
3. `Events::UserHit` carries `at: Instant` instead of `processing_delay`.
   `Audio::track_user_hit` stores `clock_tick = estimator.tick_at(at)`.
4. Keyboard input: use frame start minus half a frame (the expected value) as `at`, and
   label it "low precision" in the journal (pitch 02).

### B. One latency model, in milliseconds

Define a single quantity:

> `output_latency_ms` (≥ 0): the time from a sample's scheduled clock time until the
> player hears it (OS buffer, DAC, Bluetooth).

This assumes the player is playing to what they hear (the app's audio or click). Then:

- `corrected_hit_tick = raw_hit_tick − ms_to_ticks(output_latency_ms, bpm)`
- The playhead is drawn at `clock_tick − ms_to_ticks(output_latency_ms)`, showing what
  is being *heard*.
- The input-latency side (MIDI module processing, usually 2–5ms) is folded into the same
  number by calibration. Keep a separate `input_latency_ms` field reserved, default 0.

Implementation:
- `timebase.rs`: `fn ms_to_ticks(ms, bpm) -> f64` and `fn ticks_to_ms(ticks, bpm) -> f64`,
  using `TICKS_PER_QUARTER_NOTE`. Delete `UIState::get_audio_latency_in_beats`.
- **Correct at write time.** Store corrected ticks in `UserHit` (plus `raw_tick` for the
  journal), so no downstream consumer can forget to apply latency. This removes problem
  5 by construction.
- `AppConfig` v2: `{ version: 2, output_latency_ms: f64, timing_window: ... }`. On
  loading a v1 config (`audio_latency_seconds`), drop the value, set
  `needs_calibration = true`, and show a one-time banner: "Timing engine updated, please
  recalibrate (30s)".

### C. Guided calibration

Replace "tap `=`" with a calibration screen (a modal egui window):
1. Plays a click every quarter note at 100 BPM for 16 clicks. No groove.
2. The player hits **any pad** along with what they hear.
3. Compute each hit's offset to the nearest click in ms and drop the first 4 and any
   outliers (more than 2.5 × MAD). `output_latency_ms = median(offsets)`.
4. Show the result: "Latency: 38ms · consistency ±6ms". If the spread is above 25ms,
   suggest "try wired headphones" or a retry.
5. Fine-tune slider (±1ms per step, ±5ms with Shift) with live preview against the grid.
   This addresses the TODO.md complaint that `]` is too slow and `Shift+]` too far.

### D. One scoring function with one-to-one matching

New API in `score.rs` (keep the old functions as thin wrappers until callers migrate):

```rust
pub struct TimingWindows { pub correct: Window, pub close: Window } // see E
pub enum Judgement { Correct, Early, Late, Miss, Pending }
pub struct NoteResult { pub instrument: Instrument, pub target_tick: f64,
                        pub judgement: Judgement, pub offset_ms: Option<f64>,
                        pub hit_idx: Option<usize> }
pub struct TakeResult { pub notes: Vec<NoteResult>, pub extras: Vec<usize> /* hit idxs */ }

pub fn judge_take(hits: &[UserHit], voices: &Voices, loop_idx: usize,
                  beats_per_loop: usize, bpm: f64, windows: &TimingWindows,
                  now_tick: Option<f64> /* None = loop complete */) -> TakeResult
```

Matching, per instrument:
1. Candidate pairs are `(hit, note)` with `|offset| ≤ close window`, including the
   wrap-around (an early hit for beat 0 of loop n+1 belongs to loop n+1).
2. Sort the candidates by `|offset|` ascending and greedily assign while both sides are
   unassigned. This gives an optimal-enough one-to-one matching for drum densities.
3. Unmatched notes before `now_tick` (minus the close window) are `Miss`; later ones are
   `Pending`. Unmatched hits are `extras`.

Score (keep it simple and explainable):
`score = (correct + 0.5 × close) / (notes + extras)`. An "Ace" requires all notes
Correct and 0 extras, matching DESIGN.md.

The grid, the loop summary, Gold Mode, and the journal all call `judge_take`. Cache it:
recompute only when hits, voices, or the loop index change, or when `now_tick` crosses a
note. This also fixes the per-frame cost of re-scoring the whole session.

Rendering: extras are drawn as gray ✕ markers on their row.

### E. Explicit timing windows

```rust
pub enum Window { Ms(f64), FractionOfTick(f64) }
```
- Default: **absolute ms**, with Correct ±30ms and Close ±70ms, each clamped to at most
  40% of the minimum spacing between notes on that voice so adjacent notes can't overlap.
- Setting: "Strictness": Relaxed (±45/±100) · Standard (±30/±70) · Tight (±18/±45) ·
  Legacy (tick-relative 0.151/0.3).
- Dev Tools edit the live `TimingWindows`. This removes the unused `correct_margin` and
  `miss_margin` fields.

### F. Prove it: the robot drummer

- **Unit tests:** `judge_take` property tests. Perfect hits → all Correct, 0 extras.
  Shifting every hit by +d ms → mean offset = d at 60, 120, and 200 BPM. One extra hit →
  1 extra. Two hits near one note → 1 Correct and 1 extra (fixes #21).
- **Estimator tests:** feed a simulated clock that advances in 10.7ms steps plus random
  frame times. The estimator's error SD should be under 1ms.
- **End-to-end harness** (`cargo run --example robot_drummer`): opens a virtual MIDI
  output (macOS IAC / `midir::os::unix::VirtualOutput`), connects the app to it, and
  plays a loop's notes with known offsets. The app logs `TakeResult`s, and the harness
  asserts on them. This answers #25 and becomes the regression test for timing.

## Rabbit holes

- **Perfect clock sync across Kira and CoreMIDI timestamps.** Don't. Arrival `Instant`
  plus the estimator is good to about 1ms, which is well under human perception (~10ms).
- **Exact Bluetooth latency.** It varies over time. Recalibration and "use wired"
  guidance are enough.
- **Re-basing ticks to quarter notes (#19)** inside this pitch. Tempting, but it touches
  every loop file. Do it with format v2 in pitch 03, and use `TICKS_PER_QUARTER_NOTE`
  meanwhile.
- **Hungarian-algorithm matching.** Greedy matching on sorted |offset| is sufficient.

## No-gos

- No audio-input or acoustic support here.
- No UI redesign beyond the calibration modal, the extras markers, and the strictness
  setting.

## Success criteria

- The robot drummer playing perfectly scores 100% (Ace) at 60, 120, and 200 BPM, 20
  takes in a row.
- With a constant +15ms offset, the reported mean offset is 15 ± 1.5ms.
- The grid colors and Gold Mode never disagree (it's the same function).
- After calibration, a human on a quarter-note click shows hit-offset SD at least 30%
  lower than before (E1 in the assessment).

## Files touched (estimate)

`src/timebase.rs` (new), `src/audio.rs`, `src/score.rs`, `src/game.rs`,
`src/egui_ui.rs`, `src/events.rs`, `src/midi.rs`, `src/midi_input_handler.rs`,
`src/keyboard_input_handler.rs`, `src/config.rs`, `examples/robot_drummer.rs` (new).

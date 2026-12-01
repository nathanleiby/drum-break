# Pitch 04: Coach Mode (adaptive practice)

## Pitch

> **Sit down, press one pad, and Drum Break runs your practice: warm-up, the thing you're
> weakest at, then your repertoire, each pushed just past your edge.**

Gold Mode proved that adaptive difficulty is motivating (3 perfect takes → +2 BPM). But
it only ever goes up, it needs a perfect score, and it's the only mechanic. A good
teacher does more. They start you below tempo and climb. They back off when you fall
apart. They take the click away so you own the time. They isolate the limb that's
struggling. And they tell you what to work on tomorrow.

Coach Mode generalizes Gold Mode into a small set of **practice mechanics**, combined
into **routines**, driven by the journal (pitch 02) and fair scores (pitch 01).

**Appetite:** ~2 weeks. **Depends on:** 01 (required), 02 (for focus and plans), and 03
(nice to have, for drill variety). **Related issues:** #7, #13, #30, and DESIGN.md
"Drill types".

## Solution

### A. Takes: count-in, play, stop, review

Introduce an explicit **take** lifecycle on top of the infinite clock:

```mermaid
stateDiagram-v2
  [*] --> Idle
  Idle --> CountIn: Space / any pad x2
  CountIn --> Playing: after 1 bar of clicks
  Playing --> Playing: loop boundary → judge take, apply mechanic
  Playing --> Review: Space / step complete / 2 idle loops
  Review --> CountIn: any pad (next step)
  Review --> Idle: Esc
```

- Count-in: one bar of clicks (accent on beat 1). Hits during the count-in aren't scored.
- A stop (#7) resets the clock to 0, so each take starts on a clean loop.
- The Review card shows score, clean tempo, the tendency line from 02, and what changed:
  "+2 BPM", "back to 110", "metronome off next".
- **Pads as controls**, so you stay at the kit: hit the kick twice to start or continue.
  Holding a crash choke (or the pedal hi-hat ×3) stops. These are configurable.

### B. Mechanics (each a small, testable state machine)

```rust
trait Mechanic {
    fn on_take(&mut self, take: &TakeResult, ctx: &mut CoachCtx) -> Vec<CoachAction>;
}
enum CoachAction { SetBpm(f64), SetMetronome(MetronomeMode), SetPlayback(PlaybackMode),
                   Advance /* next step */, Message(String), Celebrate }
```

1. **Tempo ladder** (generalized Gold Mode):
   - Parameters: `start_pct = 0.8`, `target_bpm`, `up = +3 after 2 takes ≥ 0.9`,
     `down = −5 after 2 takes < 0.7`, `floor = start`.
   - The current Gold Mode is a preset: `start = current BPM, up = +2 after 3 aces, no
     down`.
   - It reaches the target, then holds for 3 clean takes and advances.
2. **Gap click** (E4 in the assessment): `MetronomeMode::Gap { on_bars: 3, off_bars: 1 }`,
   progressing to `1 on / 1 off` and then `1 on / 3 off` as scores hold. Scoring
   continues through the gaps. This trains the internal clock.
3. **Scaffold fade:** `PlaybackMode` steps through *full groove audio* → *only the
   instruments you're not playing* → *click only* → *nothing*. Optionally the grid's
   target notes fade too (E5, memorization).
4. **Focus limb:** from the journal, pick the instrument with the worst
   `miss_rate + |mean_ms|/30 + sd_ms/30`. Then:
   (a) hide the other rows and play them as audio while you play only that voice,
   (b) add one other voice back at a time,
   (c) play the full pattern.
5. **Endurance:** hold the target tempo for N minutes. The score is the fraction of takes
   that stay ≥ 0.85.

### C. Routines

A routine is a list of steps. Each step is `{ loop_id, mechanics[], exit_condition,
max_minutes }`, stored as JSON in `<data_dir>/routines/` with a few built-ins:

- **Daily 15** (default):
  1. Warm-up: an 8th-note hi-hat/kick/snare loop, tempo ladder from 70% to 100%, max 3
     minutes.
  2. Focus: the loop with the lowest recent clean-tempo/target ratio, using the focus
     limb mechanic, max 6 minutes.
  3. Repertoire: the last 2 loops practiced, tempo ladder plus gap click, max 6 minutes.
- **Speed builder:** one loop, tempo ladder only, until a new personal best.
- **Time keeper:** one loop, gap click progression plus scaffold fade.

The Coach panel replaces the left "Advanced" panel when active. It shows the current
step, progress through the routine, and a "skip step" control.

### D. Session wrap-up

At routine end (or on quit), show:
- Minutes practiced, new personal bests, and the biggest tendency change compared to
  last time.
- "Tomorrow: Focus on kick on 'Use Me' (dragging 14ms)." Store this as `next_focus` in
  the journal so it seeds the next Daily 15.
- Optional, for experiment E8: send the session JSONL to an LLM for a 5-line coaching
  note. It stays behind a flag and needs an explicit user-provided API key, since it's
  the only feature that would send data off-device.

### E. Feedback polish (cheap, high-delight)

- A success SFX on level-up or ace (the TODO in `game.rs`). Scheduled on the Kira clock
  at the next downbeat so it lands musically.
- A screen flash or border glow on ace. A "−5 BPM, regroup" message is shown neutrally,
  never as a failure sound.

## Rabbit holes

- **A general rule engine or DSL for routines.** Use plain structs and a handful of
  mechanics. Add new mechanics as code.
- **ML-based difficulty modeling.** Thresholds are enough to start. The journal will tell
  us whether they're right.
- **Generative drills.** That's the next pitch, once 03 exists. Coach Mode only *selects*
  loops.

## No-gos

- No streaks or guilt mechanics, no notifications, no social features.
- The freeform mode (today's behavior) remains the default for anyone who doesn't open
  Coach.

## Success criteria

- Daily 15 can be completed without touching the keyboard or mouse after launch (pads
  only).
- Over 2 weeks of dogfooding, the clean tempo on at least 2 target loops rises
  measurably in the journal, and sessions are as long as or longer than before.
- Every mechanic has unit tests that drive it with synthetic `TakeResult` sequences.

## Files touched (estimate)

`src/coach/{mod,mechanics,routine}.rs` (new), `src/game.rs` (take lifecycle, apply
`CoachAction`s; Gold Mode becomes a preset), `src/audio.rs` (count-in, metronome and
playback modes, per-instrument mute, SFX), `src/midi_input_handler.rs` (pad gestures),
`src/egui_ui.rs` (coach panel, review card, wrap-up), `src/events.rs`.

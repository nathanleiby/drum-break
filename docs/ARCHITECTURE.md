# Architecture

_Last updated: 2026-12-01, after Pitch 05 phase 1 (macroquad → eframe). This replaces
the outdated "System Design" section that used to be in DEVELOPMENT.md._

## Stack

| Concern | Choice | Notes |
|---|---|---|
| App shell / window / input | [eframe 0.38](https://github.com/emilk/egui/tree/main/crates/eframe) (glow) | Single-threaded. `DrumBreak::ui` runs once per frame and calls `request_repaint()` |
| UI | egui 0.38 + `egui_plot` | Via `eframe::egui` |
| Audio + master clock | [kira 0.9](https://tesselode.github.io/kira/) | Samples are scheduled on a Kira `Clock`; the clock is the app's source of truth for time |
| MIDI in | [midir 0.11](https://github.com/Boddlnagg/midir) | Callback thread writes into `Arc<Mutex<HashMap>>` |
| Config | `confy` | Persists `hit_offset_ms`, `strictness`, last loop/BPM, volumes |
| Content | `include_dir!` of `assets/loops/*.json` and `assets/sounds/*.wav` | Loops and samples are compiled into the binary |
| Web | `wasm-bindgen --target web` + `web/index.html` (`build-wasm.sh`) | eframe `WebRunner`, started from a click so audio may play. Output committed to `github_pages/` |

About 3k lines of app code in `src/`. Tests cover `score.rs`, `timebase.rs`, `voices.rs`,
`config.rs`, `midi.rs` and `midi_input_handler.rs`.

## Module map

```mermaid
graph TD
  main["main.rs<br/>eframe App (DrumBreak), frame loop, loop loading"]
  game["game.rs<br/>GameState, event processing,<br/>loop completion, Gold Mode, metrics"]
  events["events.rs<br/>Events enum"]
  kb["keyboard_input_handler.rs"]
  midiH["midi_input_handler.rs<br/>DeviceMapping → instrument"]
  midi["midi.rs<br/>midir connection (own thread),<br/>arrival-timestamped note-ons"]
  egui["egui_ui.rs<br/>UIState, panels, help"]
  sheet["sheet.rs<br/>central view: grid / staff,<br/>page / scrolling"]
  notation["notation.rs<br/>staff positions, voices,<br/>beaming and rests"]
  audio["audio.rs<br/>Kira clock, scheduling,<br/>user_hits (heard time), calibration"]
  timebase["timebase.rs<br/>ms⇄ticks, ClockEstimator"]
  score["score.rs<br/>judge_loop, Strictness"]
  voices["voices.rs<br/>Instrument, Voices, Loop (JSON)"]
  config["config.rs<br/>confy AppConfig"]

  main --> game & audio & egui & kb & midiH
  kb -->|Events| main
  midiH -->|Events| main
  midi --> midiH
  egui -->|Events| main
  game --> audio & score & config
  egui --> score & sheet
  sheet --> score & notation
  audio --> timebase
  score --> timebase & voices
```

The intended pattern is **input → `Events` → state mutation → render**. Input handlers
and the UI only *emit* `Events`. `game::process_user_events` is the single place that
mutates state in response to them.

## The frame

```mermaid
sequenceDiagram
  participant MQ as eframe frame (DrumBreak::ui)
  participant A as Audio (Kira clock)
  participant In as Keyboard / MIDI / UI buffer
  participant G as game.rs
  participant U as egui_ui

  MQ->>A: update_clock_estimate()
  MQ->>In: keyboard.process(input) / midi.process() / last frame's UI events
  In-->>MQ: Vec<Events> (UserHit carries an Instant)
  MQ->>G: update_windows (Strictness ms → ticks @ BPM)
  MQ->>G: process_loop_completion
  Note over G: when heard time passes (n+1)·L − miss:<br/>judge_loop(n) → metric file, Gold Mode
  MQ->>G: process_user_events(events)
  G->>A: track_user_hit(ins, at) / set_bpm / ...
  MQ->>A: schedule(voices)
  Note over A: schedule samples for (last_scheduled, now+2 ticks]
  MQ->>U: layout_ui(compute_ui_state(...)) → UI events for next frame
  Note over U: gets only the last ~6 loops of hits,<br/>judges current loop + recent history
  MQ->>MQ: ctx.request_repaint()
```

### Threads

```mermaid
graph LR
  subgraph main thread
    loop[eframe frame loop]
  end
  subgraph kira audio thread
    clock[Clock + mixer]
  end
  subgraph midir callback thread
    cb[MIDI callback:<br/>Instant::now, parse, filter note-ons]
  end
  cb -- "Mutex&lt;Vec&lt;MidiInputDataRaw&gt;&gt;" --> loop
  loop -- "play(sound @ ClockTime)" --> clock
  loop -- "clock.time() (polled each frame)" --> clock
```

## Data model

```mermaid
classDiagram
  class Loop {
    bpm: usize
    length_in_beats: usize  // in ticks (8ths)
    voices: VoicesFromJSON
  }
  class VoicesFromJSON {
    all 10 instruments, each optional: Vec~f64~
  }
  class Voices {
    data: Vec~Voice~  // one per ALL_INSTRUMENTS
    toggle_beat()
    get_instrument_beats()
  }
  class UserHit {
    instrument: Instrument
    clock_tick: f64  // absolute, HIT time (hit_offset-corrected)
  }
  class GameState {
    voices, loops, selected_loop_idx
    gold_mode, flags
    strictness, windows (derived)
    beats_per_loop, last_completed_loop
  }
  class Audio {
    clock, clock_estimator, bpm, beats_per_loop
    user_hits: Vec~UserHit~  // sorted by clock_tick
    hit_offset_ms
  }
  class LoopResult {
    notes: Vec~NoteResult~  // accuracy + offset per desired note
    hits: Vec~HitResult~   // matched accuracy, or None = extra
    score() is_ace() extras()
  }
  Loop --> VoicesFromJSON
  VoicesFromJSON ..> Voices : new_from_voices_old_model
  GameState --> Voices
  Audio --> UserHit
```

Loop JSON files also carry `id` (uuid) and `name`. serde ignores both today.

Notable properties:
- **The session is one infinite timeline.** `UserHit.clock_tick` is absolute. Loop *n*
  covers `[n·L − miss, (n+1)·L − miss)`, so early hits on beat 0 count toward the next loop.
- **Changing BPM mid-session** changes clock speed but not tick positions, so past hits
  stay aligned to the grid.
- **Changing loop length** (switching loops) reinterprets every past `clock_tick` against
  the new length.
- **Nothing about a session is persisted** except per-loop
  `{system_time_ms, loop_name, score, extras, bpm}` files in `./log/` (see Pitch 02).

## Time domains & latency

| Domain | Source | Used for |
|---|---|---|
| Raw Kira clock ticks | `audio.clock.time()` | Scheduling only. Advances in audio-buffer steps (~23ms measured on macOS) |
| Estimated clock ticks | `timebase::ClockEstimator::tick_at(instant)` | The playhead (`Audio::playhead_tick`), and placing hits. About 1.5ms jitter measured |
| Hit ticks | estimated − `ms_to_ticks(hit_offset_ms)` | `UserHit.clock_tick`, scoring, loop completion (`Audio::hit_clock_tick`) |
| Hit instants | `Instant::now()` in the midir callback (MIDI), or mid-frame (keyboard) | Input to the estimator |
| Wall clock | `web_time::SystemTime` | Metric file names |

**ClockEstimator.** Each frame it observes `(now, raw tick)`. It extrapolates from an
anchor at the known tempo, and re-anchors whenever the raw clock is *ahead* of the
prediction (the clock just stepped). Every 0.5s it pulls the estimate back by the
closest approach seen, if the raw clock never caught up (the audio clock running slightly
slow). Large discrepancies (over 100ms, e.g. a reset) re-sync immediately. Any constant
offset (such as Kira rendering one buffer ahead) is absorbed by hit-offset calibration.

**Latency.** Scheduled sounds play as the clock reaches them, so the playhead uses the
estimated clock directly. Output latency (a few ms) isn't modelled. `hit_offset_ms` is
how late the player's hits register relative to the sound they play along with (output
latency + MIDI input delay + playing habits). It shifts hits earlier when recorded and
only affects scoring. Calibration (`=`) records each tap's raw offset to the nearest
quarter note in ms and uses the median of the last 8 taps. The setting used to be called
`output_latency_ms` (read via a serde alias) and was also applied to the playhead, which
made a negative value move the playhead ahead of the audio. Pre-v0.0.18 configs stored
`audio_latency_seconds`. Because of the old unit bug, that shifted hits *later* by
`seconds/2`, so it is migrated to `hit_offset_ms = −seconds × 500`.

## Scoring

```mermaid
flowchart TD
  A["hits in loop n<br/>(loop_index_for_tick, lead = miss)"] --> B[per instrument: all hit×note pairs<br/>with abs offset ≤ miss]
  B --> C[sort by abs offset, greedily match<br/>each hit and note at most once]
  C --> D{per note}
  D -->|matched, ≤ correct| OK[Correct]
  D -->|matched, early| E[Early]
  D -->|matched, late| L[Late]
  D -->|unmatched, window passed| M[Miss]
  D -->|unmatched, not yet heard| U[Unknown]
  C --> X[unmatched hits = extras]
  OK & E & L & M & X --> S["score = (correct + 0.5·(early+late)) / (notes + extras)<br/>ace = all correct and 0 extras"]
```

- Windows come from `Strictness`, in ms: Relaxed ±50/±100, **Standard ±35/±75 (default)**,
  Tight ±20/±50, or tempo-relative (0.151/0.3 ticks, the old behavior). Miss is capped
  at 0.5 ticks.
- The grid, the Gold Mode panel, and loop completion all call `judge_loop`, so they agree.
- Notes are drawn as drum-notation heads (x cymbals, circled x open hi-hat, solid drums)
  in "ink" until judged, then colored by accuracy; a missed note fades and gets a red
  ring. On the grid, hits are ticks in a lane under each note: bold for this loop, fading
  for the last 3 (on a page). Extras are gray, with a small x on the note line. On the
  staff, this loop's hits are dots behind the note heads.

## The central view (`sheet.rs`)

Two notations, each on a page or scrolling (both persisted in `AppConfig`):

- **Grid** (`Sheet::grid`): a row per drum, in staff order (cymbals at the top, feet at the
  bottom, split by a divider). Only drums the groove uses or the player hit get a row
  unless "Show unused drums" is on.
- **Staff** (`Sheet::staff`): drum notation. `notation.rs` holds the rules: the drum key
  (`staff_step`), hands stemmed up and feet down (`voice`), and how each beat of a voice
  is written (`beat_figure`: rest, quarter, 8th rest + flagged 8th, or beamed).

Both draw through one `TimeAxis`, which maps ticks to x. On a **page** it folds time into
one loop with `grid_x`, and the playhead sweeps and wraps. **Scrolling**, it's linear
with the playhead fixed a quarter of the way in, so the next notes are always ahead of
it, across the loop seam too. Spacing is proportional to time in both notations.

`just ui_snapshots` renders the views headlessly (egui_kittest + wgpu, with a simulated
drummer's hits) to `target/ui-snapshots/*.png`.

## Audio scheduling

`Audio::schedule` runs each frame. If the clock has passed `last_scheduled_tick`, it
schedules every note in `(last_scheduled_tick, now + TICK_SCHEDULE_AHEAD]` (2 ticks) and
handles wrap-around at the loop boundary. Consequences:
- Notes already scheduled can't be cancelled, so toggling a note off can still play it
  once (issue #22).
- A note toggled *on* inside the scheduled window won't play this time around.
- The metronome is a fixed pattern `[0,2,…,14]` (quarter notes, assuming a 16-tick loop).

## Build & deploy

```mermaid
flowchart LR
  src[src + assets] -->|cargo build --release x86/arm| rel[release.sh → zip → gh release]
  src -->|build-wasm.sh: wasm32 + wasm-bindgen| dist[dist/] -->|release-wasm.sh| gp[github_pages/ committed] -->|push to main| pages[GitHub Pages]
  src -->|clippy, build, test| ci[GitHub Actions]
```

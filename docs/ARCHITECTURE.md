# Architecture

_Last audited: 2026-11-30 (v0.0.17). This replaces the outdated "System Design" section
that used to be in DEVELOPMENT.md._

## Stack

| Concern | Choice | Notes |
|---|---|---|
| Game loop / window / input | [macroquad 0.4](https://github.com/not-fl3/macroquad) | Single-threaded, `async fn main`, `next_frame().await` |
| UI | egui 0.28 + `egui_plot` | Rendered via **vendored** `egui_macroquad` / `egui_miniquad` (pinned `miniquad =0.4.5`) |
| Audio + master clock | [kira 0.9](https://tesselode.github.io/kira/) | Samples are scheduled on a Kira `Clock`; the clock is the app's source of truth for time |
| MIDI in | [midir 0.9](https://github.com/Boddlnagg/midir) | Callback thread writes into `Arc<Mutex<HashMap>>` |
| Config | `confy` | Persists only `audio_latency_seconds` |
| Content | `include_dir!` of `assets/loops/*.json` | Loops are compiled into the binary |
| Web | `wasm-bindgen` plus a sed-patched JS shim (`wasm-bindgen-macroquad.sh`) | Output committed to `github_pages/` |

About 3k lines of app code in `src/`. Tests cover `score.rs`, `voices.rs` and `midi.rs`.

## Module map

```mermaid
graph TD
  main["main.rs<br/>frame loop, loop loading"]
  game["game.rs<br/>GameState, event processing,<br/>Gold Mode, metric logging"]
  events["events.rs<br/>Events enum"]
  kb["keyboard_input_handler.rs"]
  midiH["midi_input_handler.rs<br/>device → instrument mapping"]
  midi["midi.rs<br/>midir connection (own thread)"]
  ui["ui.rs<br/>event buffer wrapper"]
  egui["egui_ui.rs<br/>UIState, panels, beat grid"]
  audio["audio.rs<br/>Kira clock, scheduling,<br/>user_hits, calibration"]
  score["score.rs<br/>accuracy + loop summaries"]
  voices["voices.rs<br/>Instrument, Voices, Loop (JSON)"]
  consts["consts.rs<br/>ALL_INSTRUMENTS, UserHit, TxMsg"]
  config["config.rs<br/>confy AppConfig"]

  main --> game & audio & ui & kb & midiH
  kb -->|Events| main
  midiH -->|Events| main
  midi --> midiH
  ui -->|Events| main
  ui --> egui
  game --> audio & score & voices & config
  audio -->|"TxMsg::StartingLoop (mpsc)"| game
  egui --> score
  score --> voices & consts
  audio --> voices & consts
```

The intended pattern is **input → `Events` → state mutation → render**. Input handlers
and the UI only *emit* `Events`. `game::process_user_events` is the single place that
mutates state in response to them.

## The frame

```mermaid
sequenceDiagram
  participant MQ as macroquad frame
  participant In as Keyboard / MIDI / UI buffer
  participant G as game.rs
  participant A as Audio (Kira clock)
  participant U as egui_ui

  MQ->>In: process() / flush_events()
  In-->>MQ: Vec<Events>
  MQ->>G: process_system_events(rx)
  Note over G: on StartingLoop: score previous loop,<br/>write log/user_metric-*.json, Gold Mode
  MQ->>G: process_user_events(events)
  G->>A: track_user_hit / set_bpm / toggle_pause ...
  MQ->>A: schedule(voices)
  Note over A: schedule samples for (last_scheduled, now+2 ticks]
  MQ->>U: render(compute_ui_state(gs, audio, midi))
  Note over U: clones all user_hits + voices,<br/>recomputes accuracy for every note
  MQ->>MQ: next_frame().await
```

### Threads

```mermaid
graph LR
  subgraph main thread
    loop[macroquad loop]
  end
  subgraph kira audio thread
    clock[Clock + mixer]
  end
  subgraph midir callback thread
    cb[MIDI callback]
  end
  cb -- "Mutex&lt;HashMap&lt;note, MidiInputDataRaw&gt;&gt;" --> loop
  loop -- "play(sound @ ClockTime)" --> clock
  loop -- "clock.time() (polled)" --> clock
```

`TxMsg::StartingLoop` is sent over `mpsc` but **from the main thread to itself**.
`Audio::schedule` → `check_if_new_beat_or_new_loop` detects the integer beat crossing
zero. The channel works as a deferred event queue, not a cross-thread one.

## Data model

```mermaid
classDiagram
  class Loop {
    bpm: usize
    length_in_beats: usize  // in ticks (8ths)
    voices: VoicesFromJSON
  }
  class VoicesFromJSON {
    closed_hihat, snare, kick,
    open_hihat, ride, crash: Vec~f64~
  }
  class Voices {
    data: Vec~Voice~  // one per ALL_INSTRUMENTS
    toggle_beat()
    get_instrument_beats()
  }
  class UserHit {
    instrument: Instrument
    clock_tick: f64  // absolute ticks since clock start
    beat(beats_per_loop) = clock_tick % len
  }
  class GameState {
    voices, loops, selected_loop_idx
    gold_mode, flags
    correct_margin, miss_margin  // edited in dev tools, unused
    beats_per_loop
  }
  class Audio {
    clock, bpm, beats_per_loop
    user_hits: Vec~UserHit~  // grows for whole session
    configured_audio_latency_seconds
  }
  Loop --> VoicesFromJSON
  VoicesFromJSON ..> Voices : new_from_voices_old_model
  GameState --> Voices
  Audio --> UserHit
```

Loop JSON files also carry `id` (uuid) and `name`. serde ignores both today.

Notable properties:
- **The session is one infinite timeline.** `UserHit.clock_tick` is absolute. Loop *n*
  is `[n·L − MISS_MARGIN, (n+1)·L − MISS_MARGIN)` (see `score::get_hits_from_nth_loop`),
  so early hits on beat 0 count toward the next loop.
- **Changing BPM mid-session** changes clock speed but not tick positions, so past hits
  stay aligned to the grid. That works because everything is in ticks.
- **Changing loop length** (switching loops) reinterprets every past `clock_tick` against
  the new length.
- **Nothing about a session is persisted** except per-loop
  `{system_time_ms, score, bpm}` files in `./log/`, which have no loop id.

## Time domains & latency

There are several clocks in play:

| Domain | Source | Used for |
|---|---|---|
| Kira clock ticks | `audio.clock.time()` (ticks + fraction) | Playback, `UserHit.clock_tick`, playhead |
| Frame time | macroquad `next_frame` | When input is *observed* (hits are stamped with the clock tick at observation time) |
| MIDI timestamp | midir `stamp` (µs, backend-specific) | Captured, **unused** |
| Wall clock | `web_time::SystemTime` | Metric file names |
| Output latency | DAC / Bluetooth / OS buffer | Unmodeled except via the user-tuned `audio_latency_seconds` |

How latency is applied today:
- Config `audio_latency_seconds` (edited with `[` `]` or the right panel ±0.1s, persisted
  via confy).
- `UIState::get_audio_latency_in_beats` = `seconds × bpm/60`. That's **quarter notes**,
  but the grid is in 8th-note ticks, so the shift is half the intended size.
- The UI **adds** that offset to both the user-hit positions and the playhead. It also
  adds it to hits when coloring the target notes on the grid.
- `game::process_system_events` (Gold Mode and logged score) **does not** apply latency,
  so the grid colors and Gold Mode can disagree.
- `Audio::track_for_calibration` (`=` key) averages each tap's distance to the nearest
  integer *tick* and returns that number, which is then saved **as seconds**. It's also
  positive when you're late, while the UI *adds* the offset (making late look later).

Until this is cleaned up, the safest mental model is that `audio_latency_seconds` is an
opaque "visual nudge" the user tunes by eye. See `pitches/01-trustworthy-timing.md`.

## Scoring

```mermaid
flowchart TD
  A[user hits in loop n] --> B[group by instrument<br/>beat = clock_tick mod L]
  B --> C{for each desired note d}
  C -->|d > current beat| U[Unknown]
  C --> D[first user hit h with abs h-d ≤ MISS_MARGIN<br/>incl. wrap-around to d+L when d = 0]
  D -->|none| M[Miss]
  D -->|abs ≤ CORRECT_MARGIN| OK[Correct]
  D -->|h < d| E[Early]
  D -->|h > d| L[Late]
  OK & E & L & M --> S["score = (correct + 0.5 × early/late) / #desired"]
```

Properties worth knowing:
- Extra hits and wrong-drum hits don't lower the score.
- "First matching hit" (not "closest") is used per note, and one hit can satisfy two
  nearby notes.
- The windows are in ticks: CORRECT ±0.151 and MISS ±0.3. At 120 BPM one tick is
  250ms, so CORRECT ≈ ±38ms and MISS ≈ ±75ms.
- The grid recomputes all of this **every frame** from the whole `user_hits` history,
  filtered to the current loop.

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
  src -->|wasm32 + wasm-bindgen + gsed patch| dist[dist/] -->|release-wasm.sh| gp[github_pages/ committed] -->|push to main| pages[GitHub Pages]
  src -->|clippy, build, test| ci[GitHub Actions]
```

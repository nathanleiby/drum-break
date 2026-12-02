# CLAUDE.md

Guidance for AI agents (and humans) working in this repo.

## What this is

**Drum Break** is an alpha-stage drum practice tool written in Rust. You plug an
electronic drum kit into your computer over MIDI. The app loops a short groove (shown as
a step-sequencer grid or as drum notation, with optional audio), records your hits, and colors each target
note by how well you hit it (Correct / Early / Late / Miss). "Gold Mode" raises the tempo
after three perfect loops in a row. Native macOS builds ship via GitHub Releases. A WASM
build is deployed to GitHub Pages, but its MIDI support is unproven.

Read these next:
- `docs/ARCHITECTURE.md`: module map, frame loop, time domains, data model (mermaid diagrams)
- `docs/PRODUCT_ASSESSMENT.md`: product pillars, current gaps, levers, experiments
- `docs/pitches/`: pitches and specs for the next bodies of work
- `docs/EXPERIMENTS.md`: UI/practice ideas we tried and turned off (and why)
- `DESIGN.md`: the author's original design notes (drill types, "ace"/"great" definitions)
- GitHub issues are the source of truth for TODOs (`gh issue list`). `TODO.md` is a scratchpad.

## Commands

```bash
just lint          # cargo clippy --all --all-features --tests -- -D warnings  (CI runs this)
just test_all      # cargo test (alias: just t)
just build         # cargo build
just pre_commit    # lint + test + build (alias: just pc)
just ui_snapshots  # render the views to target/ui-snapshots/*.png (headless, needs a GPU)
cargo run          # run natively (needs a MIDI device for drums; keyboard 1-0 also works)
./dev.sh           # cargo run on every file change (needs `entr`)
just hot           # hot-patch code into the running app (needs dioxus-cli 0.7; see DEVELOPMENT.md)
./dev-wasm.sh      # WASM build served on :4001 (needs wasm-bindgen-cli matching Cargo.lock, basic-http-server)
./release.sh       # macOS x86+arm release zip -> GitHub prerelease (reads VERSION)
                   # (CI does the same when VERSION changes on main: .github/workflows/release.yml)
./release-wasm.sh  # rebuilds github_pages/ (commit it; Pages deploys on push)
```

CI (`.github/workflows/rust.yml`) runs clippy with `-D warnings`, build, and test on
Ubuntu (with `libasound2-dev`). Keep `just lint` clean.

## Architecture in 30 seconds

Single-threaded eframe app (`src/main.rs`, `DrumBreak::ui`, repainting continuously). Each frame does the following:

1. **`audio.update_clock_estimate()`.** Feeds the raw Kira clock to `timebase::ClockEstimator`,
   which smooths the buffer-stepped clock so any `Instant` can be mapped to a tick.
2. **Collect input as `Events`.** Sources are `KeyboardInputHandler`, `MidiInputHandler`
   (midir's thread pushes timestamped note-ons into an `Arc<Mutex<Vec>>`), and UI clicks
   emitted during the previous frame's render. `Events::UserHit` carries the `Instant` the hit happened.
3. **`game::update_windows` + `game::process_loop_completion`.** Derives tick windows
   from the `Strictness` (ms) at the current BPM. Once all hits for a loop are in, it
   judges that loop, writes `log/user_metric-*.json`, and updates Gold Mode.
4. **`game::process_user_events`.** A big `match` that mutates `GameState` and `Audio`.
5. **`audio.schedule(&voices)`.** Schedules the next `TICK_SCHEDULE_AHEAD` ticks of
   samples on the Kira clock.
6. **`game::compute_ui_state` → `egui_ui::layout_ui`.** egui immediate-mode UI in `egui_ui.rs`.
   It judges the last few loops each frame, using only recent hits.

`Audio` owns the Kira clock (the master timeline) **and** `user_hits`, so recorded
hits and playback share one time base.

## Timing model (read before changing timing/scoring code)

- **A "beat" is an 8th note.** The Kira clock runs at `bpm * TICKS_PER_QUARTER_NOTE (2)`
  ticks/min (`timebase.rs`). Loop JSON, `Voices`, grid columns, and `UserHit::clock_tick`
  are all in ticks. A 16-"beat" loop is 2 bars of 4/4. Issue #19 tracks re-basing this.
- **Hits are stored in hit time.** `Audio::track_user_hit` computes
  `estimator.tick_at(hit_instant) − ms_to_ticks(hit_offset_ms)`. Scoring, loop
  completion and `current_beat`/`current_loop` use the same domain (`hit_clock_tick`).
  Nothing downstream should apply the offset again.
- **The playhead is the clock itself** (`playhead_tick`, no offset): sounds play as the
  clock reaches them. Don't shift it by `hit_offset_ms`.
- **Beats are drawn at the centre of their grid cells** (`timebase::grid_x`): cell `c`
  covers ticks `[c − ½, c + ½)`, and grid lines run through the beats. A sound plays as
  the playhead crosses the middle of its note, and early/late hits land in the left/right
  half of the note. Advanced View → Timing → "Show timing windows" is a debug view that
  draws each note's windows behind it (faded = miss window, solid = correct).
- **The central view is `sheet.rs`** (grid or staff, page or scrolling; see
  ARCHITECTURE.md). Everything is placed through `TimeAxis::x`, never by hand, so both
  notations and both modes agree. Staff rules (drum key, voices, beaming) are pure
  functions in `notation.rs`. Check visual changes with `just ui_snapshots`, which writes
  PNGs to `target/ui-snapshots/` (needs a GPU, so it's an ignored test).
- **`hit_offset_ms`** (confy `AppConfig`, formerly `output_latency_ms`) is how late hits
  register vs. the sound played along with (audio + MIDI latency + habits). Calibrate with
  `=` (tap along with the metronome; median of the last 8 taps against the nearest
  quarter note), or nudge with `[` / `]`. Legacy `audio_latency_seconds` configs are
  migrated exactly (`config.rs`).
- **One scoring path: `score::judge_loop`.** Matching is one-to-one per instrument,
  closest pair first. Unmatched hits are *extras* and lower the score:
  `(correct + 0.5·close) / (notes + extras)`. Gold Mode needs `is_ace()`.
- **Loop membership:** a hit up to `windows.miss` before a downbeat belongs to the next
  loop (`score::loop_index_for_tick`). Loop *n* is judged once hit time passes
  `(n+1)·L − miss`.
- **Windows are in ms** via `score::Strictness` (Relaxed/Standard/Tight, or the legacy
  tempo-relative one), converted to ticks every frame. Miss is capped at half an 8th note.

## Other gotchas

- **Loop JSON** (`VoicesFromJSON`) supports all 10 instruments, and every field is optional:
  `closed_hihat, snare, kick, open_hihat, ride, crash, tom1, tom2, tom3, pedal_hihat`.
  Positions are still on whatever tick grid you write (the editor only toggles whole 8ths).
- **Loops are compiled into the binary** (`include_dir!("./assets/loops")`). Adding a loop
  means adding a JSON file and rebuilding. A malformed file is skipped with an error log.
  `SaveLoop` (key `x`) is intentionally disabled.
- **Window, input and rendering come from eframe** (glow backend). egui is used through
  `eframe::egui`. Keyboard input is read from `egui::InputState` (non-repeat key presses only).
- **Samples are compiled into the binary** (`include_dir!("./assets/sounds")` in `audio.rs`).
- **MIDI device mapping** lives in `midi_input_handler.rs` as `DeviceMapping` consts
  (Roland TD/GM, Alesis Nitro, MPK Mini). The app prefers the first port with a known
  name, and unknown devices use the Roland/GM map.
- **`Audio::new` needs an audio device**, so `Audio` isn't unit-testable. Keep timing
  logic in pure functions (`timebase.rs`, `score.rs`) and test it there.
- **`github_pages/` is generated output** (a copy of `assets/` plus the wasm). Don't
  hand-edit it.
- `migrate_loops*.py` are one-off historical migrations of the loop JSON format.

## Keyboard shortcuts (`keyboard_input_handler.rs`)

`1`-`0` hit an instrument (Crash, Ride, OpenHH, ClosedHH, Tom1-3, Snare, Kick, PedalHH) ·
`Space` play/pause · `s` stop (rewind + clear hits) · `↑/↓` BPM ±1 (hold `←/→` to repeat) · `m` metronome · `r` reset hits ·
`=` calibration tap · `[` / `]` hit offset ∓1ms (Shift: 10ms) · `n` grid / staff ·
`f` scrolling on/off · `a` dev tools · `z` FPS · `/` help · `q` quit.

## Conventions

- Commit messages use a conventional-ish prefix (`feat:`, `fix:`, `docs:`, `chore:`).
- Prefer adding pure, unit-testable functions to `score.rs` / `voices.rs`. Tests live in
  `#[cfg(test)] mod tests` at the bottom of each file.
- New user actions should be new `Events` variants handled in `game::process_user_events`.
  Input handlers and UI should only emit events, never mutate state.
- Persisted config goes through `confy` (`config.rs`). Saving silently no-ops on web.
  Mutate `gs.config` and set `gs.config_dirty`; the main loop saves at most once a
  second and on quit. The last loop, BPM, metronome and volumes are restored at launch.
- **Audio scheduling:** `Audio::schedule` books sounds `TICK_SCHEDULE_AHEAD` ticks ahead
  and keeps their handles. Call `audio.reschedule()` after changing anything that affects
  what should play (voices, loop, metronome, volumes) so future sounds are re-booked.

# CLAUDE.md

Guidance for AI agents (and humans) working in this repo.

## What this is

**Drum Break** is an alpha-stage drum practice tool written in Rust. You plug an
electronic drum kit into your computer over MIDI. The app loops a short groove (shown as
a step-sequencer grid, with optional audio), records your hits, and colors each target
note by how well you hit it (Correct / Early / Late / Miss). "Gold Mode" raises the tempo
after three perfect loops in a row. Native macOS builds ship via GitHub Releases. A WASM
build is deployed to GitHub Pages, but its MIDI support is unproven.

Read these next:
- `docs/ARCHITECTURE.md`: module map, frame loop, time domains, data model (mermaid diagrams)
- `docs/PRODUCT_ASSESSMENT.md`: product pillars, current gaps, levers, experiments
- `docs/pitches/`: pitches and specs for the next bodies of work
- `DESIGN.md`: the author's original design notes (drill types, "ace"/"great" definitions)
- GitHub issues are the source of truth for TODOs (`gh issue list`). `TODO.md` is a scratchpad.

## Commands

```bash
just lint          # cargo clippy --all --all-features --tests -- -D warnings  (CI runs this)
just test_all      # cargo test (alias: just t)
just build         # cargo build
just pre_commit    # lint + test + build (alias: just pc)
cargo run          # run natively (needs a MIDI device for drums; keyboard 1-0 also works)
./dev.sh           # cargo run on every file change (needs `entr`)
./dev-wasm.sh      # WASM build served on :4001 (needs wasm-bindgen-cli, gsed, basic-http-server)
./release.sh       # macOS x86+arm release zip -> GitHub prerelease (reads VERSION)
./release-wasm.sh  # rebuilds github_pages/ (commit it; Pages deploys on push)
```

CI (`.github/workflows/rust.yml`) runs clippy with `-D warnings`, build, and test on
Ubuntu (with `libasound2-dev`). Keep `just lint` clean.

## Architecture in 30 seconds

Single-threaded macroquad game loop (`src/main.rs`). Each frame does the following:

1. **Collect input as `Events`.** Sources are `KeyboardInputHandler`, `MidiInputHandler`
   (midir writes from its own thread into an `Arc<Mutex<HashMap>>`), and UI clicks
   buffered by `ui::UI`.
2. **`game::process_system_events`.** Drains the `mpsc` channel from `Audio`
   (`TxMsg::StartingLoop`), scores the loop that just finished, writes
   `log/user_metric-*.json`, and updates Gold Mode.
3. **`game::process_user_events`.** A big `match` that mutates `GameState` and `Audio`.
4. **`audio.schedule(&voices)`.** Schedules the next `TICK_SCHEDULE_AHEAD` ticks of
   samples on the Kira clock.
5. **`game::compute_ui_state` → `ui.render`.** egui immediate-mode UI in `egui_ui.rs`.
   This includes the beat grid, which recomputes per-note accuracy every frame.

`Audio` owns both the Kira clock (the master timeline) **and** `user_hits`, so recorded
hits and playback share one time base.

## Gotchas (read before changing timing/scoring code)

- **A "beat" is an 8th note.** The Kira clock runs at `bpm * TICKS_PER_QUARTER_NOTE (2)`
  ticks/min. Loop JSON, `Voices`, grid columns, `UserHit::clock_tick`, and
  `CORRECT_MARGIN`/`MISS_MARGIN` are all in ticks. A 16-"beat" loop is 2 bars of 4/4.
  Issue #19 tracks re-basing this.
- **Timing windows are tempo-relative** (in ticks, not ms). ±0.151 ticks is about ±76ms
  at 60 BPM and about ±25ms at 180 BPM.
- **Hits are timestamped at frame time**, not MIDI time (`processing_delay` is always 0),
  which adds 0–16ms of jitter (issue #23).
- **Latency units are inconsistent.** `audio_latency_seconds` is converted with `bpm/60`
  (quarter notes) in the UI, while calibration (`=` key) returns ticks. See
  ARCHITECTURE.md → "Time domains & latency". Don't "fix" one side alone: saved user
  configs depend on current behavior.
- **Scoring ignores extra hits.** It is desired-note-centric (`score::compute_loop_performance_for_voice`).
  The loop summary used for Gold Mode and metrics doesn't apply latency, but the grid does.
- **Loop JSON supports only 6 voices** (`closed_hihat, snare, kick, open_hihat, ride, crash`,
  via `VoicesFromJSON`). Toms and pedal hi-hat exist in-app but can't be saved or loaded.
- **Loops are compiled into the binary** (`include_dir!("./assets/loops")`). Adding a loop
  means adding a JSON file and rebuilding. `SaveLoop` (key `x`) is intentionally disabled.
- **`GameState.correct_margin`/`miss_margin` are editable in Dev Tools but unused.**
  Scoring reads the constants.
- **The `egui_macroquad/` and `egui_miniquad/` workspace crates are vendored forks**,
  pinned to `miniquad =0.4.5`, to make egui 0.28 work with macroquad 0.4. Avoid editing
  them unless you're working on the UI integration.
- **MIDI device mapping is hard-coded** by port-name substring in
  `midi_input_handler.rs` (MPK Mini, TD-17, TD-27, Alesis Nitro). Unknown devices fall back
  to TD-27. Only the first MIDI port is used.
- **`github_pages/` is generated output** (a copy of `assets/` plus the wasm). Don't
  hand-edit it.
- `migrate_loops*.py` are one-off historical migrations of the loop JSON format.

## Keyboard shortcuts (`keyboard_input_handler.rs`)

`1`-`0` hit an instrument (Crash, Ride, OpenHH, ClosedHH, Tom1-3, Snare, Kick, PedalHH) ·
`Space` play/pause · `↑/↓` BPM ±1 (hold `←/→` to repeat) · `m` metronome · `r` reset hits ·
`=` calibration tap · `[` / `]` latency ∓1ms (Shift: ×100) · `a` dev tools · `z` FPS ·
`/` help · `q` quit. A cvars console (backtick) is wired up but only has a placeholder var.

## Conventions

- Commit messages use a conventional-ish prefix (`feat:`, `fix:`, `docs:`, `chore:`).
- Prefer adding pure, unit-testable functions to `score.rs` / `voices.rs`. Tests live in
  `#[cfg(test)] mod tests` at the bottom of each file.
- New user actions should be new `Events` variants handled in `game::process_user_events`.
  Input handlers and UI should only emit events, never mutate state.
- Persisted config goes through `confy` (`config.rs`). Saving silently no-ops on web.

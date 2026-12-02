# Pitch 05: Stack Modernization

> **Status (2026-12-01):** Phase 1 has shipped (commits `ef96b67`, `04b6f1e`): eframe 0.38 /
> egui 0.38, the vendored forks and cvars are gone, midir is on 0.11, and the web build is
> plain `wasm-bindgen` (`build-wasm.sh`). Phases 2 and 3 are shaped but not started. See
> [Phase 1 follow-ups](#phase-1-follow-ups) for what's still open.

## Pitch

> **Time lives in one place, the UI is just a view, and the toolchain has no forks.**

Every library Drum Break uses works. The problem is where *time* lives. The Kira clock is
polled from a 60fps game loop and advances in ~23ms audio-buffer steps. Hits are stamped on
the MIDI thread, and `timebase::ClockEstimator` stitches the two together with heuristics.
The UI also depends on two vendored forks (`egui_macroquad`, `egui_miniquad`) pinned to
`miniquad =0.4.5`. Those forks are the reason for an old egui (0.28), the sed-patched WASM
shim, and the "Time shouldn't move backwards" panic class (#26).

The target architecture for a rhythm trainer:

1. **The audio callback is the master clock.** Its timeline is the count of samples
   rendered.
2. **Every input is timestamped at its source** and mapped onto that timeline.
3. **The UI thread only displays results.** Frame rate affects nothing but visuals.

**Appetite:** about 1 week across the three phases, and each phase ships on its own.
**Unlocks:** easier work on 02 (journal) and 03 (groove library), a WASM build without
shims, and a testable audio engine. **Related issues:** #18, #23, #24, #26.

## Review of the current stack

| Current | Verdict | Replacement | Why |
|---|---|---|---|
| macroquad 0.4 (loop, window, input) | **Replace** | eframe (egui's own native and web shell) | No game-engine features are used. It forces the vendored egui forks and the WASM shim. |
| egui 0.28 + egui_plot | **Keep, upgrade** | current egui and egui_plot via eframe | Immediate mode suits a live grid. The upgrade comes free once macroquad is gone. |
| kira 0.9 (audio + clock) | **Replace (Phase 2)** | cpal + a small custom sampler, with `rtrb` command queue | We only trigger ~10 one-shot samples on a grid. If we own the callback, we get sample-accurate scheduling and an exact `Instant` → sample mapping from `OutputCallbackInfo::timestamp()`. That replaces the estimator heuristics and makes the engine unit-testable with an offline render. |
| midir 0.9 (MIDI in) | **Keep** | n/a | The de facto cross-platform crate. Callback `Instant::now()` is already sub-ms on CoreMIDI. It has a Web MIDI backend for WASM. |
| confy (config) | Keep | n/a | Fine for a few settings. |
| `./log/*.json` per loop | **Replace (Phase 3)** | JSONL in the platform data dir (`directories`), then SQLite when queries are needed | Writing to the working directory breaks inside an `.app` bundle. |
| `include_dir!` loops | **Augment (Phase 3)** | built-ins plus a user loops folder, with `midly` for import later | Pitch 03 needs loops that don't require a rebuild. |
| cvars console | **Drop** | n/a | It has a placeholder var only, and it's tied to macroquad. |

### The alternative we're not taking (yet): browser-first

Web Audio and Web MIDI solve the timing problem natively. `MIDIMessageEvent.timeStamp`
plus `AudioContext.getOutputTimestamp()` is exactly the mapping `ClockEstimator`
approximates. A web build also removes install, signing and update friction. The costs are
that Safari has no Web MIDI, the codebase would be two languages (TS UI plus Rust/WASM
core), and the UI would be a rewrite. Revisit it if distribution or sharing becomes the
priority. The eframe move keeps the option open, because the Rust core and the egui UI
both compile to WASM.

## Spec

### Phase 1: macroquad → eframe

- Replace `#[macroquad::main]` with `eframe::run_native` (native) and `eframe::WebRunner`
  (wasm). The frame body moves into `eframe::App::ui`, and
  `ctx.request_repaint()` keeps rendering continuous.
- Delete the vendored `egui_macroquad/` and `egui_miniquad/` crates, `cvars`,
  `cvars-console-macroquad`, `fps.rs`, `mq_js_bundle_0.4.7.js`, and
  `wasm-bindgen-macroquad.sh`.
- `keyboard_input_handler.rs` reads `egui::InputState` (`key_pressed` / `key_down`).
  Keyboard hits are timestamped from the event-arrival time when possible, and otherwise
  at mid-frame as before.
- Sample loading becomes synchronous: native reads from `assets/`, and the samples could
  be `include_bytes!` so a release doesn't need an `assets/` folder next to the binary.
- macroquad colors in `egui_ui.rs` become `egui::Color32` consts. Replace
  `macroquad::rand` with a time-based client name.
- Quit (`q` and window close) goes through `Events::Quit` → save config →
  `ViewportCommand::Close`.
- The FPS overlay becomes a small egui label from `ctx.input(|i| i.stable_dt)`.
- WASM: build with `wasm-bindgen --target web` and a static `index.html` that calls the
  exported `start`. No sed patches.

**Done when:** `just pre_commit` passes, the app runs natively with keyboard and MIDI, and
no file references macroquad.

### Phase 1 follow-ups

Open items:
- [ ] **Regenerate `github_pages/`** with `./release-wasm.sh` and commit it. The site still
  serves the old macroquad build.
- [ ] **Test the web build with real hardware**: audio after the start click, and Web MIDI
  in Chrome. It has only been seen rendering in headless Chrome.
- [ ] **Check UI scale on a 1x display.** The old code forced `pixels_per_point = 2.0`;
  eframe now uses the display's native scale, so text may look small on non-Retina
  monitors. If so, set a zoom factor in `DrumBreak::new`.
- [ ] **Check #26** ("Time shouldn't move backwards"). It came from the vendored
  egui-miniquad, so it should be gone; close it after a few sessions without it.
- [ ] Measure keyboard-hit timing. Keys are still stamped at mid-frame (egui key events
  carry no timestamp), so keyboard play stays less precise than MIDI.

Learnings:
- The WASM build was already failing to link on main before Phase 1, so the deployed site
  was stale for a while. CI doesn't build wasm32; consider adding
  `cargo build --target wasm32-unknown-unknown` to CI.
- midir 0.9's Web MIDI backend no longer compiles against current `web-sys`; 0.11 needed
  no code changes natively.
- The `wasm-bindgen` CLI must exactly match the `wasm-bindgen` crate in `Cargo.lock`
  (currently 0.2.130): `cargo install wasm-bindgen-cli --version <x>`.
- egui's `key_pressed` also fires on OS key repeat. The handler reads
  `Event::Key { pressed: true, repeat: false }` instead, which also counts two presses in
  one frame as two hits.
- Commit `ef96b67` (docs) accidentally contains the deletion of the vendored crates, so it
  doesn't build on its own. Skip it when bisecting.

### Phase 2: Kira → cpal sampler that owns the clock

- `engine` module: an audio-thread `Sampler` renders voices from pre-decoded `f32` buffers.
  It consumes `rtrb` commands (`Play{sample, at_frame, gain}`, `CancelAfter(frame)`,
  `SetGain`) and publishes `(frames_rendered, playback_instant)` each callback through
  an atomic snapshot.
- Main thread: `frame_at(instant)` is exact interpolation from the latest snapshot.
  `tick = (frame − loop_start_frame) · bpm·2 / (60·sample_rate)`, with tempo changes
  recorded as `(frame, tick, tps)` segments so past hits stay aligned.
- `ClockEstimator` is deleted, or kept only as a fallback for backends with bad
  timestamps. Report cpal's playback-vs-callback delta as a "hardware latency" hint
  next to the calibrated value.
- Tests: render offline into a buffer and assert that sample onsets land on the expected
  frames.
- **Measure before committing:** compare hit-placement jitter against the current
  estimator (about 1.5ms) with the virtual-MIDI robot drummer (Pitch 01 F).

### Phase 3: storage and content locations

- `directories::ProjectDirs` for `data_dir/journal.jsonl` and `data_dir/loops/`.
- Load built-in loops, then user loops (user loops win on id).
- Move metrics out of `./log/`. This is groundwork for Pitch 02.

## Rabbit holes

- The tempting next step after eframe is re-theming the UI. Don't; that's a separate pitch.
- Phase 2 latency math: keep `output_latency_ms` as the single user-facing knob. The
  hardware hint is informational only.
- Web audio via cpal needs a user gesture to start the `AudioContext`. Keep the "click to
  start" pattern.

## No-gos

- Bevy, Tauri, or a TypeScript rewrite in this pitch.
- Changing scoring or timing semantics in Phase 1. It's a pure port.

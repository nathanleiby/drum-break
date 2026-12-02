# Development

## Running

- install rust: https://www.rust-lang.org/tools/install
- clone this repo
- run it: `cargo run`

There are some helper scripts for local runs, too. See:

- `./dev.sh`
- `./dev-wasm.sh`

### Hot reloading (experimental)

Code edits can be patched into the running app without a restart, so the loop, tempo,
MIDI connection and recorded hits all survive. This uses Dioxus's
[subsecond](https://docs.rs/subsecond) hot-patcher, which works with any Rust binary
(Dioxus isn't required). It's behind the `hotpatch` Cargo feature, so normal builds are
unaffected.

One-time setup (the `dx` version must match the `subsecond` version in `Cargo.lock`, 0.7.x):

```bash
cargo install dioxus-cli --version 0.7.11 --locked
```

Then run `just hot` (`dx serve --hotpatch --features hotpatch`) and edit away.

How it works: `DrumBreak::ui` runs each frame through `subsecond::call`, so any function
reached from the frame loop (`egui_ui.rs` layout, `game.rs`, `score.rs` and so on) picks
up the new code on the next frame.

What still needs a restart:
- **Changing a struct's fields or layout** (`GameState`, `UIState`, `Audio`, …). The
  running app holds the old layout in memory. Subsecond tries to rewind the hot call when
  this happens, but a full restart is safest.
- **Code that runs once at startup**: `DrumBreak::new`, `Audio::new`, MIDI connection, and
  anything `include_dir!` embeds (loops, samples).
- **Code on other threads** (midir's callback, Kira's audio thread). Only code reached
  through `subsecond::call` is patched.
- Dependency changes or `Cargo.toml` edits.
- Native only. The WASM build doesn't support this.

## Creating a release

- update the `VERSION` file
  - versioning scheme is semver with leading `v`, e.g. `v0.0.1`
- run `./release.sh`

To release the web version:

- run `./release-wasm.sh`
- commit the generated code (in `github_pages/`) and push

## Architecture & product docs

- [docs/ARCHITECTURE.md](./docs/ARCHITECTURE.md): module map, frame loop, threads, time domains, scoring (with diagrams)
- [docs/PRODUCT_ASSESSMENT.md](./docs/PRODUCT_ASSESSMENT.md): pillars, current state, levers, experiments
- [docs/pitches/](./docs/pitches/): shaped proposals for what's next
- [CLAUDE.md](./CLAUDE.md): quick orientation and gotchas

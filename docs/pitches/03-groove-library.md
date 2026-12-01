# Pitch 03: Groove Library (open the content pipe)

## Pitch

> **Any groove you're learning can be in Drum Break in under five minutes, with 16ths,
> toms, swing, and odd meters.**

Drum Break's material is 15 hand-written JSON files compiled into the binary. They use
6 of the 10 instruments on an 8th-note grid. The in-app editor can't save, and there's
no import. Real grooves need 16ths, ghost notes, toms, 6/8 (#28), and swing (#20). This
pitch introduces **loop format v2** and a **user library** that the editor can save to.
It adds three importers: drumpatterns.onether.com text (#34), Standard MIDI Files, and a
curated pack from the Groove MIDI Dataset.

**Appetite:** 1–2 weeks. **Independent of 01/02** (it can run in parallel). **Related
issues:** #12, #17, #18, #19, #20, #28, #31, #34.

## Solution

### A. Loop format v2

```jsonc
{
  "format": 2,
  "id": "9d5e400c-…",            // uuid, stable across renames
  "name": "Samba",
  "tags": ["latin", "beginner"],
  "source": "drumpatterns.onether.com/samba",   // optional attribution
  "bpm": 120,
  "time_signature": [4, 4],
  "ppq": 480,                     // ticks per quarter note (MIDI convention)
  "length_ticks": 3840,           // 2 bars of 4/4
  "grid": 4,                      // editor snap: subdivisions per quarter (4 = 16ths)
  "swing": 0.0,                   // 0.0 straight … 0.33 hard triplet swing (applies to grid off-beats)
  "notes": [
    {"t": 0,   "ins": "kick",  "vel": 110},
    {"t": 0,   "ins": "closed_hihat"},
    {"t": 240, "ins": "snare", "vel": 40, "accent": "ghost"}
  ]
}
```

Decisions:
- **Integer ticks at 480 PPQ.** This removes float equality hacks (#18, the `0.151`
  margin) and the "beat = 8th note" confusion (#19). Floats only appear at the boundary
  with the Kira clock.
- **A flat list of notes** instead of per-voice arrays. It supports velocity and
  articulation, and all 10 instruments plus future ones (ride bell, splash, cross-stick)
  via `ins` strings.
- **Swing is applied at playback and judging time**, not baked into note positions. That
  way, the same loop can be practiced straight or swung.

Runtime: `Voices` becomes `Pattern { notes: Vec<Note>, ppq, length_ticks, ... }`, with
`fn notes_for(ins) -> impl Iterator<Item=f64 /* clock ticks */>`. The conversion to Kira
clock ticks happens in one place:
`clock_tick = t / ppq × TICKS_PER_QUARTER_NOTE`, with swing applied.

Migration: `serde(untagged)` loading accepts v1 (`voices` arrays, 8th-note ticks), and
converting is `t = beat × 240`. Ship a one-off `cargo run --bin migrate_loops` that
rewrites `assets/loops/*.json` to v2 and replaces `migrate_loops*.py`.

### B. User library and saving

- Built-in loops stay embedded (`include_dir!`), so they keep working on the web.
- User loops live in `<data_dir>/loops/*.json` (same `ProjectDirs` as pitch 02) and are
  loaded at startup and on "Refresh".
- Re-enable `Events::SaveLoop` (`Cmd/Ctrl+S` and a "Save" button):
  - Editing a built-in loop and saving creates "Save as copy" in the user library, with
    a new id and `source: "builtin:<id>"`.
  - Editing a user loop overwrites it, keeping a `.bak` of the previous version.
- Loop picker: a two-level menu (Built-in / My Loops / Imported), filtered by tags, with
  a search box.

### C. Editor upgrades (minimum needed for v2)

- The grid columns follow `grid` (8ths or 16ths; triplets come later). Clicking toggles
  a note at the snapped tick.
- Shift-click cycles velocity: normal → accent → ghost. Ghost notes draw smaller.
- Show all instruments that are present in the loop, plus a "+ add instrument row"
  control. The hide-empty-tracks toggle remains.
- Loop length and time signature are editable in the side panel. This covers #17.

### D. Importers

All importers produce v2 JSON in `<data_dir>/loops/imported/`. Each has a CLI entry
point (fast to build and testable). The GUI can come later via drag-and-drop if miniquad
supports dropped files on all targets.

1. **drumpatterns text** (`drum-break import pattern.txt`): parse the `Tempo:`, `Time:`,
   and `Swing:` headers and the `[n] name` sections with 16-step rows. Map
   `BD→kick, SD→snare, CH→closed_hihat, OH→open_hihat, CY→crash, LT/MT/HT and
   LC/MC/HC→tom3/2/1, RS→snare (cross-stick)`. Skip `CB/CL/MA` with a warning. Each
   section becomes one loop, or optionally concatenate them.
2. **Standard MIDI File** (`drum-break import groove.mid --bars 5-6`): use the `midly`
   crate. Read channel 10 (or every channel with `--any-channel`) and map General MIDI
   drum notes using the same tables as `midi_input_handler.rs`. Refactor those tables
   into a shared `instrument_map.rs`. Quantize to the `--grid` option, keeping velocity.
   Microtiming is discarded by default; `--keep-feel` stores offsets as a feel template
   for a future "feel scoring" spike.
3. **Groove MIDI Dataset pack** (Magenta, CC BY 4.0): a script picks about 50 short,
   4/4, beat-type grooves across genres and BPMs. It imports them via (2) and writes
   attribution into `source`. Ship them as a built-in "Real Drummers" category.

### E. Validation

- `Pattern::validate()`: notes inside `[0, length_ticks)`, known instruments, no
  duplicate `(t, ins)`, and sane BPM. Show validation errors in the UI instead of
  panicking (today `read_loops` `?`-fails the whole app on one bad file).

## Rabbit holes

- **Notation rendering (#33).** Valuable, but separate. The grid with 16ths is enough
  here.
- **Full-track playback with A/B looping (#31).** It needs a different data model
  (sections). Not here.
- **Triplet grids and polyrhythms.** The format supports them (ticks are exact at 480
  PPQ = 2⁵·3·5), but the editor UI for them is out of scope.
- **Audio transcription (#32).** Out of scope.

## No-gos

- No online loop sharing or marketplace.
- Copyrighted song transcriptions stay user-local. Don't ship more built-in song
  transcriptions. Prefer original, public-domain-style, or CC-licensed grooves for
  built-ins.

## Success criteria

- A 16th-note groove with ghost notes and a tom fill (2 bars) can be imported from a
  MIDI file, practiced, edited, and saved in under 5 minutes.
- All existing built-in loops round-trip v1 → v2 and play identically (a golden test
  compares the scheduled tick lists).
- One malformed user loop file doesn't stop the app from launching.

## Files touched (estimate)

`src/pattern.rs` (new, replaces most of `voices.rs`), `src/instrument_map.rs` (new,
shared with MIDI input), `src/import/{drumpatterns,smf}.rs` (new), `src/bin/migrate_loops.rs`,
`src/main.rs` (library loading, CLI subcommand), `src/audio.rs` (scheduling from the
pattern, swing), `src/score.rs` (judging against the pattern), `src/egui_ui.rs`
(editor, picker), `Cargo.toml` (`midly`, `directories`, `uuid`).

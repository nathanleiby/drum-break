# Pitch 02: Practice Journal and Tendency Report

## Pitch

> **Every hit you play is remembered. Drum Break tells you what you're getting better
> at, and what you keep doing wrong.**

The founding design note says "I need to collect all the data so I can start to analyze
it." Today we keep a score and BPM per loop with no loop id, in the current working
directory. This pitch makes the **session** a first-class, append-only record: raw hits,
judgements, and per-take summaries, all tied to a loop id and the timing settings in use.

On top of that record, ship two visible payoffs right away:
1. a **Tendency Report**: "Snare: rushing 11ms (±9ms) · Kick: on time (±14ms, inconsistent)"
2. a **Journal panel** with time practiced, personal bests per loop, and a score-vs-BPM
   trend. It also resumes where you left off (#3).

**Appetite:** ~1 week. **Depends on:** 01 (offsets in ms, `TakeResult`). It can start in
parallel by logging raw hits first. **Related issues:** #1, #3.

## Solution

### A. Storage

- Location: `directories::ProjectDirs::from("", "", "drum-break").data_dir()/sessions/`.
  On macOS that's `~/Library/Application Support/drum-break/sessions/`. Not the CWD.
- One file per app run: `2026-11-30T19-02-11Z.jsonl`. Append one JSON object per line.
  Flush after every take and on quit, so a crash loses at most the current take.
- Web build: skip disk and keep an in-memory journal for the session (stretch goal:
  `localStorage`, capped at 5MB).
- `schema_version` on every record. Write a pure-Rust reader (`journal::read_all`) so the
  app and the tests share it. Python notebooks can read JSONL directly.

### B. Record types

```jsonc
{"t":"session_start","v":1,"at":"2026-11-30T19:02:11Z","app":"v0.0.18",
 "midi_device":"TD-17","output_latency_ms":38.0,"windows":"standard"}
{"t":"loop_selected","v":1,"at_tick":0.0,"loop_id":"9d5e…","loop_name":"samba",
 "loop_hash":"sha1-of-voices","bpm":120,"length_ticks":16}
{"t":"bpm_changed","v":1,"at_tick":812.4,"bpm":122,"cause":"gold_mode"}   // or "user"
{"t":"hit","v":1,"tick":815.03,"raw_tick":815.21,"ins":"snare","vel":97,
 "src":"midi","note":42}
{"t":"take","v":1,"loop_id":"9d5e…","loop_idx":51,"bpm":122,
 "score":0.94,"ace":false,"extras":1,
 "per_ins":{"snare":{"n":7,"correct":6,"early":1,"late":0,"miss":0,"extra":1,
                     "mean_ms":-8.2,"sd_ms":9.1}, "...":{}}}
{"t":"session_end","v":1,"at":"2026-11-30T19:41:55Z","active_s":1904}
```

- `loop_hash` detects when the user edited the grid mid-session. A changed hash is
  treated as a different "variant" of the loop for personal bests.
- `hit` is emitted from `Audio::track_user_hit`. `take` is emitted where
  `TxMsg::StartingLoop` is handled. It replaces `log_user_metric`, which gets deleted.
- Skip takes with zero hits ("idle loops") so walking away doesn't pollute stats.

### C. Tendency Report (in-app)

- Computed from the last **N = 8 takes** of the current loop (a rolling window, reset on
  loop change).
- Per instrument with at least 6 judged notes, show the mean signed offset (ms), the SD
  (ms), and the miss rate.
- Phrase it musically, with thresholds:
  - |mean| < 5ms → "on time"; mean < −5 → "rushing"; > +5 → "dragging"
  - SD < 10 → "tight"; 10–20 → "ok"; > 20 → "inconsistent"
- UI: a compact table in the (renamed) left panel, plus an optional tiny per-row
  histogram drawn at the right edge of the beat grid (11 bins from −50 to +50ms).
- Stretch: per *position* tendencies ("the snare on beat 4 is always late"). Compute
  `mean_ms` per `(instrument, target_tick)` and tint each note's border by its bias.

### D. Journal panel

A new top-bar button, "Journal" (keyboard `j`), opens a window with:
- **Today / this week:** active minutes, takes, loops practiced.
- **Per loop:** best BPM with score ≥ 0.9 ("clean tempo"), best Ace BPM, last practiced
  date, and a sparkline of clean tempo over days.
- **Chart** (`egui_plot`): x = date, y = clean tempo for the selected loop. Points are
  colored by average score.

Aggregation runs at startup over all session files. Thousands of takes take
milliseconds; cache it in `journal_index.json` if it ever gets slow.

### E. Resume (#3)

On `session_start`, read the last `loop_selected` and `bpm_changed` from the most recent
file, and start on that loop and BPM, paused. Show a toast: "Resumed: samba @ 122 BPM".

### F. Analysis notebook (optional)

`analysis/journal.ipynb` loads all JSONL with polars and plots offset distributions per
instrument and clean-tempo progress. This serves the "Python notebook" idea in DESIGN.md
without putting it in the app.

## Rabbit holes

- **A database (SQLite, Turso, Neon...).** JSONL in the data dir is enough until
  multi-device sync is a real need.
- **Cloud sync.** Not now. Optionally document "point the data dir at a synced folder."
- **Perfect "active time."** Approximate it: the clock is ticking and at least one hit
  happened in the last 2 loops.

## No-gos

- No accounts, no telemetry, nothing leaves the machine.
- No coaching logic here (that's pitch 04). This pitch only *measures and shows*.

## Success criteria

- After a week of normal use, the Journal answers "what's my clean tempo on Use Me, and
  is it rising?" without opening a file.
- The Tendency Report matches the robot drummer's injected bias within ±2ms (reuses the
  01 harness).
- Relaunching the app resumes the last loop and BPM.

## Files touched (estimate)

`src/journal.rs` (new: writer, reader, aggregation), `src/game.rs` (emit records, remove
`log_user_metric`), `src/audio.rs` (hit hook), `src/egui_ui.rs` (tendency table, journal
window), `src/events.rs` (`ToggleJournal`), `Cargo.toml` (`directories`).

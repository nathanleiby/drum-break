# Product Assessment

_Audit date: 2026-11-30 · version v0.0.17 · ~275 commits from Dec 2023 to Apr 2025 · 34 open issues._

## 1. What Drum Break is for

> "Drum Break is an experimental drum training tool. By plugging your electronic drums
> into your computer, Drum Break can analyze your playing and give you feedback. You can
> use it to structure your practice sessions and level up your skills." (README)

In practice, the target user is a drummer with an e-kit who is learning specific
material. The built-in loops (Bulls on Parade, Basket Case, Use Me, Cup Stacker, lesson
exercises like `l1-3*` and `breakout-l4-r1`) look like one player's lesson plan and
repertoire. The real job to be done is this:

> **"Help me get a specific groove clean, at tempo, and show me that I'm improving."**

Other tools in this space: Melodics, Drumeo, and playdrumsonline (structured lessons, a
closed catalog, gamified); Clone Hero (game first, songs as content); and a metronome plus
a teacher (the honest baseline). Drum Break's plausible niche is the **honest timing coach
for *your* material**. It's open and loop-centric. The data is yours, and you can see
measurements a teacher can hear but can't put numbers on.

## 2. Product pillars

Inferred from DESIGN.md, the issues, and what got built. Each pillar has a short test
for whether the product meets it.

| # | Pillar | Test |
|---|---|---|
| P1 | **Honest feedback.** The app tells the truth about your timing. | "If I play it perfectly, it says perfect. If it says I'm late, I am late." |
| P2 | **Deliberate-practice loop.** Short loops, instant feedback, repetition, incremental difficulty. | "I know what to fix on the next pass, and the app ramps the challenge when I'm ready." |
| P3 | **Progress made visible.** Days and weeks, not just this loop. | "I can see I'm better than last week, and at what." |
| P4 | **Your material.** Practice what you're actually learning. | "I can get the groove my teacher gave me into the app in under 5 minutes." |
| P5 | **Stay at the kit.** Low friction, flow, sticks in hand. | "I sit down, it's ready, and I never have to grab the mouse." |

## 3. How well it fulfills them today

```mermaid
quadrantChart
  title Pillar maturity vs. leverage
  x-axis Low maturity --> High maturity
  y-axis Low leverage --> High leverage
  quadrant-1 Protect
  quadrant-2 Invest here
  quadrant-3 Later
  quadrant-4 Polish
  P1 Honest feedback: [0.3, 0.95]
  P2 Practice loop: [0.55, 0.7]
  P3 Progress: [0.1, 0.75]
  P4 Your material: [0.25, 0.65]
  P5 Stay at kit: [0.35, 0.4]
```

### P1 Honest feedback: 2/5
**Works:** the per-note Correct/Early/Late/Miss coloring on a step grid, with raw hit
markers overlaid, is clear and immediately useful. The scoring core is pure and tested.

**Undermines trust:**
- **Frame-quantized input.** MIDI hits are stamped when the next frame runs (0–16.7ms
  late at 60fps). At 175 BPM (Basket Case) the "Correct" window is about ±26ms, so jitter
  alone can be about 60% of the window. The MIDI timestamp is captured and thrown away
  (issue #23).
- **Kira clock granularity.** `clock.time()` seen from the main thread advances in
  audio-buffer steps, which adds another few ms of jitter.
- **Latency math is inconsistent.** The UI converts seconds to quarter notes, but the
  grid is in 8th notes (off by 2×). Calibration returns ticks but saves them as seconds,
  and the sign convention is unclear (see ARCHITECTURE.md). Users get by with a
  hand-tuned "nudge."
- **Two scoring paths disagree.** The grid applies latency, but Gold Mode and the logged
  metrics don't. You can see all green and still not get Gold.
- **Extra hits are free.** Flailing on every 16th still scores 100%, which contradicts
  DESIGN.md's definition of "ace."
- **Windows are tempo-relative.** They get about 3× stricter from 60 to 180 BPM. This may
  be musically defensible, but it's implicit and it compounds the jitter problem at speed.
- **MIDI edge cases** (fixed in this audit): velocity-0 note-ons counted as hits, and
  1-byte realtime messages could panic the callback.

### P2 Deliberate-practice loop: 3/5
**Works:** loop playback with a metronome; the 5-loop emoji streak and score plot; Gold
Mode (3 perfect takes → +2 BPM) is a real adaptive mechanic; BPM is adjustable from the
keyboard.

**Missing:** tempo never steps *down*. There's no count-in or stop (#7), no notion of a
goal ("Use Me at 100 BPM"), and no feedback on *which* notes you consistently miss across
loops. Gold needs a 100% score, which, given the P1 jitter, can be noise-dominated at high
tempos.

### P3 Progress made visible: 1/5
Each completed loop writes `log/user_metric-<ms>.json` to the working directory with
`{time, score, bpm}`. There's no loop id, no per-instrument data, no raw hits, and no
in-app viewer. Nothing is restored on relaunch (#3). The founding design note ("I need to
collect all the data...") is still mostly unbuilt. This is the biggest gap between intent
and reality.

### P4 Your material: 2/5
There are 15 hand-authored JSON loops, compiled into the binary. The grid editor works,
but it **can't save** (SaveLoop is disabled). The file format only knows 6 of the 10
instruments and positions on an 8th-note grid. 16th-note grooves, toms, pedal hi-hat, 6/8
(#28), and swing (#20) can't be expressed. There's no import (#34, MIDI). New material
needs a code change and a rebuild.

### P5 Stay at the kit: 2/5
Auto-detection of four kits by name is good, and keyboard shortcuts exist. But only the
first MIDI port is used, unknown kits silently get the TD-27 map, and there's no
remapping UI (#24). Loop selection needs the mouse. The macOS binary is unsigned (the
README needs a security-settings screenshot). The web build exists, but MIDI there is
unverified. Only settings are remembered between runs (last loop, BPM, metronome,
volumes, hit offset); no practice history yet.

### Engineering health (enablers)
- ✅ Small, readable codebase with a sensible event architecture and CI (clippy, build,
  test). Pure scoring functions with tests.
- ⚠️ `game::process_user_events` takes 10 `&mut` parameters, and `UIState` is a big
  setter bag that clones all `user_hits` every frame (O(session length) per frame, plus
  accuracy recomputed for every note).
- ✅ ~~egui is a vendored fork pinned to `miniquad =0.4.5`, with a recurring egui panic
  (#26) and a sed-patched WASM shim.~~ Replaced by eframe in Pitch 05 phase 1 (2026-12).
- ⚠️ Floats for musical positions (#18). The `0.151` "hack" margin exists to dodge float
  equality.

**Overall:** the core interaction (loop, play, see per-note truth) is proven and fun. The
product is held back by **trust in its numbers** (P1) and **lack of memory** (P3). Both
are foundations that every higher-level feature (coaching, progression, content) would
build on.

## 4. Biggest levers

Ranked by (value unlocked × confidence) / cost:

1. **Make the timing trustworthy** (P1). Use MIDI arrival times, one coherent
   latency model in ms, one scoring path, penalize extras, and explicit windows. This
   multiplies the value of everything else, because a coach that misjudges you is worse
   than none. → [`pitches/01-trustworthy-timing.md`](pitches/01-trustworthy-timing.md)
2. **Record sessions as first-class data** (P3). Store raw hits plus per-take summaries
   with loop ids in an append-only journal. That unlocks personal bests, trend charts,
   tendency analysis, resume-where-you-left-off, and future coaching.
   → [`pitches/02-practice-journal.md`](pitches/02-practice-journal.md)
3. **Open the content pipe** (P4). Format v2 (all instruments, PPQ ticks, time
   signature, swing), saving from the editor, and importers (drumpatterns text, MIDI files,
   Groove MIDI Dataset). Without this, any user runs out of material in an hour.
   → [`pitches/03-groove-library.md`](pitches/03-groove-library.md)
4. **Turn Gold Mode into a coach** (P2). Tempo ladders that go up *and* down, gap-click,
   focus on the weakest voice, count-in/stop, and goals.
   → [`pitches/04-coach-mode.md`](pitches/04-coach-mode.md)
5. **Richer feedback signals** (P1/P2): per-voice timing tendencies ("snare rushes
   11ms"), consistency (SD), and dynamics (velocity is captured and discarded). The
   tendency readout is folded into pitch 02 as its first visible payoff.

Deliberately lower priority: visual polish/Figma pass, notation view (#33), full-track
support (#31), web distribution. All of these are worth doing *after* the numbers are
trustworthy and remembered.

## 5. Experiments worth running

Cheap, informative, and mostly reversible. Each one answers a question that changes what
we build next.

| # | Experiment | Effort | Question it answers |
|---|---|---|---|
| E1 | **MIDI arrival timestamps**: stamp hits with `Instant` in the midir callback and feed the existing `processing_delay` plumbing. Measure the before/after SD of offsets on a steady quarter-note pattern. | ½ day | How much of the "noise" in scores is ours rather than the player's? |
| E2 | **Tendency readout**: show mean signed offset (ms) and SD per instrument over the last N loops. | 1 day | Do players find microtiming insight motivating and actionable? (Validates the "honest coach" niche.) |
| E3 | **Penalize extras**: one-to-one hit↔note matching, with extras shown as gray "X" marks. Compare how fair the scores feel. | 1 day | Does stricter scoring feel fair or punishing? Does it fix #21? |
| E4 | **Gap click**: metronome and/or groove playback mutes for 1 of every N bars. | ½ day | Does training the internal clock beat always-on playback? |
| E5 | **Fade the grid**: target notes fade out as your streak grows (memorization mode). | ½ day | Is "learn it until you don't need the chart" a compelling progression? |
| E6 | **Hear yourself**: replay your last take through the drum samples, optionally layered over the target. | 1 day | Does audio replay of your own errors teach faster than colors? |
| E7 | **Groove MIDI Dataset import** (Magenta, CC BY 4.0): ship ~50 curated real-drummer grooves. | 2 days | Does a large library change how often and how long you practice? |
| E8 | **LLM practice summary**: feed one session's journal JSONL to Claude for a 5-line coaching note and a suggested next session. | ½ day (after #2) | Is narrative coaching on top of the data valuable, or gimmicky? |

## 6. Risky bets and unknowns (possible outsized value)

- **Acoustic drums via microphone.** Onset detection plus per-drum classification would
  open the product to most of the world's drummers (most don't own e-kits). It's hard:
  latency, bleed between drums, and classification accuracy. *Spike:* snare-only onset
  detection with `cpal` and spectral flux, compared against a MIDI ground truth recorded
  at the same time on an e-kit through its speakers. It either flops fast or changes the
  whole market.
- **Score "feel," not just the grid.** Let a loop declare a feel target (laid-back snare
  +15ms, swung 8ths at 62%, pushed hats) and score against *that*. No mainstream tool
  does this. It could become the signature feature for intermediate and advanced players,
  or it could confuse beginners. It depends on P1 being solid.
- **Generative, weakness-driven drills.** Use the journal to find your weakest voice or
  pattern (e.g. "16th kicks after the snare"), then procedurally generate ostinato
  variations that target it (DESIGN.md's "generative drills"). High upside, and it needs
  P3 and P4 first.
- **Platform: native vs. web-first.** (Pitch 05 moved native to eframe, which removed
  the forks and shim and keeps the web option open.) The vendored egui, the patched WASM shim, and
  #26 are a tax. A web-first app (WebMIDI event timestamps plus WebAudio scheduling) would
  remove install friction and give precise input timestamps for free. A native shell
  (Tauri) is possible later. Before committing, prototype by porting only the grid and
  the scoring core, keeping Rust → WASM for scoring. This is the riskiest choice in the
  list and could pay off most for distribution. Decide *after* pitch 01, because pitch 01
  tells us how good native timing can get.
- **Tempo-relative vs. absolute windows.** It's unknown which one matches how drummers
  perceive "tight." Make it a setting, record it in the journal, and let the data decide.
- **Unit of practice: infinite timeline vs. discrete "takes."** Today a session is one
  endless clock. Takes (count-in → N loops → stop → review) map better onto practice and
  data, but they change the feel. Coach Mode (pitch 04) is the place to test it.

## 7. Recommended sequence

```mermaid
flowchart LR
  A[01 Trustworthy Timing] --> B[02 Practice Journal]
  A --> D[04 Coach Mode]
  B --> D
  C[03 Groove Library] --> D
  B -.-> X1[E8 LLM coach]
  A -.-> X2[Spike: feel scoring]
  A -.-> X3[Spike: web-first port]
  C -.-> X4[Generative drills]
```

1. **01 Trustworthy Timing** (~1–2 weeks). Nothing else is meaningful without it.
2. **02 Practice Journal** (~1 week). Starts banking data immediately, and the tendency
   readout makes it visible.
3. **03 Groove Library** (~1–2 weeks, can run in parallel with 02).
4. **04 Coach Mode** (~2 weeks). Builds on all three.

## Appendix: Fixes made during this audit

- `Audio::set_bpm` used the unclamped BPM for the clock. Now it uses the clamped value.
- `schedule_note` floored fractional ticks, so off-grid notes would have played early.
  Now it passes `ClockTime.fraction`.
- MIDI: velocity-0 note-ons (note-offs) no longer count as hits. Messages shorter than 3
  bytes (Active Sensing, Clock) no longer index out of bounds in the callback. Note-offs
  are no longer stored, so they can't overwrite a same-frame hit. Added tests.
- Introduced `audio::TICKS_PER_QUARTER_NOTE` and documented the known inconsistencies
  inline (latency units, unused dev-tools margins, summary vs. grid latency, extras not
  penalized).
- Fixed clippy errors under the newer toolchain, so `just lint` is clean again.

## Status update (2026-11-30, after the follow-up work)

Most of Pitch 01 and several smaller findings have shipped (see `git log`):

| Finding | Status |
|---|---|
| Frame-quantized MIDI input; buffer-stepped clock | ✅ Hits are stamped on MIDI arrival and placed with `ClockEstimator` (~1.5ms jitter vs ~12ms raw, measured) |
| Latency unit/sign bugs; calibration in wrong units | ✅ A single `output_latency_ms`, applied once at record time. The legacy config is migrated exactly. Calibration uses the median of 8 taps |
| Grid vs. Gold Mode disagree | ✅ A single `judge_loop` path |
| Extra hits are free; one hit satisfies two notes (#21) | ✅ One-to-one matching; extras lower the score and block an ace |
| Tempo-relative windows | ✅ Windows in ms with a Strictness setting (legacy mode kept) |
| Dev-tools margins unused | ✅ Replaced by Strictness; dev tools show live windows |
| UI cost grows with session length | ✅ The UI gets only recent hits (sorted, binary search) |
| Loop JSON limited to 6 instruments; one bad file breaks launch | ✅ All 10 instruments; bad files are skipped |
| Alesis Nitro mapping incomplete; first MIDI port only; per-frame mapping/log spam | ✅ Fixed |
| Guided calibration modal; robot-drummer end-to-end harness | ⏳ Not done (see Pitch 01) |
| Progress over time (P3), content pipeline (P4), coaching (P2) | ⏳ Pitches 02–04 |

Revised scores: **P1 Honest feedback 2 → 4** (pending validation on a real kit),
**P4 Your material 2 → 2.5**. The rest are unchanged.

**Needs a human with a kit:** recalibrate once (`m` for the metronome, then tap `=` along
with it ~8 times). Then sanity-check that a steady groove you play well shows mostly
green and that Gold Mode triggers.

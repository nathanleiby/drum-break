/*
 Conversions between musical time (clock ticks) and real time (milliseconds).

 One Kira clock tick is one 8th note (see TICKS_PER_QUARTER_NOTE). All musical positions
 in the app (loop files, Voices, UserHit::clock_tick, the grid) are in ticks.
*/

/// The Kira clock ticks twice per quarter note, i.e. **one tick == one 8th note**.
///
/// Every "beat" value in the app is measured in these ticks, so a 16-"beat" loop is two
/// bars of 4/4. See GitHub issue #19 for the plan to re-base everything on quarter notes.
pub const TICKS_PER_QUARTER_NOTE: f64 = 2.;

pub fn ticks_per_second(bpm: f64) -> f64 {
    bpm * TICKS_PER_QUARTER_NOTE / 60.
}

pub fn ms_to_ticks(ms: f64, bpm: f64) -> f64 {
    ms / 1000. * ticks_per_second(bpm)
}

pub fn ticks_to_ms(ticks: f64, bpm: f64) -> f64 {
    ticks / ticks_per_second(bpm) * 1000.
}

/// Signed distance (in ticks) from `tick` to the nearest multiple of `grid`.
/// Positive means `tick` is after the grid point (late).
pub fn offset_from_grid(tick: f64, grid: f64) -> f64 {
    tick - (tick / grid).round() * grid
}

/// Horizontal position on the beat grid, in cells, of a tick (absolute or loop-relative).
///
/// Each beat is drawn at the *centre* of its cell: cell `c` covers ticks `[c − ½, c + ½)`.
/// A perfect hit lands mid-note, early hits on its left half and late hits on its right,
/// and the sound plays as the playhead crosses the middle of the note. Wraps to
/// `[0, beats_per_loop)`, so an early hit for the downbeat lands in cell 0.
pub fn grid_x(tick: f64, beats_per_loop: f64) -> f64 {
    (tick + 0.5).rem_euclid(beats_per_loop)
}

/// Ticks per bar (4/4 is assumed throughout).
pub const TICKS_PER_BAR: usize = 4 * TICKS_PER_QUARTER_NOTE as usize;

/// How prominent the grid line through an (integer) tick is.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum BeatLine {
    Bar,
    Quarter,
    Eighth,
}

pub fn beat_line(tick: usize) -> BeatLine {
    if tick.is_multiple_of(TICKS_PER_BAR) {
        BeatLine::Bar
    } else if tick.is_multiple_of(TICKS_PER_QUARTER_NOTE as usize) {
        BeatLine::Quarter
    } else {
        BeatLine::Eighth
    }
}

/// The count spoken at an (integer) tick: "1", "&", "2", "&", ... restarting every bar.
pub fn count_label(tick: usize) -> String {
    let per_quarter = TICKS_PER_QUARTER_NOTE as usize;
    if tick.is_multiple_of(per_quarter) {
        ((tick % TICKS_PER_BAR) / per_quarter + 1).to_string()
    } else {
        "&".to_string()
    }
}

/// Median of a slice (None if empty). Used for calibration, which must be robust to the
/// occasional stray tap.
pub fn median(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut v = values.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = v.len() / 2;
    Some(if v.len().is_multiple_of(2) {
        (v[mid - 1] + v[mid]) / 2.
    } else {
        v[mid]
    })
}

/// If the raw clock falls this far (seconds) behind the estimate, assume a discontinuity
/// (e.g. the clock was reset) and re-sync instead of waiting for it to catch up.
const MAX_ESTIMATE_LEAD_S: f64 = 0.1;

/// Length of the window over which the upper envelope is measured for drift correction.
/// Must be comfortably longer than one audio buffer.
const DRIFT_WINDOW_S: f64 = 0.5;
/// Minimum observations in a window before correcting drift (avoids acting on one sample).
const DRIFT_MIN_SAMPLES: u32 = 8;

/// Estimates the audio clock position at any instant, with sub-millisecond resolution.
///
/// Reading the Kira clock from the main thread gives a value that only advances once per
/// audio buffer (~5-20ms steps), and we only read it once per frame (~16ms). Stamping hits
/// with that reading adds up to a buffer + a frame of jitter.
///
/// Instead, each frame we `observe` the raw clock and extrapolate linearly from an anchor
/// at the known tempo. The anchor follows the *upper envelope* of raw readings: a raw value
/// above the prediction means the clock just stepped forward, so we re-anchor there. Raw
/// values below the prediction are usually just stale. But if the audio device clock runs
/// slightly slower than the system clock (tens of ppm is normal), the estimate would creep
/// ahead, so once per `DRIFT_WINDOW_S` we pull it back by the closest approach seen in that
/// window. Any constant offset this introduces (e.g. one buffer) is absorbed by latency
/// calibration; what matters is low jitter.
#[derive(Debug, Clone, Default)]
pub struct ClockEstimator {
    anchor_secs: f64,
    anchor_tick: f64,
    ticks_per_sec: f64,
    ticking: bool,
    initialized: bool,
    window_start_secs: f64,
    /// max(raw − predicted) during the current drift window (≤ 0 unless re-anchored).
    window_max_err: f64,
    window_samples: u32,
}

impl ClockEstimator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed one observation of the raw clock, taken at `now_secs` (monotonic seconds).
    pub fn observe(&mut self, now_secs: f64, raw_tick: f64, ticks_per_sec: f64, ticking: bool) {
        let state_changed = !self.initialized
            || ticking != self.ticking
            || (ticks_per_sec - self.ticks_per_sec).abs() > f64::EPSILON;
        if state_changed {
            // Keep continuity across tempo changes: start from the current estimate unless
            // the raw clock is ahead of it.
            let start = if self.initialized && self.ticking && ticking {
                self.tick_at(now_secs).max(raw_tick)
            } else {
                raw_tick
            };
            self.anchor(now_secs, start, ticks_per_sec, ticking);
            return;
        }
        if !ticking {
            self.anchor(now_secs, raw_tick, ticks_per_sec, ticking);
            return;
        }

        let predicted = self.tick_at(now_secs);
        let max_lead = MAX_ESTIMATE_LEAD_S * ticks_per_sec;
        if raw_tick > predicted || predicted - raw_tick > max_lead {
            self.anchor(now_secs, raw_tick, ticks_per_sec, ticking);
            return;
        }

        self.window_max_err = self.window_max_err.max(raw_tick - predicted);
        self.window_samples += 1;
        if now_secs - self.window_start_secs >= DRIFT_WINDOW_S
            && self.window_samples >= DRIFT_MIN_SAMPLES
        {
            // The raw clock never caught up to the estimate during the whole window, so the
            // estimate is running ahead: pull it back.
            self.anchor_tick += self.window_max_err;
            self.window_start_secs = now_secs;
            self.window_max_err = f64::NEG_INFINITY;
            self.window_samples = 0;
        }
    }

    fn anchor(&mut self, now_secs: f64, tick: f64, ticks_per_sec: f64, ticking: bool) {
        self.anchor_secs = now_secs;
        self.anchor_tick = tick;
        self.ticks_per_sec = ticks_per_sec;
        self.ticking = ticking;
        self.initialized = true;
        self.window_start_secs = now_secs;
        self.window_max_err = f64::NEG_INFINITY;
        self.window_samples = 0;
    }

    /// Estimated clock tick at `secs` (may be slightly in the past or future).
    pub fn tick_at(&self, secs: f64) -> f64 {
        if !self.ticking {
            return self.anchor_tick;
        }
        self.anchor_tick + (secs - self.anchor_secs) * self.ticks_per_sec
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Simulate a clock that only advances in `buffer_s` steps, observed at irregular
    /// frame times. The estimate should track true time (+ a constant) with tiny jitter.
    #[test]
    fn it_estimates_a_stepping_clock_with_low_jitter() {
        let tps = ticks_per_second(120.);
        let buffer_s = 512. / 48_000.; // ~10.7ms
        let raw_at = |t: f64| ((t / buffer_s).floor() + 1.) * buffer_s * tps; // renders ahead

        let mut est = ClockEstimator::new();
        let mut t = 0.;
        let mut errors_ms = vec![];
        let mut naive_errors_ms = vec![];
        let mut i = 0u64;
        while t < 5. {
            // frame times jitter between ~14 and ~19ms
            t += 0.014 + ((i * 7919) % 50) as f64 / 10_000.;
            i += 1;
            est.observe(t, raw_at(t), tps, true);
            if t > 0.5 {
                // a hit arriving mid-frame
                let hit_t = t + 0.007;
                errors_ms.push(ticks_to_ms(est.tick_at(hit_t) - hit_t * tps, 120.));
                naive_errors_ms.push(ticks_to_ms(raw_at(t + 0.016) - hit_t * tps, 120.));
            }
        }
        let spread = |v: &[f64]| {
            v.iter().cloned().fold(f64::MIN, f64::max) - v.iter().cloned().fold(f64::MAX, f64::min)
        };
        assert!(
            spread(&errors_ms) < 1.0,
            "estimator spread {}ms",
            spread(&errors_ms)
        );
        assert!(
            spread(&naive_errors_ms) > 10.0,
            "naive spread {}ms",
            spread(&naive_errors_ms)
        );
    }

    /// An audio clock running 100ppm slow (vs. the system clock) over a 10 minute session
    /// must not accumulate error or cause a large jump.
    #[test]
    fn it_tracks_slow_audio_clock_drift() {
        let tps = ticks_per_second(120.);
        let buffer_s = 0.023;
        let rate = 1. - 100e-6;
        let raw_at = |t: f64| ((t * rate / buffer_s).floor() + 1.) * buffer_s * tps;

        let mut est = ClockEstimator::new();
        let mut t = 0.;
        let mut prev_est: Option<f64> = None;
        let mut max_err_ms: f64 = 0.;
        while t < 600. {
            t += 0.0167;
            est.observe(t, raw_at(t), tps, true);
            let e = est.tick_at(t);
            if let (Some(p), true) = (prev_est, t > 1.) {
                let jump_ms = ticks_to_ms(e - p, 120.) - 16.7;
                assert!(jump_ms.abs() < 2., "jump of {jump_ms}ms at t={t}");
            }
            prev_est = Some(e);
            if t > 1. {
                // error vs. the true audio position (top of the current buffer)
                let truth = (t * rate + buffer_s) * tps;
                max_err_ms = max_err_ms.max(ticks_to_ms(e - truth, 120.).abs());
            }
        }
        assert!(max_err_ms < buffer_s * 1000., "max error {max_err_ms}ms");
    }

    #[test]
    fn it_holds_still_while_paused_and_resyncs_on_jumps() {
        let mut est = ClockEstimator::new();
        est.observe(1.0, 8.0, 4.0, false);
        assert_eq!(est.tick_at(5.0), 8.0);

        est.observe(2.0, 8.0, 4.0, true);
        assert_eq!(est.tick_at(2.5), 10.0);

        // clock reset to 0 (e.g. a stop): re-sync rather than ignoring the stale-looking value
        est.observe(3.0, 0.0, 4.0, true);
        assert_eq!(est.tick_at(3.0), 0.0);
    }

    #[test]
    fn it_stays_continuous_across_tempo_changes() {
        let mut est = ClockEstimator::new();
        est.observe(0.0, 0.0, 4.0, true);
        est.observe(1.0, 3.9, 4.0, true); // stale raw reading; estimate is 4.0
        est.observe(1.0, 3.9, 8.0, true); // tempo doubles
        assert_eq!(est.tick_at(1.0), 4.0);
        assert_eq!(est.tick_at(1.5), 8.0);
    }

    #[test]
    fn it_converts_ms_and_ticks() {
        // 120 BPM => 4 ticks (8ths) per second => 250ms per tick
        assert_eq!(ms_to_ticks(250., 120.), 1.);
        assert_eq!(ticks_to_ms(1., 120.), 250.);
        assert!((ticks_to_ms(ms_to_ticks(37.5, 173.), 173.) - 37.5).abs() < 1e-9);
    }

    #[test]
    fn it_computes_offset_from_grid() {
        assert!((offset_from_grid(4.1, 2.) - 0.1).abs() < 1e-9);
        assert!((offset_from_grid(3.9, 2.) + 0.1).abs() < 1e-9);
        assert!((offset_from_grid(-0.1, 2.) + 0.1).abs() < 1e-9);
    }

    #[test]
    fn it_centres_beats_in_grid_cells() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(close(grid_x(0., 16.), 0.5));
        assert!(close(grid_x(3., 16.), 3.5));
        // early/late hits stay inside their note's cell
        assert!(close(grid_x(2.8, 16.), 3.3));
        assert!(close(grid_x(3.2, 16.), 3.7));
        // an early downbeat hit (negative, or just before the loop end) lands in cell 0
        assert!(close(grid_x(-0.2, 16.), 0.3));
        assert!(close(grid_x(15.8, 16.), 0.3));
        assert!(close(grid_x(15.4, 16.), 15.9));
        // absolute ticks in later loops
        assert!(close(grid_x(16., 16.), 0.5));
        assert!(close(grid_x(37., 16.), 5.5));
    }

    #[test]
    fn it_labels_beats() {
        assert_eq!(beat_line(0), BeatLine::Bar);
        assert_eq!(beat_line(1), BeatLine::Eighth);
        assert_eq!(beat_line(2), BeatLine::Quarter);
        assert_eq!(beat_line(8), BeatLine::Bar);
        let counts: Vec<String> = (0..10).map(count_label).collect();
        assert_eq!(counts, ["1", "&", "2", "&", "3", "&", "4", "&", "1", "&"]);
    }

    #[test]
    fn it_computes_median() {
        assert_eq!(median(&[]), None);
        assert_eq!(median(&[3., 1., 2.]), Some(2.));
        assert_eq!(median(&[4., 1., 3., 2.]), Some(2.5));
        assert_eq!(median(&[10., 11., 12., 400.]), Some(11.5));
    }
}

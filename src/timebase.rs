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

/// Median of a slice (None if empty). Used for calibration, which must be robust to the
/// occasional stray tap.
pub fn median(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut v = values.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = v.len() / 2;
    Some(if v.len() % 2 == 0 {
        (v[mid - 1] + v[mid]) / 2.
    } else {
        v[mid]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn it_computes_median() {
        assert_eq!(median(&[]), None);
        assert_eq!(median(&[3., 1., 2.]), Some(2.));
        assert_eq!(median(&[4., 1., 3., 2.]), Some(2.5));
        assert_eq!(median(&[10., 11., 12., 400.]), Some(11.5));
    }
}

/*
  Computes score by comparing timings of user's hits vs desired hits.

  There is exactly one scoring path: `judge_loop`. The beat grid, the Gold Mode panel and
  loop completion (Gold Mode / metrics) all call it, so they can never disagree.

  All positions are in clock ticks (8th notes, see timebase.rs), and user hits are already
  in *heard* time (corrected for output latency when recorded).
*/

use crate::{
    consts::{UserHit, ALL_INSTRUMENTS},
    voices::{Instrument, Voices},
};

#[derive(Debug, PartialEq, Copy, Clone)]
pub enum Accuracy {
    Correct,
    Early,
    Late,
    Miss,
    /// The note's window hasn't passed yet.
    Unknown,
}

// TODO: consider using Decimal type for exact math on beats.
// - Floating point math has comparison/equality challenges
// - Can't hash floating point numbers out of the gate

// Default windows, in *ticks* (8th notes), so they scale with tempo: at 60 BPM,
// CORRECT_MARGIN ≈ ±76ms; at 180 BPM it is ≈ ±25ms.
pub const CORRECT_MARGIN: f64 = 0.151; // TODO: hacky fix 0.15 -> 0.151 due to floating point comparison. let's try Decimal later
pub const MISS_MARGIN: f64 = 0.3;

/// Timing windows, in ticks. A hit within `correct` of a note is Correct; within `miss`
/// it is Early/Late; further away it can't be matched to that note.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimingWindows {
    pub correct: f64,
    pub miss: f64,
}

impl Default for TimingWindows {
    fn default() -> Self {
        Self {
            correct: CORRECT_MARGIN,
            miss: MISS_MARGIN,
        }
    }
}

impl TimingWindows {
    fn classify(&self, offset: f64) -> Accuracy {
        if offset.abs() <= self.correct {
            Accuracy::Correct
        } else if offset < 0. {
            Accuracy::Early
        } else {
            Accuracy::Late
        }
    }
}

/// Result for one desired note.
#[derive(Debug, Clone, PartialEq)]
pub struct NoteResult {
    pub instrument: Instrument,
    /// Loop-relative position of the note.
    pub beat: f64,
    pub accuracy: Accuracy,
    /// Signed distance (ticks) of the matched hit; positive = late.
    pub offset: Option<f64>,
}

/// Result for one user hit.
#[derive(Debug, Clone, PartialEq)]
pub struct HitResult {
    pub instrument: Instrument,
    /// Loop-relative position of the hit. In `[-miss, beats_per_loop - miss)`, so it can be
    /// slightly negative for an early hit on the downbeat.
    pub beat: f64,
    /// Accuracy of the note this hit was matched to, or None if it's an extra hit.
    pub accuracy: Option<Accuracy>,
}

#[derive(Debug, Clone, Default)]
pub struct LoopResult {
    pub notes: Vec<NoteResult>,
    pub hits: Vec<HitResult>,
}

impl LoopResult {
    pub fn count(&self, acc: Accuracy) -> usize {
        self.notes.iter().filter(|n| n.accuracy == acc).count()
    }

    /// Hits that didn't match any note (wrong drum, double hits, flams on single notes...).
    pub fn extras(&self) -> usize {
        self.hits.iter().filter(|h| h.accuracy.is_none()).count()
    }

    /// Ratio from 0 to 1. Near-hits count half, and extra hits count against you:
    /// `(correct + 0.5 × (early + late)) / (notes + extras)`.
    pub fn score(&self) -> f64 {
        let denominator = self.notes.len() + self.extras();
        if denominator == 0 {
            return 0.;
        }
        let close = self.count(Accuracy::Early) + self.count(Accuracy::Late);
        (self.count(Accuracy::Correct) as f64 + 0.5 * close as f64) / denominator as f64
    }

    /// "Ace" per DESIGN.md: every note Correct and no extra hits.
    pub fn is_ace(&self) -> bool {
        !self.notes.is_empty()
            && self.count(Accuracy::Correct) == self.notes.len()
            && self.extras() == 0
    }
}

/// Which loop a hit at `clock_tick` belongs to. Hits up to `lead` ticks before a loop's
/// downbeat belong to that loop, since they could be early or on-time hits for beat 0.
pub fn loop_index_for_tick(clock_tick: f64, beats_per_loop: usize, lead: f64) -> i64 {
    ((clock_tick + lead) / beats_per_loop as f64).floor() as i64
}

/// Judge one loop of play.
///
/// - `loop_idx`: which loop (hits are selected with `loop_index_for_tick`, lead = `windows.miss`)
/// - `heard_until`: loop-relative position heard so far; notes whose window hasn't fully
///   passed and have no hit yet are `Unknown`. Pass `f64::INFINITY` for a finished loop.
///
/// Matching is one-to-one per instrument: all (hit, note) pairs within the miss window are
/// considered closest-first, and each hit and each note is used at most once. Unmatched
/// notes are misses; unmatched hits are extras.
pub fn judge_loop(
    user_hits: &[UserHit],
    voices: &Voices,
    loop_idx: i64,
    beats_per_loop: usize,
    windows: &TimingWindows,
    heard_until: f64,
) -> LoopResult {
    let loop_start = loop_idx as f64 * beats_per_loop as f64;
    let mut result = LoopResult::default();

    for ins in ALL_INSTRUMENTS.iter() {
        let hits: Vec<f64> = user_hits
            .iter()
            .filter(|h| {
                h.instrument == *ins
                    && loop_index_for_tick(h.clock_tick, beats_per_loop, windows.miss) == loop_idx
            })
            .map(|h| h.clock_tick - loop_start)
            .collect();
        let notes = voices.get_instrument_beats(ins);

        // candidate pairs, closest first
        let mut pairs: Vec<(f64, usize, usize)> = vec![];
        for (hi, h) in hits.iter().enumerate() {
            for (ni, n) in notes.iter().enumerate() {
                let offset = h - n;
                if offset.abs() <= windows.miss {
                    pairs.push((offset, hi, ni));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));

        let mut hit_match: Vec<Option<Accuracy>> = vec![None; hits.len()];
        let mut note_match: Vec<Option<f64>> = vec![None; notes.len()];
        for (offset, hi, ni) in pairs {
            if hit_match[hi].is_none() && note_match[ni].is_none() {
                hit_match[hi] = Some(windows.classify(offset));
                note_match[ni] = Some(offset);
            }
        }

        for (ni, note) in notes.iter().enumerate() {
            let accuracy = match note_match[ni] {
                Some(offset) => windows.classify(offset),
                None if heard_until > note + windows.miss => Accuracy::Miss,
                None => Accuracy::Unknown,
            };
            result.notes.push(NoteResult {
                instrument: *ins,
                beat: *note,
                accuracy,
                offset: note_match[ni],
            });
        }
        for (hi, beat) in hits.iter().enumerate() {
            result.hits.push(HitResult {
                instrument: *ins,
                beat: *beat,
                accuracy: hit_match[hi],
            });
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::consts::DEFAULT_BEATS_PER_LOOP;

    const L: usize = DEFAULT_BEATS_PER_LOOP;

    fn kick_on(beats: &[f64]) -> Voices {
        let mut v = Voices::new();
        for b in beats {
            v.toggle_beat(Instrument::Kick, *b);
        }
        v
    }

    fn kicks(ticks: &[f64]) -> Vec<UserHit> {
        ticks
            .iter()
            .map(|t| UserHit::new(Instrument::Kick, *t))
            .collect()
    }

    fn judge_at(hits: &[UserHit], notes: &[f64], loop_idx: i64, heard_until: f64) -> LoopResult {
        judge_loop(
            hits,
            &kick_on(notes),
            loop_idx,
            L,
            &TimingWindows::default(),
            heard_until,
        )
    }

    fn judge(hits: &[f64], notes: &[f64]) -> LoopResult {
        judge_at(&kicks(hits), notes, 0, f64::INFINITY)
    }

    fn accs(r: &LoopResult) -> Vec<Accuracy> {
        r.notes.iter().map(|n| n.accuracy).collect()
    }

    #[test]
    fn it_classifies_a_single_hit_against_the_windows() {
        use Accuracy::*;
        let late = CORRECT_MARGIN + (MISS_MARGIN - CORRECT_MARGIN) / 2.;
        for (hit, expected) in [
            (0.0, Correct),
            (CORRECT_MARGIN, Correct),
            (-CORRECT_MARGIN, Correct),
            (late, Late),
            (-late, Early),
            (MISS_MARGIN, Late),
            (-MISS_MARGIN, Early),
        ] {
            assert_eq!(
                accs(&judge(&[4. + hit], &[4.])),
                vec![expected],
                "hit {hit}"
            );
        }

        let r = judge(&[4. + MISS_MARGIN + 1e-9], &[4.]);
        assert_eq!(accs(&r), vec![Miss]);
        assert_eq!(r.extras(), 1);
    }

    #[test]
    fn it_matches_early_hits_before_the_downbeat_to_beat_zero() {
        // a hit just before loop 1 starts belongs to loop 1's beat 0
        let hits = kicks(&[L as f64 - 0.1]);
        let r = judge_at(&hits, &[0.], 1, f64::INFINITY);
        assert_eq!(accs(&r), vec![Accuracy::Correct]);
        assert!((r.notes[0].offset.unwrap() + 0.1).abs() < 1e-9);

        // ...and not to loop 0
        let r = judge_at(&hits, &[0.], 0, f64::INFINITY);
        assert_eq!(accs(&r), vec![Accuracy::Miss]);
    }

    #[test]
    fn it_uses_each_hit_at_most_once() {
        // one hit between two close notes must not satisfy both
        let r = judge(&[0.5], &[0.25, 0.75]);
        assert_eq!(r.count(Accuracy::Miss), 1);
        assert_eq!(r.extras(), 0);
    }

    #[test]
    fn it_counts_double_hits_as_extras() {
        // issue #21: two hits near one note => 1 correct + 1 extra, and the closest wins
        let r = judge(&[2.1, 2.0], &[2.]);
        assert_eq!(accs(&r), vec![Accuracy::Correct]);
        assert_eq!(r.notes[0].offset, Some(0.0));
        assert_eq!(r.extras(), 1);
        assert!(!r.is_ace());
        assert_eq!(r.score(), 0.5);
    }

    #[test]
    fn it_penalizes_flailing() {
        let every_16th: Vec<f64> = (0..32).map(|i| i as f64 * 0.5).collect();
        let r = judge(&every_16th, &[0., 4., 8., 12.]);
        assert_eq!(r.count(Accuracy::Correct), 4);
        assert_eq!(r.extras(), 28);
        assert!(r.score() < 0.2);
    }

    #[test]
    fn it_aces_a_perfect_loop() {
        let r = judge(&[0., 4., 8., 12.], &[0., 4., 8., 12.]);
        assert!(r.is_ace());
        assert_eq!(r.score(), 1.);
    }

    #[test]
    fn it_marks_unheard_notes_as_unknown() {
        let r = judge_at(&kicks(&[0.]), &[0., 8.], 0, 4.);
        assert_eq!(accs(&r), vec![Accuracy::Correct, Accuracy::Unknown]);
    }

    #[test]
    fn it_ignores_other_loops_and_counts_wrong_drums_as_extras() {
        let mut hits = kicks(&[0., L as f64 + 4.]);
        hits.push(UserHit::new(Instrument::Snare, 4.));
        let r = judge_at(&hits, &[0., 4.], 0, f64::INFINITY);
        assert_eq!(accs(&r), vec![Accuracy::Correct, Accuracy::Miss]);
        assert_eq!(r.extras(), 1); // the stray snare
    }
}

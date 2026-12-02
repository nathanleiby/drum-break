/*
  Drum notation rules for the staff view: where each instrument sits on the staff, which
  voice it's written in, and how each beat of a voice is written (notes, beams, rests).

  Positions are in ticks (8th notes, see timebase.rs), so a quarter note is two ticks.
*/

use crate::{timebase::TICKS_PER_QUARTER_NOTE, voices::Instrument};

/// Staff position, in half-spaces above the bottom line (E4 = 0, so the five lines are at
/// 0, 2, 4, 6, 8). The common drum key (e.g. Weinberg's / PAS): kick in the bottom space,
/// snare in the third space, toms around it, cymbals on and above the top line.
pub fn staff_step(ins: Instrument) -> i32 {
    match ins {
        Instrument::Crash => 10, // A5, ledger line above
        Instrument::OpenHihat | Instrument::ClosedHihat => 9, // G5, above the staff
        Instrument::Ride => 8,   // F5, top line
        Instrument::Tom1 => 7,   // E5
        Instrument::Tom2 => 6,   // D5
        Instrument::Snare => 5,  // C5
        Instrument::Tom3 => 3,   // A4
        Instrument::Kick => 1,   // F4
        Instrument::PedalHiHat => -1, // D4, below the staff
    }
}

/// Drum parts are usually written in two voices: hands with stems up, feet with stems down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voice {
    Hands,
    Feet,
}

pub fn voice(ins: Instrument) -> Voice {
    match ins {
        Instrument::Kick | Instrument::PedalHiHat => Voice::Feet,
        _ => Voice::Hands,
    }
}

/// How one voice is written for one beat (quarter note).
#[derive(Debug, Clone, PartialEq)]
pub enum BeatFigure {
    /// Nothing played: a quarter rest.
    Rest,
    /// One note on the beat, held to the next beat: a quarter note.
    Quarter,
    /// Nothing on the beat, one note after it: an 8th rest, then a flagged 8th note.
    RestThenEighth,
    /// Several notes in the beat, beamed together.
    Beamed,
}

/// The figure for a beat, given the distinct onsets (ticks, relative to the beat, in
/// `[0, TICKS_PER_QUARTER_NOTE)`) of the voice within it.
pub fn beat_figure(onsets: &[f64]) -> BeatFigure {
    match onsets {
        [] => BeatFigure::Rest,
        [t] if *t == 0. => BeatFigure::Quarter,
        [_] => BeatFigure::RestThenEighth,
        _ => BeatFigure::Beamed,
    }
}

/// The beat (quarter note index) containing a tick.
pub fn beat_of(tick: f64) -> i64 {
    (tick / TICKS_PER_QUARTER_NOTE).floor() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_writes_each_beat_with_the_right_figure() {
        assert_eq!(beat_figure(&[]), BeatFigure::Rest);
        assert_eq!(beat_figure(&[0.]), BeatFigure::Quarter);
        assert_eq!(beat_figure(&[1.]), BeatFigure::RestThenEighth);
        assert_eq!(beat_figure(&[0., 1.]), BeatFigure::Beamed);
        // off-grid positions (e.g. 16ths in a hand-written loop) still beam
        assert_eq!(beat_figure(&[0., 0.5, 1.]), BeatFigure::Beamed);
        assert_eq!(beat_figure(&[0.5]), BeatFigure::RestThenEighth);
    }

    #[test]
    fn it_groups_ticks_into_beats() {
        assert_eq!(beat_of(0.), 0);
        assert_eq!(beat_of(1.), 0);
        assert_eq!(beat_of(2.), 1);
        assert_eq!(beat_of(15.), 7);
        assert_eq!(beat_of(-1.), -1);
    }

    #[test]
    fn feet_are_written_below_hands() {
        assert_eq!(voice(Instrument::Kick), Voice::Feet);
        assert_eq!(voice(Instrument::Snare), Voice::Hands);
        assert!(staff_step(Instrument::Kick) < staff_step(Instrument::Snare));
        assert!(staff_step(Instrument::Snare) < staff_step(Instrument::ClosedHihat));
        assert!(staff_step(Instrument::ClosedHihat) < staff_step(Instrument::Crash));
    }
}

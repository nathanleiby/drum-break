//
// UI
//

use crate::voices::Instrument;

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub const WINDOW_WIDTH: i32 = 1280;
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub const WINDOW_HEIGHT: i32 = 720;

pub const DEFAULT_BEATS_PER_LOOP: usize = 16;

//
// Audio
//
// TODO: I notice that if the BPM is high in a web build (like 180) it seems like things are hiccuping. Maybe could schedule further ahead?
// pub const TICK_SCHEDULE_AHEAD: f64 = 4.; // schedule audio this many (N) ticks ahead of time (i.e. N seconds ahead if at 60bpm)
pub const TICK_SCHEDULE_AHEAD: f64 = 2.; // schedule audio this many (N) ticks ahead of time (i.e. N seconds ahead if at 60bpm)

// General use
pub const ALL_INSTRUMENTS: [Instrument; 10] = [
    Instrument::Crash,
    Instrument::Ride,
    Instrument::OpenHihat,
    Instrument::ClosedHihat,
    Instrument::Tom1,
    Instrument::Tom2,
    Instrument::Tom3,
    Instrument::Snare,
    Instrument::Kick,
    Instrument::PedalHiHat,
];

/// MOVED FROM AUDIO
#[derive(Debug, Clone)]
pub struct UserHit {
    pub instrument: Instrument,
    /// Absolute position in clock ticks, in *heard* time (corrected for output latency).
    pub clock_tick: f64,
}

impl UserHit {
    pub fn new(instrument: Instrument, clock_tick: f64) -> Self {
        Self {
            instrument,
            clock_tick,
        }
    }
}

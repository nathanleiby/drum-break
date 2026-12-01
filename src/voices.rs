/*
  Data structures describing the notes to be played on each instrument.
*/
use serde::{Deserialize, Serialize};

use crate::consts::ALL_INSTRUMENTS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Instrument {
    ClosedHihat,
    Snare,
    Kick,
    OpenHihat,
    PedalHiHat,
    Ride,
    // RideBell,
    Tom1,
    Tom2,
    Tom3,
    Crash,
}

/// Voice represents the notes to be played on an instrument.
#[derive(Debug, Clone)]
pub struct Voice {
    instrument: Instrument,
    beat_timings: Vec<f64>,
}

impl Voice {
    pub fn new(instrument: Instrument) -> Self {
        Self {
            instrument,
            beat_timings: vec![],
        }
    }
}

/// The on-disk (loop JSON) representation of the notes for each instrument, in ticks.
///
/// Every field is optional in the file, so loops only need to list the instruments they use.
#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct VoicesFromJSON {
    closed_hihat: Vec<f64>,
    snare: Vec<f64>,
    kick: Vec<f64>,
    open_hihat: Vec<f64>,
    ride: Vec<f64>,
    crash: Vec<f64>,
    tom1: Vec<f64>,
    tom2: Vec<f64>,
    tom3: Vec<f64>,
    pedal_hihat: Vec<f64>,
}

impl VoicesFromJSON {
    fn new() -> Self {
        Self::default()
    }

    pub fn new_mock() -> Self {
        let mut voices = VoicesFromJSON::new();
        voices.closed_hihat = vec![1.0, 3.0];
        voices
    }
}

/// Voices represents the notes to be played on each instrument.
#[derive(Debug, Clone)]
pub struct Voices {
    data: Vec<Voice>,
}

impl Voices {
    pub fn new() -> Self {
        let mut data = vec![];
        for ins in ALL_INSTRUMENTS.iter() {
            data.push(Voice::new(*ins))
        }
        Self { data }
    }

    pub fn new_from_voices_old_model(vo: &VoicesFromJSON) -> Self {
        let mut data = vec![];
        for ins in ALL_INSTRUMENTS.iter() {
            let beat_timings = match ins {
                Instrument::ClosedHihat => vo.closed_hihat.clone(),
                Instrument::Snare => vo.snare.clone(),
                Instrument::Kick => vo.kick.clone(),
                Instrument::OpenHihat => vo.open_hihat.clone(),
                Instrument::Ride => vo.ride.clone(),
                Instrument::Crash => vo.crash.clone(),
                Instrument::Tom1 => vo.tom1.clone(),
                Instrument::Tom2 => vo.tom2.clone(),
                Instrument::Tom3 => vo.tom3.clone(),
                Instrument::PedalHiHat => vo.pedal_hihat.clone(),
            };
            data.push(Voice {
                instrument: *ins,
                beat_timings,
            });
        }
        Self { data }
    }

    pub fn toggle_beat(&mut self, ins: Instrument, beat: f64) {
        let ins_vec = self.get_instrument_beats_mut(&ins);
        if let Some(pos) = ins_vec.iter().position(|x| *x == beat) {
            ins_vec.remove(pos);
        } else {
            ins_vec.push(beat);
        }
    }

    pub fn get_instrument_beats(&self, ins: &Instrument) -> &Vec<f64> {
        if let Some(pos) = self.data.iter().position(|x| x.instrument == *ins) {
            &self.data[pos].beat_timings
        } else {
            panic!("couldn't find instrument, though ALL_INSTRUMENTS should be present");
        }
    }

    fn get_instrument_beats_mut(&mut self, ins: &Instrument) -> &mut Vec<f64> {
        if let Some(pos) = self.data.iter().position(|x| x.instrument == *ins) {
            &mut self.data[pos].beat_timings
        } else {
            panic!("couldn't find instrument, though ALL_INSTRUMENTS should be present");
        }
    }

    pub fn get_audio_file_for_instrument(ins: &Instrument) -> &str {
        // TODO: verify required sound files exist on startup- right now it fails during runtime
        match ins {
            Instrument::ClosedHihat => "assets/sounds/closed-hihat.wav",
            Instrument::Snare => "assets/sounds/snare.wav",
            Instrument::Kick => "assets/sounds/kick.wav",
            Instrument::OpenHihat => "assets/sounds/open-hihat.wav",
            Instrument::Ride => "assets/sounds/ride.wav",
            Instrument::Crash => "assets/sounds/crash.wav",
            Instrument::Tom1 => "assets/sounds/tom-hi.wav",
            Instrument::Tom2 => "assets/sounds/tom-med.wav",
            Instrument::Tom3 => "assets/sounds/tom-low.wav",
            Instrument::PedalHiHat => "assets/sounds/pedal-hihat.wav",
            // Instrument::Metronome => "assets/sounds/click.wav",
        }
    }
}

/// Loop is the full information required to play a loop. It can be read/written to a file.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Loop {
    pub bpm: usize,
    pub length_in_beats: usize,
    pub voices: VoicesFromJSON,
}

// Loops are embedded with include_dir! at runtime; reading from disk is only used by tests.
#[cfg(test)]
impl Loop {
    pub fn new_from_file(path: &str) -> Result<Self, Box<dyn std::error::Error>> {
        // load file at path
        let f = std::fs::File::open(path)?;
        let out: Self = serde_json::from_reader(f)?;
        Ok(out)
    }
}
#[cfg(test)]
mod tests {
    use crate::voices::{Instrument, Loop, Voices};

    #[test]
    fn it_can_load_a_loop_from_file() {
        let result = Loop::new_from_file("assets/loops/samba.json");
        let loop_data = result.unwrap();
        assert_eq!(loop_data.bpm, 120);
        assert_eq!(loop_data.length_in_beats, 16);
        let voices = Voices::new_from_voices_old_model(&loop_data.voices);
        assert_eq!(
            voices.get_instrument_beats(&Instrument::ClosedHihat).len(),
            12
        );
        assert_eq!(voices.get_instrument_beats(&Instrument::Snare).len(), 7);

        assert_eq!(voices.get_instrument_beats(&Instrument::Kick).len(), 8);
        assert_eq!(voices.get_instrument_beats(&Instrument::OpenHihat).len(), 4);
        assert_eq!(voices.get_instrument_beats(&Instrument::Ride).len(), 0);
    }

    #[test]
    fn it_loads_all_instruments_and_tolerates_missing_ones() {
        let json = r#"{"bpm": 90, "length_in_beats": 8, "voices": {
            "kick": [0.0], "tom1": [6.0], "tom3": [7.0, 7.5], "pedal_hihat": [1.0, 3.0]
        }}"#;
        let loop_data: Loop = serde_json::from_str(json).unwrap();
        let voices = Voices::new_from_voices_old_model(&loop_data.voices);
        assert_eq!(voices.get_instrument_beats(&Instrument::Kick), &vec![0.0]);
        assert_eq!(voices.get_instrument_beats(&Instrument::Tom1), &vec![6.0]);
        assert_eq!(voices.get_instrument_beats(&Instrument::Tom3).len(), 2);
        assert_eq!(
            voices.get_instrument_beats(&Instrument::PedalHiHat).len(),
            2
        );
        assert!(voices.get_instrument_beats(&Instrument::Snare).is_empty());
    }

    #[test]
    fn all_builtin_loops_parse() {
        for entry in std::fs::read_dir("assets/loops").unwrap() {
            let path = entry.unwrap().path();
            Loop::new_from_file(path.to_str().unwrap())
                .unwrap_or_else(|e| panic!("{path:?} failed to parse: {e}"));
        }
    }
}

/*
  Capture user input from midi. convert it into events.

  This is stateful because it depends on setting up a connection to a midi input,
  and flushing the internally stored events after the have been consumed via process().
*/

use std::collections::HashSet;

use web_time::Instant;

use crate::{consts::*, events::Events, midi::MidiInput, voices::Instrument};

pub struct MidiInputHandler {
    midi_input: Option<MidiInput>,
}

impl MidiInputHandler {
    pub fn new() -> Self {
        let mut midi_input = MidiInput::new();
        match midi_input {
            Some(ref mut midi_input) => {
                midi_input.connect();
            }
            None => log::warn!("warning: no midi input device found"),
        }

        Self { midi_input }
    }

    pub fn refresh_connected_device(&mut self) {
        let mut midi_input = MidiInput::new();
        match midi_input {
            Some(ref mut midi_input) => {
                midi_input.connect();
            }
            None => log::warn!("warning: no midi input device found"),
        }

        self.midi_input = midi_input;
    }

    pub fn attached_device_name(&self) -> &str {
        if let Some(midi_input) = &self.midi_input {
            midi_input.get_device_name()
        } else {
            "none"
        }
    }

    /// convert any user input since the last frame into Events
    ///
    /// Each hit carries the instant its MIDI message arrived, so Audio can place it on the
    /// clock precisely instead of at frame time.
    pub fn process(&mut self) -> Vec<Events> {
        let Some(midi_input) = &self.midi_input else {
            return vec![];
        };
        get_midi_hits(midi_input)
            .into_iter()
            .map(|(instrument, at)| Events::UserHit { instrument, at })
            .collect()
    }
}

struct InputConfigMidi {
    kick: HashSet<u8>,
    snare: HashSet<u8>,
    closed_hi_hat: HashSet<u8>,
    open_hi_hat: HashSet<u8>,
    ride: HashSet<u8>,
    crash: HashSet<u8>,
    tom_1: HashSet<u8>,
    tom_2: HashSet<u8>,
    tom_3: HashSet<u8>,
    pedal_hihat: HashSet<u8>,
}

impl InputConfigMidi {
    pub fn get_note_numbers(&self, ins: &Instrument) -> &HashSet<u8> {
        match ins {
            Instrument::ClosedHihat => &self.closed_hi_hat,
            Instrument::Snare => &self.snare,
            Instrument::Kick => &self.kick,
            Instrument::OpenHihat => &self.open_hi_hat,
            Instrument::Ride => &self.ride,
            Instrument::Crash => &self.crash,
            Instrument::Tom1 => &self.tom_1,
            Instrument::Tom2 => &self.tom_2,
            Instrument::Tom3 => &self.tom_3,
            Instrument::PedalHiHat => &self.pedal_hihat,
        }
    }
}

fn get_midi_hits(midi_input: &MidiInput) -> Vec<(Instrument, Instant)> {
    let mut out = vec![];

    // midi device: "MPK Mini Mk II"
    let mpk_mini_mk_ii = InputConfigMidi {
        closed_hi_hat: HashSet::from_iter(vec![44, 48]),
        snare: HashSet::from_iter(vec![45, 49]),
        kick: HashSet::from_iter(vec![46, 50]),
        open_hi_hat: HashSet::from_iter(vec![47, 51]),
        ride: HashSet::from_iter(vec![]),
        crash: HashSet::from_iter(vec![]),
        tom_1: HashSet::from_iter(vec![]),
        tom_2: HashSet::from_iter(vec![]),
        tom_3: HashSet::from_iter(vec![]),
        pedal_hihat: HashSet::from_iter(vec![]),
    };

    // https://support.roland.com/hc/en-us/articles/360005173411-TD-17-Default-Factory-MIDI-Note-Map
    let td17 = InputConfigMidi {
        closed_hi_hat: HashSet::from_iter(vec![42, 22]),
        snare: HashSet::from_iter(vec![38, 40, 37]),
        kick: HashSet::from_iter(vec![36]),
        open_hi_hat: HashSet::from_iter(vec![46, 26]),
        ride: HashSet::from_iter(vec![51, 53, 59]),
        crash: HashSet::from_iter(vec![49, 55, 57, 52]),
        tom_1: HashSet::from_iter(vec![50, 48]),
        tom_2: HashSet::from_iter(vec![47, 45]),
        tom_3: HashSet::from_iter(vec![58, 43]),
        pedal_hihat: HashSet::from_iter(vec![44]),
    };

    // https://support.roland.com/hc/en-us/articles/4407474950811-TD-27-Default-MIDI-Note-Map
    let td27 = InputConfigMidi {
        closed_hi_hat: HashSet::from_iter(vec![42, 22]),
        snare: HashSet::from_iter(vec![38, 40, 37]),
        kick: HashSet::from_iter(vec![36]),
        open_hi_hat: HashSet::from_iter(vec![46, 26]),
        ride: HashSet::from_iter(vec![51, 53, 59]),
        crash: HashSet::from_iter(vec![49, 55, 57, 52]),
        tom_1: HashSet::from_iter(vec![50, 48]),
        tom_2: HashSet::from_iter(vec![47, 45]),
        tom_3: HashSet::from_iter(vec![58, 43]),
        pedal_hihat: HashSet::from_iter(vec![44]),
    };

    let alesis_nitro = InputConfigMidi {
        closed_hi_hat: HashSet::from_iter(vec![42]),
        snare: HashSet::from_iter(vec![38]),
        kick: HashSet::from_iter(vec![36]),
        open_hi_hat: HashSet::from_iter(vec![46, 23]),
        ride: HashSet::from_iter(vec![]),
        crash: HashSet::from_iter(vec![]),
        tom_1: HashSet::from_iter(vec![]),
        tom_2: HashSet::from_iter(vec![]),
        tom_3: HashSet::from_iter(vec![]),
        pedal_hihat: HashSet::from_iter(vec![]),
    };

    let ic_midi = match midi_input.get_device_name() {
        "MPK Mini Mk II" => mpk_mini_mk_ii,
        s if s.contains("TD-17") => td17,
        s if s.contains("TD-27") => td27,
        s if s.contains("Nitro") => alesis_nitro,
        _ => {
            log::warn!("warning: unknown midi device, using default of 'td27'");
            td27
        }
    };

    // map each note-on to the instrument(s) it triggers for this device
    for midi in midi_input.drain_note_ons() {
        for ins in ALL_INSTRUMENTS.iter() {
            if ic_midi.get_note_numbers(ins).contains(&midi.note_number) {
                out.push((*ins, midi.arrived_at));
            }
        }
    }

    out
}

/*
  Capture user input from midi. convert it into events.

  This is stateful because it depends on setting up a connection to a midi input,
  and flushing the internally stored events after the have been consumed via process().
*/

use std::time::Duration;

use web_time::Instant;

use crate::{consts::*, events::Events, midi::MidiInput, voices::Instrument};

/// While no MIDI device is attached, look for one this often, so a kit can be plugged in
/// after the app starts (#24).
const RECONNECT_INTERVAL: Duration = Duration::from_secs(3);

pub struct MidiInputHandler {
    midi_input: Option<MidiInput>,
    /// Note mapping for the connected device, chosen once at connect time.
    mapping: DeviceMapping,
    last_connect_attempt: Instant,
}

impl MidiInputHandler {
    pub fn new() -> Self {
        let mut handler = Self {
            midi_input: None,
            mapping: mapping_for_device(""),
            last_connect_attempt: Instant::now(),
        };
        handler.refresh_connected_device();
        handler
    }

    /// (Re)connect, preferring a port whose name matches a known kit.
    pub fn refresh_connected_device(&mut self) {
        self.connect(true);
    }

    fn connect(&mut self, warn_if_missing: bool) {
        self.last_connect_attempt = Instant::now();
        // drop any old connection first, so its port is released
        self.midi_input = None;
        let midi_input = match MidiInput::new(is_known_device) {
            Some(mut m) => {
                if m.connect() {
                    self.mapping = mapping_for_device(m.get_device_name());
                    log::info!(
                        "using MIDI mapping '{}' for device '{}'",
                        self.mapping.label,
                        m.get_device_name()
                    );
                    Some(m)
                } else {
                    None
                }
            }
            None => {
                if warn_if_missing {
                    log::warn!("no midi input device found");
                } else {
                    log::debug!("no midi input device found");
                }
                None
            }
        };

        self.midi_input = midi_input;
    }

    pub fn attached_device_name(&self) -> &str {
        if let Some(midi_input) = &self.midi_input {
            midi_input.get_device_name()
        } else {
            "none"
        }
    }

    /// Which note mapping is in use (e.g. "Roland TD / General MIDI").
    pub fn mapping_label(&self) -> &'static str {
        self.mapping.label
    }

    /// convert any user input since the last frame into Events
    ///
    /// Each hit carries the instant its MIDI message arrived, so Audio can place it on the
    /// clock precisely instead of at frame time.
    pub fn process(&mut self) -> Vec<Events> {
        if self.midi_input.is_none() && self.last_connect_attempt.elapsed() >= RECONNECT_INTERVAL {
            self.connect(false);
        }
        let Some(midi_input) = &self.midi_input else {
            return vec![];
        };
        let mut events = vec![];
        for midi in midi_input.drain_note_ons() {
            match self.mapping.instrument_for(midi.note_number) {
                Some(ins) => {
                    log::info!(
                        "MIDI note {} (velocity {}) -> {:?}",
                        midi.note_number,
                        midi.note_velocity,
                        ins
                    );
                    events.push(Events::UserHit {
                        instrument: ins,
                        at: midi.arrived_at,
                    });
                }
                None => log::warn!(
                    "MIDI note {} (velocity {}) isn't mapped to an instrument in '{}'",
                    midi.note_number,
                    midi.note_velocity,
                    self.mapping.label
                ),
            }
        }
        events
    }
}

/// MIDI note numbers that trigger each instrument, for one kind of device.
struct DeviceMapping {
    label: &'static str,
    kick: &'static [u8],
    snare: &'static [u8],
    closed_hihat: &'static [u8],
    open_hihat: &'static [u8],
    pedal_hihat: &'static [u8],
    ride: &'static [u8],
    crash: &'static [u8],
    tom1: &'static [u8],
    tom2: &'static [u8],
    tom3: &'static [u8],
}

impl DeviceMapping {
    /// The instrument a note triggers, if any (a note maps to at most one instrument; see
    /// the `no_note_triggers_two_instruments` test).
    fn instrument_for(&self, note: u8) -> Option<Instrument> {
        ALL_INSTRUMENTS
            .iter()
            .copied()
            .find(|ins| self.notes(ins).contains(&note))
    }

    fn notes(&self, ins: &Instrument) -> &'static [u8] {
        match ins {
            Instrument::ClosedHihat => self.closed_hihat,
            Instrument::Snare => self.snare,
            Instrument::Kick => self.kick,
            Instrument::OpenHihat => self.open_hihat,
            Instrument::Ride => self.ride,
            Instrument::Crash => self.crash,
            Instrument::Tom1 => self.tom1,
            Instrument::Tom2 => self.tom2,
            Instrument::Tom3 => self.tom3,
            Instrument::PedalHiHat => self.pedal_hihat,
        }
    }
}

/// Roland TD-17 / TD-27 factory map, which is also close to the General MIDI drum map, so
/// it's the fallback for unknown devices. See docs/td17-midi-mapping.md.
/// - https://support.roland.com/hc/en-us/articles/360005173411-TD-17-Default-Factory-MIDI-Note-Map
/// - https://support.roland.com/hc/en-us/articles/4407474950811-TD-27-Default-MIDI-Note-Map
const ROLAND_TD: DeviceMapping = DeviceMapping {
    label: "Roland TD / General MIDI",
    kick: &[36],
    snare: &[38, 40, 37],    // head, rim, cross-stick
    closed_hihat: &[42, 22], // bow, edge
    open_hihat: &[46, 26],   // bow, edge
    pedal_hihat: &[44],
    ride: &[51, 53, 59],      // bow, bell, edge
    crash: &[49, 55, 57, 52], // crash 1 bow/edge, crash 2 bow/edge
    tom1: &[48, 50],          // head, rim
    tom2: &[45, 47],          // head, rim
    tom3: &[43, 58],          // head, rim
};

/// Alesis Nitro module (user guide v1.2, p38). See docs/td17-midi-mapping.md.
const ALESIS_NITRO: DeviceMapping = DeviceMapping {
    label: "Alesis Nitro",
    kick: &[36],
    snare: &[38, 40], // head, rim
    closed_hihat: &[42],
    open_hihat: &[46, 23], // open, half-open
    pedal_hihat: &[44],
    ride: &[51],
    crash: &[49, 57, 21],    // crash 1, crash 2, splash
    tom1: &[48, 50],         // head, rim
    tom2: &[45, 47],         // head, rim
    tom3: &[43, 58, 41, 39], // tom 3 + tom 4 (head, rim)
};

/// Akai MPK Mini Mk II pads (handy for testing without a kit).
const MPK_MINI_MK_II: DeviceMapping = DeviceMapping {
    label: "MPK Mini Mk II",
    kick: &[46, 50],
    snare: &[45, 49],
    closed_hihat: &[44, 48],
    open_hihat: &[47, 51],
    pedal_hihat: &[],
    ride: &[],
    crash: &[],
    tom1: &[],
    tom2: &[],
    tom3: &[],
};

fn known_mapping(device_name: &str) -> Option<DeviceMapping> {
    match device_name {
        "MPK Mini Mk II" => Some(MPK_MINI_MK_II),
        s if s.contains("TD-17") || s.contains("TD-27") => Some(ROLAND_TD),
        s if s.contains("Nitro") => Some(ALESIS_NITRO),
        _ => None,
    }
}

fn is_known_device(device_name: &str) -> bool {
    known_mapping(device_name).is_some()
}

fn mapping_for_device(device_name: &str) -> DeviceMapping {
    known_mapping(device_name).unwrap_or_else(|| {
        if !device_name.is_empty() {
            log::warn!(
                "unknown midi device '{}', using the '{}' mapping",
                device_name,
                ROLAND_TD.label
            );
        }
        ROLAND_TD
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_maps_known_devices_and_falls_back_to_general_midi() {
        assert_eq!(mapping_for_device("TD-17").label, ROLAND_TD.label);
        assert_eq!(
            mapping_for_device("Roland TD-27 MIDI 1").label,
            ROLAND_TD.label
        );
        assert_eq!(mapping_for_device("Alesis Nitro").label, ALESIS_NITRO.label);
        assert_eq!(mapping_for_device("Some Other Kit").label, ROLAND_TD.label);
        assert!(!is_known_device("IAC Driver Bus 1"));
    }

    #[test]
    fn it_looks_up_instruments_by_note() {
        assert_eq!(ROLAND_TD.instrument_for(42), Some(Instrument::ClosedHihat));
        assert_eq!(ROLAND_TD.instrument_for(46), Some(Instrument::OpenHihat));
        assert_eq!(ROLAND_TD.instrument_for(36), Some(Instrument::Kick));
        assert_eq!(ROLAND_TD.instrument_for(0), None);
    }

    #[test]
    fn no_note_triggers_two_instruments() {
        for mapping in [ROLAND_TD, ALESIS_NITRO, MPK_MINI_MK_II] {
            let mut seen = std::collections::HashMap::new();
            for ins in ALL_INSTRUMENTS {
                for note in mapping.notes(&ins) {
                    if let Some(prev) = seen.insert(*note, ins) {
                        panic!(
                            "{}: note {note} maps to {prev:?} and {ins:?}",
                            mapping.label
                        );
                    }
                }
            }
        }
    }
}

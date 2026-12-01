/*
 Connect to midi device. Process midi input.

 Thanks to: https://github.com/TanTanDev/midi_game
*/

use std::string::*;
use std::sync::{Arc, Mutex};
use web_time::Instant;

pub struct MidiInput {
    input_port: midir::MidiInputPort,
    device_name: String,
    // optional because it needs to be consumed and sent to the connection thread
    midi_input: Option<midir::MidiInput>,
    connection: Option<midir::MidiInputConnection<()>>,

    /// Note-ons received since the last `drain_note_ons`, in arrival order.
    note_ons: Arc<Mutex<Vec<MidiInputDataRaw>>>,
}

#[derive(Eq, Clone, Debug, Copy, PartialEq)]
pub struct MidiInputDataRaw {
    pub note_number: u8,
    /// midir's backend-specific timestamp (µs). Kept for debugging only.
    pub timestamp: u64,
    /// When the message reached our callback (on midir's thread). This is what hits are
    /// timed by, so they aren't quantized to the next game frame.
    pub arrived_at: Instant,
    // https://www.logosfoundation.org/kursus/1075.html
    status: u8,
    pub note_velocity: u8,
}

impl MidiInputDataRaw {
    /// Parse a raw MIDI message. Returns `None` for anything that isn't a 3-byte
    /// channel message (e.g. 1-byte realtime messages like Active Sensing `0xFE` or
    /// Timing Clock `0xF8`, which midir delivers because ignore flags default to `None`).
    pub fn parse(stamp: u64, message: &[u8], arrived_at: Instant) -> Option<Self> {
        if message.len() < 3 || message[0] < 0x80 {
            return None;
        }
        Some(Self {
            note_number: message[1],
            timestamp: stamp,
            arrived_at,
            status: message[0],
            note_velocity: message[2],
        })
    }

    /// True for a Note On with non-zero velocity.
    ///
    /// Per the MIDI spec, "Note On, velocity 0" means Note Off; many drum modules send
    /// note-offs this way, and counting them would double-trigger hits (see issue #9).
    pub fn is_note_on(&self) -> bool {
        (0x90..=0x9F).contains(&self.status) && self.note_velocity > 0
    }
}

impl MidiInput {
    /// Open the first input port for which `prefer(port_name)` is true, or else the first
    /// port. Returns None if there are no MIDI inputs.
    pub fn new(prefer: impl Fn(&str) -> bool) -> Option<Self> {
        log::debug!("MidiInput::new()");
        // Unique per connection attempt, so reconnecting doesn't collide with the old client.
        let client_name = format!("midi_input_{}", crate::time::current_time_millis());
        let midi_input = midir::MidiInput::new(client_name.as_str());
        if midi_input.is_err() {
            return None;
        }
        let midi_input = midi_input.unwrap();

        let ports: Vec<(midir::MidiInputPort, String)> = midi_input
            .ports()
            .into_iter()
            .filter_map(|p| midi_input.port_name(&p).ok().map(|name| (p, name)))
            .collect();
        log::debug!(
            "MIDI input ports: {:?}",
            ports.iter().map(|(_, n)| n).collect::<Vec<_>>()
        );
        let idx = ports.iter().position(|(_, name)| prefer(name)).unwrap_or(0);
        let (input_port, device_name) = ports.into_iter().nth(idx)?;

        Some(Self {
            midi_input: Some(midi_input),
            input_port,
            device_name,
            connection: None,
            note_ons: Arc::new(Mutex::new(Vec::with_capacity(16))),
        })
    }

    /// Take all note-ons received since the last call.
    pub fn drain_note_ons(&self) -> Vec<MidiInputDataRaw> {
        let pressed = std::mem::take(&mut *self.note_ons.lock().unwrap());
        pressed
    }

    /// Start listening. Returns false (and logs why) if the port couldn't be opened, e.g.
    /// because the device was unplugged in the meantime.
    pub fn connect(&mut self) -> bool {
        log::info!("Connecting to midi device: {}", self.device_name);
        let Some(midi_input) = self.midi_input.take() else {
            // already connected
            return self.connection.is_some();
        };
        let note_ons = self.note_ons.clone();
        let result = midi_input.connect(
            &self.input_port,
            self.device_name.as_str(),
            // NOTE: runs on midir's thread, not the game thread. Stamp arrival time
            // first, before any logging or locking.
            move |stamp, message, _| {
                let arrived_at = Instant::now();
                let Some(v) = MidiInputDataRaw::parse(stamp, message, arrived_at) else {
                    return;
                };
                // Debug level: aftertouch / CC from hi-hat pedals can be very chatty.
                // Run with RUST_LOG=debug to see every message.
                log::debug!(
                    "{}: {} {:?}",
                    stamp,
                    MIDI_FUNCTION_NAMES[v.status as usize - 128],
                    v
                );
                if v.is_note_on() {
                    note_ons.lock().unwrap().push(v);
                }
            },
            (),
        );
        match result {
            Ok(connection) => {
                self.connection = Some(connection);
                true
            }
            Err(e) => {
                log::error!("can't connect to midi device '{}': {}", self.device_name, e);
                false
            }
        }
    }

    pub fn get_device_name(&self) -> &str {
        &self.device_name
    }
}

// Midi Spec

// from 128-255, these are the functions corresponding to a Midi Note's 1st byte
const MIDI_FUNCTION_NAMES: [&str; 128] = [
    "Chan 1 Note off",
    "Chan 2 Note off",
    "Chan 3 Note off",
    "Chan 4 Note off",
    "Chan 5 Note off",
    "Chan 6 Note off",
    "Chan 7 Note off",
    "Chan 8 Note off",
    "Chan 9 Note off",
    "Chan 10 Note off",
    "Chan 11 Note off",
    "Chan 12 Note off",
    "Chan 13 Note off",
    "Chan 14 Note off",
    "Chan 15 Note off",
    "Chan 16 Note off",
    "Chan 1 Note on",
    "Chan 2 Note on",
    "Chan 3 Note on",
    "Chan 4 Note on",
    "Chan 5 Note on",
    "Chan 6 Note on",
    "Chan 7 Note on",
    "Chan 8 Note on",
    "Chan 9 Note on",
    "Chan 10 Note on",
    "Chan 11 Note on",
    "Chan 12 Note on",
    "Chan 13 Note on",
    "Chan 14 Note on",
    "Chan 15 Note on",
    "Chan 16 Note on",
    "Chan 1 Polyphonic Aftertouch",
    "Chan 2 Polyphonic Aftertouch",
    "Chan 3 Polyphonic Aftertouch",
    "Chan 4 Polyphonic Aftertouch",
    "Chan 5 Polyphonic Aftertouch",
    "Chan 6 Polyphonic Aftertouch",
    "Chan 7 Polyphonic Aftertouch",
    "Chan 8 Polyphonic Aftertouch",
    "Chan 9 Polyphonic Aftertouch",
    "Chan 10 Polyphonic Aftertouch",
    "Chan 11 Polyphonic Aftertouch",
    "Chan 12 Polyphonic Aftertouch",
    "Chan 13 Polyphonic Aftertouch",
    "Chan 14 Polyphonic Aftertouch",
    "Chan 15 Polyphonic Aftertouch",
    "Chan 16 Polyphonic Aftertouch",
    "Chan 1 Control/Mode Change",
    "Chan 2 Control/Mode Change",
    "Chan 3 Control/Mode Change",
    "Chan 4 Control/Mode Change",
    "Chan 5 Control/Mode Change",
    "Chan 6 Control/Mode Change",
    "Chan 7 Control/Mode Change",
    "Chan 8 Control/Mode Change",
    "Chan 9 Control/Mode Change",
    "Chan 10 Control/Mode Change",
    "Chan 11 Control/Mode Change",
    "Chan 12 Control/Mode Change",
    "Chan 13 Control/Mode Change",
    "Chan 14 Control/Mode Change",
    "Chan 15 Control/Mode Change",
    "Chan 16 Control/Mode Change",
    "Chan 1 Program Change",
    "Chan 2 Program Change",
    "Chan 3 Program Change",
    "Chan 4 Program Change",
    "Chan 5 Program Change",
    "Chan 6 Program Change",
    "Chan 7 Program Change",
    "Chan 8 Program Change",
    "Chan 9 Program Change",
    "Chan 10 Program Change",
    "Chan 11 Program Change",
    "Chan 12 Program Change",
    "Chan 13 Program Change",
    "Chan 14 Program Change",
    "Chan 15 Program Change",
    "Chan 16 Program Change",
    "Chan 1 Channel Aftertouch",
    "Chan 2 Channel Aftertouch",
    "Chan 3 Channel Aftertouch",
    "Chan 4 Channel Aftertouch",
    "Chan 5 Channel Aftertouch",
    "Chan 6 Channel Aftertouch",
    "Chan 7 Channel Aftertouch",
    "Chan 8 Channel Aftertouch",
    "Chan 9 Channel Aftertouch",
    "Chan 10 Channel Aftertouch",
    "Chan 11 Channel Aftertouch",
    "Chan 12 Channel Aftertouch",
    "Chan 13 Channel Aftertouch",
    "Chan 14 Channel Aftertouch",
    "Chan 15 Channel Aftertouch",
    "Chan 16 Channel Aftertouch",
    "Chan 1 Pitch Bend Change",
    "Chan 2 Pitch Bend Change",
    "Chan 3 Pitch Bend Change",
    "Chan 4 Pitch Bend Change",
    "Chan 5 Pitch Bend Change",
    "Chan 6 Pitch Bend Change",
    "Chan 7 Pitch Bend Change",
    "Chan 8 Pitch Bend Change",
    "Chan 9 Pitch Bend Change",
    "Chan 10 Pitch Bend Change",
    "Chan 11 Pitch Bend Change",
    "Chan 12 Pitch Bend Change",
    "Chan 13 Pitch Bend Change",
    "Chan 14 Pitch Bend Change",
    "Chan 15 Pitch Bend Change",
    "Chan 16 Pitch Bend Change",
    "System Exclusive",
    "MIDI Time Code Qtr. Frame",
    "Song Position Pointer",
    "Song Select (Song #)",
    "Undefined (Reserved)",
    "Undefined (Reserved)",
    "Tune request",
    "End of SysEx (EOX)",
    "Timing clock",
    "Undefined (Reserved)",
    "Start",
    "Continue",
    "Stop",
    "Undefined (Reserved)",
    "Active Sensing",
    "System Reset",
];

#[cfg(test)]
mod tests {
    use super::MidiInputDataRaw;
    use web_time::Instant;

    #[test]
    fn it_ignores_short_realtime_messages() {
        // Active Sensing / Timing Clock are single-byte messages
        assert!(MidiInputDataRaw::parse(0, &[0xFE], Instant::now()).is_none());
        assert!(MidiInputDataRaw::parse(0, &[0xF8], Instant::now()).is_none());
    }

    #[test]
    fn it_treats_note_on_with_zero_velocity_as_note_off() {
        let hit = MidiInputDataRaw::parse(0, &[0x99, 38, 100], Instant::now()).unwrap();
        assert!(hit.is_note_on());

        let release = MidiInputDataRaw::parse(0, &[0x99, 38, 0], Instant::now()).unwrap();
        assert!(!release.is_note_on());

        let note_off = MidiInputDataRaw::parse(0, &[0x89, 38, 64], Instant::now()).unwrap();
        assert!(!note_off.is_note_on());
    }
}

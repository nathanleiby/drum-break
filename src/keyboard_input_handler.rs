/*
  Capture user input (keyboard, midi) and convert it into events.
*/

use std::time::Duration;

use eframe::egui::{self, Key};
use web_time::Instant;

use crate::{consts::*, events::Events};

pub struct KeyboardInputHandler {}

const INSTRUMENT_KEYS: [Key; 10] = [
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
    Key::Num9,
    Key::Num0,
];

impl KeyboardInputHandler {
    pub fn new() -> Self {
        Self {}
    }

    /// convert any user input from the last frame into Events
    pub fn process(&self, input: &egui::InputState) -> Vec<Events> {
        let mut events: Vec<Events> = vec![];

        // Playing the drums //
        // Key events arrive once per frame without timestamps, so we don't know exactly
        // when a key went down. The expected value is the middle of the previous frame.
        let half_frame = Duration::from_secs_f32(input.unstable_dt / 2.);
        let at = Instant::now()
            .checked_sub(half_frame)
            .unwrap_or_else(Instant::now);

        // Every new press counts (two hits in one frame are two hits), but OS key
        // repeat doesn't.
        for event in &input.events {
            let egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } = event
            else {
                continue;
            };

            if let Some(idx) = INSTRUMENT_KEYS.iter().position(|k| k == key) {
                events.push(Events::UserHit {
                    instrument: ALL_INSTRUMENTS[idx],
                    at,
                });
                continue;
            }

            // `[` / `]` nudge the hit offset by 1ms; hold Shift for 10ms steps.
            let offset_step_ms = if modifiers.shift { 10. } else { 1. };

            let e = match key {
                Key::Space => Events::Pause,
                Key::S => Events::Stop,
                Key::Equals => Events::TrackForCalibration,
                Key::OpenBracket => Events::AdjustHitOffset {
                    delta_ms: -offset_step_ms,
                },
                Key::CloseBracket => Events::AdjustHitOffset {
                    delta_ms: offset_step_ms,
                },
                Key::ArrowUp => Events::ChangeBPM { delta: 1. },
                Key::ArrowDown => Events::ChangeBPM { delta: -1. },
                Key::M => Events::ToggleMetronome,
                Key::F => Events::ToggleScrolling,
                Key::N => Events::CycleNotation,
                Key::Z => Events::ToggleDebugMode,
                Key::A => Events::ToggleDevToolsVisibility,
                Key::Q => Events::Quit,
                Key::R => Events::ResetHits,
                Key::X => Events::SaveLoop,
                Key::Slash => Events::ToggleHelpVisibility,
                _ => continue,
            };
            events.push(e);
        }

        // Holding Right / Left changes the BPM every frame.
        if input.key_down(Key::ArrowRight) {
            events.push(Events::ChangeBPM { delta: 1. });
        }
        if input.key_down(Key::ArrowLeft) {
            events.push(Events::ChangeBPM { delta: -1. });
        }

        events
    }
}

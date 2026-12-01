/*
  Capture user input (keyboard, midi) and convert it into events.
*/

use macroquad::prelude::*;

use std::time::Duration;
use web_time::Instant;

use crate::{consts::*, events::Events};

pub struct KeyboardInputHandler {}

/// `[` / `]` nudge latency by 1ms; hold Shift for 10ms steps.
fn latency_step_ms() -> f64 {
    if is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift) {
        10.
    } else {
        1.
    }
}

impl KeyboardInputHandler {
    pub fn new() -> Self {
        Self {}
    }

    /// convert any user input from the last frame into Events
    pub fn process(&self) -> Vec<Events> {
        let mut events: Vec<Events> = vec![];

        // Playing the drums //
        // macroquad only reports key presses per frame, so we don't know exactly when a
        // key went down. The expected value is the middle of the previous frame.
        let half_frame = Duration::from_secs_f32(get_frame_time() / 2.);
        let at = Instant::now()
            .checked_sub(half_frame)
            .unwrap_or_else(Instant::now);

        for (idx, ins) in ALL_INSTRUMENTS.iter().enumerate() {
            let key_code = match idx {
                0 => KeyCode::Key1,
                1 => KeyCode::Key2,
                2 => KeyCode::Key3,
                3 => KeyCode::Key4,
                4 => KeyCode::Key5,
                5 => KeyCode::Key6,
                6 => KeyCode::Key7,
                7 => KeyCode::Key8,
                8 => KeyCode::Key9,
                9 => KeyCode::Key0,
                _ => panic!("more than hard-coded num instruments, failed to map key codes"),
            };
            if is_key_pressed(key_code) {
                events.push(Events::UserHit {
                    instrument: *ins,
                    at,
                });
            }
        }

        if is_key_pressed(KeyCode::Space) {
            events.push(Events::Pause)
        }

        if is_key_pressed(KeyCode::S) {
            events.push(Events::Stop)
        }

        if is_key_pressed(KeyCode::Equal) {
            events.push(Events::TrackForCalibration);
        }

        if is_key_pressed(KeyCode::LeftBracket) {
            events.push(Events::SetAudioLatency {
                delta_ms: -latency_step_ms(),
            });
        }

        if is_key_pressed(KeyCode::RightBracket) {
            events.push(Events::SetAudioLatency {
                delta_ms: latency_step_ms(),
            });
        }

        // Improve UX here
        // Check if down < 0.5s then go fast? (then can use same key incr.. "Up")
        if is_key_pressed(KeyCode::Up) {
            events.push(Events::ChangeBPM { delta: 1. });
        }
        if is_key_down(KeyCode::Right) {
            events.push(Events::ChangeBPM { delta: 1. });
        }

        if is_key_pressed(KeyCode::Down) {
            events.push(Events::ChangeBPM { delta: -1. });
        }

        if is_key_down(KeyCode::Left) {
            events.push(Events::ChangeBPM { delta: -1. });
        }

        if is_key_pressed(KeyCode::M) {
            events.push(Events::ToggleMetronome);
        }

        if is_key_pressed(KeyCode::Z) {
            events.push(Events::ToggleDebugMode);
        }

        if is_key_pressed(KeyCode::A) {
            events.push(Events::ToggleDevToolsVisibility);
        }

        if is_key_pressed(KeyCode::Q) {
            events.push(Events::Quit)
        }

        if is_key_pressed(KeyCode::R) {
            events.push(Events::ResetHits)
        }

        if is_key_pressed(KeyCode::X) {
            events.push(Events::SaveLoop);
        }

        // TODO(bug):
        // On MacOS.. KeyCode::Slash seems to map to '/' .. isn't that Backslash?
        // and KeyCode::Backslash doesn't seem to match anything
        if is_key_pressed(KeyCode::Slash) {
            events.push(Events::ToggleHelpVisibility);
        }

        events
    }
}

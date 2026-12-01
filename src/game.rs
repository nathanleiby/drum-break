use std::error::Error;
use std::{env, fs};

use crate::audio::Audio;
use crate::config::AppConfig;
use crate::consts::DEFAULT_BEATS_PER_LOOP;
use crate::egui_ui::{UIState, UI_LOOKBACK_LOOPS};
use crate::midi_input_handler::MidiInputHandler;
use crate::score::{judge_loop, Strictness, TimingWindows};
use crate::time::current_time_millis;
use crate::voices::{Voices, VoicesFromJSON};

use log::info;
use macroquad::prelude::*;
use serde::Serialize;

use crate::{events::Events, voices::Loop};

const GOLD_MODE_BPM_STEP: f64 = 2.;
const GOLD_MODE_CORRECT_TAKES: i32 = 3;

pub struct GoldMode {
    pub correct_takes: i32,
    pub was_gold: bool,
}

pub struct Flags {
    pub ui_debug_mode: bool,
    pub dev_tools_visible: bool,
    pub help_visible: bool,
    pub hide_empty_tracks: bool,
    pub side_panels_visible: bool,
}

impl Flags {
    pub fn new() -> Self {
        Self {
            ui_debug_mode: false,
            dev_tools_visible: false,
            help_visible: false,
            hide_empty_tracks: false,
            side_panels_visible: false,
        }
    }
}

pub type Loops = Vec<(String, Loop)>;

pub struct GameState {
    pub voices: Voices,
    pub gold_mode: GoldMode,
    pub selected_loop_idx: usize,
    pub loops: Loops,
    pub flags: Flags,
    pub strictness: Strictness,
    /// Derived from `strictness` and the current BPM every frame (see `update_windows`).
    pub windows: TimingWindows,
    pub beats_per_loop: usize,
    /// Highest loop index that has been scored by `process_loop_completion`.
    pub last_completed_loop: i64,
}

impl GameState {
    pub fn new(loops: Loops) -> Self {
        Self {
            voices: Voices::new(),
            gold_mode: GoldMode {
                correct_takes: 0,
                was_gold: false,
            },
            selected_loop_idx: 0,
            loops,
            flags: Flags::new(),
            strictness: Strictness::default(),
            windows: TimingWindows::default(),
            beats_per_loop: DEFAULT_BEATS_PER_LOOP,
            last_completed_loop: -1,
        }
    }

    pub fn new_mock_game_state() -> Self {
        let voices_from_json = VoicesFromJSON::new_mock();
        let voices = Voices::new_from_voices_old_model(&voices_from_json);
        Self {
            voices,
            gold_mode: GoldMode {
                correct_takes: 0,
                was_gold: false,
            },
            selected_loop_idx: 0,
            loops: vec![(
                "Foo".to_string(),
                Loop {
                    bpm: 112,
                    length_in_beats: 16,
                    voices: voices_from_json,
                },
            )],
            flags: Flags::new(),
            strictness: Strictness::default(),
            windows: TimingWindows::default(),
            beats_per_loop: DEFAULT_BEATS_PER_LOOP,
            last_completed_loop: -1,
        }
    }
}

// TODO: simplify how we init this.. I don't think all the mutability and helper fns are needed
pub fn compute_ui_state(gs: &GameState, audio: &Audio, midi_device_name: &str) -> UIState {
    let selector_vec = gs.loops.iter().map(|(name, _)| name.to_string()).collect();
    let mut ui_state = UIState::default().selector_vec(&selector_vec);
    ui_state.set_selected_idx(gs.selected_loop_idx);
    ui_state.set_current_beat(audio.current_beat());
    ui_state.set_current_loop(audio.current_loop());
    ui_state.set_is_playing(!audio.is_paused());
    ui_state.set_bpm(audio.get_bpm() as f32);
    ui_state.set_beats_per_loop(gs.beats_per_loop);
    ui_state.set_output_latency_ms(audio.get_output_latency_ms());
    // Only hand the UI the hits it can show (it judges recent loops every frame), not the
    // whole session. One extra loop of margin covers hits assigned early to the next loop.
    let lookback_loops = UI_LOOKBACK_LOOPS + 1;
    let since_tick = (audio.current_loop() - lookback_loops) as f64 * gs.beats_per_loop as f64;
    ui_state.set_user_hits(audio.hits_since(since_tick));
    ui_state.set_desired_hits(&gs.voices);
    ui_state.set_are_side_panels_visible(gs.flags.side_panels_visible);
    ui_state.set_metronome_enabled(audio.is_metronome_enabled());

    ui_state.set_is_dev_tools_visible(gs.flags.dev_tools_visible);
    ui_state.set_windows(gs.windows);
    ui_state.set_strictness(gs.strictness);
    ui_state.set_is_help_visible(gs.flags.help_visible);
    ui_state.set_hide_empty_tracks(gs.flags.hide_empty_tracks);
    ui_state.set_midi_device_name(midi_device_name);
    ui_state
}

#[derive(Debug, Serialize)]
struct UserMetric {
    system_time_ms: u128,
    loop_name: String,
    score: f64,
    extras: usize,
    bpm: f64,
}

/// Timing windows are defined in ms (per `Strictness`) but scoring works in ticks, so
/// they're re-derived whenever the tempo may have changed.
pub fn update_windows(gs: &mut GameState, audio: &Audio) {
    gs.windows = gs.strictness.windows(audio.get_bpm());
}

/// Scores each loop once all of its hits are in, then logs a metric and updates Gold Mode.
///
/// Hits up to `windows.miss` before a downbeat belong to that next loop (see
/// `score::loop_index_for_tick`), and hits are in heard time, so loop `n` is complete
/// once the heard position reaches `(n+1)·L − windows.miss`.
pub fn process_loop_completion(gs: &mut GameState, audio: &mut Audio) {
    let len = gs.beats_per_loop as f64;
    let completed = ((audio.heard_clock_tick() + gs.windows.miss) / len).floor() as i64 - 1;
    if completed < gs.last_completed_loop {
        // loop length grew (e.g. switched loops); don't re-report old loops
        gs.last_completed_loop = completed;
        return;
    }
    if completed == gs.last_completed_loop {
        return;
    }
    gs.last_completed_loop = completed;

    let result = judge_loop(
        &audio.user_hits,
        &gs.voices,
        completed,
        gs.beats_per_loop,
        &gs.windows,
        f64::INFINITY,
    );
    info!(
        "[loop {}] score={:.2} ace={} extras={}",
        completed,
        result.score(),
        result.is_ace(),
        result.extras()
    );

    if !result.hits.is_empty() {
        // Log user metric to a file, for eventual data analysis
        let user_metric = UserMetric {
            system_time_ms: current_time_millis(),
            loop_name: gs
                .loops
                .get(gs.selected_loop_idx)
                .map(|(name, _)| name.clone())
                .unwrap_or_default(),
            bpm: audio.get_bpm(),
            score: result.score(),
            extras: result.extras(),
        };
        if let Err(e) = log_user_metric(&user_metric) {
            log::error!("error logging user_metric. error was: {e}")
        }
    }

    let gold_mode = &mut gs.gold_mode;
    gold_mode.was_gold = false;
    if result.is_ace() {
        gold_mode.correct_takes += 1;
    } else {
        gold_mode.correct_takes = 0;
    }

    if gold_mode.correct_takes == GOLD_MODE_CORRECT_TAKES {
        audio.set_bpm(audio.get_bpm() + GOLD_MODE_BPM_STEP);
        gold_mode.correct_takes = 0;
        gold_mode.was_gold = true;
        // TODO: schedule a 1-off "success!" SFX to play
    }
}

fn log_user_metric(user_metric: &UserMetric) -> Result<(), Box<dyn Error>> {
    log::info!("user_metric = {:?}", user_metric);
    let data = serde_json::to_string(&user_metric)?;
    let current_dir = env::current_dir()?;
    log::info!("user_metric (json) = {}", data);
    let dir = current_dir.join("log");
    fs::create_dir_all(&dir)?;
    let fpath = dir.join(format!("user_metric-{}.json", user_metric.system_time_ms));
    fs::write(fpath, data)?;
    Ok(())
}

/// update application state based on events (that came from user input)
#[allow(clippy::too_many_arguments)]
pub fn process_user_events(
    voices: &mut Voices,
    audio: &mut Audio,
    flags: &mut Flags,
    loops: &Vec<(String, Loop)>,
    selected_loop_idx: &mut usize,
    events: &Vec<Events>,
    strictness: &mut Strictness,
    midi_input: &mut MidiInputHandler,
    beats_per_loop: &mut usize,
) -> Result<(), Box<dyn Error>> {
    for event in events {
        info!("[user event] {:?}", event);
        match event {
            Events::UserHit { instrument, at } => {
                audio.track_user_hit(*instrument, *at);
            }
            Events::Pause => {
                audio.toggle_pause();
            }
            Events::ChangeBPM { delta } => {
                audio.set_bpm(audio.get_bpm() + delta);
            }
            Events::SetBPM(val) => {
                audio.set_bpm(*val);
            }
            Events::Quit => {
                std::process::exit(0);
            }
            Events::ResetHits => {
                audio.user_hits = vec![];
            }
            Events::SaveLoop => {
                warn!("SaveLoop temporarily disabled in favor of portability of include_dir");
            }
            Events::ToggleBeat { ins, beat } => {
                info!("toggling beat: {:?} {:?}", *ins, *beat);
                voices.toggle_beat(*ins, *beat);
            }
            Events::TrackForCalibration => {
                if let Some(latency_ms) = audio.track_for_calibration() {
                    audio.set_output_latency_ms(latency_ms);
                    AppConfig::with(latency_ms, *strictness).save();
                }
            }
            Events::SetAudioLatency { delta_ms } => {
                let updated_val = audio.get_output_latency_ms() + delta_ms;
                audio.set_output_latency_ms(updated_val);
                AppConfig::with(updated_val, *strictness).save();
            }
            Events::ToggleDebugMode => {
                flags.ui_debug_mode = !flags.ui_debug_mode;
            }
            Events::ToggleMetronome => {
                audio.toggle_metronome();
            }
            Events::ChangeLoop(loop_num) => {
                // voices_options.iter().for_each(|(name, new_loop)| {
                // if ui.button(None, format!("{:?} ({:?})", name.as_str(), new_loop.bpm)) {
                let new_loop = loops.as_slice()[*loop_num].clone().1;
                *voices = Voices::new_from_voices_old_model(&new_loop.voices);
                audio.set_bpm(new_loop.bpm as f64);
                *beats_per_loop = new_loop.length_in_beats;
                audio.set_beats_per_loop(new_loop.length_in_beats);
                *selected_loop_idx = *loop_num;
            }
            Events::ToggleDevToolsVisibility => {
                flags.dev_tools_visible = !flags.dev_tools_visible;
            }
            Events::SetStrictness(val) => {
                *strictness = *val;
                AppConfig::with(audio.get_output_latency_ms(), *strictness).save();
            }
            Events::ToggleHelpVisibility => {
                flags.help_visible = !flags.help_visible;
            }
            Events::ToggleEmptyTrackVisibility => {
                flags.hide_empty_tracks = !flags.hide_empty_tracks;
            }
            Events::ToggleSidePanelVisibility => {
                flags.side_panels_visible = !flags.side_panels_visible;
            }
            Events::RefreshConnectedMidiDevice => {
                midi_input.refresh_connected_device();
            }
        }
    }

    Ok(())
}

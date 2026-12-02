use std::error::Error;
use std::{env, fs};

use crate::audio::{Audio, VolumeChannel};
use crate::config::AppConfig;
use crate::consts::DEFAULT_BEATS_PER_LOOP;
use crate::egui_ui::{UIState, UI_LOOKBACK_LOOPS};
use crate::midi_input_handler::MidiInputHandler;
use crate::score::{judge_loop, Strictness, TimingWindows};
use crate::time::current_time_millis;
use crate::voices::{Voices, VoicesFromJSON};

use log::{info, warn};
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
    pub show_empty_tracks: bool,
    pub side_panels_visible: bool,
    /// Debug view: draw each note as its timing windows.
    pub show_timing_windows: bool,
    /// Shade the 8th note being played (off: it flickers cell to cell; see docs/EXPERIMENTS.md).
    pub highlight_current_beat: bool,
    /// Put the count being played in a pill (off: see docs/EXPERIMENTS.md).
    pub highlight_current_count: bool,
}

impl Flags {
    pub fn new() -> Self {
        Self {
            ui_debug_mode: false,
            dev_tools_visible: false,
            help_visible: false,
            show_empty_tracks: false,
            side_panels_visible: false,
            show_timing_windows: false,
            highlight_current_beat: false,
            highlight_current_count: false,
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
    /// Persisted settings. Set `config_dirty` after changing them (see `save_config_if_dirty`).
    pub config: AppConfig,
    pub config_dirty: bool,
    /// Set by `Events::Quit`; the app closes the window at the end of the frame.
    pub quit_requested: bool,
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
            config: AppConfig::default(),
            config_dirty: false,
            quit_requested: false,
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
            config: AppConfig::default(),
            config_dirty: false,
            quit_requested: false,
        }
    }
}

// TODO: simplify how we init this.. I don't think all the mutability and helper fns are needed
pub fn compute_ui_state(gs: &GameState, audio: &Audio, midi_device_name: &str) -> UIState {
    let selector_vec = gs.loops.iter().map(|(name, _)| name.to_string()).collect();
    let mut ui_state = UIState::default().selector_vec(&selector_vec);
    ui_state.set_selected_idx(gs.selected_loop_idx);
    ui_state.set_current_beat(audio.current_beat());
    ui_state.set_playhead_tick(audio.playhead_tick());
    ui_state.set_current_loop(audio.current_loop());
    ui_state.set_is_playing(!audio.is_paused());
    ui_state.set_bpm(audio.get_bpm() as f32);
    ui_state.set_beats_per_loop(gs.beats_per_loop);
    ui_state.set_hit_offset_ms(audio.get_hit_offset_ms());
    // Only hand the UI the hits it can show (it judges recent loops every frame), not the
    // whole session. One extra loop of margin covers hits assigned early to the next loop.
    let lookback_loops = UI_LOOKBACK_LOOPS + 1;
    let since_tick = (audio.current_loop() - lookback_loops) as f64 * gs.beats_per_loop as f64;
    ui_state.set_user_hits(audio.hits_since(since_tick));
    ui_state.set_desired_hits(&gs.voices);
    ui_state.set_are_side_panels_visible(gs.flags.side_panels_visible);
    ui_state.set_metronome_enabled(audio.is_metronome_enabled());
    ui_state.set_volumes(
        audio.volume(VolumeChannel::Master),
        audio.volume(VolumeChannel::Groove),
        audio.volume(VolumeChannel::Metronome),
    );

    ui_state.set_is_dev_tools_visible(gs.flags.dev_tools_visible);
    ui_state.set_windows(gs.windows);
    ui_state.set_strictness(gs.strictness);
    ui_state.set_is_help_visible(gs.flags.help_visible);
    ui_state.set_show_empty_tracks(gs.flags.show_empty_tracks);
    ui_state.set_show_timing_windows(gs.flags.show_timing_windows);
    ui_state.highlight_current_beat = gs.flags.highlight_current_beat;
    ui_state.highlight_current_count = gs.flags.highlight_current_count;
    ui_state.set_scrolling(gs.config.scrolling);
    ui_state.set_notation(gs.config.notation);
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

/// Persist settings changes, at most every `min_interval_s` (holding an arrow key changes
/// the BPM every frame, and we don't want to write the file that often).
pub fn save_config_if_dirty(
    gs: &mut GameState,
    now_s: f64,
    last_save_s: &mut f64,
    min_interval_s: f64,
) {
    if gs.config_dirty && now_s - *last_save_s >= min_interval_s {
        gs.config.save();
        gs.config_dirty = false;
        *last_save_s = now_s;
    }
}

/// Timing windows are defined in ms (per `Strictness`) but scoring works in ticks, so
/// they're re-derived whenever the tempo may have changed.
pub fn update_windows(gs: &mut GameState, audio: &Audio) {
    gs.windows = gs.strictness.windows(audio.get_bpm());
}

/// Scores each loop once all of its hits are in, then logs a metric and updates Gold Mode.
///
/// Hits up to `windows.miss` before a downbeat belong to that next loop (see
/// `score::loop_index_for_tick`), and hits are in hit time, so loop `n` is complete
/// once hit time reaches `(n+1)·L − windows.miss`.
pub fn process_loop_completion(gs: &mut GameState, audio: &mut Audio) {
    let len = gs.beats_per_loop as f64;
    let completed = ((audio.hit_clock_tick() + gs.windows.miss) / len).floor() as i64 - 1;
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

/// Apply settings restored from the config at launch (#3).
pub fn startup_events(gs: &GameState) -> Vec<Events> {
    let mut events = vec![];
    let idx = gs
        .config
        .last_loop
        .as_ref()
        .and_then(|name| gs.loops.iter().position(|(n, _)| n == name))
        .unwrap_or(0);
    if idx < gs.loops.len() {
        events.push(Events::ChangeLoop(idx));
    }
    if let Some(bpm) = gs.config.last_bpm {
        events.push(Events::SetBPM(bpm));
    }
    events
}

/// update application state based on events (that came from user input)
pub fn process_user_events(
    gs: &mut GameState,
    audio: &mut Audio,
    midi_input: &mut MidiInputHandler,
    events: &[Events],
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
            Events::Stop => {
                audio.stop();
                gs.last_completed_loop = -1;
                gs.gold_mode.correct_takes = 0;
                gs.gold_mode.was_gold = false;
            }
            Events::SetVolume { channel, value } => {
                audio.set_volume(*channel, *value);
                let v = audio.volume(*channel);
                match channel {
                    VolumeChannel::Master => gs.config.master_volume = v,
                    VolumeChannel::Groove => gs.config.groove_volume = v,
                    VolumeChannel::Metronome => gs.config.metronome_volume = v,
                }
                gs.config_dirty = true;
            }
            Events::ChangeBPM { delta } => {
                audio.set_bpm(audio.get_bpm() + delta);
                gs.config.last_bpm = Some(audio.get_bpm());
                gs.config_dirty = true;
            }
            Events::SetBPM(val) => {
                audio.set_bpm(*val);
                gs.config.last_bpm = Some(audio.get_bpm());
                gs.config_dirty = true;
            }
            Events::Quit => {
                gs.config.save();
                gs.config_dirty = false;
                gs.quit_requested = true;
            }
            Events::ResetHits => {
                audio.user_hits = vec![];
            }
            Events::SaveLoop => {
                warn!("SaveLoop temporarily disabled in favor of portability of include_dir");
            }
            Events::ToggleBeat { ins, beat } => {
                info!("toggling beat: {:?} {:?}", *ins, *beat);
                gs.voices.toggle_beat(*ins, *beat);
                audio.reschedule();
            }
            Events::TrackForCalibration => {
                if let Some(offset_ms) = audio.track_for_calibration() {
                    audio.set_hit_offset_ms(offset_ms);
                    gs.config.hit_offset_ms = offset_ms;
                    gs.config_dirty = true;
                }
            }
            Events::AdjustHitOffset { delta_ms } => {
                let updated_val = audio.get_hit_offset_ms() + delta_ms;
                audio.set_hit_offset_ms(updated_val);
                gs.config.hit_offset_ms = updated_val;
                gs.config_dirty = true;
            }
            Events::ToggleDebugMode => {
                gs.flags.ui_debug_mode = !gs.flags.ui_debug_mode;
            }
            Events::ToggleMetronome => {
                audio.toggle_metronome();
                gs.config.metronome_enabled = audio.is_metronome_enabled();
                gs.config_dirty = true;
            }
            Events::ChangeLoop(loop_num) => {
                let Some((name, new_loop)) = gs.loops.get(*loop_num).cloned() else {
                    continue;
                };
                gs.voices = Voices::new_from_voices_old_model(&new_loop.voices);
                audio.set_bpm(new_loop.bpm as f64);
                gs.beats_per_loop = new_loop.length_in_beats;
                audio.set_beats_per_loop(new_loop.length_in_beats);
                audio.reschedule();
                gs.selected_loop_idx = *loop_num;
                gs.config.last_loop = Some(name);
                gs.config.last_bpm = Some(audio.get_bpm());
                gs.config_dirty = true;
            }
            Events::ToggleDevToolsVisibility => {
                gs.flags.dev_tools_visible = !gs.flags.dev_tools_visible;
            }
            Events::SetStrictness(val) => {
                gs.strictness = *val;
                gs.config.strictness = *val;
                gs.config_dirty = true;
            }
            Events::ToggleHelpVisibility => {
                gs.flags.help_visible = !gs.flags.help_visible;
            }
            Events::ToggleEmptyTrackVisibility => {
                gs.flags.show_empty_tracks = !gs.flags.show_empty_tracks;
            }
            Events::ToggleTimingWindows => {
                gs.flags.show_timing_windows = !gs.flags.show_timing_windows;
            }
            Events::ToggleBeatHighlight => {
                gs.flags.highlight_current_beat = !gs.flags.highlight_current_beat;
            }
            Events::ToggleCountHighlight => {
                gs.flags.highlight_current_count = !gs.flags.highlight_current_count;
            }
            Events::SetNotation(notation) => {
                gs.config.notation = *notation;
                gs.config_dirty = true;
            }
            Events::CycleNotation => {
                gs.config.notation = gs.config.notation.next();
                gs.config_dirty = true;
            }
            Events::ToggleScrolling => {
                gs.config.scrolling = !gs.config.scrolling;
                gs.config_dirty = true;
            }
            Events::ToggleSidePanelVisibility => {
                gs.flags.side_panels_visible = !gs.flags.side_panels_visible;
            }
            Events::RefreshConnectedMidiDevice => {
                midi_input.refresh_connected_device();
            }
        }
    }

    Ok(())
}

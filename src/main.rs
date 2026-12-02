mod audio;
mod config;
mod consts;
mod egui_ui;
mod events;
mod game;
mod keyboard_input_handler;

mod midi;
mod midi_input_handler;
mod notation;
use midi_input_handler::MidiInputHandler;

mod score;
mod sheet;
mod time;
mod timebase;
#[cfg(test)]
mod ui_snapshots;
mod voices;

use std::error::Error;

use crate::config::AppConfig;

use audio::{Audio, VolumeChannel};
use eframe::egui;
use egui_ui::layout_ui;
use events::Events;
use game::{
    compute_ui_state, process_loop_completion, process_user_events, save_config_if_dirty,
    startup_events, update_windows, GameState, Loops,
};
use keyboard_input_handler::KeyboardInputHandler;

use voices::Loop;

use include_dir::{include_dir, Dir};

const LOOPS_DIR: Dir = include_dir!("./assets/loops");

// TOOD: move this to an env var controlled flag or similar
const MOCK_INITIAL_STATE: bool = false;

/// The whole app. eframe calls `ui` once per frame; we repaint continuously so the
/// playhead, scheduling and loop judging keep running.
struct DrumBreak {
    gs: GameState,
    audio: Audio,
    keyboard_input: KeyboardInputHandler,
    midi_input: MidiInputHandler,
    /// Events to process on the next frame: startup events, then whatever the UI emitted.
    pending_events: Vec<Events>,
    last_config_save_s: f64,
}

impl DrumBreak {
    fn new() -> Result<Self, Box<dyn Error>> {
        let version = include_str!("../VERSION").trim();
        log::info!("version: {}", version);

        // Setup game state
        let loops: Loops = read_loops()?;
        let mut gs = if MOCK_INITIAL_STATE {
            GameState::new_mock_game_state()
        } else {
            GameState::new(loops)
        };

        // Setup audio. Kira mixes on its own thread; we schedule sounds on its clock and
        // poll the clock each frame.
        let conf = AppConfig::new();
        log::debug!("App Config: {:?}", conf);
        gs.strictness = conf.strictness;
        gs.config = conf.clone();

        let mut audio = if MOCK_INITIAL_STATE {
            Audio::new_mock(&conf)
        } else {
            Audio::new(&conf)
        };
        audio.initialize()?;
        audio.set_volume(VolumeChannel::Master, conf.master_volume);
        audio.set_volume(VolumeChannel::Groove, conf.groove_volume);
        audio.set_volume(VolumeChannel::Metronome, conf.metronome_volume);
        if conf.metronome_enabled {
            audio.toggle_metronome();
        }

        // resume where the user left off (#3)
        let pending_events = startup_events(&gs);

        Ok(Self {
            gs,
            audio,
            keyboard_input: KeyboardInputHandler::new(),
            midi_input: MidiInputHandler::new(),
            pending_events,
            last_config_save_s: 0.,
        })
    }
}

impl eframe::App for DrumBreak {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // With `--features hotpatch` under `dx serve --hotpatch`, code edits reached from
        // here are patched into the running app at the next frame.
        #[cfg(feature = "hotpatch")]
        subsecond::call(|| self.frame(ui));
        #[cfg(not(feature = "hotpatch"))]
        self.frame(ui);
    }
}

impl DrumBreak {
    fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let (gs, audio) = (&mut self.gs, &mut self.audio);

        audio.update_clock_estimate();

        let mut events = std::mem::take(&mut self.pending_events);
        // read user's input and translate to events
        let (key_events, now_s, close_requested) = ctx.input(|i| {
            (
                self.keyboard_input.process(i),
                i.time,
                i.viewport().close_requested(),
            )
        });
        if !ctx.egui_wants_keyboard_input() {
            events.extend(key_events);
        }
        events.extend(self.midi_input.process());
        if close_requested {
            // Saves settings; the window then closes on its own.
            events.push(Events::Quit);
        }

        // change game state
        update_windows(gs, audio);
        process_loop_completion(gs, audio);
        if let Err(e) = process_user_events(gs, audio, &mut self.midi_input, &events) {
            log::error!("processing events: {}", e);
        }
        save_config_if_dirty(gs, now_s, &mut self.last_config_save_s, 1.0);

        if let Err(e) = audio.schedule(&gs.voices) {
            log::error!("scheduling audio: {}", e);
        }

        // render UI. Its events are handled next frame.
        let ui_state = compute_ui_state(
            gs,
            audio,
            &format!(
                "{} ({} mapping)",
                self.midi_input.attached_device_name(),
                self.midi_input.mapping_label()
            ),
        );
        layout_ui(ui, &ui_state, &mut self.pending_events);

        if gs.flags.ui_debug_mode {
            draw_fps(&ctx);
        }

        if gs.quit_requested && !close_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        ctx.request_repaint();
    }
}

/// Debug overlay (toggled with `z`).
fn draw_fps(ctx: &egui::Context) {
    let dt = ctx.input(|i| i.stable_dt).max(f32::EPSILON);
    egui::Area::new(egui::Id::unique("fps"))
        .fixed_pos(egui::pos2(8., 8.))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.colored_label(egui::Color32::GRAY, format!("FPS: {:.0}", 1. / dt));
        });
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    use consts::{WINDOW_HEIGHT, WINDOW_WIDTH};

    init_native_logger();
    #[cfg(feature = "hotpatch")]
    dioxus_devtools::connect_subsecond();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Drum Break")
            .with_inner_size([WINDOW_WIDTH as f32, WINDOW_HEIGHT as f32]),
        ..Default::default()
    };
    eframe::run_native(
        "Drum Break",
        options,
        Box::new(|_cc| Ok(Box::new(DrumBreak::new().map_err(|e| e.to_string())?))),
    )
}

#[cfg(target_arch = "wasm32")]
fn main() {
    wasm_logger::init(wasm_logger::Config::default());
}

/// Called from `index.html` after a click, since browsers only start audio after a user
/// gesture.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn start() {
    use wasm_bindgen::JsCast;

    let canvas = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("drum_break_canvas"))
        .expect("missing #drum_break_canvas")
        .dyn_into::<web_sys::HtmlCanvasElement>()
        .expect("#drum_break_canvas is not a canvas");

    wasm_bindgen_futures::spawn_local(async move {
        let result = eframe::WebRunner::new()
            .start(
                canvas,
                eframe::WebOptions::default(),
                Box::new(|_cc| Ok(Box::new(DrumBreak::new().map_err(|e| e.to_string())?))),
            )
            .await;
        if let Err(e) = result {
            log::error!("failed to start: {:?}", e);
        }
    });
}

/// Without RUST_LOG: Info for this app, Warn for dependencies (e.g. symphonia logs every
/// sample it probes at Debug). With RUST_LOG set, that level applies everywhere.
#[cfg(not(target_arch = "wasm32"))]
fn init_native_logger() {
    use log::LevelFilter;
    use simple_logger::SimpleLogger;
    let logger = if std::env::var_os("RUST_LOG").is_some() {
        SimpleLogger::new().with_level(LevelFilter::Info).env()
    } else {
        SimpleLogger::new()
            .with_level(LevelFilter::Warn)
            .with_module_level("drum_break", LevelFilter::Info)
    };
    logger.init().unwrap();
}

fn read_loops() -> Result<Vec<(String, Loop)>, Box<dyn Error>> {
    let loopdata = LOOPS_DIR.files().map(|f| (f.path(), f.contents()));

    // for each file name, load the file into Voices
    let mut loops = Vec::<(String, Loop)>::new();
    for (p, ld) in loopdata {
        // A broken loop file shouldn't stop the app from launching.
        let v: Loop = match serde_json::from_slice(ld) {
            Ok(v) => v,
            Err(e) => {
                log::error!("skipping loop {:?}: {}", p, e);
                continue;
            }
        };

        // get the name without the '.json'
        let n = p
            .to_str()
            .unwrap()
            .split(".json")
            .next()
            .expect("unable to split file name");

        loops.push((n.to_string(), v));
    }

    // sort loops by name
    loops.sort_by(|a, b| a.0.cmp(&b.0));

    Ok(loops)
}

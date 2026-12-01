mod audio;
mod config;
mod consts;
mod egui_ui;
mod events;
mod fps;
mod game;
mod keyboard_input_handler;

mod midi;
mod midi_input_handler;
use cvars_console_macroquad::MacroquadConsole;
use midi_input_handler::MidiInputHandler;

mod score;
mod time;
mod timebase;
mod ui;
mod voices;

use std::error::Error;

use crate::config::AppConfig;
use crate::fps::Fps;
use crate::ui::*;

use audio::{Audio, VolumeChannel};
use consts::{WINDOW_HEIGHT, WINDOW_WIDTH};
use game::{
    compute_ui_state, process_loop_completion, process_user_events, save_config_if_dirty,
    startup_events, update_windows, GameState, Loops,
};
use keyboard_input_handler::KeyboardInputHandler;

use macroquad::prelude::*;
use voices::Loop;

use include_dir::{include_dir, Dir};

const LOOPS_DIR: Dir = include_dir!("./assets/loops");

fn window_conf() -> Conf {
    Conf {
        window_title: "Drum Break".to_owned(),
        // fullscreen: true,
        window_width: WINDOW_WIDTH,
        window_height: WINDOW_HEIGHT,
        high_dpi: true,
        ..Default::default()
    }
}

use cvars::cvars;

// TODO: Can I wrap make a static var wrapped with std::sync::LazyLock, so this let's me effectively edit globals
// Or do I need to pass the value down via dependency injection?
cvars! {
    //! Documentation for the generated struct
    #![derive(Debug, Clone)]
    #![cvars(sorted)]

    /// Documentation for the cvar
    g_test_bool: bool = false,
}

impl Cvars {
    /// Create a new Cvars object with the default RecWars settings.
    pub fn new() -> Self {
        Self::default()
    }
}

// TOOD: move this to an env var controlled flag or similar
const MOCK_INITIAL_STATE: bool = false;

#[macroquad::main(window_conf)]
async fn main() -> Result<(), Box<dyn Error>> {
    #[cfg(not(target_arch = "wasm32"))]
    init_native_logger();
    #[cfg(target_arch = "wasm32")]
    wasm_logger::init(wasm_logger::Config::default());

    let mut my_cvars = Cvars::new();
    let mut macroquad_console = MacroquadConsole::new();

    let version = include_str!("../VERSION").trim();
    log::info!("version: {}", version);

    // Setup game state
    let loops: Loops = read_loops().await?;
    let keyboard_input = KeyboardInputHandler::new();
    let mut midi_input = MidiInputHandler::new();

    let mut gs = if MOCK_INITIAL_STATE {
        GameState::new_mock_game_state()
    } else {
        GameState::new(loops)
    };

    // Setup audio. Kira mixes on its own thread; we schedule sounds on its clock and poll
    // the clock each frame.
    let conf = AppConfig::new();
    log::debug!("App Config: {:?}", &conf);
    gs.strictness = conf.strictness;
    gs.config = conf.clone();

    let mut audio = if MOCK_INITIAL_STATE {
        Audio::new_mock(&conf)
    } else {
        Audio::new(&conf)
    };
    audio.initialize().await?;
    audio.set_volume(VolumeChannel::Master, conf.master_volume);
    audio.set_volume(VolumeChannel::Groove, conf.groove_volume);
    audio.set_volume(VolumeChannel::Metronome, conf.metronome_volume);
    if conf.metronome_enabled {
        audio.toggle_metronome();
    }
    // resume where the user left off (#3)
    let mut pending_events = startup_events(&gs);
    let mut last_config_save_s = 0.;

    // debug
    let mut fps_tracker = Fps::new();

    // Let us save settings when the window is closed (handled as Events::Quit).
    prevent_quit();

    let mut ui = UI::new();
    loop {
        audio.update_clock_estimate();

        let mut events = std::mem::take(&mut pending_events);
        // read user's input and translate to events
        if !macroquad_console.is_open() {
            events.extend(keyboard_input.process());
        }
        events.extend(ui.flush_events());

        events.extend(midi_input.process());
        if is_quit_requested() {
            events.push(events::Events::Quit);
        }

        // change game state
        update_windows(&mut gs, &audio);
        process_loop_completion(&mut gs, &mut audio);
        process_user_events(&mut gs, &mut audio, &mut midi_input, &events)?;
        save_config_if_dirty(&mut gs, get_time(), &mut last_config_save_s, 1.0);

        audio.schedule(&gs.voices).await?;

        // render UI
        ui.render(&compute_ui_state(
            &gs,
            &audio,
            &format!(
                "{} ({} mapping)",
                midi_input.attached_device_name(),
                midi_input.mapping_label()
            ),
        ));

        macroquad_console.update(&mut my_cvars);
        if gs.flags.ui_debug_mode {
            fps_tracker.update();
            fps_tracker.render();
        }

        // wait for next frame from game engine
        next_frame().await
    }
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

async fn read_loops() -> Result<Vec<(String, Loop)>, Box<dyn Error>> {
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

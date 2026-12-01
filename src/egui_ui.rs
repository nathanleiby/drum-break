use eframe::egui::{
    self,
    emath::{self, RectTransform},
    pos2, CollapsingHeader, Color32, Shape, Widget,
};

use egui_plot::{Line, Plot};

use log::info;
// The palette the grid has always used (originally macroquad's named colors).
const ORANGE: Color32 = Color32::from_rgb(255, 161, 0);
const PURPLE: Color32 = Color32::from_rgb(200, 122, 255);
const GREEN: Color32 = Color32::from_rgb(0, 228, 48);
const RED: Color32 = Color32::from_rgb(230, 41, 55);
const LIGHTGRAY: Color32 = Color32::from_rgb(200, 200, 200);
const DARKBLUE: Color32 = Color32::from_rgb(0, 82, 172);

use crate::{
    audio::VolumeChannel,
    consts::{UserHit, ALL_INSTRUMENTS},
    events::Events,
    score::{judge_loop, Accuracy, LoopResult, Strictness, TimingWindows},
    timebase::{beat_line, count_label, grid_x, BeatLine, TICKS_PER_QUARTER_NOTE},
    voices::{Instrument, Voices},
};

// This resource holds information about the game:
pub struct UIState {
    selector_vec: Vec<String>,
    selected_idx: usize,

    is_playing: bool,
    bpm: f32,
    is_metronome_enabled: bool,
    volume_master: f64,
    volume_metronome: f64,
    volume_groove: f64,

    // audio
    current_loop: i64,  // nth loop (in hit time)
    current_beat: f32,  // position in the loop (in hit time), for judging
    playhead_tick: f64, // clock position (what's being heard), for the playhead
    beats_per_loop: usize,

    hit_offset_ms: f64,

    user_hits: Vec<UserHit>,
    desired_hits: Voices,

    is_help_visible: bool,
    are_side_panels_visible: bool,

    is_dev_tools_visible: bool,
    windows: TimingWindows,
    strictness: Strictness,

    hide_empty_tracks: bool,
    show_timing_windows: bool,
    midi_device_name: String,
    // user interaction state
    // is_dragging,
}

impl Default for UIState {
    fn default() -> Self {
        Self {
            // Example stuff:
            is_playing: false,

            selector_vec: vec![
                // TODO: String::from() vs .. "".to_owned() ?
                String::from("Rock"),
                String::from("Breakbeat"),
                String::from("Samba"),
            ],
            selected_idx: 0,

            current_loop: 2,
            current_beat: 2.3,
            playhead_tick: 2.3,

            beats_per_loop: 16,
            bpm: 120.,

            is_metronome_enabled: false,
            volume_master: 1.,
            volume_metronome: 1.,
            volume_groove: 1.,

            hit_offset_ms: 0.,

            user_hits: vec![],
            desired_hits: Voices::new(),

            is_help_visible: false,
            are_side_panels_visible: false,

            is_dev_tools_visible: false,
            windows: TimingWindows::default(),
            strictness: Strictness::default(),

            hide_empty_tracks: false,
            show_timing_windows: false,

            midi_device_name: "".to_string(),
        }
    }
}

impl UIState {
    // TODO: rename related to choosing a loop
    // TODO: investigate a fix for the clippy error. Changing to a slice threw errors elsewhere in code.
    #[allow(clippy::ptr_arg)]
    pub fn selector_vec(mut self, selector_vec: &Vec<String>) -> Self {
        self.selector_vec = selector_vec.clone();
        self
    }

    pub fn set_selected_idx(&mut self, idx: usize) {
        self.selected_idx = idx;
    }

    pub fn set_is_playing(&mut self, is_playing: bool) {
        self.is_playing = is_playing;
    }

    pub fn set_current_beat(&mut self, beat: f64) {
        self.current_beat = beat as f32;
    }

    pub fn set_playhead_tick(&mut self, tick: f64) {
        self.playhead_tick = tick;
    }

    pub fn set_current_loop(&mut self, val: i64) {
        self.current_loop = val;
    }

    pub fn set_bpm(&mut self, bpm: f32) {
        self.bpm = bpm;
    }

    pub fn set_beats_per_loop(&mut self, value: usize) {
        self.beats_per_loop = value;
    }

    pub fn set_hit_offset_ms(&mut self, val: f64) {
        self.hit_offset_ms = val;
    }

    pub fn set_user_hits(&mut self, hits: &[UserHit]) {
        self.user_hits = hits.to_vec().clone();
    }

    pub fn set_desired_hits(&mut self, voices: &Voices) {
        self.desired_hits = voices.clone();
    }

    pub fn set_metronome_enabled(&mut self, enabled: bool) {
        self.is_metronome_enabled = enabled;
    }

    pub fn set_volumes(&mut self, master: f64, groove: f64, metronome: f64) {
        self.volume_master = master;
        self.volume_groove = groove;
        self.volume_metronome = metronome;
    }

    pub fn set_is_help_visible(&mut self, val: bool) {
        self.is_help_visible = val;
    }

    pub fn set_is_dev_tools_visible(&mut self, enabled: bool) {
        self.is_dev_tools_visible = enabled;
    }

    pub fn set_are_side_panels_visible(&mut self, visible: bool) {
        self.are_side_panels_visible = visible;
    }

    pub fn set_windows(&mut self, val: TimingWindows) {
        self.windows = val;
    }

    pub fn set_strictness(&mut self, val: Strictness) {
        self.strictness = val;
    }

    /// Judge loop `loop_idx` (relative to what has been heard so far).
    fn judge(&self, loop_idx: i64) -> LoopResult {
        let heard_until = if loop_idx < self.current_loop {
            f64::INFINITY
        } else if loop_idx == self.current_loop {
            self.current_beat as f64
        } else {
            f64::NEG_INFINITY
        };
        judge_loop(
            &self.user_hits,
            &self.desired_hits,
            loop_idx,
            self.beats_per_loop,
            &self.windows,
            heard_until,
        )
    }

    pub fn set_show_timing_windows(&mut self, val: bool) {
        self.show_timing_windows = val;
    }

    pub fn set_hide_empty_tracks(&mut self, val: bool) {
        self.hide_empty_tracks = val;
    }

    pub fn set_midi_device_name(&mut self, val: &str) {
        self.midi_device_name = val.to_owned();
    }
}

pub fn layout_ui(ui: &mut egui::Ui, ui_state: &UIState, events: &mut Vec<Events>) {
    dev_tools(ui, ui_state, events);

    draw_top_panel(ui, ui_state, events);

    draw_left_panel(ui, ui_state, events);

    draw_right_panel(ui, ui_state, events);

    draw_central_panel(ui, ui_state, events);

    help_window(ui.ctx(), ui_state);
}

fn help_window(ctx: &egui::Context, ui_state: &UIState) {
    if !ui_state.is_help_visible {
        return;
    }

    const SHORTCUTS: &[(&str, &str)] = &[
        (
            "1 - 0",
            "Hit Crash, Ride, Open HH, Closed HH, Tom 1-3, Snare, Kick, Pedal HH",
        ),
        ("Space", "Play / Pause"),
        ("s", "Stop (rewind and clear hits)"),
        ("Up / Down", "BPM +1 / -1"),
        ("Right / Left (hold)", "BPM up / down quickly"),
        ("m", "Toggle metronome"),
        ("r", "Clear your hits"),
        (
            "=",
            "Calibration tap (tap along with the metronome ~8 times)",
        ),
        ("[ / ]", "Hit offset -1ms / +1ms (Shift: 10ms)"),
        ("a", "Show dev tools"),
        ("z", "Show FPS"),
        ("/", "Show / hide this help"),
        ("q", "Quit"),
    ];

    let title = format!("Help (Drum Break {})", include_str!("../VERSION").trim());
    egui::Window::new(title).show(ctx, |ui| {
        egui::Grid::new("help_grid")
            .num_columns(2)
            .striped(true)
            .show(ui, |ui| {
                for (key, action) in SHORTCUTS {
                    ui.monospace(*key);
                    ui.label(*action);
                    ui.end_row();
                }
            });
        ui.separator();
        ui.label("Grid colors: green = correct, orange = early, purple = late, red = miss.");
        ui.label("Gold Mode: 3 perfect loops in a row raises the BPM.");
        ui.label("Click a grid cell to add or remove a note.");
    });
}

fn dev_tools(ui: &mut egui::Ui, ui_state: &UIState, _events: &mut Vec<Events>) {
    if !ui_state.is_dev_tools_visible {
        return;
    }

    egui::Panel::bottom("bottom_panel").show(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.heading("Dev Tools");
        });
        CollapsingHeader::new("Accuracy")
            .default_open(true)
            .show(ui, |ui| {
                let (correct_ms, miss_ms) = ui_state.windows.as_ms(ui_state.bpm as f64);
                ui.label(format!(
                    "{} @ {:.0} BPM: correct ±{:.1}ms ({:.3} ticks), miss ±{:.1}ms ({:.3} ticks)",
                    ui_state.strictness.label(),
                    ui_state.bpm,
                    correct_ms,
                    ui_state.windows.correct,
                    miss_ms,
                    ui_state.windows.miss,
                ));
            });
    });
}

fn draw_top_panel(ui: &mut egui::Ui, ui_state: &UIState, events: &mut Vec<Events>) {
    egui::Panel::top("top_panel").show(ui, |ui| {
        egui::MenuBar::new().ui(ui, |ui| {
            let button_text = match ui_state.is_playing {
                true => "Pause",
                false => "Play",
            };
            if ui.button(button_text).clicked() {
                events.push(Events::Pause);
            }
            if ui
                .button("Stop")
                .on_hover_text("Rewind to the start and clear your hits (s)")
                .clicked()
            {
                events.push(Events::Stop);
            }

            ui.separator();

            ui.add(egui::Label::new("BPM"));

            let mut local_bpm = ui_state.bpm;
            let bpm_slider = egui::Slider::new(&mut local_bpm, 40.0..=240.0);
            let bpm_slider_resp = bpm_slider.ui(ui);
            if bpm_slider_resp.changed() {
                events.push(Events::SetBPM(local_bpm as f64));
            }
            if ui.button("-").clicked() {
                events.push(Events::ChangeBPM { delta: -1. });
            }
            if ui.button("+").clicked() {
                events.push(Events::ChangeBPM { delta: 1. });
            }

            ui.separator();

            let selector_text = if !ui_state.selector_vec.is_empty() {
                &ui_state.selector_vec[ui_state.selected_idx]
            } else {
                "No loops"
            };
            egui::ComboBox::from_label("")
                .selected_text(selector_text.to_string())
                .show_ui(ui, |ui| {
                    for i in 0..ui_state.selector_vec.len() {
                        let mut current_value = &ui_state.selector_vec[i];
                        let value = ui.selectable_value(
                            &mut current_value,
                            &ui_state.selector_vec[ui_state.selected_idx],
                            &ui_state.selector_vec[i],
                        );
                        if value.clicked() {
                            events.push(Events::ChangeLoop(i));
                        }
                    }
                });

            ui.separator();

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Advanced View").clicked() {
                    events.push(Events::ToggleSidePanelVisibility);
                }
            });
        });
    });
}

fn draw_left_panel(ui: &mut egui::Ui, ui_state: &UIState, events: &mut Vec<Events>) {
    if !ui_state.are_side_panels_visible {
        return;
    }

    egui::Panel::left("left_panel")
        .resizable(true)
        .default_size(150.0)
        .size_range(80.0..=240.0)
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.heading("Left Panel");
            });

            ui.separator();

            ui.add(egui::Label::new("**Volume**"));
            for (label, channel, value) in [
                ("Master", VolumeChannel::Master, ui_state.volume_master),
                ("Groove", VolumeChannel::Groove, ui_state.volume_groove),
                (
                    "Metronome",
                    VolumeChannel::Metronome,
                    ui_state.volume_metronome,
                ),
            ] {
                ui.label(label);
                let mut v = value;
                if ui
                    .add(egui::Slider::new(&mut v, 0.0..=1.0).show_value(false))
                    .changed()
                {
                    events.push(Events::SetVolume { channel, value: v });
                }
            }
            let button_text = match ui_state.is_metronome_enabled {
                true => "Disable Metronome",
                false => "Enable Metronome",
            };
            if ui.button(button_text).clicked() {
                events.push(Events::ToggleMetronome);
            }

            ui.separator();

            ui.add(egui::Label::new("**Loop Status**"));
            ui.add(egui::Label::new("Current Loop"));
            ui.add(egui::Label::new(format!("{}", ui_state.current_loop)));
            ui.add(egui::Label::new("Current Beat"));
            ui.add(egui::Label::new(format!("{}", ui_state.current_beat)));

            ui.separator();

            gold_mode(ui, ui_state);
        });
}

fn draw_right_panel(ui: &mut egui::Ui, ui_state: &UIState, events: &mut Vec<Events>) {
    if !ui_state.are_side_panels_visible {
        return;
    }

    egui::Panel::right("right_panel")
        .resizable(true)
        .default_size(150.0)
        .size_range(80.0..=240.0)
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.heading("Right Panel");
            });

            ui.group(|ui| {
                ui.add(egui::Label::new("Hit offset"))
                    .on_hover_text("How late your hits register (audio + MIDI latency). Only affects scoring. Tap '=' along with the metronome to calibrate. '[' / ']' nudge by 1ms (Shift: 10ms).");
                ui.label(format!("{:.0} ms", ui_state.hit_offset_ms));
                ui.horizontal(|ui| {
                    if ui.button("-10").clicked() {
                        events.push(Events::AdjustHitOffset { delta_ms: -10. });
                    }
                    if ui.button("-1").clicked() {
                        events.push(Events::AdjustHitOffset { delta_ms: -1. });
                    }
                    if ui.button("+1").clicked() {
                        events.push(Events::AdjustHitOffset { delta_ms: 1. });
                    }
                    if ui.button("+10").clicked() {
                        events.push(Events::AdjustHitOffset { delta_ms: 10. });
                    }
                });
            });

            ui.separator();

            ui.group(|ui| {
                ui.add(egui::Label::new("Timing"))
                    .on_hover_text("How close a hit must be to count as Correct. Extra hits always count against your score.");
                egui::ComboBox::from_id_salt("strictness")
                    .selected_text(ui_state.strictness.label())
                    .show_ui(ui, |ui| {
                        for s in Strictness::ALL {
                            if ui
                                .selectable_label(s == ui_state.strictness, s.label())
                                .clicked()
                            {
                                events.push(Events::SetStrictness(s));
                            }
                        }
                    });
                let mut show_windows = ui_state.show_timing_windows;
                if ui
                    .checkbox(&mut show_windows, "Show timing windows")
                    .on_hover_text("Draw each note as its windows: faded = Early/Late, solid = Correct.")
                    .changed()
                {
                    events.push(Events::ToggleTimingWindows);
                }
            });

            ui.separator();
            egui::widgets::global_theme_preference_buttons(ui);

            ui.separator();

            ui.add(egui::Label::new("**UI**"));
            let button_text = match ui_state.hide_empty_tracks {
                true => "Show Empty Tracks",
                false => "Hide Empty Tracks",
            };
            if ui.button(button_text).clicked() {
                events.push(Events::ToggleEmptyTrackVisibility);
            }

            ui.separator();

            ui.group(|ui| {
                ui.add(egui::Label::new("**MIDI**"));
                ui.add(egui::Label::new(format!(
                    "attached device: {}",
                    ui_state.midi_device_name
                )));

                if ui.button("Refresh Connected Midi Device").clicked() {
                    events.push(Events::RefreshConnectedMidiDevice);
                }
            });

            ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                ui.add(egui::Hyperlink::from_label_and_url(
                    "Source code.",
                    "https://github.com/nathanleiby/drum-break",
                ));
                egui::warn_if_debug_build(ui);
            });
        });
}

fn draw_central_panel(ui: &mut egui::Ui, ui_state: &UIState, events: &mut Vec<Events>) {
    egui::CentralPanel::default_margins().show(ui, |ui| {
        draw_beat_grid(ui_state, ui, events);
    });
}

const VIRTUAL_WIDTH: f32 = 800.;
const VIRTUAL_HEIGHT: f32 = 1000.;
/// Width (in points) of the instrument-name column left of the beat grid.
const LABEL_COLUMN_WIDTH: f32 = 90.;
/// Height (in points) of the "1 & 2 & ..." row above the beat grid.
const COUNT_ROW_HEIGHT: f32 = 22.;

fn draw_beat_grid(ui_state: &UIState, ui: &mut egui::Ui, events: &mut Vec<Events>) {
    let (response, painter) = ui.allocate_painter(
        egui::Vec2::new(ui.available_width(), ui.available_height()),
        egui::Sense::hover(),
    );
    // a row of counts ("1 & 2 & ...") on top, and instrument names in their own column
    let (count_rect, body_rect) = response
        .rect
        .split_top_bottom_at_y(response.rect.top() + COUNT_ROW_HEIGHT);
    let (label_rect, grid_rect) =
        body_rect.split_left_right_at_x(body_rect.left() + LABEL_COLUMN_WIDTH);

    let to_screen = emath::RectTransform::from_to(
        egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::Vec2::new(VIRTUAL_WIDTH, VIRTUAL_HEIGHT),
        ),
        grid_rect,
    );
    let from_screen = emath::RectTransform::from_to(
        grid_rect,
        egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::Vec2::new(VIRTUAL_WIDTH, VIRTUAL_HEIGHT),
        ),
    );

    let visible_instruments: Vec<&Instrument> = if ui_state.hide_empty_tracks {
        ALL_INSTRUMENTS
            .iter()
            .enumerate()
            .filter(|(_, ins)| !ui_state.desired_hits.get_instrument_beats(ins).is_empty())
            .map(|(_, ins)| ins)
            .collect()
    } else {
        ALL_INSTRUMENTS.iter().filter(|_| true).collect()
    };

    let visible_rows = visible_instruments.len();
    let visible_cols = ui_state.beats_per_loop;

    let width_scale: f32 = VIRTUAL_WIDTH / visible_cols as f32;
    let height_scale: f32 = VIRTUAL_HEIGHT / visible_rows as f32;

    // capture mouse clicks and toggle relevant beat
    ui.input(|i| {
        for event in &i.raw.events {
            if let egui::Event::PointerButton {
                pos, pressed: true, ..
            } = event
            {
                // check if click is within the beat grid's bounds
                if !grid_rect.contains(*pos) {
                    continue;
                }

                // Translate to (row, col)
                let tpos = from_screen.transform_pos(*pos);
                let row = (tpos.y * visible_rows as f32 / VIRTUAL_HEIGHT) as usize;
                let col = (tpos.x * visible_cols as f32 / VIRTUAL_WIDTH) as usize;
                info!(
                    "click at position = {:?} [[tpos = {:?}]] (row={:?}, col={:?})",
                    pos, tpos, row, col,
                );

                // map from UI display to instrument
                let res = visible_instruments.iter().enumerate().find(|x| x.0 == row);
                let ins = match res {
                    Some(x) => *x.1,
                    None => panic!("invalid instrument idx"),
                };
                events.push(Events::ToggleBeat {
                    ins: *ins,
                    beat: col as f64,
                });
            }
        }
    });

    let mut shapes = vec![];

    draw_background(to_screen, &mut shapes);

    draw_zebra_stripes(visible_rows, height_scale, to_screen, &mut shapes);

    draw_quarter_note_shading(visible_cols, width_scale, to_screen, &mut shapes);

    draw_beat_lines(visible_cols, width_scale, to_screen, &mut shapes);

    draw_horizontal_lines(visible_rows, height_scale, to_screen, &mut shapes);

    // Draw Note Successes
    let current = ui_state.judge(ui_state.current_loop);
    draw_note_successes(
        &current,
        ui_state.show_timing_windows.then_some(&ui_state.windows),
        to_screen,
        &mut shapes,
        width_scale,
        height_scale,
        &visible_instruments,
    );

    // Draw User Hits
    draw_user_hits(
        ui_state,
        to_screen,
        &mut shapes,
        height_scale,
        &visible_instruments,
    );

    draw_current_beat(
        ui_state.playhead_tick,
        to_screen,
        ui,
        &mut shapes,
        ui_state.beats_per_loop,
    );

    // render them
    painter.extend(shapes);

    draw_counts(
        &painter,
        ui,
        count_rect,
        to_screen,
        visible_cols,
        width_scale,
        ui_state.playhead_tick,
    );

    for (row, item) in visible_instruments.iter().enumerate().take(visible_rows) {
        let name = match item {
            Instrument::ClosedHihat => "Hi-hat",
            Instrument::Snare => "Snare",
            Instrument::Kick => "Kick",
            Instrument::OpenHihat => "Open Hi-hat",
            Instrument::Ride => "Ride",
            Instrument::Crash => "Crash",
            Instrument::Tom1 => "Tom1 (High)",
            Instrument::Tom2 => "Tom2 (Med)",
            Instrument::Tom3 => "Tom3 (Low)",
            Instrument::PedalHiHat => "Pedal Hi-hat",
        };
        let row_height = grid_rect.height() / visible_rows as f32;
        let t_rect = egui::Rect::from_min_size(
            pos2(
                label_rect.left(),
                label_rect.top() + row as f32 * row_height,
            ),
            egui::Vec2::new(label_rect.width() - 4., row_height),
        );
        ui.put(
            t_rect,
            egui::Label::new(name).wrap_mode(egui::TextWrapMode::Truncate),
        );
    }
}

fn draw_background(to_screen: RectTransform, shapes: &mut Vec<Shape>) {
    let bg_rect = egui::Shape::rect_filled(
        to_screen.transform_rect(egui::Rect {
            min: pos2(0., 0.),
            max: pos2(VIRTUAL_WIDTH, VIRTUAL_HEIGHT),
        }),
        egui::CornerRadius::default(),
        Color32::LIGHT_BLUE,
    );
    shapes.push(bg_rect);
}

/// Draw horizontal "zebra" stripes for row legibility
fn draw_zebra_stripes(
    visible_rows: usize,
    height_scale: f32,
    to_screen: RectTransform,
    shapes: &mut Vec<Shape>,
) {
    const LIGHTER_BLUE: Color32 = Color32::from_rgb(163, 206, 220);
    for visible_row in 0..visible_rows {
        if visible_row % 2 == 0 {
            continue;
        }

        let base_pos = pos2(0., (visible_row as f32) * height_scale);
        let start_pt = to_screen.transform_pos(base_pos);
        let end_pt =
            to_screen.transform_pos(base_pos + egui::Vec2::new(VIRTUAL_WIDTH, 1. * height_scale));
        let shape = egui::Shape::rect_filled(
            egui::Rect::from_two_pos(start_pt, end_pt),
            egui::CornerRadius::default(),
            LIGHTER_BLUE,
        );
        shapes.push(shape);
    }
}

/// Shade every other quarter note's cells (its "1" and "&"), so beats are easy to count.
fn draw_quarter_note_shading(
    visible_cols: usize,
    width_scale: f32,
    to_screen: RectTransform,
    shapes: &mut Vec<Shape>,
) {
    let per_quarter = TICKS_PER_QUARTER_NOTE as usize;
    for col in (per_quarter..visible_cols).step_by(2 * per_quarter) {
        let rect = to_screen.transform_rect(egui::Rect::from_min_size(
            pos2(col as f32 * width_scale, 0.),
            egui::Vec2::new(per_quarter as f32 * width_scale, VIRTUAL_HEIGHT),
        ));
        shapes.push(egui::Shape::rect_filled(
            rect,
            egui::CornerRadius::default(),
            Color32::from_black_alpha(14),
        ));
    }
}

/// Vertical lines through each beat (the centre of its cell, see `grid_x`): strongest on
/// bars, then quarter notes, with dashed 8th notes.
fn draw_beat_lines(
    visible_cols: usize,
    width_scale: f32,
    to_screen: RectTransform,
    shapes: &mut Vec<Shape>,
) {
    for col in 0..visible_cols {
        let x = (col as f32 + 0.5) * width_scale;
        let points = [
            to_screen.transform_pos(pos2(x, 0.)),
            to_screen.transform_pos(pos2(x, VIRTUAL_HEIGHT)),
        ];
        match beat_line(col) {
            BeatLine::Bar => {
                shapes.push(Shape::line_segment(points, (2.5, Color32::DARK_GRAY)));
            }
            BeatLine::Quarter => {
                shapes.push(Shape::line_segment(points, (1., Color32::DARK_GRAY)));
            }
            BeatLine::Eighth => {
                shapes.extend(Shape::dashed_line(&points, (1., Color32::GRAY), 6., 6.));
            }
        }
    }
}

/// "1 & 2 & ..." above each beat, with the one under the playhead highlighted.
fn draw_counts(
    painter: &egui::Painter,
    ui: &egui::Ui,
    count_rect: egui::Rect,
    to_screen: RectTransform,
    visible_cols: usize,
    width_scale: f32,
    playhead_tick: f64,
) {
    let current_col = grid_x(playhead_tick, visible_cols as f64).floor() as usize;
    for col in 0..visible_cols {
        let x = to_screen
            .transform_pos(pos2((col as f32 + 0.5) * width_scale, 0.))
            .x;
        let is_quarter = beat_line(col) != BeatLine::Eighth;
        let color = if col == current_col {
            ui.visuals().strong_text_color()
        } else if is_quarter {
            ui.visuals().text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        let size = if is_quarter { 15. } else { 12. };
        painter.text(
            pos2(x, count_rect.center().y),
            egui::Align2::CENTER_CENTER,
            count_label(col),
            egui::FontId::proportional(size),
            color,
        );
    }
}

/// Draw a horizontal line through the middle of each instrument's track
fn draw_horizontal_lines(
    visible_rows: usize,
    height_scale: f32,
    to_screen: RectTransform,
    shapes: &mut Vec<Shape>,
) {
    for visible_row in 0..visible_rows {
        let base_pos = pos2(0., (visible_row as f32 + 0.5) * height_scale);
        let start_pt = to_screen.transform_pos(base_pos);
        let end_pt = to_screen.transform_pos(base_pos + egui::Vec2::new(VIRTUAL_WIDTH, 0.));
        let shape = egui::Shape::line(
            vec![start_pt, end_pt],
            egui::Stroke::new(1.0_f32, Color32::DARK_GRAY),
        );
        shapes.push(shape);
    }
}

/// Gap around a cell's contents, as a fraction of the cell size.
const CELL_PADDING: f32 = 0.02;

/// The cell for column `beat`. A note at tick `beat` is centred in it (see `grid_x`), on
/// that beat's grid line.
fn rect_for_col_row(
    beat: f64,
    row: usize,
    to_screen: RectTransform,
    width_scale: f32,
    height_scale: f32,
) -> egui::Rect {
    let base_pos = pos2(beat as f32 * width_scale, row as f32 * height_scale);

    let percent_padding = CELL_PADDING;
    to_screen.transform_rect(egui::Rect {
        min: base_pos
            + egui::Vec2::new(
                width_scale * percent_padding,
                height_scale * percent_padding,
            ),
        max: base_pos
            + egui::Vec2::new(
                width_scale * (1. - percent_padding),
                height_scale * (1. - percent_padding),
            ),
    })
}

fn draw_current_beat(
    playhead_tick: f64,
    to_screen: RectTransform,
    ui: &egui::Ui,
    shapes: &mut Vec<Shape>,
    beats_per_loop: usize,
) {
    let x =
        grid_x(playhead_tick, beats_per_loop as f64) as f32 / beats_per_loop as f32 * VIRTUAL_WIDTH;
    let base_pos = pos2(x - 1., 0.);
    let t_rect = to_screen.transform_rect(egui::Rect {
        min: base_pos,
        max: base_pos + egui::Vec2::new(2., VIRTUAL_HEIGHT),
    });

    let bar_color = if ui.visuals().dark_mode {
        Color32::YELLOW
    } else {
        Color32::BLUE
    };
    let shape = egui::Shape::rect_filled(t_rect, egui::CornerRadius::default(), bar_color);
    shapes.push(shape);
}

/// How many past loops of hits to show (older ones fade out).
const HIT_HISTORY_LOOPS: i64 = 4;

/// How many past loops the UI needs hits for (Gold Mode panel shows the last 5).
pub const UI_LOOKBACK_LOOPS: i64 = 5;

fn draw_user_hits(
    ui_state: &UIState,
    to_screen: RectTransform,
    shapes: &mut Vec<Shape>,
    height_scale: f32,
    visible_instruments: &[&Instrument],
) {
    // Include the next loop too: early hits for its downbeat arrive during this loop.
    for loop_idx in (ui_state.current_loop - HIT_HISTORY_LOOPS + 1)..=(ui_state.current_loop + 1) {
        let age = (ui_state.current_loop - loop_idx).max(0);
        let alpha = 1. - age as f32 / HIT_HISTORY_LOOPS as f32;
        for hit in ui_state.judge(loop_idx).hits {
            let Some(row) = visible_instruments
                .iter()
                .position(|i| **i == hit.instrument)
            else {
                continue;
            };
            draw_user_hit(
                hit.beat,
                hit.accuracy,
                alpha,
                row,
                to_screen,
                shapes,
                height_scale,
                ui_state.beats_per_loop,
            );
        }
    }
}

/// Color for a judged note or hit.
fn accuracy_color(acc: Accuracy, unknown: Color32) -> Color32 {
    match acc {
        Accuracy::Early => ORANGE,
        Accuracy::Late => PURPLE,
        Accuracy::Correct => GREEN,
        Accuracy::Miss => RED,
        Accuracy::Unknown => unknown,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_user_hit(
    beat: f64,
    accuracy: Option<Accuracy>,
    alpha: f32,
    row: usize,
    to_screen: RectTransform,
    shapes: &mut Vec<Shape>,
    height_scale: f32,
    beats_per_loop: usize,
) {
    // Early hits for the downbeat have a slightly negative loop-relative beat; `grid_x`
    // wraps them into the downbeat's cell.
    let x = grid_x(beat, beats_per_loop as f64) as f32 / beats_per_loop as f32 * VIRTUAL_WIDTH;

    let base_pos = pos2(x - 1., row as f32 * height_scale);
    let t_rect = to_screen.transform_rect(egui::Rect {
        min: base_pos,
        max: base_pos + egui::Vec2::new(2., height_scale * 0.95),
    });

    // extra hits (matched to no note) are drawn dark gray
    let color = match accuracy {
        Some(acc) => accuracy_color(acc, LIGHTGRAY),
        None => Color32::from_gray(60),
    }
    .gamma_multiply(alpha);

    shapes.push(egui::Shape::rect_filled(
        t_rect,
        egui::CornerRadius::default(),
        color,
    ));
}

/// Each note is a box centred on its beat line.
///
/// With `windows` (a debug view), it's drawn as its timing windows instead: the full width
/// is the miss window (a hit inside it counts as Early/Late) and the solid inner band is
/// the Correct window. Both are in ticks, so they narrow at slower tempos or stricter
/// settings, and the miss window maxes out at a full cell at fast tempos.
fn draw_note_successes(
    result: &LoopResult,
    windows: Option<&TimingWindows>,
    to_screen: RectTransform,
    shapes: &mut Vec<Shape>,
    width_scale: f32,
    height_scale: f32,
    visible_instruments: &[&Instrument],
) {
    for note in &result.notes {
        let Some(row) = visible_instruments
            .iter()
            .position(|i| **i == note.instrument)
        else {
            continue;
        };
        let color = accuracy_color(note.accuracy, DARKBLUE);
        let cell = rect_for_col_row(note.beat, row, to_screen, width_scale, height_scale);
        let rounding = egui::CornerRadius::default().at_least(5);
        let Some(windows) = windows else {
            shapes.push(Shape::rect_filled(cell, rounding, color));
            continue;
        };
        let tick_width = cell.width() / (1. - 2. * CELL_PADDING);
        let band = |half_width_ticks: f64| {
            egui::Rect::from_center_size(
                cell.center(),
                egui::Vec2::new(
                    (2. * half_width_ticks as f32 * tick_width).min(cell.width()),
                    cell.height(),
                ),
            )
        };
        shapes.push(Shape::rect_filled(
            band(windows.miss),
            rounding,
            color.gamma_multiply(0.45),
        ));
        shapes.push(Shape::rect_filled(band(windows.correct), rounding, color));
    }
}

fn gold_mode(ui: &mut egui::Ui, ui_state: &UIState) {
    ui.add(egui::Label::new("**Gold Mode**"));

    // build up a string
    let mut s = String::new();

    let mut points: Vec<[f64; 2]> = vec![];
    for i in 1..=UI_LOOKBACK_LOOPS {
        let result = ui_state.judge(ui_state.current_loop - i);

        // Simpler than chart.. TODO: support for colored emoji
        // 🔴
        // 🟠
        // 🟡
        // 🟢
        // ✅
        let ratio = result.score();
        s.push(if result.is_ace() {
            '✅'
        } else if ratio > 0.7 {
            '🟢'
        } else {
            '🔴'
        });
        points.push([i as f64, ratio * 100_f64]);
    }
    ui.add(egui::Label::new(s));

    // PLOT
    let line = Line::new("gold_mode", points).color(Color32::from_rgb(100, 200, 100));

    let plot = Plot::new("Gold Mode")
        // .legend(Legend::default())
        .show_axes([true, true])
        .include_y(0.0)
        .include_y(100.0)
        .allow_drag(false);

    plot.show(ui, |plot_ui| {
        plot_ui.line(line);
    });
}

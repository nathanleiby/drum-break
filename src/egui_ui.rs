use eframe::egui::{self, CollapsingHeader, Color32, Widget};

use egui_plot::{Line, Plot};

use crate::{
    audio::VolumeChannel,
    consts::UserHit,
    events::Events,
    score::{judge_loop, LoopResult, Strictness, TimingWindows},
    voices::Voices,
};

// This resource holds information about the game:
pub struct UIState {
    pub(crate) selector_vec: Vec<String>,
    pub(crate) selected_idx: usize,

    pub(crate) is_playing: bool,
    pub(crate) bpm: f32,
    pub(crate) is_metronome_enabled: bool,
    pub(crate) volume_master: f64,
    pub(crate) volume_metronome: f64,
    pub(crate) volume_groove: f64,

    // audio
    pub(crate) current_loop: i64,  // nth loop (in hit time)
    pub(crate) current_beat: f32,  // position in the loop (in hit time), for judging
    pub(crate) playhead_tick: f64, // clock position (what's being heard), for the playhead
    pub(crate) beats_per_loop: usize,

    pub(crate) hit_offset_ms: f64,

    pub(crate) user_hits: Vec<UserHit>,
    pub(crate) desired_hits: Voices,

    pub(crate) is_help_visible: bool,
    pub(crate) are_side_panels_visible: bool,

    pub(crate) is_dev_tools_visible: bool,
    pub(crate) windows: TimingWindows,
    pub(crate) strictness: Strictness,

    pub(crate) show_empty_tracks: bool,
    pub(crate) show_timing_windows: bool,
    pub(crate) highlight_current_beat: bool,
    pub(crate) highlight_current_count: bool,
    /// Scrolling view: the music moves past a fixed playhead.
    pub(crate) scrolling: bool,
    pub(crate) notation: crate::sheet::Notation,
    pub(crate) midi_device_name: String,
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

            show_empty_tracks: false,
            show_timing_windows: false,
            highlight_current_beat: false,
            highlight_current_count: false,
            scrolling: false,
            notation: crate::sheet::Notation::default(),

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
    pub(crate) fn judge(&self, loop_idx: i64) -> LoopResult {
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

    pub fn set_notation(&mut self, val: crate::sheet::Notation) {
        self.notation = val;
    }

    pub fn set_scrolling(&mut self, val: bool) {
        self.scrolling = val;
    }

    pub fn set_show_empty_tracks(&mut self, val: bool) {
        self.show_empty_tracks = val;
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

    crate::sheet::draw_central_panel(ui, ui_state, events);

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
        ("n", "Grid / staff notation"),
        ("f", "Scrolling view on / off"),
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
        ui.label("Notes are black (white in dark mode) until played, then green = correct, orange = early, purple = late. A faded note with a red ring was missed.");
        ui.label("Your hits are the ticks under each note (dots on the staff): left of the note = early, right = late. Gray = an extra hit, which costs score.");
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

            for notation in crate::sheet::Notation::ALL {
                if ui
                    .selectable_label(ui_state.notation == notation, notation.label())
                    .on_hover_text("Grid: a row per drum. Staff: drum notation, like a chart. (n)")
                    .clicked()
                {
                    events.push(Events::SetNotation(notation));
                }
            }
            if ui
                .selectable_label(ui_state.scrolling, "Scroll")
                .on_hover_text(
                    "Move the music past a fixed playhead, so you can always read ahead (f)",
                )
                .clicked()
            {
                events.push(Events::ToggleScrolling);
            }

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
            let mut show_empty = ui_state.show_empty_tracks;
            if ui
                .checkbox(&mut show_empty, "Show unused drums")
                .on_hover_text("Show a row for every drum, not just the ones this groove (or you) played.")
                .changed()
            {
                events.push(Events::ToggleEmptyTrackVisibility);
            }
            let mut beat_highlight = ui_state.highlight_current_beat;
            if ui
                .checkbox(&mut beat_highlight, "Shade the beat being played")
                .on_hover_text("Experimental: a band behind the playhead that steps from cell to cell.")
                .changed()
            {
                events.push(Events::ToggleBeatHighlight);
            }
            let mut count_highlight = ui_state.highlight_current_count;
            if ui
                .checkbox(&mut count_highlight, "Highlight the count being played")
                .on_hover_text("Experimental: the \"1 & 2 &\" count under the playhead sits in a pill.")
                .changed()
            {
                events.push(Events::ToggleCountHighlight);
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

/// How many past loops the UI needs hits for (Gold Mode panel shows the last 5).
pub const UI_LOOKBACK_LOOPS: i64 = 5;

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

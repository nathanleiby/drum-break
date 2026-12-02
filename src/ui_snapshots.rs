//! Renders the main views headlessly to PNGs, for eyeballing UI changes without a window,
//! audio device or drum kit: `just ui_snapshots` (writes `target/ui-snapshots/*.png`).
//!
//! Ignored by default since it needs a GPU (wgpu), which CI doesn't have.

use eframe::egui;
use egui_kittest::Harness;

use crate::{
    consts::{UserHit, ALL_INSTRUMENTS},
    egui_ui::{layout_ui, UIState},
    score::Strictness,
    voices::{Loop, Voices},
};

/// A deterministic "drummer": hits most notes with some jitter, misses a few, and adds the
/// occasional extra hit, for loops `0..=current_loop` up to `current_beat`.
fn simulated_hits(
    voices: &Voices,
    len: usize,
    current_loop: i64,
    current_beat: f64,
) -> Vec<UserHit> {
    let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
    let mut rand = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % 10_000) as f64 / 10_000.
    };
    let mut hits = vec![];
    for loop_idx in 0..=current_loop {
        for ins in ALL_INSTRUMENTS {
            for beat in voices.get_instrument_beats(&ins) {
                if loop_idx == current_loop && *beat > current_beat {
                    continue;
                }
                let r = rand();
                let jitter = (rand() - 0.5) * 0.4;
                if r < 0.08 {
                    continue; // miss
                }
                let tick = loop_idx as f64 * len as f64 + beat;
                hits.push(UserHit::new(ins, tick + jitter));
                if r > 0.96 {
                    hits.push(UserHit::new(ins, tick + 0.45)); // extra
                }
            }
        }
    }
    // a wrong drum
    hits.push(UserHit::new(
        crate::voices::Instrument::Tom2,
        current_loop as f64 * len as f64 + 3.,
    ));
    hits.sort_by(|a, b| a.clock_tick.total_cmp(&b.clock_tick));
    hits
}

fn state_for(loop_file: &str, current_beat: f64, configure: impl Fn(&mut UIState)) -> UIState {
    let lp = Loop::new_from_file(&format!("assets/loops/{loop_file}.json")).unwrap();
    let voices = Voices::new_from_voices_old_model(&lp.voices);
    let len = lp.length_in_beats;
    let current_loop = 3;
    let mut s = UIState::default().selector_vec(&vec![loop_file.to_string()]);
    s.set_is_playing(true);
    s.set_bpm(lp.bpm as f32);
    s.set_beats_per_loop(len);
    s.set_current_loop(current_loop);
    s.set_current_beat(current_beat);
    s.set_playhead_tick(current_loop as f64 * len as f64 + current_beat);
    s.set_desired_hits(&voices);
    s.set_user_hits(&simulated_hits(&voices, len, current_loop, current_beat));
    s.set_strictness(Strictness::Standard);
    s.set_windows(Strictness::Standard.windows(lp.bpm as f64));
    configure(&mut s);
    s
}

fn render(name: &str, state: UIState, theme: egui::Theme, size: (f32, f32)) {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(size.0, size.1))
        .with_pixels_per_point(1.5)
        .with_theme(theme)
        .with_accessibility_check(false)
        .build_ui(|ui| {
            let mut events = vec![];
            layout_ui(ui, &state, &mut events);
        });
    harness.run();
    let image = harness.render().expect("render failed (needs a GPU)");
    let dir = std::path::Path::new("target/ui-snapshots");
    std::fs::create_dir_all(dir).unwrap();
    image.save(dir.join(format!("{name}.png"))).unwrap();
}

#[test]
#[ignore = "needs a GPU; run with `just ui_snapshots`"]
fn render_ui_snapshots() {
    const SIZE: (f32, f32) = (1280., 720.);
    // edge cases: a short loop, a hands-only exercise, the timing-windows debug view, the
    // experimental playhead highlights, and a small window
    render(
        "short_loop_staff",
        state_for("short_loop", 3.2, |s| {
            s.set_notation(crate::sheet::Notation::Staff)
        }),
        egui::Theme::Light,
        SIZE,
    );
    render(
        "l1-3_staff",
        state_for("l1-3", 6.1, |s| {
            s.set_notation(crate::sheet::Notation::Staff)
        }),
        egui::Theme::Light,
        SIZE,
    );
    render(
        "help",
        state_for("samba", 6.1, |s| s.set_is_help_visible(true)),
        egui::Theme::Light,
        SIZE,
    );
    render(
        "cup_stacker_windows",
        state_for("cup_stacker", 6.1, |s| s.set_show_timing_windows(true)),
        egui::Theme::Light,
        SIZE,
    );
    render(
        "samba_highlights",
        state_for("samba", 6.1, |s| {
            s.highlight_current_beat = true;
            s.highlight_current_count = true;
        }),
        egui::Theme::Light,
        SIZE,
    );
    render(
        "cup_stacker_small_staff",
        state_for("cup_stacker", 6.1, |s| {
            s.set_notation(crate::sheet::Notation::Staff)
        }),
        egui::Theme::Light,
        (800., 500.),
    );
    for (name, loop_file, beat) in [
        ("basket_case", "basket_case_verse", 9.3),
        ("samba", "samba", 5.6),
        ("use_me", "use_me_m2", 13.2),
    ] {
        render(
            name,
            state_for(loop_file, beat, |_| {}),
            egui::Theme::Light,
            SIZE,
        );
        render(
            &format!("{name}_scroll"),
            state_for(loop_file, beat, |s| s.set_scrolling(true)),
            egui::Theme::Light,
            SIZE,
        );
        render(
            &format!("{name}_staff"),
            state_for(loop_file, beat, |s| {
                s.set_notation(crate::sheet::Notation::Staff)
            }),
            egui::Theme::Light,
            SIZE,
        );
        render(
            &format!("{name}_staff_scroll_dark"),
            state_for(loop_file, beat, |s| {
                s.set_notation(crate::sheet::Notation::Staff);
                s.set_scrolling(true);
            }),
            egui::Theme::Dark,
            SIZE,
        );
        render(
            &format!("{name}_dark"),
            state_for(loop_file, beat, |_| {}),
            egui::Theme::Dark,
            SIZE,
        );
    }
}

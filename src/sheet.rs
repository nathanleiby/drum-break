//! The central view: the groove (what to play) and how you played it.

use eframe::egui::{
    self,
    emath::{self, RectTransform},
    pos2, Color32, Shape,
};
use log::info;

use crate::{
    consts::{UserHit, ALL_INSTRUMENTS},
    egui_ui::UIState,
    events::Events,
    score::{Accuracy, LoopResult, TimingWindows},
    timebase::{beat_line, count_label, grid_x, BeatLine, TICKS_PER_QUARTER_NOTE},
    voices::{Instrument, Voices},
};

// The palette the grid has always used (originally macroquad's named colors).
const ORANGE: Color32 = Color32::from_rgb(255, 161, 0);
const PURPLE: Color32 = Color32::from_rgb(200, 122, 255);
const GREEN: Color32 = Color32::from_rgb(0, 228, 48);
const RED: Color32 = Color32::from_rgb(230, 41, 55);
const LIGHTGRAY: Color32 = Color32::from_rgb(200, 200, 200);
const DARKBLUE: Color32 = Color32::from_rgb(0, 82, 172);

/// The rows to draw: the drums the groove uses, plus any the player has hit recently (so a
/// wrong drum shows up as extra hits in its own row). Everything when `show_empty`, or when
/// the groove is empty (so there's somewhere to click notes in).
fn visible_instruments(voices: &Voices, hits: &[UserHit], show_empty: bool) -> Vec<Instrument> {
    let used: Vec<Instrument> = ALL_INSTRUMENTS
        .into_iter()
        .filter(|ins| {
            show_empty
                || !voices.get_instrument_beats(ins).is_empty()
                || hits.iter().any(|h| h.instrument == *ins)
        })
        .collect();
    if used.is_empty() {
        ALL_INSTRUMENTS.to_vec()
    } else {
        used
    }
}

pub fn draw_central_panel(ui: &mut egui::Ui, ui_state: &UIState, events: &mut Vec<Events>) {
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

    let visible = visible_instruments(
        &ui_state.desired_hits,
        &ui_state.user_hits,
        ui_state.show_empty_tracks,
    );
    let visible_instruments: Vec<&Instrument> = visible.iter().collect();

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_shows_only_used_drums_plus_ones_you_hit() {
        let mut voices = Voices::new();
        voices.toggle_beat(Instrument::Kick, 0.);
        voices.toggle_beat(Instrument::Snare, 2.);
        assert_eq!(
            visible_instruments(&voices, &[], false),
            vec![Instrument::Snare, Instrument::Kick]
        );

        let hits = [UserHit::new(Instrument::Tom2, 3.)];
        assert_eq!(
            visible_instruments(&voices, &hits, false),
            vec![Instrument::Tom2, Instrument::Snare, Instrument::Kick]
        );

        assert_eq!(visible_instruments(&voices, &[], true).len(), 10);
        assert_eq!(visible_instruments(&Voices::new(), &[], false).len(), 10);
    }
}

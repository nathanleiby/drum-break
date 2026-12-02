//! The central view: the groove (what to play) and how you played it.
//!
//! Notes are drawn like drum notation: cymbals as ✕, open hi-hat as a circled ✕, drums as
//! solid heads. A note is "ink" until it's judged, then takes the color of how it was hit
//! (Correct / Early / Late). A missed note fades and gets a red ring, so it stays readable.

use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Shape, Stroke};
use log::info;
use serde::{Deserialize, Serialize};

use crate::{
    consts::{UserHit, ALL_INSTRUMENTS},
    egui_ui::UIState,
    events::Events,
    notation::{self, beat_figure, beat_of, staff_step, BeatFigure, Voice},
    score::{Accuracy, NoteResult, TimingWindows},
    timebase::{beat_line, count_label, grid_x, BeatLine, TICKS_PER_BAR, TICKS_PER_QUARTER_NOTE},
    voices::{Instrument, Voices},
};

// Judgement colors: saturated enough to read on light and dark backgrounds.
const GREEN: Color32 = Color32::from_rgb(20, 180, 70);
const ORANGE: Color32 = Color32::from_rgb(240, 140, 0);
const PURPLE: Color32 = Color32::from_rgb(160, 90, 235);
const RED: Color32 = Color32::from_rgb(225, 40, 50);

/// The rows to draw: the drums the groove uses, plus any the player has hit recently (so a
/// wrong drum shows up as extra hits in its own row). Everything when `show_empty`, or when
/// the groove is empty (so there's somewhere to click notes in).
fn visible_instruments(voices: &Voices, hits: &[UserHit], show_empty: bool) -> Vec<Instrument> {
    let used: Vec<Instrument> = DISPLAY_ORDER
        .into_iter()
        .filter(|ins| {
            show_empty
                || !voices.get_instrument_beats(ins).is_empty()
                || hits.iter().any(|h| h.instrument == *ins)
        })
        .collect();
    if used.is_empty() {
        DISPLAY_ORDER.to_vec()
    } else {
        used
    }
}

pub fn draw_central_panel(ui: &mut egui::Ui, ui_state: &UIState, events: &mut Vec<Events>) {
    egui::CentralPanel::default_margins().show(ui, |ui| {
        draw_sheet(ui_state, ui, events);
    });
}

/// Width (in points) of the instrument-name column left of the beat grid.
const LABEL_COLUMN_WIDTH: f32 = 120.;
/// Height (in points) of the "1 & 2 & ..." row above the beat grid.
const COUNT_ROW_HEIGHT: f32 = 26.;
/// Rows stop growing past this, so a three-drum groove isn't drawn with giant notes.
const MAX_ROW_HEIGHT: f32 = 96.;

/// In the scrolling view, this fraction of the visible span is behind the playhead.
const SCROLL_LEAD: f64 = 0.25;

/// Maps musical time (ticks) to x on screen.
///
/// A *page* (the default) shows one loop, and the playhead sweeps across it and wraps. A
/// *scrolling* view keeps the playhead still and moves the music past it, so what's coming
/// is always ahead of it, across the end of the loop too.
#[derive(Clone, Copy)]
struct TimeAxis {
    left: f32,
    /// Width of one tick (an 8th note).
    tick_width: f32,
    beats_per_loop: usize,
    /// Scrolling: the (absolute) tick at the left edge.
    scroll_start: Option<f64>,
}

impl TimeAxis {
    fn len(&self) -> i64 {
        self.beats_per_loop as i64
    }

    /// x of a tick: absolute when scrolling; on a page, absolute or loop-relative (each beat
    /// is centred in its cell, see `grid_x`).
    fn x(&self, tick: f64) -> f32 {
        match self.scroll_start {
            None => self.left + grid_x(tick, self.beats_per_loop as f64) as f32 * self.tick_width,
            Some(start) => self.left + (tick - start) as f32 * self.tick_width,
        }
    }

    /// The beats on screen, as ticks to pass to `x`.
    fn beats(&self) -> std::ops::RangeInclusive<i64> {
        match self.scroll_start {
            None => 0..=self.len() - 1,
            Some(start) => (start.ceil() as i64)..=((start + self.len() as f64).floor() as i64),
        }
    }

    /// Position of a beat within its loop.
    fn in_loop(&self, beat: i64) -> usize {
        beat.rem_euclid(self.len()) as usize
    }

    /// The (loop-relative) beat drawn nearest `x`.
    fn beat_at(&self, x: f32) -> Option<usize> {
        let cells = (x - self.left) / self.tick_width;
        match self.scroll_start {
            None => {
                let col = cells.floor();
                (col >= 0. && (col as usize) < self.beats_per_loop).then_some(col as usize)
            }
            Some(start) => Some(self.in_loop((start + cells as f64).round() as i64)),
        }
    }

    /// The loops whose notes are on screen (never before the first loop).
    fn loops(&self, current_loop: i64) -> std::ops::RangeInclusive<i64> {
        match self.scroll_start {
            None => current_loop..=current_loop,
            Some(start) => {
                let len = self.len() as f64;
                let first = ((start - 1.) / len).floor() as i64;
                let last = ((start + len + 1.) / len).floor() as i64;
                first.max(0)..=last.max(0)
            }
        }
    }

    /// The tick to draw loop-relative `beat` of loop `loop_idx` at.
    fn tick_of(&self, loop_idx: i64, beat: f64) -> f64 {
        match self.scroll_start {
            None => beat,
            Some(_) => (loop_idx * self.len()) as f64 + beat,
        }
    }
}

/// Theme-aware colors for the grid.
struct Palette {
    /// Upcoming notes, and the strongest lines.
    ink: Color32,
    canvas: Color32,
    /// Alternate rows, and every other quarter note.
    stripe: Color32,
    line: Color32,
    playhead: Color32,
    /// Text on the playhead color.
    on_playhead: Color32,
    /// Extra hits (matched to no note).
    extra: Color32,
}

impl Palette {
    fn new(visuals: &egui::Visuals) -> Self {
        let ink = visuals.strong_text_color();
        Self {
            ink,
            canvas: visuals.extreme_bg_color,
            stripe: ink.gamma_multiply(0.035),
            line: ink.gamma_multiply(0.25),
            playhead: if visuals.dark_mode {
                Color32::from_rgb(255, 210, 0)
            } else {
                Color32::from_rgb(0, 100, 240)
            },
            on_playhead: if visuals.dark_mode {
                Color32::BLACK
            } else {
                Color32::WHITE
            },
            extra: visuals.weak_text_color(),
        }
    }

    /// Color for a judged note or hit.
    fn accuracy(&self, acc: Accuracy) -> Color32 {
        match acc {
            Accuracy::Early => ORANGE,
            Accuracy::Late => PURPLE,
            Accuracy::Correct => GREEN,
            Accuracy::Miss => RED,
            Accuracy::Unknown => self.ink,
        }
    }
}

/// How a note is drawn, following drum-notation conventions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadShape {
    /// Drums: snare, toms, kick.
    Solid,
    /// Cymbals: closed hi-hat, ride, crash, hi-hat foot.
    Cross,
    /// Open hi-hat.
    CircledCross,
}

pub fn head_shape(ins: Instrument) -> HeadShape {
    match ins {
        Instrument::Snare
        | Instrument::Kick
        | Instrument::Tom1
        | Instrument::Tom2
        | Instrument::Tom3 => HeadShape::Solid,
        Instrument::OpenHihat => HeadShape::CircledCross,
        Instrument::ClosedHihat | Instrument::PedalHiHat | Instrument::Ride | Instrument::Crash => {
            HeadShape::Cross
        }
    }
}

/// A note head of radius `r` centred on `c`.
fn draw_head(shapes: &mut Vec<Shape>, shape: HeadShape, c: Pos2, r: f32, color: Color32) {
    let cross = |shapes: &mut Vec<Shape>, r: f32, width: f32| {
        let stroke = Stroke::new(width, color);
        shapes.push(Shape::line_segment(
            [c + vec2(-r, -r), c + vec2(r, r)],
            stroke,
        ));
        shapes.push(Shape::line_segment(
            [c + vec2(-r, r), c + vec2(r, -r)],
            stroke,
        ));
    };
    let width = (r * 0.28).max(2.);
    match shape {
        HeadShape::Solid => shapes.push(Shape::circle_filled(c, r, color)),
        HeadShape::Cross => cross(shapes, r * 0.8, width),
        HeadShape::CircledCross => {
            shapes.push(Shape::circle_stroke(c, r, Stroke::new(width * 0.7, color)));
            cross(shapes, r * 0.55, width * 0.8);
        }
    }
}

/// Note-head radius for cells of this size: leaves a clear gap between neighboring 8ths,
/// so rhythms read as distinct notes rather than merged blocks.
fn head_radius(tick_width: f32, row_height: f32) -> f32 {
    (tick_width * 0.3).min(row_height * 0.36)
}

fn draw_sheet(ui_state: &UIState, ui: &mut egui::Ui, events: &mut Vec<Events>) {
    let (response, painter) = ui.allocate_painter(
        egui::Vec2::new(ui.available_width(), ui.available_height()),
        egui::Sense::hover(),
    );
    let palette = Palette::new(ui.visuals());

    let visible = visible_instruments(
        &ui_state.desired_hits,
        &ui_state.user_hits,
        ui_state.show_empty_tracks,
    );
    let len = ui_state.beats_per_loop;

    // a row of counts ("1 & 2 & ...") on top, and a column for instrument names
    let (count_rect, body_rect) = response
        .rect
        .split_top_bottom_at_y(response.rect.top() + COUNT_ROW_HEIGHT);
    let (label_rect, content_rect) =
        body_rect.split_left_right_at_x(body_rect.left() + LABEL_COLUMN_WIDTH);

    let axis = TimeAxis {
        left: content_rect.left(),
        tick_width: content_rect.width() / len as f32,
        beats_per_loop: len,
        scroll_start: ui_state
            .scrolling
            .then_some(ui_state.playhead_tick - SCROLL_LEAD * len as f64),
    };
    let notes: Vec<(f64, NoteResult)> = axis
        .loops(ui_state.current_loop)
        .flat_map(|loop_idx| {
            ui_state
                .judge(loop_idx)
                .notes
                .into_iter()
                .map(move |note| (axis.tick_of(loop_idx, note.beat), note))
        })
        .collect();
    let hits = hits_to_draw(ui_state, &axis);

    let sheet = Sheet {
        ui_state,
        palette: &palette,
        axis: &axis,
        visible: &visible,
        notes: &notes,
        hits: &hits,
    };
    let mut shapes = vec![];
    let drawn = match ui_state.notation {
        Notation::Grid => sheet.grid(ui, &painter, label_rect, content_rect, &mut shapes, events),
        Notation::Staff => sheet.staff(ui, &painter, label_rect, content_rect, &mut shapes, events),
    };

    // playhead, optionally over a band marking the 8th note being played
    let x = axis.x(ui_state.playhead_tick);
    if ui_state.highlight_current_beat {
        let now = axis.x(ui_state.playhead_tick.round());
        shapes.push(Shape::rect_filled(
            Rect::from_x_y_ranges(
                (now - axis.tick_width / 2.)..=(now + axis.tick_width / 2.),
                drawn.y_range(),
            ),
            0.,
            palette.playhead.gamma_multiply(0.12),
        ));
    }
    shapes.push(Shape::line_segment(
        [pos2(x, drawn.top()), pos2(x, drawn.bottom())],
        (3., palette.playhead),
    ));
    let clip = Rect::from_x_y_ranges(drawn.x_range(), count_rect.bottom() - 4.0..=drawn.bottom())
        .expand(2.);
    painter.with_clip_rect(clip).extend(shapes);

    draw_counts(
        &painter.with_clip_rect(Rect::from_x_y_ranges(
            content_rect.x_range(),
            count_rect.y_range(),
        )),
        ui,
        &palette,
        count_rect,
        &axis,
        ui_state
            .highlight_current_count
            .then_some(ui_state.playhead_tick),
    );
}

/// Everything the grid and staff views draw from.
struct Sheet<'a> {
    ui_state: &'a UIState,
    palette: &'a Palette,
    axis: &'a TimeAxis,
    visible: &'a [Instrument],
    /// Judged notes on screen, at the tick to draw them at.
    notes: &'a [(f64, NoteResult)],
    hits: &'a [HitToDraw],
}

impl Sheet<'_> {
    /// Shade every other quarter note, so beats are easy to count.
    fn shade_quarters(&self, area: Rect, shapes: &mut Vec<Shape>) {
        let per_quarter = TICKS_PER_QUARTER_NOTE as usize;
        for beat in self.axis.beats() {
            if (self.axis.in_loop(beat) / per_quarter) % 2 == 1 {
                let x = self.axis.x(beat as f64);
                shapes.push(Shape::rect_filled(
                    Rect::from_x_y_ranges(
                        (x - self.axis.tick_width / 2.)..=(x + self.axis.tick_width / 2.),
                        area.y_range(),
                    ),
                    0.,
                    self.palette.stripe,
                ));
            }
        }
    }

    /// The step-sequencer view: a row per drum. Returns the area drawn.
    fn grid(
        &self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        label_rect: Rect,
        content_rect: Rect,
        shapes: &mut Vec<Shape>,
        events: &mut Vec<Events>,
    ) -> Rect {
        let (axis, palette, visible) = (self.axis, self.palette, self.visible);
        let row_height = (content_rect.height() / visible.len() as f32).min(MAX_ROW_HEIGHT);
        let grid_rect = Rect::from_min_size(
            content_rect.min,
            vec2(content_rect.width(), row_height * visible.len() as f32),
        );
        let row_rect = |row: usize| {
            Rect::from_min_size(
                pos2(grid_rect.left(), grid_rect.top() + row as f32 * row_height),
                vec2(grid_rect.width(), row_height),
            )
        };

        // clicking a cell toggles that note
        on_click(
            ui,
            grid_rect,
            |pos| {
                let row = ((pos.y - grid_rect.top()) / row_height) as usize;
                Some((*visible.get(row)?, axis.beat_at(pos.x)?))
            },
            events,
        );

        // canvas, with alternate rows and every other quarter note shaded
        shapes.push(Shape::rect_filled(grid_rect, 0., palette.canvas));
        for row in (1..visible.len()).step_by(2) {
            shapes.push(Shape::rect_filled(row_rect(row), 0., palette.stripe));
        }
        self.shade_quarters(grid_rect, shapes);

        // lines through each beat: strongest on bars (and the start of the loop when
        // scrolling), then quarter notes, dashed 8ths
        for beat in axis.beats() {
            let x = axis.x(beat as f64);
            let points = [pos2(x, grid_rect.top()), pos2(x, grid_rect.bottom())];
            let col = axis.in_loop(beat);
            match beat_line(col) {
                BeatLine::Bar if col == 0 && axis.scroll_start.is_some() => shapes.push(
                    Shape::line_segment(points, (4., palette.ink.gamma_multiply(0.5))),
                ),
                BeatLine::Bar => shapes.push(Shape::line_segment(points, (2.5, palette.line))),
                BeatLine::Quarter => shapes.push(Shape::line_segment(points, (1., palette.line))),
                BeatLine::Eighth => {
                    shapes.extend(Shape::dashed_line(&points, (1., palette.line), 4., 6.))
                }
            }
        }

        // notes
        let r = head_radius(axis.tick_width, row_height);
        let windows = self
            .ui_state
            .show_timing_windows
            .then_some(&self.ui_state.windows);
        for (tick, note) in self.notes {
            let Some(row) = visible.iter().position(|i| *i == note.instrument) else {
                continue;
            };
            let c = pos2(axis.x(*tick), row_rect(row).center().y);
            if let Some(windows) = windows {
                draw_timing_windows(
                    shapes,
                    windows,
                    c,
                    axis,
                    row_height,
                    palette.accuracy(note.accuracy),
                );
            }
            draw_note(shapes, palette, note.instrument, note.accuracy, c, r);
        }

        // hits, in a lane under each note so they don't cover it. A hit's x against the
        // note's shows how early or late it was.
        for hit in self.hits {
            let Some(row) = visible.iter().position(|i| *i == hit.instrument) else {
                continue;
            };
            let x = axis.x(hit.tick);
            let center_y = row_rect(row).center().y;
            let top = center_y + r + 3.;
            let bottom = (top + r * 0.7).min(row_rect(row).bottom() - 2.);
            shapes.push(Shape::line_segment(
                [pos2(x, top), pos2(x, bottom)],
                (hit.width(), hit.color(palette)),
            ));
            if hit.accuracy.is_none() && hit.age == 0 {
                // an extra hit also gets a small mark on the note line, since it costs score
                draw_head(
                    shapes,
                    HeadShape::Cross,
                    pos2(x, center_y),
                    r * 0.35,
                    palette.extra,
                );
            }
        }

        draw_labels(painter, ui, palette, label_rect, row_height, visible);

        // hands above, feet below
        if let Some(first_foot) = visible.iter().position(|i| is_foot(*i)).filter(|r| *r > 0) {
            let y = row_rect(first_foot).top();
            painter.line_segment(
                [pos2(label_rect.left(), y), pos2(label_rect.right(), y)],
                (2., palette.line),
            );
            shapes.push(Shape::line_segment(
                [pos2(grid_rect.left(), y), pos2(grid_rect.right(), y)],
                (2., palette.line),
            ));
        }

        grid_rect
    }
}

/// How the groove is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Notation {
    /// A row per drum, like a step sequencer.
    #[default]
    Grid,
    /// Drum notation on a five-line staff, like a drum chart.
    Staff,
}

impl Notation {
    pub const ALL: [Notation; 2] = [Notation::Grid, Notation::Staff];

    pub fn label(&self) -> &'static str {
        match self {
            Notation::Grid => "Grid",
            Notation::Staff => "Staff",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Notation::Grid => Notation::Staff,
            Notation::Staff => Notation::Grid,
        }
    }
}

/// The staff view's vertical extent, in half-spaces above the bottom line: room for
/// stems and beams above the crash and below the hi-hat foot.
const STAFF_TOP_STEP: i32 = 18;
const STAFF_BOTTOM_STEP: i32 = -9;

impl Sheet<'_> {
    /// The drum-chart view. Notes sit on a five-line staff (see `notation::staff_step`),
    /// hands with stems up and feet with stems down, beamed by beat. Spacing is
    /// proportional to time, so the playhead moves at a steady speed. Returns the area
    /// drawn.
    fn staff(
        &self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        label_rect: Rect,
        content_rect: Rect,
        shapes: &mut Vec<Shape>,
        events: &mut Vec<Events>,
    ) -> Rect {
        let (axis, palette) = (self.axis, self.palette);
        // A staff space: as big as fits, since it's read from behind a drum kit.
        let steps = (STAFF_TOP_STEP - STAFF_BOTTOM_STEP) as f32;
        let space = (content_rect.height() * 2. / steps)
            .min(axis.tick_width * 0.42)
            .clamp(8., 30.);
        let area = Rect::from_min_size(
            content_rect.min,
            vec2(content_rect.width(), space * steps / 2.),
        );
        let bottom_line = area.top() + STAFF_TOP_STEP as f32 * space / 2.;
        let y = |step: i32| bottom_line - step as f32 * space / 2.;

        // clicking toggles the nearest drum's note (closed rather than open hi-hat)
        on_click(
            ui,
            area,
            |pos| {
                let step = ((bottom_line - pos.y) / (space / 2.)).round() as i32;
                let ins =
                    self.visible.iter().copied().min_by_key(|i| {
                        ((staff_step(*i) - step).abs(), *i == Instrument::OpenHihat)
                    })?;
                Some((ins, axis.beat_at(pos.x)?))
            },
            events,
        );

        shapes.push(Shape::rect_filled(area, 0., palette.canvas));
        self.shade_quarters(area, shapes);

        let staff_stroke = Stroke::new(1.2, palette.ink.gamma_multiply(0.55));
        for step in (0..=8).step_by(2) {
            shapes.push(Shape::line_segment(
                [pos2(area.left(), y(step)), pos2(area.right(), y(step))],
                staff_stroke,
            ));
        }
        // bar lines sit between the last note of a bar and the next downbeat; the loop's
        // start (and, on a page, its end) is heavier
        let mut bar_xs: Vec<(f32, bool)> = axis
            .beats()
            .filter(|b| axis.in_loop(*b).is_multiple_of(TICKS_PER_BAR))
            .map(|b| {
                (
                    axis.x(b as f64) - axis.tick_width / 2.,
                    axis.in_loop(b) == 0,
                )
            })
            .collect();
        if axis.scroll_start.is_none() {
            bar_xs.push((area.right() - 1.5, true));
        }
        for (x, is_loop_start) in bar_xs {
            let width = if is_loop_start { 3.5 } else { 1.5 };
            shapes.push(Shape::line_segment(
                [pos2(x, y(8)), pos2(x, y(0))],
                (width, palette.ink.gamma_multiply(0.8)),
            ));
        }

        // this loop's hits: dots behind the note heads, so an on-time hit hides behind its
        // note and an early or late one peeks out to its left or right (earlier loops'
        // hits would crowd the staff; the grid shows them)
        for hit in self.hits {
            if hit.age > 0 || !self.visible.contains(&hit.instrument) {
                continue;
            }
            let c = pos2(axis.x(hit.tick), y(staff_step(hit.instrument)));
            shapes.push(Shape::circle_filled(c, space * 0.22, hit.color(palette)));
            if hit.accuracy.is_none() && hit.age == 0 {
                draw_head(shapes, HeadShape::Cross, c, space * 0.35, palette.extra);
            }
        }

        let r = space * 0.55;
        let stem_len = space * 3.3;
        let stem_stroke = Stroke::new((space * 0.1).max(1.2), palette.ink);
        let rest_color = palette.ink.gamma_multiply(0.45);
        let beats: std::collections::BTreeSet<i64> = axis
            .beats()
            .map(|b| {
                beat_of(if axis.scroll_start.is_some() {
                    b as f64
                } else {
                    axis.in_loop(b) as f64
                })
            })
            .collect();

        for voice in [Voice::Hands, Voice::Feet] {
            let up = voice == Voice::Hands;
            // a voice the groove doesn't use (e.g. no feet in a hands exercise) gets no rests
            let in_groove = ALL_INSTRUMENTS.iter().any(|i| {
                notation::voice(*i) == voice
                    && !self
                        .ui_state
                        .desired_hits
                        .get_instrument_beats(i)
                        .is_empty()
            });
            for beat in &beats {
                let beat_start = *beat as f64 * TICKS_PER_QUARTER_NOTE;
                let notes: Vec<&(f64, NoteResult)> = self
                    .notes
                    .iter()
                    .filter(|(t, n)| notation::voice(n.instrument) == voice && beat_of(*t) == *beat)
                    .collect();
                let mut onsets: Vec<f64> = notes.iter().map(|(t, _)| *t).collect();
                onsets.sort_by(f64::total_cmp);
                onsets.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
                let relative: Vec<f64> = onsets.iter().map(|t| t - beat_start).collect();
                let figure = beat_figure(&relative);

                // rests
                let rest_y = if up { y(7) } else { y(2) };
                let rest_x = axis.x(beat_start);
                let played = axis.scroll_start.is_none() || beat_start >= 0.;
                match figure {
                    BeatFigure::Rest if in_groove && played => {
                        quarter_rest(shapes, pos2(rest_x, rest_y), space, rest_color)
                    }
                    BeatFigure::RestThenEighth if played => {
                        eighth_rest(shapes, pos2(rest_x, rest_y), space, rest_color)
                    }
                    _ => {}
                }
                if onsets.is_empty() {
                    continue;
                }

                // stems: from the chord's far note to a common end (the beam)
                let chord_steps = |t: f64| {
                    let steps = notes
                        .iter()
                        .filter(|(nt, _)| (*nt - t).abs() < 1e-6)
                        .map(|(_, n)| staff_step(n.instrument));
                    (steps.clone().min().unwrap_or(0), steps.max().unwrap_or(0))
                };
                let stem_end = |t: f64| {
                    let (lo, hi) = chord_steps(t);
                    if up {
                        y(hi) - stem_len
                    } else {
                        y(lo) + stem_len
                    }
                };
                let end_y = onsets.iter().map(|t| stem_end(*t));
                let end_y = if up {
                    end_y.fold(f32::INFINITY, f32::min)
                } else {
                    end_y.fold(f32::NEG_INFINITY, f32::max)
                };
                let stem_x = |t: f64| axis.x(t) + if up { r * 0.95 } else { -r * 0.95 };
                for t in &onsets {
                    let (lo, hi) = chord_steps(*t);
                    let from = if up { y(lo) } else { y(hi) };
                    shapes.push(Shape::line_segment(
                        [pos2(stem_x(*t), from), pos2(stem_x(*t), end_y)],
                        stem_stroke,
                    ));
                }
                match figure {
                    BeatFigure::Beamed => {
                        let (first, last) = (onsets[0], onsets[onsets.len() - 1]);
                        let thick = space * 0.45;
                        let (top, bottom) = if up {
                            (end_y, end_y + thick)
                        } else {
                            (end_y - thick, end_y)
                        };
                        shapes.push(Shape::rect_filled(
                            Rect::from_x_y_ranges(
                                stem_x(first) - stem_stroke.width / 2.
                                    ..=stem_x(last) + stem_stroke.width / 2.,
                                top..=bottom,
                            ),
                            0.,
                            palette.ink,
                        ));
                    }
                    BeatFigure::RestThenEighth => flag(
                        shapes,
                        pos2(stem_x(onsets[0]), end_y),
                        up,
                        space,
                        palette.ink,
                    ),
                    _ => {}
                }

                // heads, with ledger lines above / below the staff
                for (t, note) in &notes {
                    let step = staff_step(note.instrument);
                    let c = pos2(axis.x(*t), y(step));
                    let ledgers = (10..=step)
                        .step_by(2)
                        .chain((step..=-2).filter(|s| s % 2 == 0));
                    for ledger in ledgers {
                        shapes.push(Shape::line_segment(
                            [
                                pos2(c.x - r * 1.5, y(ledger)),
                                pos2(c.x + r * 1.5, y(ledger)),
                            ],
                            staff_stroke,
                        ));
                    }
                    draw_staff_note(shapes, palette, note.instrument, note.accuracy, c, r);
                }
            }
        }

        // percussion clef, and a key to which drum is on which line
        for dx in [10., 17.] {
            painter.line_segment(
                [
                    pos2(label_rect.right() - dx, y(6)),
                    pos2(label_rect.right() - dx, y(2)),
                ],
                (4., palette.ink),
            );
        }
        // (drums on the same or neighbouring positions share a label, so they don't overlap)
        let mut keyed: Vec<(f32, Vec<&str>)> = vec![];
        let mut by_step: Vec<Instrument> = self.visible.to_vec();
        by_step.sort_by_key(|i| -staff_step(*i));
        for ins in by_step {
            let label_y = y(staff_step(ins));
            match keyed.last_mut() {
                Some((last_y, names)) if label_y - *last_y < 13. => {
                    if !names.contains(&short_name(ins)) {
                        names.push(short_name(ins));
                    }
                }
                _ => keyed.push((label_y, vec![short_name(ins)])),
            }
        }
        for (label_y, names) in keyed {
            painter.text(
                pos2(label_rect.right() - 26., label_y),
                egui::Align2::RIGHT_CENTER,
                names.join(" / "),
                egui::FontId::proportional(11.),
                ui.visuals().weak_text_color(),
            );
        }

        area
    }
}

/// A note head on the staff: like the grid's, but drum heads are ovals.
fn draw_staff_note(
    shapes: &mut Vec<Shape>,
    palette: &Palette,
    ins: Instrument,
    accuracy: Accuracy,
    c: Pos2,
    r: f32,
) {
    let color = match accuracy {
        Accuracy::Miss => palette.ink.gamma_multiply(0.3),
        acc => palette.accuracy(acc),
    };
    match head_shape(ins) {
        HeadShape::Solid => shapes.push(Shape::ellipse_filled(c, vec2(r, r * 0.78), color)),
        shape => draw_head(shapes, shape, c, r * 0.85, color),
    }
    if accuracy == Accuracy::Miss {
        shapes.push(Shape::circle_stroke(c, r * 1.4, Stroke::new(2., RED)));
    }
}

/// A point `(x, y)` spaces from `c`.
fn at(c: Pos2, space: f32, x: f32, y: f32) -> Pos2 {
    c + vec2(x * space, y * space)
}

fn quarter_rest(shapes: &mut Vec<Shape>, c: Pos2, space: f32, color: Color32) {
    let points = [
        (-0.2, -1.4),
        (0.3, -0.8),
        (-0.2, -0.2),
        (0.3, 0.4),
        (-0.15, 0.35),
        (0.1, 1.1),
    ];
    shapes.push(Shape::line(
        points.iter().map(|(x, y)| at(c, space, *x, *y)).collect(),
        Stroke::new(space * 0.2, color),
    ));
}

fn eighth_rest(shapes: &mut Vec<Shape>, c: Pos2, space: f32, color: Color32) {
    shapes.push(Shape::circle_filled(
        at(c, space, -0.3, -0.45),
        space * 0.2,
        color,
    ));
    shapes.push(Shape::line(
        vec![
            at(c, space, -0.3, -0.35),
            at(c, space, 0.35, -0.6),
            at(c, space, -0.05, 0.8),
        ],
        Stroke::new(space * 0.13, color),
    ));
}

/// An 8th note's flag, from the end of its stem.
fn flag(shapes: &mut Vec<Shape>, stem_end: Pos2, up: bool, space: f32, color: Color32) {
    let dir = if up { 1. } else { -1. };
    let points = [(0., 0.), (0.15, 0.6), (0.7, 1.05), (0.55, 1.9)];
    shapes.push(Shape::line(
        points
            .iter()
            .map(|(x, y)| at(stem_end, space, *x, dir * y))
            .collect(),
        Stroke::new(space * 0.16, color),
    ));
}

/// Toggles the note at a clicked position (`at` maps a click to an instrument and beat).
fn on_click(
    ui: &egui::Ui,
    area: Rect,
    at: impl Fn(Pos2) -> Option<(Instrument, usize)>,
    events: &mut Vec<Events>,
) {
    ui.input(|i| {
        for event in &i.raw.events {
            let egui::Event::PointerButton {
                pos, pressed: true, ..
            } = event
            else {
                continue;
            };
            if !area.contains(*pos) {
                continue;
            }
            let Some((ins, beat)) = at(*pos) else {
                continue;
            };
            info!("click at {:?} ({:?}, beat={})", pos, ins, beat);
            events.push(Events::ToggleBeat {
                ins,
                beat: beat as f64,
            });
        }
    });
}

/// Instrument names: each with its note head (the legend for the shapes) and the key that
/// plays it.
fn draw_labels(
    painter: &egui::Painter,
    ui: &egui::Ui,
    palette: &Palette,
    label_rect: Rect,
    row_height: f32,
    visible: &[Instrument],
) {
    let r = (row_height * 0.16).clamp(4., 8.);
    for (row, ins) in visible.iter().enumerate() {
        let y = label_rect.top() + (row as f32 + 0.5) * row_height;
        draw_head_on(
            painter,
            head_shape(*ins),
            pos2(label_rect.left() + r + 2., y),
            r,
            palette.ink,
        );
        painter.text(
            pos2(label_rect.left() + 2. * r + 10., y),
            egui::Align2::LEFT_CENTER,
            short_name(*ins),
            egui::FontId::proportional(15.),
            ui.visuals().text_color(),
        );
        if let Some(key) = ALL_INSTRUMENTS.iter().position(|i| i == ins) {
            painter.text(
                pos2(label_rect.right() - 8., y),
                egui::Align2::RIGHT_CENTER,
                ((key + 1) % 10).to_string(),
                egui::FontId::monospace(11.),
                ui.visuals().weak_text_color(),
            );
        }
    }
}

fn draw_head_on(painter: &egui::Painter, shape: HeadShape, c: Pos2, r: f32, color: Color32) {
    let mut shapes = vec![];
    draw_head(&mut shapes, shape, c, r, color);
    painter.extend(shapes);
}

pub fn short_name(ins: Instrument) -> &'static str {
    match ins {
        Instrument::Crash => "Crash",
        Instrument::OpenHihat => "Open HH",
        Instrument::ClosedHihat => "Hi-hat",
        Instrument::Ride => "Ride",
        Instrument::Tom1 => "Tom 1",
        Instrument::Tom2 => "Tom 2",
        Instrument::Snare => "Snare",
        Instrument::Tom3 => "Floor tom",
        Instrument::Kick => "Kick",
        Instrument::PedalHiHat => "Foot HH",
    }
}

fn is_foot(ins: Instrument) -> bool {
    matches!(ins, Instrument::Kick | Instrument::PedalHiHat)
}

/// Rows top to bottom, in the order of a drum chart's staff (high to low): cymbals, toms
/// and snare, then the feet.
const DISPLAY_ORDER: [Instrument; 10] = [
    Instrument::Crash,
    Instrument::OpenHihat,
    Instrument::ClosedHihat,
    Instrument::Ride,
    Instrument::Tom1,
    Instrument::Tom2,
    Instrument::Snare,
    Instrument::Tom3,
    Instrument::Kick,
    Instrument::PedalHiHat,
];

/// A note head, colored by how it was played. A missed note is faded and ringed in red, so
/// it still reads as the note it was.
fn draw_note(
    shapes: &mut Vec<Shape>,
    palette: &Palette,
    ins: Instrument,
    accuracy: Accuracy,
    c: Pos2,
    r: f32,
) {
    if accuracy == Accuracy::Miss {
        draw_head(
            shapes,
            head_shape(ins),
            c,
            r,
            palette.ink.gamma_multiply(0.3),
        );
        shapes.push(Shape::circle_stroke(c, r * 1.3, Stroke::new(2.5, RED)));
    } else {
        draw_head(shapes, head_shape(ins), c, r, palette.accuracy(accuracy));
    }
}

/// Debug view: the note's miss window (faded) and Correct window (solid), behind its head.
/// Both are in ticks, so they narrow at slower tempos or stricter settings.
fn draw_timing_windows(
    shapes: &mut Vec<Shape>,
    windows: &TimingWindows,
    c: Pos2,
    axis: &TimeAxis,
    row_height: f32,
    color: Color32,
) {
    let band = |half_width_ticks: f64| {
        Rect::from_center_size(
            c,
            vec2(
                2. * half_width_ticks as f32 * axis.tick_width,
                row_height * 0.9,
            ),
        )
    };
    shapes.push(Shape::rect_filled(
        band(windows.miss),
        4.,
        color.gamma_multiply(0.2),
    ));
    shapes.push(Shape::rect_filled(
        band(windows.correct),
        4.,
        color.gamma_multiply(0.45),
    ));
}

/// "1 & 2 & ..." above each beat, with the one under the playhead (if given) highlighted.
fn draw_counts(
    painter: &egui::Painter,
    ui: &egui::Ui,
    palette: &Palette,
    count_rect: Rect,
    axis: &TimeAxis,
    playhead_tick: Option<f64>,
) {
    // the beat whose cell the playhead is in
    let current = playhead_tick.map(|tick| match axis.scroll_start {
        None => axis.in_loop(grid_x(tick, axis.beats_per_loop as f64).floor() as i64) as i64,
        Some(_) => tick.round() as i64,
    });
    for beat in axis.beats() {
        let col = axis.in_loop(beat);
        let is_quarter = beat_line(col) != BeatLine::Eighth;
        let pos = pos2(axis.x(beat as f64), count_rect.center().y);
        let font = egui::FontId::proportional(if is_quarter { 17. } else { 13. });
        if current == Some(beat) {
            // "you are here": the count being played, in a pill the color of the playhead
            let galley = painter.layout_no_wrap(count_label(col), font, Color32::PLACEHOLDER);
            let pill =
                Rect::from_center_size(pos, galley.size() + vec2(12., 2.)).intersect(count_rect);
            painter.rect_filled(pill, 6., palette.playhead);
            painter.galley(
                pill.center() - galley.size() / 2.,
                galley,
                palette.on_playhead,
            );
            continue;
        }
        let color = if is_quarter {
            ui.visuals().text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        painter.text(
            pos,
            egui::Align2::CENTER_CENTER,
            count_label(col),
            font,
            color,
        );
    }
}

/// How many past loops of hits to show (older ones fade out).
const HIT_HISTORY_LOOPS: i64 = 4;

/// A hit to draw, with how many loops ago it was played.
struct HitToDraw {
    tick: f64,
    instrument: Instrument,
    accuracy: Option<Accuracy>,
    age: i64,
}

impl HitToDraw {
    /// The current loop's hits are bold; earlier loops' are thin and fade out.
    fn color(&self, palette: &Palette) -> Color32 {
        let alpha = 1. - self.age as f32 / HIT_HISTORY_LOOPS as f32;
        match self.accuracy {
            Some(acc) => palette.accuracy(acc),
            None => palette.extra,
        }
        .gamma_multiply(alpha)
    }

    fn width(&self) -> f32 {
        if self.age == 0 {
            2.5
        } else {
            1.5
        }
    }
}

fn hits_to_draw(ui_state: &UIState, axis: &TimeAxis) -> Vec<HitToDraw> {
    // On a page, earlier loops' hits are overlaid (fading). Include the next loop too:
    // early hits for its downbeat arrive during this loop. Scrolling shows each loop's
    // hits where they happened.
    let loops = match axis.scroll_start {
        None => (ui_state.current_loop - HIT_HISTORY_LOOPS + 1)..=(ui_state.current_loop + 1),
        Some(_) => axis.loops(ui_state.current_loop),
    };
    let mut out = vec![];
    for loop_idx in loops {
        let age = match axis.scroll_start {
            None => (ui_state.current_loop - loop_idx).max(0),
            Some(_) => 0,
        };
        for hit in ui_state.judge(loop_idx).hits {
            // Early hits for the downbeat have a slightly negative beat; on a page, `grid_x`
            // wraps them into the downbeat's cell.
            out.push(HitToDraw {
                tick: axis.tick_of(loop_idx, hit.beat),
                instrument: hit.instrument,
                accuracy: hit.accuracy,
                age,
            });
        }
    }
    out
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

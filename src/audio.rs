use std::{
    collections::{HashMap, VecDeque},
    error::Error,
    io::Cursor,
};

use kira::{
    clock::{ClockHandle, ClockSpeed, ClockTime},
    manager::{backend::DefaultBackend, AudioManager, AudioManagerSettings},
    sound::static_sound::{StaticSoundData, StaticSoundHandle, StaticSoundSettings},
    tween::Tween,
};

use include_dir::{include_dir, Dir};
use web_time::Instant;

use crate::{
    config::AppConfig,
    consts::{UserHit, ALL_INSTRUMENTS, DEFAULT_BEATS_PER_LOOP, TICK_SCHEDULE_AHEAD},
    timebase::{
        median, ms_to_ticks, offset_from_grid, ticks_per_second, ticks_to_ms, ClockEstimator,
        TICKS_PER_QUARTER_NOTE,
    },
    voices::{Instrument, Voices},
};

/// Independently adjustable volumes (#11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeChannel {
    Master,
    /// The loop's drum sounds.
    Groove,
    Metronome,
}

/// How many recent calibration taps are used to estimate latency.
const CALIBRATION_TAPS: usize = 8;

/// Audio is the audio player and tracks the user's hits in relation to the audio timing.
///
/// These two responsibilities co-exist so that the audio player's subtle timing issues
/// can be measured and corrected for.
pub struct Audio {
    manager: AudioManager<DefaultBackend>,
    clock: ClockHandle,
    last_scheduled_tick: f64,
    bpm: f64,
    beats_per_loop: usize,
    metronome_enabled: bool,

    sounds: HashMap<Instrument, StaticSoundData>,
    metronome_sound: Option<StaticSoundData>,
    /// Sounds handed to Kira that may not have started yet, by absolute clock tick.
    scheduled: Vec<(f64, StaticSoundHandle)>,
    /// `clock.stop()` was called but the audio thread may not have reset the clock yet.
    pending_reset: bool,
    /// Volume multipliers (0..=1) for the groove and the metronome. See #11.
    master_volume: f64,
    groove_volume: f64,
    metronome_volume: f64,

    /// Hits in *hit* time, i.e. already corrected for `hit_offset_ms`.
    /// Kept sorted by `clock_tick` (see `track_user_hit`, `hits_since`).
    pub user_hits: Vec<UserHit>,
    /// Recent calibration tap offsets, in ms (raw, uncorrected).
    calibration_input: VecDeque<f64>,
    hit_offset_ms: f64,

    /// Smooths the stepwise Kira clock so hits can be placed precisely (see ClockEstimator).
    clock_estimator: ClockEstimator,
    /// Reference point for converting `Instant`s to seconds for the estimator.
    origin: Instant,
}

const SOUNDS_DIR: Dir = include_dir!("./assets/sounds");

fn load_sound(file_name: &str) -> Result<StaticSoundData, Box<dyn Error>> {
    let f = SOUNDS_DIR
        .get_file(file_name)
        .ok_or_else(|| format!("missing sound: {}", file_name))?;
    Ok(StaticSoundData::from_cursor(Cursor::new(f.contents()))?)
}

const DEFAULT_BPM: f64 = 60.;
const MIN_BPM: f64 = 40.;
const MAX_BPM: f64 = 240.;

impl Audio {
    pub fn new(conf: &AppConfig) -> Self {
        let mut manager =
            AudioManager::<DefaultBackend>::new(AudioManagerSettings::default()).unwrap();
        let clock = manager
            .add_clock(ClockSpeed::TicksPerMinute(
                DEFAULT_BPM * TICKS_PER_QUARTER_NOTE,
            ))
            .unwrap();

        Self {
            manager,
            clock,
            last_scheduled_tick: -1.,
            bpm: DEFAULT_BPM,
            beats_per_loop: DEFAULT_BEATS_PER_LOOP,
            metronome_enabled: false,

            sounds: HashMap::new(),
            metronome_sound: None,
            scheduled: vec![],
            pending_reset: false,
            master_volume: 1.,
            groove_volume: 1.,
            metronome_volume: 1.,

            user_hits: vec![],
            calibration_input: VecDeque::new(),
            hit_offset_ms: conf.hit_offset_ms,
            clock_estimator: ClockEstimator::new(),
            origin: Instant::now(),
        }
    }

    pub fn new_mock(conf: &AppConfig) -> Self {
        let mut audio = Audio::new(conf);
        audio.user_hits = vec![UserHit {
            instrument: Instrument::ClosedHihat,
            clock_tick: 1.0,
        }];
        audio
    }

    /// Decodes the samples, which are compiled into the binary (see `SOUNDS_DIR`).
    pub fn initialize(&mut self) -> Result<(), Box<dyn Error>> {
        for ins in ALL_INSTRUMENTS {
            let sound = load_sound(Voices::get_audio_file_for_instrument(&ins))?;
            self.sounds.insert(ins, sound);
        }
        self.metronome_sound = Some(load_sound("click.wav")?);

        Ok(())
    }

    // hit offset (calibrated latency between a sound being scheduled and the player's
    // hit for it being recorded: output latency + MIDI input latency + playing habits)
    pub fn get_hit_offset_ms(&self) -> f64 {
        self.hit_offset_ms
    }

    pub fn set_hit_offset_ms(&mut self, offset_ms: f64) {
        self.hit_offset_ms = offset_ms;
    }

    fn hit_offset_ticks(&self) -> f64 {
        ms_to_ticks(self.hit_offset_ms, self.bpm)
    }

    // beats per loop
    pub fn set_beats_per_loop(&mut self, val: usize) {
        self.beats_per_loop = val;
    }

    /// schedule should be run within each game tick to schedule the audio.
    ///
    /// Schedules everything up to `TICK_SCHEDULE_AHEAD` ticks past the clock. This also
    /// runs while paused, so the first notes are ready the moment playback starts.
    pub fn schedule(&mut self, voices: &Voices) -> Result<(), Box<dyn Error>> {
        let current = self.current_clock_tick();
        let tick_to_schedule = current + TICK_SCHEDULE_AHEAD;
        if tick_to_schedule <= self.last_scheduled_tick {
            return Ok(());
        }

        log::debug!(
            "Scheduling from {} to {}",
            self.last_scheduled_tick,
            tick_to_schedule
        );

        let len = self.beats_per_loop as f64;
        let from = self.last_scheduled_tick;
        for ins in ALL_INSTRUMENTS.iter() {
            let notes = voices.get_instrument_beats(ins);
            let ticks = notes_in_window(notes, from, tick_to_schedule, len);
            if ticks.is_empty() {
                continue;
            }
            // fetch sound data from hashmap and the clone() it to re-use
            let sound = self
                .sounds
                .get(ins)
                .expect("Failed to load sound for instrument: {} ... was audio.initialize() run?")
                .clone();
            let volume = get_volume(ins) * self.groove_volume;
            for tick in ticks {
                self.schedule_note(tick, &sound, volume, 1.)?;
            }
        }

        if self.is_metronome_enabled() {
            let metronome_notes = metronome_notes(self.beats_per_loop);
            let sound = self
                .metronome_sound
                .clone()
                .expect("Failed to load sound for 'Metronome'... was audio.initialize() run?");
            for tick in notes_in_window(&metronome_notes, from, tick_to_schedule, len) {
                // accent the first beat of each bar with a higher-pitched click
                let is_downbeat = offset_from_grid(tick, TICKS_PER_BAR).abs() < 1e-9;
                let rate = if is_downbeat { 1.5 } else { 1. };
                self.schedule_note(tick, &sound, self.metronome_volume, rate)?;
            }
        }

        self.last_scheduled_tick = tick_to_schedule;
        // forget sounds that have already started
        self.scheduled.retain(|(tick, _)| *tick >= current - 1.);

        Ok(())
    }

    /// schedules a single sound to be played at an absolute clock tick
    fn schedule_note(
        &mut self,
        tick: f64,
        sound: &StaticSoundData,
        volume: f64,
        playback_rate: f64,
    ) -> Result<(), Box<dyn Error>> {
        log::debug!("\tScheduling {:?} at {}", sound.settings, tick);

        // Split into whole ticks + fraction so that notes off the 8th-note grid (e.g. 16ths
        // at x.5) play at the right time instead of being floored.
        let settings = StaticSoundSettings::new()
            .volume(volume)
            .playback_rate(playback_rate)
            .start_time(ClockTime {
                clock: self.clock.id(),
                ticks: tick.floor() as u64,
                fraction: tick.fract(),
            });

        let handle = self.manager.play(sound.with_settings(settings))?;
        self.scheduled.push((tick, handle));
        Ok(())
    }

    /// Drop sounds scheduled for the future and schedule them again on the next
    /// `schedule()` call. Use when the voices, loop or volumes change, so edits are heard
    /// immediately and removed notes don't play (#22).
    pub fn reschedule(&mut self) {
        let current = self.current_clock_tick();
        // While paused, a note exactly at the playhead hasn't played yet either.
        let cutoff = if self.is_paused() {
            current - 1e-6
        } else {
            current
        };
        self.scheduled.retain_mut(|(tick, handle)| {
            if *tick > cutoff {
                handle.stop(Tween::default());
                false
            } else {
                true
            }
        });
        self.last_scheduled_tick = self.last_scheduled_tick.min(cutoff);
    }

    /// Stop playback, rewind to the start of the loop, and clear the user's hits.
    pub fn stop(&mut self) {
        self.clock.stop();
        for (_, handle) in self.scheduled.iter_mut() {
            handle.stop(Tween::default());
        }
        self.scheduled.clear();
        self.user_hits.clear();
        self.last_scheduled_tick = -1.;
        // The audio thread applies the reset asynchronously; until it has, treat the
        // clock as being at 0 (see `current_clock_tick`).
        self.pending_reset = true;
        self.clock_estimator = ClockEstimator::new();
    }

    /// Raw Kira clock position. Advances in audio-buffer steps; use for scheduling only.
    fn current_clock_tick(&self) -> f64 {
        if self.pending_reset {
            return 0.;
        }
        self.raw_clock_tick()
    }

    fn raw_clock_tick(&self) -> f64 {
        let time = self.clock.time();
        time.ticks as f64 + time.fraction
    }

    fn secs_since_origin(&self, at: Instant) -> f64 {
        at.saturating_duration_since(self.origin).as_secs_f64()
    }

    /// Call once per frame, before processing input.
    pub fn update_clock_estimate(&mut self) {
        if self.pending_reset && self.raw_clock_tick() == 0. {
            self.pending_reset = false;
        }
        let now = self.secs_since_origin(Instant::now());
        let raw = self.current_clock_tick();
        let tps = ticks_per_second(self.bpm);
        let ticking = self.clock.ticking();
        self.clock_estimator.observe(now, raw, tps, ticking);
    }

    /// Smoothed clock position at `at`.
    fn clock_tick_at(&self, at: Instant) -> f64 {
        self.clock_estimator.tick_at(self.secs_since_origin(at))
    }

    /// The clock position right now. Scheduled sounds play as the clock reaches them, so
    /// this is what the player is hearing (output latency is a few ms and not modelled).
    /// Drives the playhead.
    pub fn playhead_tick(&self) -> f64 {
        self.clock_tick_at(Instant::now())
    }

    /// "Now" in hit time: the tick a hit recorded right now would get (clock minus
    /// `hit_offset_ms`). Scoring and loop completion live in this time domain.
    pub fn hit_clock_tick(&self) -> f64 {
        self.playhead_tick() - self.hit_offset_ticks()
    }

    /// Position within the loop (in hit time), in `[0, beats_per_loop)`.
    pub fn current_beat(&self) -> f64 {
        self.hit_clock_tick().rem_euclid(self.beats_per_loop as f64)
    }

    /// Index of the loop being judged (in hit time). Negative just after start if the
    /// hit offset is > 0.
    pub fn current_loop(&self) -> i64 {
        (self.hit_clock_tick() / self.beats_per_loop as f64).floor() as i64
    }

    pub fn get_bpm(&self) -> f64 {
        self.bpm
    }

    pub fn set_bpm(&mut self, bpm: f64) {
        self.bpm = bpm.clamp(MIN_BPM, MAX_BPM);
        // Use the *clamped* value so the audio clock and `self.bpm` never disagree.
        // (`* 2.` because one clock tick is an 8th note; see TICKS_PER_QUARTER_NOTE.)
        self.clock.set_speed(
            ClockSpeed::TicksPerMinute(self.bpm * TICKS_PER_QUARTER_NOTE),
            Tween::default(),
        )
    }

    pub fn toggle_pause(&mut self) {
        if self.clock.ticking() {
            self.clock.pause();
        } else {
            self.clock.start();
        }
    }

    pub fn is_paused(&self) -> bool {
        !self.clock.ticking()
    }

    pub fn toggle_metronome(&mut self) {
        self.metronome_enabled = !self.metronome_enabled;
        self.reschedule();
    }

    pub fn volume(&self, channel: VolumeChannel) -> f64 {
        match channel {
            VolumeChannel::Master => self.master_volume,
            VolumeChannel::Groove => self.groove_volume,
            VolumeChannel::Metronome => self.metronome_volume,
        }
    }

    /// Set a volume (amplitude, clamped to 0..=1).
    pub fn set_volume(&mut self, channel: VolumeChannel, value: f64) {
        let value = value.clamp(0., 1.);
        match channel {
            VolumeChannel::Master => {
                self.master_volume = value;
                self.manager
                    .main_track()
                    .set_volume(value, Tween::default());
            }
            VolumeChannel::Groove => {
                self.groove_volume = value;
                self.reschedule();
            }
            VolumeChannel::Metronome => {
                self.metronome_volume = value;
                self.reschedule();
            }
        }
    }

    pub fn is_metronome_enabled(&self) -> bool {
        self.metronome_enabled
    }

    // TODO: Feels like this could be moved elsewhere, with a quick lookup against audio if needed (e.g. get_seconds_per_tick)

    /// saves a user's hits, so they can be displayed and checked for accuracy
    ///
    /// `at` is when the hit happened; it's placed on the smoothed clock and converted to
    /// hit time (minus `hit_offset_ms`). Hits while paused are ignored.
    pub fn track_user_hit(&mut self, instrument: Instrument, at: Instant) {
        if self.is_paused() {
            return;
        }
        let tick = self.clock_tick_at(at) - self.hit_offset_ticks();
        // Almost always appends; hits can arrive slightly out of order across a frame or
        // after a latency change.
        let idx = self.user_hits.partition_point(|h| h.clock_tick <= tick);
        self.user_hits.insert(idx, UserHit::new(instrument, tick));
        log::debug!("Capture {:?} at hit tick {:.3}", instrument, tick);
    }

    /// Hits at or after `tick` (cheap: `user_hits` is sorted).
    pub fn hits_since(&self, tick: f64) -> &[UserHit] {
        let idx = self.user_hits.partition_point(|h| h.clock_tick < tick);
        &self.user_hits[idx..]
    }

    /// Calibration tap: the player hits along with the metronome clicks they *hear*.
    ///
    /// Each tap's raw (uncorrected) offset to the nearest quarter note is recorded in ms,
    /// and the latency estimate is the median of the last `CALIBRATION_TAPS` taps. Using
    /// quarter notes (where the metronome clicks) means latency up to half a quarter note
    /// is measured unambiguously. Returns the new `hit_offset_ms`, or None until
    /// enough taps have been collected.
    pub fn track_for_calibration(&mut self) -> Option<f64> {
        let offset_ticks =
            offset_from_grid(self.clock_tick_at(Instant::now()), TICKS_PER_QUARTER_NOTE);
        let offset_ms = ticks_to_ms(offset_ticks, self.bpm);
        self.calibration_input.push_back(offset_ms);
        if self.calibration_input.len() > CALIBRATION_TAPS {
            self.calibration_input.pop_front();
        }
        log::info!(
            "calibration tap: {:.1}ms ({} taps)",
            offset_ms,
            self.calibration_input.len()
        );
        if self.calibration_input.len() < 4 {
            return None;
        }
        let taps: Vec<f64> = self.calibration_input.iter().copied().collect();
        median(&taps)
    }
}

/// Absolute ticks in `(from, to]` at which loop-relative `notes` fall, for a loop of
/// `beats_per_loop` ticks.
fn notes_in_window(notes: &[f64], from: f64, to: f64, beats_per_loop: f64) -> Vec<f64> {
    if to <= from || beats_per_loop <= 0. {
        return vec![];
    }
    let mut out = vec![];
    let first_loop = (from / beats_per_loop).floor() as i64;
    let last_loop = (to / beats_per_loop).floor() as i64;
    for loop_num in first_loop..=last_loop {
        let base = loop_num as f64 * beats_per_loop;
        for note in notes {
            let tick = base + note;
            if tick > from && tick <= to && tick >= 0. {
                out.push(tick);
            }
        }
    }
    out.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// One 4/4 bar, in ticks.
const TICKS_PER_BAR: f64 = 4. * TICKS_PER_QUARTER_NOTE;

/// Metronome clicks on every quarter note of the loop.
fn metronome_notes(beats_per_loop: usize) -> Vec<f64> {
    (0..beats_per_loop)
        .step_by(TICKS_PER_QUARTER_NOTE as usize)
        .map(|b| b as f64)
        .collect()
}

fn get_volume(ins: &Instrument) -> f64 {
    match ins {
        Instrument::OpenHihat => 0.5,
        Instrument::PedalHiHat => 0.5,
        Instrument::Ride => 0.15,
        Instrument::Crash => 0.4,
        Instrument::Tom1 | Instrument::Tom2 | Instrument::Tom3 => 0.25,
        _ => 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_finds_notes_in_window() {
        let notes = [0., 4., 8.5];
        assert_eq!(notes_in_window(&notes, -1., 2., 16.), vec![0.]);
        assert_eq!(notes_in_window(&notes, 0., 2., 16.), Vec::<f64>::new());
        assert_eq!(notes_in_window(&notes, 3., 9., 16.), vec![4., 8.5]);
        // wraps into the next loop
        assert_eq!(notes_in_window(&notes, 15., 17., 16.), vec![16.]);
        assert_eq!(notes_in_window(&notes, 15., 16., 16.), vec![16.]);
        assert_eq!(notes_in_window(&notes, 16., 16., 16.), Vec::<f64>::new());
        // windows longer than a loop still work
        assert_eq!(notes_in_window(&[0.], -1., 33., 16.), vec![0., 16., 32.]);
    }

    #[test]
    fn it_clicks_on_quarter_notes_for_any_loop_length() {
        assert_eq!(metronome_notes(8), vec![0., 2., 4., 6.]);
        assert_eq!(metronome_notes(12).len(), 6);
        assert_eq!(metronome_notes(32).len(), 16);
    }
}

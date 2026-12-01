use std::{
    collections::{HashMap, VecDeque},
    error::Error,
    io::Cursor,
};

use kira::{
    clock::{ClockHandle, ClockSpeed, ClockTime},
    manager::{backend::DefaultBackend, AudioManager, AudioManagerSettings},
    sound::static_sound::{StaticSoundData, StaticSoundSettings},
    tween::Tween,
};

use macroquad::prelude::*;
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

    /// Hits in *heard* time, i.e. already corrected for `output_latency_ms`.
    /// Kept sorted by `clock_tick` (see `track_user_hit`, `hits_since`).
    pub user_hits: Vec<UserHit>,
    /// Recent calibration tap offsets, in ms (raw, uncorrected).
    calibration_input: VecDeque<f64>,
    output_latency_ms: f64,

    /// Smooths the stepwise Kira clock so hits can be placed precisely (see ClockEstimator).
    clock_estimator: ClockEstimator,
    /// Reference point for converting `Instant`s to seconds for the estimator.
    origin: Instant,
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

            user_hits: vec![],
            calibration_input: VecDeque::new(),
            output_latency_ms: conf.output_latency_ms,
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

    // initialize() loads required resources, like audio data
    // I've separated this from new() because it's async and it may error.
    pub async fn initialize(&mut self) -> Result<(), Box<dyn Error>> {
        for ins in ALL_INSTRUMENTS {
            let sound_path = Voices::get_audio_file_for_instrument(&ins);
            let f = load_file(sound_path).await?;
            let sound = StaticSoundData::from_cursor(Cursor::new(f))?;
            self.sounds.insert(ins, sound);
        }

        let sound_path = "assets/sounds/click.wav";
        let f = load_file(sound_path).await?;
        let sound = StaticSoundData::from_cursor(Cursor::new(f))?;
        self.metronome_sound = Some(sound);

        Ok(())
    }

    // audio latency
    pub fn get_output_latency_ms(&self) -> f64 {
        self.output_latency_ms
    }

    pub fn set_output_latency_ms(&mut self, latency_ms: f64) {
        self.output_latency_ms = latency_ms;
    }

    fn output_latency_ticks(&self) -> f64 {
        ms_to_ticks(self.output_latency_ms, self.bpm)
    }

    // beats per loop
    pub fn set_beats_per_loop(&mut self, val: usize) {
        self.beats_per_loop = val;
    }

    /// schedule should be run within each game tick to schedule the audio
    pub async fn schedule(&mut self, voices: &Voices) -> Result<(), Box<dyn Error>> {
        let current = self.current_clock_tick();
        if current <= self.last_scheduled_tick {
            return Ok(());
        }

        let tick_to_schedule = current + TICK_SCHEDULE_AHEAD;

        log::debug!(
            "Scheduling from {} to {}",
            self.last_scheduled_tick,
            tick_to_schedule
        );

        for ins in ALL_INSTRUMENTS.iter() {
            let notes = voices.get_instrument_beats(ins);
            // fetch sound data from hashmap and the clone() it to re-use
            let sound = self
                .sounds
                .get(ins)
                .expect("Failed to load sound for instrument: {} ... was audio.initialize() run?")
                .clone();

            schedule_audio(
                notes,
                &sound,
                get_volume(ins),
                &mut self.manager,
                &self.clock,
                self.last_scheduled_tick,
                tick_to_schedule,
                self.beats_per_loop as f64,
            )?;
        }

        if self.is_metronome_enabled() {
            let metronome_notes = vec![0., 2., 4., 6., 8., 10., 12., 14.];
            let sound = self
                .metronome_sound
                .clone()
                .expect("Failed to load sound for 'Metronome'... was audio.initialize() run?");
            let volume = 1.;
            schedule_audio(
                &metronome_notes,
                &sound,
                volume,
                &mut self.manager,
                &self.clock,
                self.last_scheduled_tick,
                tick_to_schedule,
                self.beats_per_loop as f64,
            )?;
        }

        self.last_scheduled_tick = tick_to_schedule;

        Ok(())
    }

    /// Raw Kira clock position. Advances in audio-buffer steps; use for scheduling only.
    fn current_clock_tick(&self) -> f64 {
        let time = self.clock.time();
        time.ticks as f64 + time.fraction
    }

    fn secs_since_origin(&self, at: Instant) -> f64 {
        at.saturating_duration_since(self.origin).as_secs_f64()
    }

    /// Call once per frame, before processing input.
    pub fn update_clock_estimate(&mut self) {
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

    /// The clock position the player is *hearing* right now (clock minus output latency).
    /// User hits, the playhead and scoring all live in this time domain.
    pub fn heard_clock_tick(&self) -> f64 {
        self.clock_tick_at(Instant::now()) - self.output_latency_ticks()
    }

    /// Position within the loop (in heard time), in `[0, beats_per_loop)`.
    pub fn current_beat(&self) -> f64 {
        self.heard_clock_tick()
            .rem_euclid(self.beats_per_loop as f64)
    }

    /// Index of the loop being heard. Negative just after start if latency > 0.
    pub fn current_loop(&self) -> i64 {
        (self.heard_clock_tick() / self.beats_per_loop as f64).floor() as i64
    }

    pub fn get_bpm(&self) -> f64 {
        self.bpm
    }

    pub fn set_bpm(&mut self, bpm: f64) {
        self.bpm = clamp(bpm, MIN_BPM, MAX_BPM);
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
    }

    pub fn is_metronome_enabled(&self) -> bool {
        self.metronome_enabled
    }

    // TODO: Feels like this could be moved elsewhere, with a quick lookup against audio if needed (e.g. get_seconds_per_tick)

    /// saves a user's hits, so they can be displayed and checked for accuracy
    ///
    /// `at` is when the hit happened; it's placed on the smoothed clock and converted to
    /// heard time (minus output latency). Hits while paused are ignored.
    pub fn track_user_hit(&mut self, instrument: Instrument, at: Instant) {
        if self.is_paused() {
            return;
        }
        let tick = self.clock_tick_at(at) - self.output_latency_ticks();
        // Almost always appends; hits can arrive slightly out of order across a frame or
        // after a latency change.
        let idx = self.user_hits.partition_point(|h| h.clock_tick <= tick);
        self.user_hits.insert(idx, UserHit::new(instrument, tick));
        log::debug!("Capture {:?} at heard tick {:.3}", instrument, tick);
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
    /// is measured unambiguously. Returns the new `output_latency_ms`, or None until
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

/// schedules notes for a single sound to be played between last_scheduled_tick and tick_to_schedule
#[allow(clippy::too_many_arguments)]
fn schedule_audio(
    notes: &[f64],
    sound: &StaticSoundData,
    volume: f64,
    manager: &mut AudioManager,
    clock: &ClockHandle,
    last_scheduled_tick: f64,
    tick_to_schedule: f64,
    beats_per_loop: f64,
) -> Result<(), Box<dyn Error>> {
    let prev_beat = last_scheduled_tick % beats_per_loop;
    let next_beat = tick_to_schedule % beats_per_loop;
    let loop_num = (last_scheduled_tick / beats_per_loop) as i32; // floor
    for note in notes.iter() {
        if note > &prev_beat && note <= &next_beat {
            schedule_note(
                note,
                loop_num,
                clock,
                manager,
                sound,
                volume,
                beats_per_loop,
            )?;
        };

        // handle wrap-around case
        if next_beat < prev_beat {
            // from prev_beat to end of loop
            if *note > prev_beat && *note <= beats_per_loop {
                schedule_note(
                    note,
                    loop_num,
                    clock,
                    manager,
                    sound,
                    volume,
                    beats_per_loop,
                )?;
            }
            // from start of loop to next beat
            if *note >= 0. && *note <= next_beat {
                schedule_note(
                    note,
                    loop_num + 1,
                    clock,
                    manager,
                    sound,
                    volume,
                    beats_per_loop,
                )?;
            }
        }
    }

    Ok(())
}

/// schedules a single note to be played at a specific tick
fn schedule_note(
    note: &f64,
    loop_num: i32,
    clock: &ClockHandle,
    manager: &mut AudioManager,
    sound: &StaticSoundData,
    volume: f64,
    beats_per_loop: f64,
) -> Result<(), Box<dyn Error>> {
    let note_tick = *note + (loop_num as f64) * beats_per_loop;
    log::debug!(
        "\tScheduling {:?} ({}) at {}",
        sound.settings,
        note,
        note_tick
    );

    // Set volume and timing. Split into whole ticks + fraction so that notes off the
    // 8th-note grid (e.g. 16ths at x.5) play at the right time instead of being floored.
    let settings = StaticSoundSettings::new()
        .volume(volume)
        .start_time(ClockTime {
            clock: clock.id(),
            ticks: note_tick.floor() as u64,
            fraction: note_tick.fract(),
        });

    manager.play(sound.with_settings(settings))?;

    Ok(())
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

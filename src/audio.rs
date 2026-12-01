use std::{
    collections::{HashMap, VecDeque},
    error::Error,
    io::Cursor,
    sync::mpsc::Sender,
};

use kira::{
    clock::{ClockHandle, ClockSpeed, ClockTime},
    manager::{backend::DefaultBackend, AudioManager, AudioManagerSettings},
    sound::static_sound::{StaticSoundData, StaticSoundSettings},
    tween::Tween,
};

use macroquad::prelude::*;

use crate::{
    config::AppConfig,
    consts::{TxMsg, UserHit, ALL_INSTRUMENTS, DEFAULT_BEATS_PER_LOOP, TICK_SCHEDULE_AHEAD},
    voices::{Instrument, Voices},
};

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

    pub user_hits: Vec<UserHit>,
    calibration_input: VecDeque<f64>,
    configured_audio_latency_seconds: f64,

    tx: Sender<TxMsg>,

    // debug only
    last_beat: i32,
}

const DEFAULT_BPM: f64 = 60.;
const MIN_BPM: f64 = 40.;
const MAX_BPM: f64 = 240.;

/// The Kira clock ticks twice per quarter note, i.e. **one tick == one 8th note**.
///
/// Every "beat" value in the app (loop JSON, `Voices`, `UserHit::beat`, the grid columns,
/// `CORRECT_MARGIN`/`MISS_MARGIN`) is measured in these ticks, so a 16-"beat" loop is
/// two bars of 4/4. See GitHub issue #19 ("Fix BPM (off by 2x)") for the plan to
/// re-base everything on quarter notes.
pub const TICKS_PER_QUARTER_NOTE: f64 = 2.;

impl Audio {
    pub fn new(conf: &AppConfig, tx: Sender<TxMsg>) -> Self {
        let mut manager =
            AudioManager::<DefaultBackend>::new(AudioManagerSettings::default()).unwrap();
        let clock = manager
            .add_clock(ClockSpeed::TicksPerMinute(
                DEFAULT_BPM * TICKS_PER_QUARTER_NOTE,
            ))
            .unwrap();

        tx.send(TxMsg::AudioNew).unwrap();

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
            configured_audio_latency_seconds: conf.audio_latency_seconds,
            last_beat: -1,

            tx,
        }
    }

    pub fn new_mock(conf: &AppConfig, tx: Sender<TxMsg>) -> Self {
        let mut audio = Audio::new(conf, tx);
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
    pub fn get_configured_audio_latency_seconds(&self) -> f64 {
        self.configured_audio_latency_seconds
    }

    pub fn set_configured_audio_latency_seconds(&mut self, latency: f64) {
        self.configured_audio_latency_seconds = latency;
    }

    // beats per loop
    pub fn set_beats_per_loop(&mut self, val: usize) {
        self.beats_per_loop = val;
    }

    // TODO: Move this outside and then use it to summary loop accuracy
    fn check_if_new_beat_or_new_loop(&mut self) {
        // For debugging, print when we pass an integer beat
        let current_beat = self.current_beat() as i32;
        if current_beat != self.last_beat {
            // log::debug!("Beat: {}", current_beat as i32);
            self.last_beat = current_beat;
            // if new loop, print that too
            if current_beat == 0 {
                self.tx
                    .send(TxMsg::StartingLoop(self.current_loop()))
                    .unwrap();
                // log::debug!("Starting loop num #{:?}", self.current_loop());
            }
        }
    }

    /// schedule should be run within each game tick to schedule the audio
    pub async fn schedule(&mut self, voices: &Voices) -> Result<(), Box<dyn Error>> {
        self.check_if_new_beat_or_new_loop();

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

    fn current_clock_tick(&self) -> f64 {
        self.clock.time().ticks as f64 + self.clock.time().fraction
    }

    pub fn current_beat(&self) -> f64 {
        self.current_clock_tick() % self.beats_per_loop as f64
    }

    pub fn current_loop(&self) -> i32 {
        (self.current_clock_tick() / self.beats_per_loop as f64) as i32
    }

    fn get_seconds_per_tick(&self) -> f64 {
        60. / self.bpm / TICKS_PER_QUARTER_NOTE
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
    pub fn track_user_hit(&mut self, instrument: Instrument, processing_delay_s: f64) {
        // convert processing delay to ticks, based on BPM
        let ticks_per_second = 1. / self.get_seconds_per_tick();
        let processing_delay_ticks = ticks_per_second * processing_delay_s;

        self.user_hits.push(UserHit::new(
            instrument,
            self.current_clock_tick() - processing_delay_ticks,
        ));

        log::debug!(
            "Capture at beat = {}, clock = {}",
            self.current_beat(),
            self.current_clock_tick()
        );
    }

    /// allows for hitting a single key repeatedly on the heard beat to calibrate the audio latency
    ///
    /// KNOWN ISSUE: the returned value is an average distance in *ticks*, but the caller
    /// stores it as `audio_latency_seconds`. The sign convention also differs from how the
    /// UI applies the offset (it is *added* to hit times). See docs/ARCHITECTURE.md
    /// ("Time domains & latency") and docs/pitches/01-trustworthy-timing.md.
    pub fn track_for_calibration(&mut self) -> f64 {
        self.calibration_input.push_back(self.current_beat());

        log::debug!(
            "Capture + calibrate at beat = {}, clock = {}",
            self.current_beat(),
            self.current_clock_tick()
        );
        // compute average distance from integer beats
        let dists = self.calibration_input.iter().map(|x| x - x.round());
        let sum = dists.clone().sum::<f64>();
        let avg_dist = sum / dists.len() as f64;
        if self.calibration_input.len() > 5 {
            self.calibration_input.pop_front();
        }
        log::debug!(
            "Average distance from integer beats: {} beats ({} seconds)",
            avg_dist,
            avg_dist / self.bpm * 60.
        );
        avg_dist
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

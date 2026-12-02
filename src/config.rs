use serde::{Deserialize, Serialize};

use crate::score::Strictness;

/// Persisted user settings (via confy; saving silently no-ops on web).
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AppConfig {
    /// How late the player's hits are recorded relative to the scheduled sound they play
    /// along with (output latency + MIDI input delay + playing habits), as measured by
    /// calibration. Hits are shifted *earlier* by this much when recorded. It only
    /// affects scoring, not the playhead. Was called `output_latency_ms`.
    #[serde(default, alias = "output_latency_ms")]
    pub hit_offset_ms: f64,

    /// Timing window strictness for scoring.
    #[serde(default)]
    pub strictness: Strictness,

    /// The loop that was selected last time (by name), restored on launch (#3).
    #[serde(default)]
    pub last_loop: Option<String>,

    /// The BPM used last time, restored on launch (#3).
    #[serde(default)]
    pub last_bpm: Option<f64>,

    #[serde(default)]
    pub metronome_enabled: bool,

    /// Grid or staff notation.
    #[serde(default)]
    pub notation: crate::sheet::Notation,

    /// Scrolling view: the music moves past a fixed playhead.
    #[serde(default)]
    pub scrolling: bool,

    /// Volumes, as amplitudes in 0..=1 (#11).
    #[serde(default = "full_volume")]
    pub master_volume: f64,
    #[serde(default = "full_volume")]
    pub groove_volume: f64,
    #[serde(default = "full_volume")]
    pub metronome_volume: f64,

    /// Legacy (<= v0.0.17) setting. Only read, to migrate into `hit_offset_ms`.
    #[serde(default, skip_serializing)]
    audio_latency_seconds: Option<f64>,
}

fn full_volume() -> f64 {
    1.
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            hit_offset_ms: 0.,
            strictness: Strictness::default(),
            last_loop: None,
            last_bpm: None,
            metronome_enabled: false,
            notation: Default::default(),
            scrolling: false,
            master_volume: full_volume(),
            groove_volume: full_volume(),
            metronome_volume: full_volume(),
            audio_latency_seconds: None,
        }
    }
}

impl AppConfig {
    pub fn new() -> Self {
        // loads or initializes
        let cfg: Self = confy::load("drum-break", "AppConfig").unwrap_or_default();
        let needs_save = cfg.audio_latency_seconds.is_some();
        let cfg = cfg.migrated();
        if needs_save {
            // persist the migrated form so this only happens once
            cfg.save();
        }
        cfg
    }

    /// The legacy value was *added* to hit positions after converting seconds with
    /// `bpm/60` (quarter notes) and treating the result as 8th-note ticks. That works out
    /// to shifting hits *later* by `seconds / 2`. The new model shifts hits *earlier* by
    /// `hit_offset_ms`, so the equivalent is `-seconds * 500`.
    fn migrated(mut self) -> Self {
        if let Some(legacy_s) = self.audio_latency_seconds.take() {
            if self.hit_offset_ms == 0. {
                self.hit_offset_ms = -legacy_s * 500.;
                log::info!(
                    "migrated legacy audio_latency_seconds={} to hit_offset_ms={}",
                    legacy_s,
                    self.hit_offset_ms
                );
            }
        }
        self
    }

    pub fn save(&self) {
        if let Err(e) = confy::store("drum-break", "AppConfig", self) {
            // expected in web builds
            log::debug!("unable to save config: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::AppConfig;

    #[test]
    fn it_migrates_legacy_latency() {
        let legacy: AppConfig = serde_json::from_str(r#"{"audio_latency_seconds": 0.1}"#).unwrap();
        assert_eq!(legacy.migrated().hit_offset_ms, -50.);

        let current: AppConfig = serde_json::from_str(r#"{"hit_offset_ms": 42.0}"#).unwrap();
        assert_eq!(current.migrated().hit_offset_ms, 42.);

        let renamed: AppConfig = serde_json::from_str(r#"{"output_latency_ms": 42.0}"#).unwrap();
        assert_eq!(renamed.migrated().hit_offset_ms, 42.);
    }

    #[test]
    fn it_defaults_missing_fields() {
        let old: AppConfig = serde_json::from_str(r#"{"hit_offset_ms": 42.0}"#).unwrap();
        assert_eq!(old.master_volume, 1.);
        assert_eq!(old.metronome_volume, 1.);
        assert_eq!(old.last_loop, None);
        assert!(!old.metronome_enabled);
    }
}

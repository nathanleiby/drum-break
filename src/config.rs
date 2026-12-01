use serde::{Deserialize, Serialize};

use crate::score::Strictness;

/// Persisted user settings (via confy; saving silently no-ops on web).
#[derive(Default, Debug, Serialize, Deserialize, Clone)]
pub struct AppConfig {
    /// Time from a sample's scheduled clock time until the player hears it (plus any
    /// MIDI input delay). Hits are shifted *earlier* by this much when recorded.
    #[serde(default)]
    pub output_latency_ms: f64,

    /// Timing window strictness for scoring.
    #[serde(default)]
    pub strictness: Strictness,

    /// Legacy (<= v0.0.17) setting. Only read, to migrate into `output_latency_ms`.
    #[serde(default, skip_serializing)]
    audio_latency_seconds: Option<f64>,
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

    pub fn with(output_latency_ms: f64, strictness: Strictness) -> Self {
        Self {
            output_latency_ms,
            strictness,
            audio_latency_seconds: None,
        }
    }

    /// The legacy value was *added* to hit positions after converting seconds with
    /// `bpm/60` (quarter notes) and treating the result as 8th-note ticks. That works out
    /// to shifting hits *later* by `seconds / 2`. The new model shifts hits *earlier* by
    /// `output_latency_ms`, so the equivalent is `-seconds * 500`.
    fn migrated(mut self) -> Self {
        if let Some(legacy_s) = self.audio_latency_seconds.take() {
            if self.output_latency_ms == 0. {
                self.output_latency_ms = -legacy_s * 500.;
                log::info!(
                    "migrated legacy audio_latency_seconds={} to output_latency_ms={}",
                    legacy_s,
                    self.output_latency_ms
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
        assert_eq!(legacy.migrated().output_latency_ms, -50.);

        let current: AppConfig = serde_json::from_str(r#"{"output_latency_ms": 42.0}"#).unwrap();
        assert_eq!(current.migrated().output_latency_ms, 42.);
    }
}

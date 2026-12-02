use web_time::Instant;

use crate::voices::Instrument;

#[derive(Clone, Debug)]
pub enum Events {
    UserHit {
        instrument: Instrument,
        /// When the hit happened (MIDI arrival time, or an estimate for keyboard input).
        at: Instant,
    },
    Pause,
    /// Pause, rewind to the start of the loop and clear hits (#7).
    Stop,
    SetVolume {
        channel: crate::audio::VolumeChannel,
        value: f64,
    },
    ChangeBPM {
        delta: f64,
    },
    SetBPM(f64),
    Quit,
    ResetHits,
    SaveLoop,
    ToggleBeat {
        ins: Instrument,
        beat: f64,
    },
    TrackForCalibration,
    /// Adjust `hit_offset_ms` (calibrated hit latency) by this many milliseconds.
    AdjustHitOffset {
        delta_ms: f64,
    },
    ToggleMetronome,
    ChangeLoop(usize), // loop idx

    ToggleHelpVisibility,
    ToggleEmptyTrackVisibility,
    /// Debug view: draw notes as their timing windows.
    ToggleTimingWindows,
    /// Shade the 8th note under the playhead.
    ToggleBeatHighlight,
    /// Highlight the count ("1 & 2 &") under the playhead.
    ToggleCountHighlight,
    ToggleSidePanelVisibility,
    /// Scrolling view (music moves past a fixed playhead) on / off.
    ToggleScrolling,
    SetNotation(crate::sheet::Notation),
    /// Switch to the next notation (grid / staff).
    CycleNotation,

    RefreshConnectedMidiDevice,

    // Dev Tools
    ToggleDebugMode,
    ToggleDevToolsVisibility,
    SetStrictness(crate::score::Strictness),
}

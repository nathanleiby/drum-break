/*
 Helper functions for time.

 Notably, we have several kinds of time: the audio clock, egui frame time, and wall time.
*/

use web_time::SystemTime;

// get curent time in milliseconds
pub fn current_time_millis() -> u128 {
    SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .unwrap()
        .as_millis()
}

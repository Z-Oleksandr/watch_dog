//! The settings for NVIDIA GPUs, which are read on Linux only.

use std::env::{self, VarError};
use std::ffi::OsString;
use std::time::Duration;

use log::warn;

use super::PROCESS_INTERVAL;

/// What an NVIDIA driver is asked for when it tells the use of the processes: the
/// samples since the previous list.
pub const SAMPLE_WINDOW: Duration = PROCESS_INTERVAL;

/// How long the process that reads the NVIDIA GPUs stays after the last reading
/// was asked for, but not before its first reading. Also how long it stays after the
/// engine is gone if the driver holds it up. Longer than the time between two process
/// lists.
pub const IDLE_LIMIT: Duration = Duration::from_secs(5);

/// How long the first reading of the NVIDIA GPUs may take. Without NVIDIA's
/// persistence daemon the driver starts each GPU for it, which takes 1 to 3 s
/// (<https://docs.nvidia.com/deploy/driver-persistence/overview.html>).
pub const FIRST_ANSWER_LIMIT: Duration = Duration::from_secs(60);

/// How long every later reading may take, its interval included.
pub const ANSWER_LIMIT: Duration = Duration::from_secs(10);

/// Pause after the NVIDIA GPUs could not be read. It doubles with every further
/// failure, because each attempt starts a process and can start the GPUs.
pub const RETRY_DELAY: Duration = Duration::from_secs(30);

/// The longest pause between two attempts to read the NVIDIA GPUs.
pub const MAX_RETRY_DELAY: Duration = Duration::from_secs(300);

/// Opening the NVIDIA GPUs takes longer than this only if the driver has to start
/// one. A GPU that is already running took 20 to 30 ms in
/// <https://github.com/obs-rust/obs-studio/pull/1233>.
pub const QUICK_OPENING: Duration = Duration::from_millis(500);

/// How long the load of an NVIDIA GPU is not shown after the driver has started it.
/// `nvml.h` warns of high readings then, while the GPU clears its ECC memory.
pub const SETTLING_TIME: Duration = Duration::from_secs(3);

/// Longest line accepted from the process that reads the NVIDIA GPUs. A process
/// takes about 15 bytes of it.
pub const MAX_REPORT_BYTES: usize = 64 * 1024;

/// Longest text from that process that is logged, in characters.
pub const MAX_LOGGED_CHARS: usize = 200;

/// Time for the engine to notice that it is being stopped together with the process
/// that reads the GPUs, before the end of that process counts as a failure.
pub const STOP_NOTICE: Duration = Duration::from_millis(200);

/// Whether NVIDIA GPUs are read, which `WATCH_DOG_NVIDIA=off` prevents.
pub fn is_enabled() -> bool {
    is_on(env::var("WATCH_DOG_NVIDIA")).unwrap_or_else(|| {
        warn!("WATCH_DOG_NVIDIA is neither `on` nor `off`, using `on`");
        true
    })
}

/// What the switch says, `None` if it makes no sense.
fn is_on(switch: Result<String, VarError>) -> Option<bool> {
    match switch {
        Err(VarError::NotPresent) => Some(true),
        Ok(value) if value.trim().eq_ignore_ascii_case("on") => Some(true),
        Ok(value) if value.trim().eq_ignore_ascii_case("off") => Some(false),
        Ok(_) | Err(VarError::NotUnicode(_)) => None,
    }
}

/// Where the operator wants libraries to be looked for besides the system's own
/// folders.
pub fn library_path() -> Option<OsString> {
    env::var_os("LD_LIBRARY_PATH")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_off_switches_the_gpus_off() {
        let read = |value: &str| is_on(Ok(value.to_string()));
        assert_eq!(read("off"), Some(false));
        assert_eq!(read(" OFF "), Some(false));
        assert_eq!(read("on"), Some(true));
        assert_eq!(is_on(Err(VarError::NotPresent)), Some(true));
        assert_eq!(read("no"), None);
        assert_eq!(read(""), None);
    }
}

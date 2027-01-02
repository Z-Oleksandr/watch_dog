use std::env::{self, VarError};
use std::time::Duration;

use log::warn;

#[cfg(target_os = "linux")]
pub mod nvidia;

/// Address the WebSocket server binds to. Override with `WATCH_DOG_ADDR`.
pub const DEFAULT_BIND_ADDR: &str = "0.0.0.0:8999";

/// Directory holding recorded stat logs, relative to the engine's working
/// directory (the front_panel npm scripts launch it from `engine/app_*`).
pub const LOG_DIR: &str = "../logs/";

/// How often the shared sampler collects and broadcasts system stats.
pub const STATS_INTERVAL: Duration = Duration::from_secs(1);

/// Temperature sensors are read on a slower cadence than the rest of the stats.
/// Reading an NVMe hwmon sensor issues an admin command to the drive and costs
/// ~12 ms per sensor, which does not belong on the 1 Hz path.
pub const TEMP_INTERVAL: Duration = Duration::from_secs(5);

/// Drive temperatures are read on the slowest cadence of all. A drive's
/// thermal mass makes its temperature change over minutes, and every read is a
/// command to the drive itself: ~12 ms for an NVMe admin command, a SMART
/// query for a SATA drive through `drivetemp`.
pub const DISK_TEMP_INTERVAL: Duration = Duration::from_secs(30);

/// A battery's charge moves by a percent in minutes at most, but plugging in or
/// pulling the charger should show on the panel without a long wait.
pub const BATTERY_INTERVAL: Duration = Duration::from_secs(10);

/// How long a battery or GPU call may take, normally about a millisecond, before
/// the panel shows that there is no reading. At startup it means that there is none.
pub const PLATFORM_READ_LIMIT: Duration = Duration::from_secs(5);

/// Age from which the busy times of the previous read are no longer compared
/// with the present ones, so that the time without a client never counts.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
pub const GPU_BASELINE_LIMIT: Duration = Duration::from_secs(10);

/// Readings of 0 % in a row after which a GPU that may fall asleep is left alone
/// for a while. One or two also occur in the gaps of a running job.
#[cfg(any(target_os = "linux", all(unix, test)))]
pub const GPU_IDLE_READINGS_BEFORE_REST: u32 = 5;

/// Added to the time a GPU waits before it falls asleep, so that it has done so
/// before it is looked at again.
#[cfg(any(target_os = "linux", all(unix, test)))]
pub const GPU_REST_MARGIN: Duration = Duration::from_secs(2);

/// Process lists from one search of all open files for GPU files to the next.
/// On Linux a search takes 15 ms of CPU time with 400 processes that have 13,000
/// files open. In between only new processes and the files already found are
/// read, so a program that turns to the GPU late appears after 15 s at most.
#[cfg(any(target_os = "linux", all(unix, test)))]
pub const GPU_FILE_SEARCH_EVERY_N_READS: u32 = 5;

/// What the first GPU reading after a pause is measured over, so that a client
/// does not wait for a second read.
#[cfg(target_os = "macos")]
pub const GPU_FIRST_INTERVAL: Duration = Duration::from_millis(250);

/// Warning threshold for spinning disks, in °C. HDD datasheets rate operation
/// up to 55-60 °C and failure rates rise well before that, so the drive's own
/// (usually 60-65 °C) limit would warn too late.
pub const HDD_TEMP_WARNING_C: f32 = 55.0;

/// Warning threshold for solid-state drives that do not report their own
/// limit, in °C. SATA SSDs are typically rated for 0-70 °C.
pub const SSD_TEMP_WARNING_FALLBACK_C: f32 = 70.0;

/// Subtracted from the limit a solid-state drive reports (NVMe WCTEMP, where
/// it starts throttling) so the panel warns before the drive is at its limit.
pub const DRIVE_LIMIT_MARGIN_C: f32 = 5.0;

/// Delay between a client receiving its static payloads and the start of its
/// live stats stream. The front-end boot animation runs for 5 s and is
/// interrupted by the first stats frame, so this window must be preserved.
pub const CLIENT_STREAM_DELAY: Duration = Duration::from_secs(5);

/// Bounded per-connection backlog of stats frames. A subscriber that falls
/// further behind than this loses the oldest frames rather than growing memory.
pub const BROADCAST_CAPACITY: usize = 100;

/// Number of dropped-frame events tolerated before a connection is closed.
pub const MAX_LAG_EVENTS: u32 = 3;

/// Interval between keepalive pings sent to each client.
pub const PING_INTERVAL: Duration = Duration::from_secs(30);

/// How long a single outbound frame may take before the client is treated as
/// unreachable. Guards against a peer that stops draining its socket.
pub const SEND_TIMEOUT: Duration = Duration::from_secs(30);

/// Consecutive unanswered pings after which a connection is considered dead.
pub const MAX_MISSED_PONGS: u32 = 3;

/// Largest accepted inbound WebSocket message. Client messages are a small
/// JSON object, so this is generous.
pub const MAX_MESSAGE_SIZE: usize = 64 * 1024;

/// Read buffer allocated up front for every connection. Requests are small, so
/// the library's 128 KiB default would only cost memory.
pub const READ_BUFFER_SIZE: usize = 4 * 1024;

/// Upper bound on concurrent WebSocket connections.
pub const MAX_CONNECTIONS: usize = 32;

/// How long a client may take to complete the WebSocket handshake. Until then
/// it occupies a connection slot, so silent clients could lock everyone out.
/// Kept below `SHUTDOWN_GRACE`.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

/// Shortest time between two warnings about refused web pages. A page can
/// reconnect many times a second, which would otherwise fill the log.
pub const REFUSAL_LOG_INTERVAL: Duration = Duration::from_secs(60);

/// Longest part of a request header repeated in the log. Real origins and host
/// names are far shorter, but a client may send up to 64 KiB.
pub const MAX_LOGGED_HEADER_CHARS: usize = 200;

/// Longest container log line buffered while TTY output is reassembled into
/// lines. Docker's log drivers split entries at the same size, so a longer
/// line is forwarded in pieces rather than held without limit.
pub const MAX_CONTAINER_LINE_BYTES: usize = 16 * 1024;

/// How often the process list is read while a client shows it. Slow enough to
/// follow the rows, and to keep the cost of walking every process small: about
/// 1 % of one core for 1100 processes on macOS. On Linux the threads count, and
/// 5000 of them take about 2 %.
pub const PROCESS_INTERVAL: Duration = Duration::from_secs(3);

/// Pauses after each read that comes before the first process list. The last
/// one is the interval the first CPU readings are measured over.
pub const PROCESS_WARM_UP_DELAYS: [Duration; 2] =
    [Duration::from_millis(250), Duration::from_secs(1)];

/// Reads of a process before its CPU usage is real. `sysinfo` needs one to
/// create the entry and, on macOS and for a program that has just started on
/// Linux, a second one to store the times it compares against.
///
/// One case stays hidden: on Linux a process that has used no CPU time at all
/// until now shows 0 once more in the first list after it gets busy.
pub const PROCESS_READS_BEFORE_CPU: u32 = 3;

/// Processes per list: enough to scroll through on the panel, about 3 KB.
pub const PROCESS_LIST_ROWS: usize = 40;

/// Longest process name sent to a client. The panel cuts names at the width of
/// its column, so this only bounds the frame.
pub const MAX_PROCESS_NAME_CHARS: usize = 64;

/// How long shutdown waits for connection tasks to finish before giving up.
pub const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);

/// Samples the recorder takes per written batch, and the interval between
/// batch writes. Kept at the historical 5 s sample / 60 s flush cadence.
pub const LOG_SAMPLE_INTERVAL: Duration = Duration::from_secs(5);
pub const LOG_FLUSH_INTERVAL: Duration = Duration::from_secs(60);

/// Resolves the bind address, falling back to the default when the environment
/// override is absent or empty.
pub fn bind_addr() -> String {
    match env::var("WATCH_DOG_ADDR") {
        Ok(addr) if !addr.trim().is_empty() => addr,
        Ok(_) => {
            warn!(
                "WATCH_DOG_ADDR is set but empty, using {}",
                DEFAULT_BIND_ADDR
            );
            DEFAULT_BIND_ADDR.to_string()
        }
        Err(_) => DEFAULT_BIND_ADDR.to_string(),
    }
}

/// Extra web origins that may connect besides the panel's own page, as the
/// comma-separated list in `WATCH_DOG_ALLOWED_ORIGINS`. Empty when unset.
pub fn allowed_origins() -> String {
    match env::var("WATCH_DOG_ALLOWED_ORIGINS") {
        Ok(origins) if !origins.trim().is_empty() => origins,
        Err(VarError::NotPresent) => String::new(),
        Ok(_) | Err(VarError::NotUnicode(_)) => {
            warn!("WATCH_DOG_ALLOWED_ORIGINS is set but empty or unreadable, ignoring it");
            String::new()
        }
    }
}

/// Number of stats frames between temperature reads.
pub fn temp_every_n_ticks() -> u32 {
    let stats = STATS_INTERVAL.as_millis().max(1);
    let temps = TEMP_INTERVAL.as_millis().max(1);
    ((temps / stats).max(1)) as u32
}

/// Number of stats frames between drive temperature reads.
pub fn disk_temp_every_n_ticks() -> u32 {
    let stats = STATS_INTERVAL.as_millis().max(1);
    let disk_temps = DISK_TEMP_INTERVAL.as_millis().max(1);
    ((disk_temps / stats).max(1)) as u32
}

/// Number of stats frames between battery reads.
pub fn battery_every_n_ticks() -> u32 {
    let stats = STATS_INTERVAL.as_millis().max(1);
    let battery = BATTERY_INTERVAL.as_millis().max(1);
    ((battery / stats).max(1)) as u32
}

/// Number of stats frames between recorder samples.
pub fn log_sample_every_n_ticks() -> u32 {
    let stats = STATS_INTERVAL.as_millis().max(1);
    let sample = LOG_SAMPLE_INTERVAL.as_millis().max(1);
    ((sample / stats).max(1)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_cadence_is_five_stats_ticks() {
        assert_eq!(temp_every_n_ticks(), 5);
    }

    #[test]
    fn the_first_process_list_has_cpu_readings() {
        let reads = PROCESS_WARM_UP_DELAYS.len() + 1;
        assert_eq!(reads, PROCESS_READS_BEFORE_CPU as usize);
    }

    #[test]
    fn disk_temp_cadence_is_thirty_stats_ticks() {
        assert_eq!(disk_temp_every_n_ticks(), 30);
    }

    #[test]
    fn battery_cadence_is_ten_stats_ticks() {
        assert_eq!(battery_every_n_ticks(), 10);
    }

    #[test]
    fn log_sample_cadence_is_five_stats_ticks() {
        assert_eq!(log_sample_every_n_ticks(), 5);
    }
}

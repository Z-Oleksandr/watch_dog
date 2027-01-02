use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use log::{error, warn};
use serde::Serialize;
use walkdir::WalkDir;

use crate::config;
use crate::logfiles::{ensure_dir, LogIndex};
use crate::ws::sink::ConnectionSink;

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
struct LogListPayload {
    data_type: u32,
    log_list: HashMap<u32, String>,
}

/// Scans `root` and its subdirectories for recorded container sessions
/// (`cnr_<stamp>.json`) and numbers their stamps from 0, oldest first. Symlinked
/// entries below `root` are skipped. Runs on the blocking pool because `WalkDir`
/// and the metadata calls are synchronous.
fn scan_log_dir(root: &Path) -> HashMap<u32, String> {
    let mut stamps = Vec::new();

    for entry in WalkDir::new(root) {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                warn!("Skipping unreadable log directory entry: {}", e);
                continue;
            }
        };

        match entry.metadata() {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => continue,
            Err(e) => {
                warn!(
                    "Skipping log entry without metadata {:?}: {}",
                    entry.path(),
                    e
                );
                continue;
            }
        }

        let file_name = entry.file_name().to_string_lossy().into_owned();
        let trimmed = file_name
            .strip_prefix("cnr_")
            .and_then(|name| name.strip_suffix(".json"));

        if let Some(trimmed) = trimmed {
            stamps.push(trimmed.to_string());
        }
    }

    number_by_time(stamps)
}

/// Numbers the stamps from 0, oldest first, since the panel takes the last one
/// for the latest recording. The recorder writes them in UTC and with a fixed
/// width, so their alphabetical order is the order in time.
fn number_by_time(mut stamps: Vec<String>) -> HashMap<u32, String> {
    stamps.sort_unstable();
    (0..).zip(stamps).collect()
}

pub async fn send_log_list(sink: Arc<ConnectionSink>, log_index: LogIndex) {
    if let Err(e) = ensure_dir(config::LOG_DIR) {
        error!(
            "Could not prepare the log directory {}: {}",
            config::LOG_DIR,
            e
        );
        return;
    }

    let scan = tokio::task::spawn_blocking(|| scan_log_dir(Path::new(config::LOG_DIR)));
    let log_list = match scan.await {
        Ok(log_list) => log_list,
        Err(e) => {
            error!("Log directory scan failed: {}", e);
            return;
        }
    };

    {
        let mut index = log_index.lock().await;
        *index = log_list.clone();
    }

    let payload = LogListPayload {
        data_type: 3,
        log_list,
    };

    let json = match serde_json::to_string(&payload) {
        Ok(json) => json,
        Err(e) => {
            error!("Failed to serialize the log list: {}", e);
            return;
        }
    };

    sink.send_text(json).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

    /// A throwaway log directory that is removed when dropped.
    struct FakeLogDir {
        root: PathBuf,
    }

    impl FakeLogDir {
        fn new() -> Self {
            let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
            let root =
                std::env::temp_dir().join(format!("watch_dog_logs_{}_{}", std::process::id(), id));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("temp dir is writable");
            FakeLogDir { root }
        }

        fn file(&self, relative: &str) -> PathBuf {
            let path = self.root.join(relative);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("temp dir is writable");
            }
            fs::write(&path, "{}").expect("temp dir is writable");
            path
        }
    }

    impl Drop for FakeLogDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn sorted_names(log_list: HashMap<u32, String>) -> Vec<String> {
        let mut names: Vec<String> = log_list.into_values().collect();
        names.sort();
        names
    }

    #[test]
    fn log_scan_lists_container_logs_in_nested_directories() {
        let dir = FakeLogDir::new();
        dir.file("cnr_2026-12-18_a.json");
        dir.file("nested/cnr_2026-12-18_b.json");
        dir.file("net_log_2026-12-18_a.json");
        dir.file("cnr_2026-12-18_c.txt");

        let names = sorted_names(scan_log_dir(&dir.root));

        assert_eq!(names, ["2026-12-18_a", "2026-12-18_b"]);
    }

    fn in_order(log_list: HashMap<u32, String>) -> Vec<String> {
        let mut entries: Vec<(u32, String)> = log_list.into_iter().collect();
        entries.sort();
        entries.into_iter().map(|(_, stamp)| stamp).collect()
    }

    #[test]
    fn stamps_are_numbered_from_the_oldest_to_the_newest() {
        let stamps = [
            "log_2026-10-25_01-30-00",
            "log_2027-01-02_09-00-00",
            "log_2024-12-29_23-59-59",
            "log_2026-10-25_00-30-00",
            "log_2026-09-30_12-00-00",
        ]
        .map(String::from)
        .to_vec();

        assert_eq!(
            in_order(number_by_time(stamps)),
            [
                "log_2024-12-29_23-59-59",
                "log_2026-09-30_12-00-00",
                "log_2026-10-25_00-30-00",
                "log_2026-10-25_01-30-00",
                "log_2027-01-02_09-00-00",
            ]
        );
    }

    /// A walk lists a directory as one block, so without sorting the recording in
    /// the middle cannot end up between the two others on any file system.
    #[test]
    fn log_scan_orders_recordings_by_time_across_directories() {
        let dir = FakeLogDir::new();
        dir.file("nested/cnr_log_2026-12-18_10-00-00.json");
        dir.file("cnr_log_2026-12-19_10-00-00.json");
        dir.file("nested/cnr_log_2026-12-20_10-00-00.json");

        assert_eq!(
            in_order(scan_log_dir(&dir.root)),
            [
                "log_2026-12-18_10-00-00",
                "log_2026-12-19_10-00-00",
                "log_2026-12-20_10-00-00",
            ]
        );
    }

    #[test]
    fn log_scan_numbers_entries_from_zero_without_gaps() {
        let dir = FakeLogDir::new();
        dir.file("cnr_a.json");
        dir.file("net_log_a.json");
        dir.file("cnr_b.json");

        let mut keys: Vec<u32> = scan_log_dir(&dir.root).into_keys().collect();
        keys.sort();

        assert_eq!(keys, [0, 1]);
    }

    #[test]
    fn log_scan_of_a_missing_directory_is_empty() {
        let dir = FakeLogDir::new();

        assert!(scan_log_dir(&dir.root.join("missing")).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn log_scan_skips_symlinked_files_and_directories() {
        let dir = FakeLogDir::new();
        let target = dir.file("cnr_2026-12-18_a.json");
        let outside = FakeLogDir::new();
        outside.file("cnr_2026-12-18_outside.json");
        std::os::unix::fs::symlink(&target, dir.root.join("cnr_2026-12-18_link.json"))
            .expect("temp dir allows symlinks");
        std::os::unix::fs::symlink(&outside.root, dir.root.join("linked_dir"))
            .expect("temp dir allows symlinks");

        let names = sorted_names(scan_log_dir(&dir.root));

        assert_eq!(names, ["2026-12-18_a"]);
    }

    #[cfg(unix)]
    #[test]
    fn log_scan_follows_a_symlinked_root_with_or_without_a_trailing_slash() {
        let dir = FakeLogDir::new();
        dir.file("cnr_2026-12-18_a.json");
        let link = FakeLogDir::new();
        let root_link = link.root.join("logs");
        std::os::unix::fs::symlink(&dir.root, &root_link).expect("temp dir allows symlinks");
        let mut with_slash = root_link.clone().into_os_string();
        with_slash.push("/");
        let with_slash = PathBuf::from(with_slash);

        assert_eq!(sorted_names(scan_log_dir(&root_link)), ["2026-12-18_a"]);
        assert_eq!(sorted_names(scan_log_dir(&with_slash)), ["2026-12-18_a"]);
    }
}

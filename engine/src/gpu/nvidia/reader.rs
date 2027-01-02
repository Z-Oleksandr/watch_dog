//! The process that reads the NVIDIA GPUs: this same program, started by the
//! engine with `ARGUMENT`. It prints one line of JSON per reading and ends when
//! nobody takes them any more.
//!
//! NVIDIA's library is loaded here and never in the engine, because
//! - loading and unloading it leaves a file handle behind every time
//!   (<https://github.com/lablup/all-smi/issues/488>), and the GPUs are only held
//!   open while somebody looks at them,
//! - a crash in it would end the engine, and a call that hangs could keep the
//!   engine from stopping.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::process::{self, ExitCode};
use std::thread;
use std::time::{Duration, Instant};

use nvml_wrapper::{Device, Nvml};
use serde::{Deserialize, Serialize};

use crate::config::{self, nvidia};

mod process_use;

pub use process_use::CardUse;

/// Makes this program the reader when it comes first on the command line.
pub const ARGUMENT: &str = "--read-nvidia";

/// What the process is called in process lists, at most 15 characters.
const PROCESS_NAME: &str = "watch-dog-gpu";

/// What the reader is started for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Task {
    /// Load the library once, without touching a GPU.
    Check,
    Loads,
    Processes,
}

impl Task {
    pub fn name(self) -> &'static str {
        match self {
            Task::Check => "check",
            Task::Loads => "loads",
            Task::Processes => "processes",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        [Task::Check, Task::Loads, Task::Processes]
            .into_iter()
            .find(|task| task.name() == name)
    }
}

/// One line of output.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Message<T> {
    Reading(T),
    /// Nothing can be read, for this reason. The last line.
    Failed(String),
}

/// Runs the reader if `args`, the whole command line, ask for it.
pub fn run_if_asked(args: impl Iterator<Item = OsString>) -> Option<ExitCode> {
    let mut args = args.skip(1);
    if args.next()? != ARGUMENT {
        return None;
    }
    let Some((task, addresses)) = parse(args) else {
        eprintln!("{ARGUMENT} is only used by watch_dog itself, to read NVIDIA GPUs.");
        return Some(ExitCode::from(2));
    };
    if let Err(e) = fs::write("/proc/self/comm", PROCESS_NAME) {
        eprintln!("The process keeps its name: {e}");
    }
    thread::spawn(end_with_the_engine);
    Some(match run(task, &addresses) {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            if let Err(e) = send(&Message::<()>::Failed(reason)) {
                eprintln!("Nobody reads the output: {e}");
            }
            ExitCode::FAILURE
        }
    })
}

/// Ends a reader that is stuck in the driver after the engine is gone, which closes
/// the input. Any other reader has ended by then, because nobody takes its next
/// line. Aborts, since a normal exit runs the library's own clean-up, which can be
/// stuck too.
fn end_with_the_engine() {
    if let Err(e) = io::copy(&mut io::stdin().lock(), &mut io::sink()) {
        eprintln!("The input cannot be read: {e}");
    }
    thread::sleep(nvidia::IDLE_LIMIT);
    process::abort();
}

fn parse(mut args: impl Iterator<Item = OsString>) -> Option<(Task, Vec<String>)> {
    let task = Task::from_name(args.next()?.to_str()?)?;
    let addresses = args
        .map(|arg| arg.into_string().ok().filter(|arg| is_pci_address(arg)))
        .collect::<Option<Vec<String>>>()?;
    (addresses.is_empty() == (task == Task::Check)).then_some((task, addresses))
}

fn is_pci_address(text: &str) -> bool {
    text.len() <= 16
        && text.contains(':')
        && text
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.')
}

fn run(task: Task, addresses: &[String]) -> Result<(), String> {
    let nvml = Nvml::init().map_err(|e| e.to_string())?;
    match task {
        Task::Check => send(&Message::Reading(())).map_err(|e| e.to_string()),
        Task::Loads => report_loads(&nvml, addresses),
        Task::Processes => process_use::report(&nvml, addresses),
    }
}

fn open<'a>(nvml: &'a Nvml, addresses: &[String]) -> Vec<Result<Device<'a>, String>> {
    addresses
        .iter()
        .map(|address| {
            nvml.device_by_pci_bus_id(address.as_str())
                .map_err(|e| e.to_string())
        })
        .collect()
}

fn report_loads(nvml: &Nvml, addresses: &[String]) -> Result<(), String> {
    let started = Instant::now();
    let devices = open(nvml, addresses);
    let opened = Instant::now();
    let opening = opened - started;
    report_every(config::STATS_INTERVAL, || {
        let loads = known_or_first_error(devices.iter().map(|device| load(device.as_ref()?)))?;
        Ok(if is_settling(opening, opened.elapsed()) {
            vec![None; loads.len()]
        } else {
            loads
        })
    })
}

/// Whether the load cannot be trusted yet, because the driver had to start a GPU.
fn is_settling(opening: Duration, since_then: Duration) -> bool {
    opening > nvidia::QUICK_OPENING && since_then < nvidia::SETTLING_TIME
}

fn load(device: &Device) -> Result<u8, String> {
    let rates = device.utilization_rates().map_err(|e| e.to_string())?;
    to_percent(rates.gpu).ok_or_else(|| format!("a load of {} %", rates.gpu))
}

fn to_percent(value: u32) -> Option<u8> {
    u8::try_from(value).ok().filter(|percent| *percent <= 100)
}

/// The readings in their places, or the first error if there is no reading.
fn known_or_first_error<T>(
    readings: impl Iterator<Item = Result<T, String>>,
) -> Result<Vec<Option<T>>, String> {
    let mut first_error = None;
    let known: Vec<Option<T>> = readings
        .map(|reading| {
            reading
                .map_err(|e| first_error.get_or_insert(e).clone())
                .ok()
        })
        .collect();
    match first_error {
        Some(e) if known.iter().all(Option::is_none) => Err(e),
        _ => Ok(known),
    }
}

/// Prints a reading per `interval` until one fails or nobody takes them.
fn report_every<T: Serialize>(
    interval: Duration,
    mut read: impl FnMut() -> Result<T, String>,
) -> Result<(), String> {
    loop {
        if send(&Message::Reading(read()?)).is_err() {
            return Ok(());
        }
        thread::sleep(interval);
    }
}

fn send<T: Serialize>(message: &Message<T>) -> io::Result<()> {
    let mut line = serde_json::to_string(message)?;
    line.push('\n');
    let mut output = io::stdout().lock();
    output.write_all(line.as_bytes())?;
    output.flush()
}

#[cfg(test)]
mod tests;

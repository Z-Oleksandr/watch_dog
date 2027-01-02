//! How busy the GPUs of this machine are.
//!
//! The GPUs are looked up once at startup and keep their positions. Reading them
//! goes through their drivers, which may hang, so callers use `background_read`.

use serde::Serialize;

#[cfg(any(target_os = "macos", test))]
mod busy_time;

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;

#[cfg(not(target_os = "macos"))]
#[path = "unsupported.rs"]
mod platform;

pub use platform::{detect, LoadReader};

/// Load per GPU in percent, 0 to 100. `None` for one that could not be read.
pub type GpuLoads = Vec<Option<f32>>;

/// One GPU as announced to the panel.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct Gpu {
    /// The model. `null` when the driver does not tell.
    pub name: Option<String>,
}

#[cfg(test)]
impl Gpu {
    pub fn named(name: &str) -> Self {
        Gpu {
            name: Some(name.to_string()),
        }
    }
}

/// Limits a load to what a GPU can do, at the one decimal that is shown.
#[cfg(any(target_os = "macos", test))]
fn to_load(percent: f64) -> f32 {
    ((percent.clamp(0.0, 100.0) * 10.0).round() / 10.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_load_has_one_decimal_and_stays_within_the_scale() {
        let loads: Vec<f32> = [41.749, 102.3, -1.0].into_iter().map(to_load).collect();
        assert_eq!(loads, vec![41.7, 100.0, 0.0]);
    }
}

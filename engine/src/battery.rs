//! Charge of the internal battery, through the operating system's own report.
//!
//! The platform handles are opened, read and dropped within one call: they
//! cannot move between threads on macOS, and a read takes about a millisecond.

use std::fmt;

use log::warn;
use serde::Serialize;
use starship_battery::units::{energy, ratio};
use starship_battery::{Battery, Manager, State};

/// The internal batteries of the machine taken as one.
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub struct BatteryStatus {
    /// Charge in percent, 0 to 100.
    pub percent: f32,
    /// Whether the machine runs on mains power. A battery that reports neither
    /// charging nor discharging counts as being on mains power.
    pub external_power: bool,
    pub charging: bool,
}

#[derive(Debug)]
pub enum BatteryError {
    Platform(starship_battery::Error),
    Missing,
    Implausible(f32),
}

impl fmt::Display for BatteryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BatteryError::Platform(e) => write!(f, "{}", e),
            BatteryError::Missing => write!(f, "no battery listed any more"),
            BatteryError::Implausible(charge) => write!(f, "implausible charge of {} %", charge),
        }
    }
}

impl From<starship_battery::Error> for BatteryError {
    fn from(e: starship_battery::Error) -> Self {
        BatteryError::Platform(e)
    }
}

/// One battery's share in the status.
struct Cell {
    percent: f32,
    capacity_wh: f32,
    state: State,
}

impl From<&Battery> for Cell {
    /// Takes the charge the system reports rather than energy over capacity,
    /// which differs from what the operating system shows.
    fn from(battery: &Battery) -> Self {
        Cell {
            percent: battery.state_of_charge().get::<ratio::percent>(),
            capacity_wh: battery.energy_full().get::<energy::watt_hour>(),
            state: battery.state(),
        }
    }
}

/// Whether the machine has an internal battery, asked once at startup.
///
/// A battery that is listed but cannot be read right now counts as present.
///
/// Performs blocking platform calls.
pub fn is_present() -> bool {
    match Manager::new().and_then(|manager| manager.batteries()) {
        Ok(batteries) => batteries.count() > 0,
        Err(e) => {
            warn!("Batteries could not be listed, reporting none: {}", e);
            false
        }
    }
}

/// Reads all internal batteries. One unreadable battery fails the read, since
/// the charge of the others alone would be wrong.
///
/// Performs blocking platform calls.
pub fn read() -> Result<BatteryStatus, BatteryError> {
    let cells = Manager::new()?
        .batteries()?
        .map(|battery| battery.map(|battery| Cell::from(&battery)))
        .collect::<Result<Vec<Cell>, _>>()?;
    combine(&cells)
}

/// Combines the batteries into one, weighted by what each can hold.
fn combine(cells: &[Cell]) -> Result<BatteryStatus, BatteryError> {
    if cells.is_empty() {
        return Err(BatteryError::Missing);
    }
    if let Some(cell) = cells
        .iter()
        .find(|cell| !(0.0..=100.0).contains(&cell.percent))
    {
        return Err(BatteryError::Implausible(cell.percent));
    }

    let has_capacities = cells
        .iter()
        .all(|cell| cell.capacity_wh.is_finite() && cell.capacity_wh > 0.0);
    let weight = |cell: &Cell| {
        if has_capacities {
            cell.capacity_wh
        } else {
            1.0
        }
    };
    let total: f32 = cells.iter().map(weight).sum();
    let charge: f32 = cells.iter().map(|cell| cell.percent * weight(cell)).sum();

    Ok(BatteryStatus {
        percent: (charge / total).clamp(0.0, 100.0),
        external_power: !cells
            .iter()
            .any(|cell| matches!(cell.state, State::Discharging | State::Empty)),
        charging: cells.iter().any(|cell| cell.state == State::Charging),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(percent: f32, capacity_wh: f32, state: State) -> Cell {
        Cell {
            percent,
            capacity_wh,
            state,
        }
    }

    fn charge_of(cells: &[Cell]) -> f32 {
        combine(cells).expect("cells are plausible").percent
    }

    fn power_of(states: &[State]) -> (bool, bool) {
        let cells: Vec<Cell> = states.iter().map(|s| cell(50.0, 50.0, *s)).collect();
        let status = combine(&cells).expect("cells are plausible");
        (status.external_power, status.charging)
    }

    #[test]
    fn a_single_battery_keeps_its_charge() {
        assert_eq!(charge_of(&[cell(80.0, 70.0, State::Full)]), 80.0);
    }

    #[test]
    fn batteries_are_weighted_by_capacity() {
        let cells = [
            cell(100.0, 30.0, State::Full),
            cell(20.0, 10.0, State::Discharging),
        ];
        assert_eq!(charge_of(&cells), 80.0);
    }

    #[test]
    fn batteries_without_a_known_capacity_count_equally() {
        for unknown in [0.0, f32::NAN] {
            let cells = [
                cell(100.0, 30.0, State::Full),
                cell(20.0, unknown, State::Full),
            ];
            assert_eq!(charge_of(&cells), 60.0);
        }
    }

    #[test]
    fn a_discharging_battery_means_no_external_power() {
        assert_eq!(power_of(&[State::Discharging]), (false, false));
        assert_eq!(power_of(&[State::Empty]), (false, false));
        assert_eq!(power_of(&[State::Full, State::Discharging]), (false, false));
    }

    #[test]
    fn a_charging_battery_means_external_power() {
        assert_eq!(power_of(&[State::Full, State::Charging]), (true, true));
    }

    #[test]
    fn a_battery_held_at_its_limit_is_on_external_power_without_charging() {
        for state in [State::Full, State::Paused, State::Unknown] {
            assert_eq!(power_of(&[state]), (true, false));
        }
    }

    #[test]
    fn no_battery_is_an_error() {
        assert!(matches!(combine(&[]), Err(BatteryError::Missing)));
    }

    #[test]
    fn an_implausible_charge_is_an_error() {
        for charge in [-1.0, 101.0, f32::NAN] {
            let cells = [
                cell(50.0, 50.0, State::Full),
                cell(charge, 50.0, State::Full),
            ];
            assert!(matches!(combine(&cells), Err(BatteryError::Implausible(_))));
        }
    }
}

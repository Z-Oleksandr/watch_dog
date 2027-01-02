use std::collections::HashSet;

use serde::Serialize;
use sysinfo::System;
use tokio::time::Instant;

use crate::battery::BatteryStatus;
use crate::helpers::is_initialized_disk;
use crate::topology::{HardwareHandles, Topology};

/// Live readings, broadcast to every connected client once per tick
/// (`data_type` 1).
///
/// `disks_used_space`, `disks_temperatures` and `temperatures` are
/// positional: entry *i* corresponds to entry *i* of `disks_space` (the first
/// two) and `temp_sensors` in the `data_type` 0 payload. The front-end indexes
/// them that way, so their order and length must track the topology for the
/// lifetime of the process.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub struct SystemStats {
    data_type: u32,
    pub cpu_usage: Vec<f32>,
    ram_total: u64,
    pub ram_used: u64,
    disks_used_space: Vec<u64>,
    /// KB since the previous reading, over `Topology::counted_interfaces`.
    pub network_received: u64,
    pub network_transmitted: u64,
    /// Milliseconds those KB were counted over, at least 1. Ticks come late on
    /// a busy machine, so the KB alone are no rate.
    network_interval_ms: u64,
    uptime: u64,
    temperatures: Vec<f32>,
    /// Drive temperature per disk in °C, positional with `disks_space`;
    /// `null` where a disk has no sensor or the read failed. Refreshed every
    /// `DISK_TEMP_INTERVAL`. Omitted when no disk has a sensor.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    disks_temperatures: Vec<Option<f32>>,
    /// The internal battery, refreshed every `BATTERY_INTERVAL`; `null` when
    /// the last read failed. Omitted on a machine without one.
    #[serde(skip_serializing_if = "Option::is_none")]
    battery: Option<Option<BatteryStatus>>,
    /// Load per GPU in percent, positional with `gpus`; `null` while there is no
    /// reading. Omitted on a machine without a GPU.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gpu_usage: Vec<Option<f32>>,
}

/// Refreshes only what the payload actually contains.
///
/// Deliberately avoids `System::refresh_all()`: that also walks every process
/// and thread on the machine collecting command lines, environments and I/O
/// counters, none of which appear in `SystemStats`.
///
/// `gpu_usage` stays empty: the caller reads it elsewhere, because that call may
/// hang.
///
/// This performs synchronous sysfs and procfs reads and must be called from a
/// blocking context, never directly on a runtime worker.
pub fn collect(
    handles: &mut HardwareHandles,
    topology: &Topology,
    temperatures: Vec<f32>,
    disks_temperatures: Vec<Option<f32>>,
    battery: Option<Option<BatteryStatus>>,
) -> SystemStats {
    handles.system.refresh_cpu_usage();
    handles.system.refresh_memory();

    let cpu_usage = handles
        .system
        .cpus()
        .iter()
        .map(|cpu| cpu.cpu_usage())
        .collect();

    let ram_total = handles.system.total_memory() / 1_000_000;
    let ram_used = handles.system.used_memory() / 1_000_000;

    // Refreshes usage of the disks enumerated at startup; the list itself is
    // intentionally not re-enumerated, so ordering stays aligned with
    // `disks_space`.
    handles.disks.refresh();
    let mut disks_used_space = Vec::with_capacity(topology.disk_names.len());
    let mut seen_this_tick = HashSet::new();

    for disk in handles.disks.list() {
        if is_initialized_disk(
            disk.name(),
            &topology.disk_names,
            disk.mount_point(),
            &mut seen_this_tick,
        ) {
            let used = disk.total_space().saturating_sub(disk.available_space());
            disks_used_space.push(used / 1_000_000);
        }
    }

    handles.networks.refresh();
    let network_interval_ms = restart_interval(&mut handles.networks_read_at);
    let (network_received, network_transmitted) = total_traffic(
        handles
            .networks
            .iter()
            .map(|(name, data)| (name.as_str(), data.received(), data.transmitted())),
        &topology.counted_interfaces,
    );

    let uptime = System::uptime();

    SystemStats {
        data_type: 1,
        cpu_usage,
        ram_total,
        ram_used,
        disks_used_space,
        network_received,
        network_transmitted,
        network_interval_ms,
        uptime,
        temperatures,
        disks_temperatures,
        battery,
        gpu_usage: Vec::new(),
    }
}

/// Milliseconds since `started`, at least 1, and sets `started` to now.
fn restart_interval(started: &mut Instant) -> u64 {
    let now = Instant::now();
    let elapsed = now.duration_since(*started);
    *started = now;
    (elapsed.as_millis() as u64).max(1)
}

/// Adds up the traffic of the `counted` interfaces.
///
/// Takes name, received and transmitted bytes of every interface; returns
/// received and transmitted KB.
fn total_traffic<'a>(
    interfaces: impl Iterator<Item = (&'a str, u64, u64)>,
    counted: &HashSet<String>,
) -> (u64, u64) {
    interfaces
        .filter(|(name, _, _)| counted.contains(*name))
        .fold((0, 0), |(received, transmitted), (_, down, up)| {
            (received + down / 1000, transmitted + up / 1000)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn only_counted_interfaces_add_to_the_traffic() {
        let interfaces = [
            ("lo", 900_000, 900_000),
            ("eth0", 5_000, 2_000),
            ("eth1", 1_000, 3_000),
        ];
        let counted = HashSet::from(["eth0".to_string(), "eth1".to_string()]);
        assert_eq!(total_traffic(interfaces.into_iter(), &counted), (6, 5));
    }

    #[tokio::test(start_paused = true)]
    async fn an_interval_reaches_from_one_reading_to_the_next() {
        let mut started = Instant::now();
        tokio::time::advance(Duration::from_millis(1096)).await;
        assert_eq!(restart_interval(&mut started), 1096);
        tokio::time::advance(Duration::from_millis(904)).await;
        assert_eq!(restart_interval(&mut started), 904);
    }

    #[tokio::test(start_paused = true)]
    async fn an_interval_is_never_zero() {
        assert_eq!(restart_interval(&mut Instant::now()), 1);
    }

    fn json_with(battery: Option<Option<BatteryStatus>>, gpu_usage: Vec<Option<f32>>) -> String {
        let stats = SystemStats {
            data_type: 1,
            cpu_usage: Vec::new(),
            ram_total: 0,
            ram_used: 0,
            disks_used_space: Vec::new(),
            network_received: 0,
            network_transmitted: 0,
            network_interval_ms: 1000,
            uptime: 0,
            temperatures: Vec::new(),
            disks_temperatures: Vec::new(),
            battery,
            gpu_usage,
        };
        serde_json::to_string(&stats).expect("stats serialize")
    }

    #[test]
    fn a_machine_without_a_battery_sends_no_battery_field() {
        assert!(!json_with(None, Vec::new()).contains("battery"));
    }

    #[test]
    fn a_failed_battery_read_is_sent_as_null() {
        assert!(json_with(Some(None), Vec::new()).ends_with(r#""battery":null}"#));
    }

    #[test]
    fn a_machine_without_a_gpu_sends_no_gpu_field() {
        assert!(!json_with(None, Vec::new()).contains("gpu"));
    }

    #[test]
    fn a_gpu_without_a_reading_is_sent_as_null_in_its_place() {
        assert!(json_with(None, vec![None, Some(41.7)]).ends_with(r#""gpu_usage":[null,41.7]}"#));
    }

    #[test]
    fn a_battery_reading_is_sent_with_its_power_source() {
        let status = BatteryStatus {
            percent: 80.0,
            external_power: true,
            charging: false,
        };
        assert!(json_with(Some(Some(status)), Vec::new())
            .ends_with(r#""battery":{"percent":80.0,"external_power":true,"charging":false}}"#));
    }
}

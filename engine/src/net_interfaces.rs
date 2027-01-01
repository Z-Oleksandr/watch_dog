//! Which network interfaces the network totals are made of.

use std::collections::HashSet;
use std::path::Path;

/// Where Linux describes its network interfaces, one directory for each.
const LINUX_CLASS_NET: &str = "/sys/class/net";

/// Names of the interfaces whose traffic is added up, chosen once at startup.
///
/// Traffic that passes through a bridge, a VPN tunnel, a bond or a VLAN shows
/// up on that virtual interface and again on the hardware that carries it, so
/// only the hardware is counted. Loopback is always left out: local traffic
/// between two processes, such as the engine's own stream to the front panel,
/// never leaves the machine.
///
/// Where no hardware interface is found, as in a container, every interface
/// but loopback counts. Windows offers no way here to tell them apart, so there
/// all of them count as well.
pub fn counted_interfaces<'a>(names: impl IntoIterator<Item = &'a String>) -> HashSet<String> {
    if cfg!(target_os = "linux") {
        let class_net = Path::new(LINUX_CLASS_NET);
        select(names, |name| {
            is_linux_hardware(name, class_net, Path::exists)
        })
    } else if cfg!(target_os = "macos") {
        select(names, is_macos_hardware)
    } else {
        select(names, |_| true)
    }
}

/// The hardware interfaces among `names`, or all but loopback if there are none.
fn select<'a>(
    names: impl IntoIterator<Item = &'a String>,
    is_hardware: impl Fn(&str) -> bool,
) -> HashSet<String> {
    let external: HashSet<String> = names
        .into_iter()
        .filter(|name| !is_loopback(name))
        .cloned()
        .collect();
    let hardware: HashSet<String> = external
        .iter()
        .filter(|name| is_hardware(name))
        .cloned()
        .collect();
    if hardware.is_empty() {
        external
    } else {
        hardware
    }
}

/// Whether the kernel links the interface to a device, which it does for
/// network cards but not for bridges, bonds, tunnels and VLANs. A card that
/// serves as a faster path for another card (as on some cloud machines) is
/// left out, because the other card, its `master`, reports the same traffic.
fn is_linux_hardware(name: &str, class_net: &Path, exists: impl Fn(&Path) -> bool) -> bool {
    let interface = class_net.join(name);
    exists(&interface.join("device")) && !exists(&interface.join("master").join("device"))
}

/// Wired, wireless and tethered connections are all named `en<number>`.
fn is_macos_hardware(name: &str) -> bool {
    has_numbered_prefix(name, "en")
}

/// `lo` on Linux, `lo0` and further numbers on macOS and the BSDs.
fn is_loopback(name: &str) -> bool {
    name == "lo" || has_numbered_prefix(name, "lo")
}

/// Whether `name` is `prefix` followed by nothing but a number.
fn has_numbered_prefix(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix).is_some_and(|number| {
        !number.is_empty() && number.chars().all(|digit| digit.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    fn set(list: &[&str]) -> HashSet<String> {
        names(list).into_iter().collect()
    }

    /// The Linux choice among `interfaces` when only `paths` exist below the
    /// class directory.
    fn linux_choice(interfaces: &[&str], paths: &[&str]) -> HashSet<String> {
        let class_net = Path::new("net");
        let existing: HashSet<_> = paths.iter().map(|path| class_net.join(path)).collect();
        select(&names(interfaces), |name| {
            is_linux_hardware(name, class_net, |path| existing.contains(path))
        })
    }

    fn macos_choice(interfaces: &[&str]) -> HashSet<String> {
        select(&names(interfaces), is_macos_hardware)
    }

    #[test]
    fn loopback_is_never_counted() {
        assert_eq!(counted_interfaces(&names(&["lo", "lo0", "lo1"])), set(&[]));
    }

    #[test]
    fn only_exact_loopback_names_are_loopback() {
        for name in ["lowpan0", "eth0", "l", "lo0a", ""] {
            assert!(!is_loopback(name), "{name}");
        }
    }

    #[test]
    fn linux_counts_a_card_but_not_the_bridges_and_tunnels_above_it() {
        let chosen = linux_choice(
            &["lo", "eth0", "docker0", "veth1a2b", "wg0", "eth0.100"],
            &["eth0/device"],
        );
        assert_eq!(chosen, set(&["eth0"]));
    }

    #[test]
    fn linux_counts_every_card_of_a_bond_once() {
        let chosen = linux_choice(
            &["eth0", "eth1", "bond0"],
            &["eth0/device", "eth0/master", "eth1/device", "eth1/master"],
        );
        assert_eq!(chosen, set(&["eth0", "eth1"]));
    }

    #[test]
    fn linux_counts_a_bridged_card() {
        let chosen = linux_choice(&["eth0", "br0"], &["eth0/device", "eth0/master"]);
        assert_eq!(chosen, set(&["eth0"]));
    }

    #[test]
    fn linux_leaves_out_a_card_whose_master_is_a_card() {
        let chosen = linux_choice(
            &["eth0", "enP1s1"],
            &[
                "eth0/device",
                "enP1s1/device",
                "enP1s1/master",
                "enP1s1/master/device",
            ],
        );
        assert_eq!(chosen, set(&["eth0"]));
    }

    #[test]
    fn linux_counts_everything_but_loopback_without_a_card() {
        let chosen = linux_choice(&["lo", "eth0", "tun0"], &[]);
        assert_eq!(chosen, set(&["eth0", "tun0"]));
    }

    #[test]
    fn macos_counts_only_numbered_en_interfaces() {
        let chosen = macos_choice(&["lo0", "en0", "en11", "bridge100", "utun3", "awdl0", "enc0"]);
        assert_eq!(chosen, set(&["en0", "en11"]));
    }

    #[test]
    fn macos_counts_everything_but_loopback_without_an_en_interface() {
        assert_eq!(macos_choice(&["lo0", "utun3"]), set(&["utun3"]));
    }
}

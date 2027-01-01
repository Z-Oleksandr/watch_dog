//! Which network interfaces the network totals are made of.

use std::collections::HashSet;

/// Names of the interfaces whose traffic is added up, chosen once at startup.
///
/// Loopback is always left out: local traffic between two processes, such as
/// the engine's own stream to the front panel, never leaves the machine.
pub fn counted_interfaces<'a>(names: impl IntoIterator<Item = &'a String>) -> HashSet<String> {
    names
        .into_iter()
        .filter(|name| !is_loopback(name))
        .cloned()
        .collect()
}

/// `lo` on Linux, `lo0` and further numbers on macOS and the BSDs.
fn is_loopback(name: &str) -> bool {
    has_numbered_prefix(name, "lo") || name == "lo"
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
}

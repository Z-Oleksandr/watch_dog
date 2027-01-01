//! Decides which web pages may open a WebSocket. Browsers let any page connect
//! to any address, so without this check every website opened on the machine
//! or its network could read the engine's data.

use std::net::SocketAddr;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use log::{debug, info, warn};
use tokio_tungstenite::tungstenite::http::header::{HeaderMap, HeaderName, HOST, ORIGIN};
use tokio_tungstenite::tungstenite::http::uri::Authority;

use crate::config;

/// A host in lower case and the port it is reached on.
#[derive(Debug, PartialEq, Eq)]
struct Endpoint {
    host: String,
    port: u16,
}

impl Endpoint {
    /// Parses `host` or `host:port`. Anything else, such as a user name or an
    /// empty host, yields `None`.
    fn parse(text: &str, default_port: u16) -> Option<Self> {
        let authority: Authority = text.parse().ok()?;
        let host = authority.host();
        if host.is_empty() {
            return None;
        }
        let port = match text.strip_prefix(host)? {
            "" => default_port,
            suffix => suffix.strip_prefix(':')?.parse().ok()?,
        };
        Some(Self {
            host: host.to_ascii_lowercase(),
            port,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scheme {
    Http,
    Https,
}

impl Scheme {
    fn parse(text: &str) -> Option<Self> {
        if text.eq_ignore_ascii_case("http") {
            Some(Self::Http)
        } else if text.eq_ignore_ascii_case("https") {
            Some(Self::Https)
        } else {
            None
        }
    }

    fn default_port(self) -> u16 {
        match self {
            Self::Http => 80,
            Self::Https => 443,
        }
    }
}

/// The origin of a web page: `http(s)://host[:port]`, without a path.
#[derive(Debug, PartialEq, Eq)]
struct Origin {
    scheme: Scheme,
    endpoint: Endpoint,
}

impl Origin {
    fn parse(text: &str) -> Option<Self> {
        let (scheme, authority) = text.split_once("://")?;
        let scheme = Scheme::parse(scheme)?;
        let endpoint = Endpoint::parse(authority, scheme.default_port())?;
        Some(Self { scheme, endpoint })
    }
}

/// Limits the warnings about refused pages, which a hostile page could
/// otherwise trigger as fast as it can reconnect.
#[derive(Default)]
struct RefusalLog {
    last_warning: Option<Instant>,
    left_out: u64,
}

impl RefusalLog {
    /// Records a refusal. Returns how many refusals went without a warning
    /// since the last one when a new warning is due, `None` otherwise.
    fn record(&mut self, now: Instant) -> Option<u64> {
        let is_due = self
            .last_warning
            .is_none_or(|last| now.saturating_duration_since(last) >= config::REFUSAL_LOG_INTERVAL);
        if !is_due {
            self.left_out = self.left_out.saturating_add(1);
            return None;
        }
        self.last_warning = Some(now);
        Some(std::mem::take(&mut self.left_out))
    }
}

/// Accepts watch_dog's own page, the origins the operator listed, and clients
/// that are not browsers.
pub struct OriginPolicy {
    allowed: Vec<Origin>,
    refusals: Mutex<RefusalLog>,
}

impl OriginPolicy {
    /// Builds the policy from a comma-separated list of extra origins. Invalid
    /// entries are skipped with a warning.
    pub fn new(allowed_origins: &str) -> Self {
        let entries = allowed_origins
            .split(',')
            .map(str::trim)
            .filter(|entry| !entry.is_empty());

        let mut allowed = Vec::new();
        for entry in entries {
            match Origin::parse(entry.strip_suffix('/').unwrap_or(entry)) {
                Some(origin) => {
                    info!("Also accepting browser connections from {}", entry);
                    allowed.push(origin);
                }
                None => warn!(
                    "Ignoring {:?} in WATCH_DOG_ALLOWED_ORIGINS, expected http(s)://host[:port]",
                    entry
                ),
            }
        }

        Self {
            allowed,
            refusals: Mutex::new(RefusalLog::default()),
        }
    }

    /// Whether a handshake with these headers may proceed. Browsers always
    /// send an `Origin` that a page cannot change; on watch_dog's own page it
    /// names the same host and port as the `Host` header.
    pub fn admits(&self, headers: &HeaderMap) -> bool {
        if !headers.contains_key(ORIGIN) {
            return true;
        }
        let Some(origin) = single_value(headers, ORIGIN).and_then(Origin::parse) else {
            return false;
        };
        if self.allowed.contains(&origin) {
            return true;
        }
        single_value(headers, HOST)
            .and_then(|host| Endpoint::parse(host, origin.scheme.default_port()))
            .is_some_and(|host| host == origin.endpoint)
    }

    /// Logs a refused handshake, as a warning at most once per
    /// `REFUSAL_LOG_INTERVAL`.
    pub fn log_refusal(&self, headers: &HeaderMap, addr: SocketAddr) {
        let origin = loggable(headers, ORIGIN);
        let host = loggable(headers, HOST);
        debug!("Refused {}: origin {:?}, host {:?}", addr, origin, host);

        let due = self
            .refusals
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .record(Instant::now());
        if let Some(left_out) = due {
            warn!(
                "Refused a browser connection from {}: the page's origin {:?} does not match the host {:?}. \
                 If this is your own panel, see WATCH_DOG_ALLOWED_ORIGINS in the README \
                 ({} more refused since the last warning)",
                addr, origin, host, left_out
            );
        }
    }
}

/// The value of a header that must appear exactly once.
fn single_value(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    match values.next() {
        Some(_) => None,
        None => value.to_str().ok(),
    }
}

/// A header's first value, shortened for the log. Empty when it is missing.
fn loggable(headers: &HeaderMap, name: HeaderName) -> String {
    headers
        .get(name)
        .map(|value| {
            String::from_utf8_lossy(value.as_bytes())
                .chars()
                .take(config::MAX_LOGGED_HEADER_CHARS)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio_tungstenite::tungstenite::http::HeaderValue;

    use super::*;

    fn headers(origins: &[&str], hosts: &[&str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, values) in [(ORIGIN, origins), (HOST, hosts)] {
            for value in values {
                let value = HeaderValue::from_str(value).expect("the test value is a valid header");
                headers.append(name.clone(), value);
            }
        }
        headers
    }

    fn admits(allowed: &str, origin: &str, host: &str) -> bool {
        OriginPolicy::new(allowed).admits(&headers(&[origin], &[host]))
    }

    #[test]
    fn accepts_the_own_page_on_every_address() {
        for (origin, host) in [
            ("http://localhost:9000", "localhost:9000"),
            ("http://127.0.0.1:9000", "127.0.0.1:9000"),
            ("http://192.168.1.20:9000", "192.168.1.20:9000"),
            ("http://[::1]:9000", "[::1]:9000"),
            ("http://server.local:9000", "server.local:9000"),
            ("http://SERVER.local:9000", "server.LOCAL:9000"),
            ("http://localhost:5000", "localhost:5000"),
        ] {
            assert!(admits("", origin, host), "{origin} on {host}");
        }
    }

    #[test]
    fn fills_in_the_default_port_of_the_page_scheme() {
        for (origin, host) in [
            ("http://nas", "nas"),
            ("http://nas", "nas:80"),
            ("https://panel.example", "panel.example"),
            ("https://panel.example", "panel.example:443"),
            ("https://panel.example:443", "panel.example"),
        ] {
            assert!(admits("", origin, host), "{origin} on {host}");
        }
        assert!(!admits("", "https://panel.example", "panel.example:80"));
        assert!(!admits("", "https://panel.example:8443", "panel.example"));
    }

    #[test]
    fn accepts_clients_without_an_origin() {
        let policy = OriginPolicy::new("");
        assert!(policy.admits(&headers(&[], &["127.0.0.1:8999"])));
        assert!(policy.admits(&headers(&[], &[])));
    }

    #[test]
    fn refuses_foreign_pages() {
        for (origin, host) in [
            ("http://evil.example", "127.0.0.1:9000"),
            ("http://evil.example:9000", "127.0.0.1:9000"),
            ("http://localhost:3000", "localhost:9000"),
            ("http://127.0.0.1:9000", "localhost:9000"),
            ("http://a.example:9000.evil.example", "a.example:9000"),
            ("http://localhost:9000@evil.example", "localhost:9000"),
            ("http://localhost:9000.evil.example", "localhost:9000"),
        ] {
            assert!(!admits("", origin, host), "{origin} on {host}");
        }
    }

    #[test]
    fn refuses_origins_that_are_not_a_web_page() {
        for origin in [
            "",
            "null",
            "file://",
            "localhost:9000",
            "ftp://localhost:9000",
            "chrome-extension://localhost:9000",
            "http://",
            "http://localhost:9000/",
            "http://localhost:9000/path",
            "http://user@localhost:9000",
            "http://localhost:9000, http://evil.example",
        ] {
            assert!(!admits("", origin, "localhost:9000"), "{origin:?}");
        }
    }

    #[test]
    fn refuses_bad_ports_and_empty_hosts() {
        for (origin, host) in [
            ("http://localhost:99999", "localhost:99999"),
            ("http://localhost:", "localhost:"),
            ("http://localhost:x", "localhost:x"),
            ("http://:9000", ":9000"),
            ("http://localhost", "localhost:99999"),
            ("http://localhost:9000", ""),
        ] {
            assert!(!admits("", origin, host), "{origin} on {host}");
        }
    }

    #[test]
    fn refuses_repeated_and_missing_headers() {
        let policy = OriginPolicy::new("");
        let own = "http://localhost:9000";
        let host = "localhost:9000";
        assert!(!policy.admits(&headers(&[own, own], &[host])));
        assert!(!policy.admits(&headers(&[own], &[host, host])));
        assert!(!policy.admits(&headers(&[own], &[])));
    }

    #[test]
    fn accepts_listed_origins_on_any_host() {
        let allowed = " https://panel.example/ ,http://localhost:8080,, https://other.example:443";
        let host = "127.0.0.1:9000";
        for origin in [
            "https://panel.example",
            "https://PANEL.example:443",
            "http://localhost:8080",
            "https://other.example",
        ] {
            assert!(admits(allowed, origin, host), "{origin}");
        }
        for origin in [
            "http://panel.example",
            "http://panel.example:443",
            "https://panel.example:8443",
            "https://sub.panel.example",
            "http://localhost:8081",
        ] {
            assert!(!admits(allowed, origin, host), "{origin}");
        }
    }

    #[test]
    fn skips_invalid_entries_in_the_list() {
        let allowed = "*,null,panel.example,https://panel.example/path,https://valid.example";
        let policy = OriginPolicy::new(allowed);
        assert_eq!(
            policy.allowed,
            [Origin::parse("https://valid.example").expect("the origin is valid")]
        );
    }

    #[test]
    fn warns_about_refusals_once_per_interval_and_counts_the_rest() {
        let mut log = RefusalLog::default();
        let start = Instant::now();
        let just_before = start + config::REFUSAL_LOG_INTERVAL - Duration::from_millis(1);
        let after = start + config::REFUSAL_LOG_INTERVAL;
        assert_eq!(log.record(start), Some(0));
        assert_eq!(log.record(start), None);
        assert_eq!(log.record(just_before), None);
        assert_eq!(log.record(after), Some(2));
        assert_eq!(log.record(after), None);
    }

    #[test]
    fn shortens_logged_headers() {
        let long = "x".repeat(config::MAX_LOGGED_HEADER_CHARS + 1);
        let headers = headers(&[&long], &[]);
        assert_eq!(
            loggable(&headers, ORIGIN).len(),
            config::MAX_LOGGED_HEADER_CHARS
        );
        assert_eq!(loggable(&headers, HOST), "");
    }
}

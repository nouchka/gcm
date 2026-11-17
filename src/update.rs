//! Update check, as in the original GCM: fetch the latest version number from
//! the project site and say so when it is newer than this version.
//!
//! The only data sent is a plain HTTP request; no user data is included.

use std::io::Read;
use std::time::Duration;

/// The original project publishes its current version here (first line).
pub const CHECK_URL: &str = "https://kuthulu.com/gcm/_current.html";
/// Page offered to the user when a newer version exists.
pub const DOWNLOAD_PAGE: &str = "https://kuthulu.com/gcm/?module=download";
/// The response is read up to this many bytes; a version number is far shorter.
const MAX_RESPONSE: u64 = 256;
const TIMEOUT: Duration = Duration::from_secs(5);

/// Numeric components of a version such as "1.2.1" or "2.0.0-dev" (the part
/// after '-' is ignored). None when it does not start with a number.
pub fn parse_version(text: &str) -> Option<Vec<u64>> {
    let core = text.trim().split('-').next()?;
    let parts: Option<Vec<u64>> = core.split('.').map(|p| p.parse().ok()).collect();
    parts.filter(|p| !p.is_empty())
}

/// True when `latest` is a higher version than `current`. Unknown formats are never newer.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => {
            // Compare component by component, padding with zeros: "1.2" == "1.2.0".
            let len = l.len().max(c.len());
            let pad = |v: &Vec<u64>| (0..len).map(|i| v.get(i).copied().unwrap_or(0)).collect::<Vec<_>>();
            pad(&l) > pad(&c)
        }
        _ => false,
    }
}

/// The version announced by a response body, if it is newer than `current`.
pub fn newer_version_in(body: &str, current: &str) -> Option<String> {
    let first = body.lines().next()?.trim();
    if parse_version(first).is_some() && is_newer(first, current) {
        Some(first.to_owned())
    } else {
        None
    }
}

/// Fetches the site and returns the newer version, if any. Blocking: call it
/// from a background thread.
pub fn check(current: &str) -> Result<Option<String>, String> {
    let agent = ureq::AgentBuilder::new().timeout(TIMEOUT).build();
    let response = agent.get(CHECK_URL).call().map_err(|e| e.to_string())?;
    let mut body = String::new();
    response
        .into_reader()
        .take(MAX_RESPONSE)
        .read_to_string(&mut body)
        .map_err(|e| e.to_string())?;
    Ok(newer_version_in(&body, current))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_and_prerelease_versions() {
        assert_eq!(parse_version("1.2.1"), Some(vec![1, 2, 1]));
        assert_eq!(parse_version(" 2.0.0-dev \n"), Some(vec![2, 0, 0]));
        assert_eq!(parse_version("latest"), None);
        assert_eq!(parse_version(""), None);
        assert_eq!(parse_version("1..2"), None);
    }

    #[test]
    fn compares_numerically_not_as_text() {
        assert!(is_newer("1.10.0", "1.9.0"));
        assert!(is_newer("1.2.2", "1.2.1"));
        assert!(!is_newer("1.2.1", "1.2.1"));
        assert!(!is_newer("1.2.0", "1.2.1"));
        assert!(is_newer("1.3", "1.2.9"));
        assert!(!is_newer("1.2", "1.2.0"), "same version with padding is not newer");
        assert!(!is_newer("garbage", "1.0.0"));
    }

    #[test]
    fn reads_the_first_line_of_the_response() {
        assert_eq!(newer_version_in("1.2.2\n", "1.2.1"), Some("1.2.2".into()));
        assert_eq!(newer_version_in("1.2.1\n", "1.2.1"), None);
        assert_eq!(newer_version_in("1.9.0\nignored 9.9.9", "1.2.1"), Some("1.9.0".into()));
        assert_eq!(newer_version_in("", "1.2.1"), None);
        assert_eq!(newer_version_in("<html>", "1.2.1"), None);
    }

    #[test]
    fn this_build_is_not_offered_the_python_release() {
        // The site publishes the Python release (1.2.1); this Rust build reports 2.0.0-dev.
        assert_eq!(newer_version_in("1.2.1\n", "2.0.0-dev"), None);
    }
}

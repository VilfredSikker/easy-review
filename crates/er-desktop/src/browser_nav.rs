use std::fmt;

use url::{Host, Url};

pub const BLANK_ADDRESS: &str = "about:blank";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressError {
    UnsupportedScheme(String),
    Invalid(String),
}

impl fmt::Display for AddressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedScheme(scheme) => {
                write!(f, "the review browser opens http and https, not {scheme}:")
            }
            Self::Invalid(input) => write!(f, "{input} is not a web address"),
        }
    }
}

impl std::error::Error for AddressError {}

pub fn normalize_address(input: &str) -> Result<Url, AddressError> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(BLANK_ADDRESS) {
        return Url::parse(BLANK_ADDRESS).map_err(|_| AddressError::Invalid(trimmed.to_string()));
    }
    match scheme_of(trimmed) {
        Some(scheme) => with_scheme(trimmed, &scheme),
        None => bare_host(trimmed),
    }
}

pub fn same_navigation_target(a: &Url, b: &Url) -> bool {
    a.scheme().eq_ignore_ascii_case(b.scheme())
        && same_host(a.host_str(), b.host_str())
        && a.port_or_known_default() == b.port_or_known_default()
        && a.path() == b.path()
        && a.query() == b.query()
        && a.fragment() == b.fragment()
}

fn same_host(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        (None, None) => true,
        _ => false,
    }
}

fn scheme_of(input: &str) -> Option<String> {
    let (head, rest) = input.split_once(':')?;
    let mut chars = head.chars();
    let starts_alpha = chars.next().is_some_and(|c| c.is_ascii_alphabetic());
    let scheme_chars = chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    if !starts_alpha || !scheme_chars {
        return None;
    }
    if rest.starts_with("//") {
        return Some(head.to_ascii_lowercase());
    }
    let port = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let is_port = !port.is_empty() && port.chars().all(|c| c.is_ascii_digit());
    (!is_port).then(|| head.to_ascii_lowercase())
}

fn with_scheme(input: &str, scheme: &str) -> Result<Url, AddressError> {
    if scheme != "http" && scheme != "https" {
        return Err(AddressError::UnsupportedScheme(scheme.to_string()));
    }
    Url::parse(input).map_err(|_| AddressError::Invalid(input.to_string()))
}

fn bare_host(input: &str) -> Result<Url, AddressError> {
    let invalid = || AddressError::Invalid(input.to_string());
    if input.chars().any(char::is_whitespace) {
        return Err(invalid());
    }
    let local = Url::parse(&format!("http://{input}")).map_err(|_| invalid())?;
    if local.host().is_some_and(is_local_host) {
        return Ok(local);
    }
    Url::parse(&format!("https://{input}")).map_err(|_| invalid())
}

fn is_local_host(host: Host<&str>) -> bool {
    match host {
        Host::Domain(domain) => {
            let domain = domain.to_ascii_lowercase();
            domain == "localhost" || domain.ends_with(".localhost")
        }
        Host::Ipv4(ip) => ip.is_loopback(),
        Host::Ipv6(ip) => ip.is_loopback(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn normalized(input: &str) -> Result<String, AddressError> {
        normalize_address(input).map(String::from)
    }

    fn same(a: &str, b: &str) -> bool {
        match (normalize_address(a), normalize_address(b)) {
            (Ok(a), Ok(b)) => same_navigation_target(&a, &b),
            other => panic!("{a} / {b}: {other:?}"),
        }
    }

    #[test]
    fn browser_nav_address_table() {
        let table: [(&str, Result<&str, AddressError>); 15] = [
            ("localhost:3000/a?b#c", Ok("http://localhost:3000/a?b#c")),
            ("app.localhost", Ok("http://app.localhost/")),
            ("[::1]:8080", Ok("http://[::1]:8080/")),
            ("127.0.0.1:5173/x", Ok("http://127.0.0.1:5173/x")),
            ("127.4.5.6", Ok("http://127.4.5.6/")),
            ("example.com", Ok("https://example.com/")),
            ("example.com:8443/p", Ok("https://example.com:8443/p")),
            ("http://example.com", Ok("http://example.com/")),
            ("HTTPS://Example.com/A", Ok("https://example.com/A")),
            (
                "ftp://x",
                Err(AddressError::UnsupportedScheme("ftp".to_string())),
            ),
            (
                "javascript:alert(1)",
                Err(AddressError::UnsupportedScheme("javascript".to_string())),
            ),
            (
                "file:///etc/passwd",
                Err(AddressError::UnsupportedScheme("file".to_string())),
            ),
            ("", Ok("about:blank")),
            ("  about:blank ", Ok("about:blank")),
            (
                "how do I center a div",
                Err(AddressError::Invalid("how do I center a div".to_string())),
            ),
        ];
        for (input, expected) in table {
            assert_eq!(normalized(input), expected.map(str::to_string), "{input:?}");
        }
    }

    #[test]
    fn browser_nav_equality_table() {
        let table = [
            ("localhost:5173/x", "localhost:3000/x", false),
            ("localhost:5173/x#x", "localhost:5173/x#y", false),
            ("LOCALHOST:80", "localhost", true),
            ("https://example.com:443/a", "example.com/a", true),
            ("http://localhost:5173", "http://localhost:5173/", true),
            ("localhost:5173/foo", "localhost:5173/foo?x=1", false),
            ("http://example.com/a", "https://example.com/a", false),
            ("localhost:5173/A", "localhost:5173/a", false),
            ("localhost:5173/a#x", "localhost:5173/a#x", true),
        ];
        for (a, b, expected) in table {
            assert_eq!(same(a, b), expected, "{a} vs {b}");
        }
    }
}

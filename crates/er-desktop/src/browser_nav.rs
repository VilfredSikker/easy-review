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
            Self::Invalid(input) => write!(f, "\"{input}\" is not a web address"),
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
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let is_port = authority.chars().all(|c| c.is_ascii_digit());
    let has_user = authority.contains('@');
    (!is_port && !has_user).then(|| head.to_ascii_lowercase())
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
            let domain = domain.trim_end_matches('.').to_ascii_lowercase();
            domain == "localhost" || domain.ends_with(".localhost") || domain.ends_with(".local")
        }
        Host::Ipv4(ip) => {
            ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified()
        }
        Host::Ipv6(ip) => {
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_unicast_link_local()
                || ip.is_unique_local()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavEvent {
    Requested { url: String },
    Committed { url: String },
    Finished { url: String },
    Url { url: Option<String> },
    Title { title: Option<String> },
    Loading { loading: bool },
    CanGoBack { can: bool },
    CanGoForward { can: bool },
    Stopped,
    OpenedExternally { url: String },
}

pub const LOAD_FAILED: &str = "The page did not load.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavFailure {
    pub url: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Provisional,
    Committed,
    Stopping,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NavState {
    pub generation: u64,
    pub navigation: u64,
    pub document: u64,
    pub requested_url: Option<String>,
    pub committed_url: Option<String>,
    pub title: Option<String>,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub failure: Option<NavFailure>,
    pub opened_externally: Option<String>,
    pub popups_opened: u64,
    phase: Phase,
}

impl NavState {
    pub fn address(&self) -> Option<&str> {
        self.committed_url
            .as_deref()
            .or(self.requested_url.as_deref())
    }

    pub fn apply(&mut self, generation: u64, event: NavEvent) -> bool {
        if generation < self.generation {
            return false;
        }
        let before = self.clone();
        if generation > self.generation {
            *self = Self {
                generation,
                ..Self::default()
            };
        }
        match event {
            NavEvent::Requested { url } => self.begin(Some(url)),
            NavEvent::Committed { url } => self.commit(url),
            NavEvent::Finished { url } => self.finish(url),
            NavEvent::Url { url: Some(url) } => self.moved(url),
            NavEvent::Url { url: None } => {}
            NavEvent::Title { title } => self.title = title,
            NavEvent::Loading { loading: true } => self.started(),
            NavEvent::Loading { loading: false } => self.settled(),
            NavEvent::CanGoBack { can } => self.can_go_back = can,
            NavEvent::CanGoForward { can } => self.can_go_forward = can,
            NavEvent::Stopped => self.stop(),
            NavEvent::OpenedExternally { url } => {
                self.opened_externally = Some(url);
                self.popups_opened += 1;
            }
        }
        *self != before
    }

    fn begin(&mut self, url: Option<String>) {
        self.navigation += 1;
        self.requested_url = url;
        self.loading = true;
        self.failure = None;
        self.opened_externally = None;
        self.phase = Phase::Provisional;
    }

    fn started(&mut self) {
        match self.phase {
            Phase::Idle | Phase::Stopping => self.begin(None),
            Phase::Provisional | Phase::Committed => self.loading = true,
        }
    }

    fn commit(&mut self, url: String) {
        if self.phase != Phase::Provisional {
            self.begin(None);
        }
        self.document += 1;
        self.committed_url = Some(url);
        self.title = None;
        self.requested_url = None;
        self.failure = None;
        self.loading = true;
        self.phase = Phase::Committed;
    }

    fn moved(&mut self, url: String) {
        match self.phase {
            Phase::Provisional => {
                if self.committed_url.as_deref() != Some(url.as_str()) {
                    self.requested_url = Some(url);
                }
            }
            Phase::Idle | Phase::Committed => self.committed_url = Some(url),
            Phase::Stopping => {}
        }
    }

    fn finish(&mut self, url: String) {
        match self.phase {
            Phase::Provisional => {
                if self.requested(&url) {
                    self.fail();
                }
            }
            Phase::Committed => {
                self.committed_url = Some(url);
                self.idle();
            }
            Phase::Stopping => self.idle(),
            Phase::Idle => {}
        }
    }

    fn settled(&mut self) {
        match self.phase {
            Phase::Provisional if self.requested_url.is_some() => self.fail(),
            Phase::Provisional | Phase::Committed | Phase::Stopping | Phase::Idle => self.idle(),
        }
    }

    fn stop(&mut self) {
        let provisional = self.phase == Phase::Provisional;
        self.idle();
        if provisional {
            self.phase = Phase::Stopping;
        }
    }

    fn requested(&self, url: &str) -> bool {
        let (Some(requested), Ok(url)) = (self.requested_url.as_deref(), Url::parse(url)) else {
            return false;
        };
        Url::parse(requested).is_ok_and(|requested| same_navigation_target(&requested, &url))
    }

    fn fail(&mut self) {
        let url = self.requested_url.take().unwrap_or_default();
        self.idle();
        self.failure = Some(NavFailure {
            url,
            message: LOAD_FAILED.to_string(),
        });
    }

    fn idle(&mut self) {
        self.loading = false;
        self.requested_url = None;
        self.phase = Phase::Idle;
    }
}

pub fn observed_event(key: &str, value: &serde_json::Value) -> Option<NavEvent> {
    let text = || value.as_str().map(str::to_string);
    match key {
        "URL" => Some(NavEvent::Url { url: text() }),
        "title" => Some(NavEvent::Title { title: text() }),
        "loading" => value.as_bool().map(|loading| NavEvent::Loading { loading }),
        "canGoBack" => value.as_bool().map(|can| NavEvent::CanGoBack { can }),
        "canGoForward" => value.as_bool().map(|can| NavEvent::CanGoForward { can }),
        _ => None,
    }
}

pub const POPUP_SPACING: std::time::Duration = std::time::Duration::from_secs(1);

pub fn popup_opens(url: &Url, last: Option<std::time::Instant>, now: std::time::Instant) -> bool {
    matches!(url.scheme(), "http" | "https")
        && last.is_none_or(|last| now.saturating_duration_since(last) >= POPUP_SPACING)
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
        let table: [(&str, Result<&str, AddressError>); 30] = [
            ("localhost:3000/a?b#c", Ok("http://localhost:3000/a?b#c")),
            ("app.localhost", Ok("http://app.localhost/")),
            ("[::1]:8080", Ok("http://[::1]:8080/")),
            ("127.0.0.1:5173/x", Ok("http://127.0.0.1:5173/x")),
            ("127.4.5.6", Ok("http://127.4.5.6/")),
            ("example.com", Ok("https://example.com/")),
            ("0.0.0.0:3000", Ok("http://0.0.0.0:3000/")),
            ("192.168.1.20:5173/x", Ok("http://192.168.1.20:5173/x")),
            ("10.0.0.5", Ok("http://10.0.0.5/")),
            ("172.16.0.1:8080", Ok("http://172.16.0.1:8080/")),
            ("172.32.0.1", Ok("https://172.32.0.1/")),
            ("169.254.1.1", Ok("http://169.254.1.1/")),
            ("[fe80::1]:3000", Ok("http://[fe80::1]:3000/")),
            ("[fd00::1]", Ok("http://[fd00::1]/")),
            ("[::]:3000", Ok("http://[::]:3000/")),
            ("mybox.local:8000", Ok("http://mybox.local:8000/")),
            ("localhost.:3000", Ok("http://localhost.:3000/")),
            ("localhost:", Ok("http://localhost/")),
            (
                "user:pw@localhost:3000",
                Ok("http://user:pw@localhost:3000/"),
            ),
            ("user:pw@example.com", Ok("https://user:pw@example.com/")),
            ("bücher.example", Ok("https://xn--bcher-kva.example/")),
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

    fn drive(state: &mut NavState, generation: u64, events: Vec<NavEvent>) {
        for event in events {
            state.apply(generation, event);
        }
    }

    fn requested(url: &str) -> NavEvent {
        NavEvent::Requested { url: url.into() }
    }

    fn url(url: &str) -> NavEvent {
        NavEvent::Url {
            url: Some(url.into()),
        }
    }

    fn committed(url: &str) -> NavEvent {
        NavEvent::Committed { url: url.into() }
    }

    fn finished(url: &str) -> NavEvent {
        NavEvent::Finished { url: url.into() }
    }

    const fn loading(loading: bool) -> NavEvent {
        NavEvent::Loading { loading }
    }

    fn loaded(at: &str) -> NavState {
        let mut state = NavState::default();
        drive(
            &mut state,
            1,
            vec![
                requested(at),
                loading(true),
                url(at),
                committed(at),
                loading(false),
                finished(at),
            ],
        );
        state
    }

    #[test]
    fn browser_nav_a_redirect_chain_ends_on_the_final_url_with_loading_off() {
        let mut state = loaded("http://localhost:5173/start.html");
        let landing = "http://localhost:5173/landing.html";
        drive(
            &mut state,
            1,
            vec![
                requested("http://localhost:5173/redirect/chain"),
                loading(true),
                url("http://localhost:5173/redirect/chain"),
                url("http://localhost:5173/redirect/path"),
            ],
        );
        assert!(state.loading);
        assert_eq!(
            state.address(),
            Some("http://localhost:5173/start.html"),
            "while loading the address shows the committed URL"
        );
        drive(
            &mut state,
            1,
            vec![
                url(landing),
                committed(landing),
                NavEvent::Title {
                    title: Some("Landing".into()),
                },
                loading(false),
                finished(landing),
            ],
        );
        assert_eq!(state.committed_url.as_deref(), Some(landing));
        assert_eq!(state.requested_url, None);
        assert!(!state.loading);
        assert_eq!(state.failure, None);
        assert_eq!((state.navigation, state.document), (2, 2));
        assert_eq!(state.title.as_deref(), Some("Landing"));
        state.apply(1, requested("http://localhost:3000/next"));
        assert_eq!(
            state.title.as_deref(),
            Some("Landing"),
            "kept while loading"
        );
        state.apply(1, committed("http://localhost:3000/next"));
        assert_eq!(state.title, None, "a new document has no title yet");
    }

    #[test]
    fn browser_nav_a_same_document_change_moves_the_address_but_not_the_document() {
        let page = "http://localhost:5173/spa.html";
        let mut state = loaded(page);
        let document = state.document;
        for next in [
            "http://localhost:5173/spa.html?route=a",
            "http://localhost:5173/spa.html?route=b",
            "http://localhost:5173/spa.html?route=b#/route-b",
        ] {
            assert!(state.apply(1, url(next)), "{next}");
            assert_eq!(state.address(), Some(next));
        }
        assert_eq!(state.document, document);
        assert_eq!(state.navigation, 1);
        assert!(!state.loading);
    }

    #[test]
    fn browser_nav_an_older_navigations_result_is_ignored() {
        let mut state = loaded("http://localhost:5173/a");
        drive(
            &mut state,
            1,
            vec![
                requested("http://localhost:5173/slow"),
                loading(true),
                requested("http://localhost:3000/b"),
            ],
        );
        assert!(!state.apply(1, finished("http://localhost:5173/slow")));
        assert!(state.loading);
        assert_eq!(state.failure, None);
        assert_eq!(
            state.requested_url.as_deref(),
            Some("http://localhost:3000/b")
        );
    }

    #[test]
    fn browser_nav_an_older_child_is_ignored_and_a_newer_one_starts_fresh() {
        let mut state = loaded("http://localhost:5173/a");
        state.apply(1, NavEvent::CanGoBack { can: true });
        assert!(state.apply(2, requested("http://localhost:3000/x")));
        assert_eq!(state.generation, 2);
        assert_eq!(state.committed_url, None);
        assert!(!state.can_go_back);
        assert_eq!(state.navigation, 1);
        for stale in [
            committed("http://localhost:5173/old"),
            loading(false),
            url("http://localhost:5173/old"),
        ] {
            assert!(!state.apply(1, stale.clone()), "{stale:?}");
        }
        assert!(state.loading);
    }

    #[test]
    fn browser_nav_a_failure_then_a_retry() {
        let page = "http://localhost:5173/a";
        let refused = "http://localhost:9/";
        let mut state = loaded(page);
        drive(
            &mut state,
            1,
            vec![
                requested(refused),
                loading(true),
                url(refused),
                url(page),
                loading(false),
            ],
        );
        assert_eq!(
            state.failure,
            Some(NavFailure {
                url: refused.into(),
                message: LOAD_FAILED.into()
            })
        );
        assert!(!state.loading);
        assert_eq!(state.committed_url.as_deref(), Some(page));
        drive(&mut state, 1, vec![requested(refused), loading(true)]);
        assert_eq!(state.failure, None);
        assert!(state.loading);
        drive(
            &mut state,
            1,
            vec![committed(refused), loading(false), finished(refused)],
        );
        assert_eq!(state.failure, None);
        assert_eq!(state.committed_url.as_deref(), Some(refused));
    }

    #[test]
    fn browser_nav_a_load_that_finishes_without_a_commit_failed() {
        let mut state = NavState::default();
        drive(
            &mut state,
            3,
            vec![
                requested("http://localhost:9/"),
                finished("http://localhost:9/"),
            ],
        );
        assert_eq!(
            state.failure.map(|failure| failure.url),
            Some("http://localhost:9/".to_string())
        );
        assert!(!state.loading);
    }

    #[test]
    fn browser_nav_a_stop_is_not_a_failure() {
        let mut state = loaded("http://localhost:5173/landing.html");
        drive(
            &mut state,
            1,
            vec![
                requested("http://localhost:5173/slow?ms=5000"),
                loading(true),
                NavEvent::Stopped,
            ],
        );
        assert!(!state.loading);
        drive(
            &mut state,
            1,
            vec![
                url("http://localhost:5173/landing.html"),
                loading(false),
                finished("http://localhost:5173/slow?ms=5000"),
            ],
        );
        assert_eq!(state.failure, None);
        assert!(!state.loading);
        assert_eq!(state.address(), Some("http://localhost:5173/landing.html"));
    }

    #[test]
    fn browser_nav_a_page_started_navigation_counts_as_a_new_navigation() {
        let mut state = loaded("http://localhost:5173/a");
        state.apply(
            1,
            NavEvent::OpenedExternally {
                url: "https://example.com/".into(),
            },
        );
        drive(
            &mut state,
            1,
            vec![
                loading(true),
                url("http://localhost:5173/b"),
                committed("http://localhost:5173/b"),
                loading(false),
            ],
        );
        assert_eq!((state.navigation, state.document), (2, 2));
        assert_eq!(state.opened_externally, None);
        let mut unobserved = loaded("http://localhost:5173/a");
        drive(
            &mut unobserved,
            1,
            vec![
                committed("http://localhost:5173/c"),
                finished("http://localhost:5173/c"),
            ],
        );
        assert_eq!((unobserved.navigation, unobserved.document), (2, 2));
        assert!(!unobserved.loading);
    }

    #[test]
    fn browser_nav_a_repeated_value_changes_nothing() {
        let mut state = loaded("http://localhost:5173/a");
        assert!(state.apply(1, NavEvent::CanGoBack { can: true }));
        assert!(!state.apply(1, NavEvent::CanGoBack { can: true }));
        assert!(!state.apply(1, url("http://localhost:5173/a")));
    }

    #[test]
    fn browser_nav_observed_values_become_events() {
        use serde_json::json;
        assert_eq!(
            observed_event("URL", &json!("http://localhost:5173/")),
            Some(url("http://localhost:5173/"))
        );
        assert_eq!(
            observed_event("URL", &json!(null)),
            Some(NavEvent::Url { url: None })
        );
        assert_eq!(observed_event("loading", &json!(true)), Some(loading(true)));
        assert_eq!(
            observed_event("canGoForward", &json!(false)),
            Some(NavEvent::CanGoForward { can: false })
        );
        assert_eq!(observed_event("estimatedProgress", &json!(0.5)), None);
        assert_eq!(observed_event("loading", &json!("yes")), None);
    }

    #[test]
    fn browser_nav_each_popup_opened_outside_is_counted_even_to_the_same_address() {
        let mut state = loaded("http://localhost:5173/a");
        let popup = || NavEvent::OpenedExternally {
            url: "https://example.com/".into(),
        };
        assert!(state.apply(1, popup()));
        assert!(state.apply(1, popup()));
        assert_eq!(state.popups_opened, 2);
        assert_eq!(
            state.opened_externally.as_deref(),
            Some("https://example.com/")
        );
    }

    #[test]
    fn browser_nav_popups_open_http_only_and_not_in_a_burst() {
        let now = std::time::Instant::now();
        let page = |raw: &str| Url::parse(raw).unwrap_or_else(|e| panic!("{raw}: {e}"));
        assert!(popup_opens(&page("https://example.com/"), None, now));
        assert!(!popup_opens(&page("javascript:alert(1)"), None, now));
        assert!(!popup_opens(&page("file:///etc/passwd"), None, now));
        assert!(!popup_opens(&page("https://example.com/"), Some(now), now));
        assert!(popup_opens(
            &page("https://example.com/"),
            Some(now),
            now + POPUP_SPACING
        ));
    }
}

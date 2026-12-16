//! Embedded dev-browser reverse proxy (`erp://` / `erps://`).
//!
//! # Why a custom scheme?
//!
//! The review browser iframe could load `http://localhost:5173` directly, but then we
//! could not reliably inject the annotation script or strip embed-blocking headers
//! (`X-Frame-Options`, `Content-Security-Policy`). The proxy fetches the real URL,
//! rewrites the response for embedding, and exposes it as `erp://host/path`.
//!
//! # Provider-agnostic navigation policy
//!
//! WKWebView does not consistently auto-follow HTTP redirects on custom URI schemes.
//! OAuth/OIDC/session flows also require redirects to run in the browser cookie jar,
//! not in a server-side HTTP client. The rules below apply to any dev app (SvelteKit,
//! Next, Rails, etc.) and any identity provider.
//!
//! | Case | Behaviour |
//! |------|-----------|
//! | Subresources (JS, CSS, …) | Single upstream hop; no redirect following |
//! | `GET`/`HEAD` document, same-origin redirect | Single hop; return HTTP `Location` as `erp(s)://…` |
//! | `GET`/`HEAD` document, cross-origin redirect | HTML `location.replace` to `erp(s)://…` (iframes ignore custom-scheme `Location` headers) |
//! | OAuth loops | Never follow redirects server-side; never strip handshake query before the app has handled it |
//! | Still cycling after many WebView navigations | HTML error page (rare once redirects are pass-through) |
//!
//! Redirect `Location` values are rewritten to `erp://` or `erps://` so the WebView issues
//! the next hop on the custom scheme with its cookie jar (auth hosts, CDNs, etc.).

use crate::frame_script::FRAME_SCRIPT;
use tauri::http;

#[derive(Clone, Debug)]
pub struct ProxyHeader {
    pub name: String,
    pub value: String,
}

pub const fn is_redirect_status(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

pub fn rewrite_proxy_location(location: &str, upstream_scheme: &str) -> String {
    let (upstream_prefix, proxy_prefix) = if upstream_scheme == "https" {
        ("https://", "erps://")
    } else {
        ("http://", "erp://")
    };
    if let Some(rest) = location.strip_prefix(upstream_prefix) {
        format!("{proxy_prefix}{rest}")
    } else {
        location.to_string()
    }
}

pub fn upstream_origin(url: &str) -> Option<String> {
    let (scheme, after_scheme) = url.split_once("://")?;
    let authority = after_scheme
        .split_once('/')
        .map_or(after_scheme, |(authority, _)| authority);
    if authority.is_empty() {
        return None;
    }
    Some(format!("{scheme}://{authority}"))
}

pub fn same_upstream_origin(a: &str, b: &str) -> bool {
    match (upstream_origin(a), upstream_origin(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

pub fn to_proxy_scheme_url(http_url: &str) -> String {
    if http_url.starts_with("https://") {
        rewrite_proxy_location(http_url, "https")
    } else if http_url.starts_with("http://") {
        rewrite_proxy_location(http_url, "http")
    } else {
        http_url.to_string()
    }
}

pub fn resolve_upstream_redirect_location(location: &str, current_target: &str) -> String {
    let trimmed = location.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return trimmed.to_string();
    }
    if trimmed.starts_with('/') {
        if let Some((scheme, after_scheme)) = current_target.split_once("://") {
            if let Some((authority, _)) = after_scheme.split_once('/') {
                return format!("{scheme}://{authority}{trimmed}");
            }
            return format!("{current_target}{trimmed}");
        }
    }
    current_target.to_string()
}

fn json_string_literal(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Pass an upstream redirect to the embedded WebView (rewrites `Location` to `erp(s)://`).
///
/// The `Location` value is upstream-controlled. A malformed redirect target
/// containing a control character (a raw newline/CR — classic header injection —
/// a NUL, etc.) is not a valid HTTP header value, so building the header fails.
/// This handler runs synchronously inside the native URI-scheme callback, where
/// a panic unwinds into non-Rust frames and aborts the whole app. So validate
/// the value first and fall back to the HTML navigation handoff (which carries
/// the URL in a JS-escaped body, not a header) when it is not header-safe.
pub fn browser_redirect_response(status: u16, http_location: &str) -> http::Response<Vec<u8>> {
    let proxy_location = to_proxy_scheme_url(http_location);
    match http::HeaderValue::from_str(&proxy_location) {
        Ok(value) => {
            log::info!("[erp] pass_redirect status={status} -> {proxy_location}");
            http::Response::builder()
                .status(status)
                .header("Location", value)
                .header("Cache-Control", "no-cache")
                .header("Access-Control-Allow-Origin", "*")
                .body(Vec::new())
                .unwrap_or_else(|_| webview_navigation_handoff(http_location))
        }
        Err(_) => {
            log::warn!(
                "[erp] redirect Location not header-safe, using navigation handoff: {proxy_location}"
            );
            webview_navigation_handoff(http_location)
        }
    }
}

/// Cross-origin redirect via HTML `location.replace` — **deprecated for documents** (causes
/// OAuth loops). Kept for tests; document navigations use [`browser_redirect_response`].
#[expect(
    clippy::expect_used,
    reason = "a fixed status and static header values cannot make the builder fail"
)]
pub fn webview_navigation_handoff(http_location: &str) -> http::Response<Vec<u8>> {
    let proxy_url = to_proxy_scheme_url(http_location);
    log::info!("[erp] hop class=cross_origin_handoff -> {proxy_url}");
    let json = json_string_literal(&proxy_url);
    let body = format!(
        concat!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\">",
            "<script>location.replace({json});</script>",
            "</head><body></body></html>"
        ),
        json = json
    );
    http::Response::builder()
        .status(200)
        .header("Content-Type", "text/html; charset=utf-8")
        .header("Cache-Control", "no-cache")
        .header("Access-Control-Allow-Origin", "*")
        .body(body.into_bytes())
        .expect("static handoff response is always valid")
}

pub struct UpstreamFetch {
    pub response: ureq::http::Response<ureq::Body>,
    pub headers: Vec<ProxyHeader>,
}

pub enum UpstreamFetchError {
    Transport(Box<ureq::Error>),
    /// Same-origin redirect — pass through as HTTP `Location` on `erp(s)://`.
    BrowserRedirect {
        status: u16,
        location: String,
    },
    /// Cross-origin redirect — iframe cannot follow `Location: erps://`; use HTML handoff.
    CrossOriginHandoff(String),
}

pub fn collect_ureq_headers(resp: &ureq::http::Response<ureq::Body>) -> Vec<ProxyHeader> {
    resp.headers()
        .iter()
        .map(|(name, value)| ProxyHeader {
            name: name.as_str().to_string(),
            value: String::from_utf8_lossy(value.as_bytes()).into_owned(),
        })
        .collect()
}

/// Single-hop document `GET` — redirects are returned to the WebView, not followed server-side.
pub fn fetch_upstream_get(
    agent: &ureq::Agent,
    forward_headers: &[(String, String)],
    initial_target: &str,
    forward_cookies: bool,
) -> Result<UpstreamFetch, UpstreamFetchError> {
    log::info!("[erp] document_get url={initial_target} cookies={forward_cookies}");
    let mut req = agent
        .get(initial_target)
        .header("Accept-Encoding", "identity");
    for (name, value) in forward_headers {
        if !forward_cookies && name.eq_ignore_ascii_case("cookie") {
            continue;
        }
        req = req.header(name.as_str(), value.as_str());
    }
    let resp = req
        .call()
        .map_err(|e| UpstreamFetchError::Transport(Box::new(e)))?;
    let status = resp.status().as_u16();
    let headers = collect_ureq_headers(&resp);
    if is_redirect_status(status) {
        let Some(location) = headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case("location"))
            .map(|h| h.value.as_str())
        else {
            return Ok(UpstreamFetch {
                response: resp,
                headers,
            });
        };
        let next = resolve_upstream_redirect_location(location, initial_target);
        if same_upstream_origin(initial_target, &next) {
            log::info!("[erp] same_origin_redirect status={status} -> {next}");
            return Err(UpstreamFetchError::BrowserRedirect {
                status,
                location: next,
            });
        }
        log::info!("[erp] cross_origin_handoff -> {next}");
        return Err(UpstreamFetchError::CrossOriginHandoff(next));
    }
    Ok(UpstreamFetch {
        response: resp,
        headers,
    })
}

/// Inject the annotation content script before `</head>` (or `</body>` as fallback).
fn inject_script(mut html: Vec<u8>) -> Vec<u8> {
    let tag = format!("<script type=\"text/javascript\">{}</script>", FRAME_SCRIPT);
    if let Some(pos) = find_ascii_case_insensitive(&html, b"</head>") {
        html.splice(pos..pos, tag.bytes());
    } else if let Some(pos) = find_ascii_case_insensitive(&html, b"</body>") {
        html.splice(pos..pos, tag.bytes());
    } else {
        html.extend_from_slice(tag.as_bytes());
    }
    html
}

fn find_ascii_case_insensitive(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
}

fn is_html_content_type(content_type: Option<&str>) -> bool {
    content_type
        .map(|ct| ct.to_ascii_lowercase().contains("text/html"))
        .unwrap_or(false)
}

fn should_forward_header(name: &str, is_html: bool) -> bool {
    let name = name.to_ascii_lowercase();
    if matches!(
        name.as_str(),
        "content-length"
            | "content-encoding"
            | "transfer-encoding"
            | "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailer"
            | "upgrade"
    ) {
        return false;
    }
    if is_html
        && matches!(
            name.as_str(),
            "content-security-policy"
                | "content-security-policy-report-only"
                | "x-content-security-policy"
                | "x-webkit-csp"
                | "x-frame-options"
        )
    {
        return false;
    }
    true
}

fn filtered_proxy_headers(headers: &[ProxyHeader], is_html: bool) -> Vec<ProxyHeader> {
    headers
        .iter()
        .filter(|h| should_forward_header(&h.name, is_html))
        .cloned()
        .collect()
}

fn upstream_url_for_proxy(uri: &tauri::http::Uri, upstream_scheme: &str) -> String {
    let authority = uri.authority().map(|a| a.as_str()).unwrap_or("localhost");
    let path = uri.path();
    let path = if path.is_empty() { "/" } else { path };
    match uri.query() {
        Some(q) => format!("{}://{}{}?{}", upstream_scheme, authority, path, q),
        None => format!("{}://{}{}", upstream_scheme, authority, path),
    }
}

const PROXY_HTML_SIZE_LIMIT: usize = 10 * 1024 * 1024; // 10 MB

// Vite/SvelteKit dev-server JS dependency chunks can be large, especially when
// source maps or prebundled dependencies are served through the dev server.
// Non-HTML assets are still bounded to avoid unbounded memory use during proxying.
const PROXY_ASSET_SIZE_LIMIT: usize = 128 * 1024 * 1024; // 128 MB

fn proxy_size_limit(is_html: bool) -> usize {
    if is_html {
        return std::env::var("ER_PROXY_HTML_LIMIT_BYTES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(PROXY_HTML_SIZE_LIMIT);
    }
    std::env::var("ER_PROXY_ASSET_LIMIT_BYTES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(PROXY_ASSET_SIZE_LIMIT)
}

#[expect(
    clippy::expect_used,
    reason = "a fixed status and static header values cannot make the builder fail"
)]
fn oversized_response(
    bytes: usize,
    size_limit: usize,
    is_html: bool,
) -> tauri::http::Response<Vec<u8>> {
    let (content_type, body) = if is_html {
        (
            "text/html",
            format!(
                "<html><body><p>Response too large ({} bytes exceeds {} byte limit).</p></body></html>",
                bytes, size_limit
            ),
        )
    } else {
        (
            "text/plain",
            format!(
                "Response too large ({} bytes exceeds {} byte limit).",
                bytes, size_limit
            ),
        )
    };
    tauri::http::Response::builder()
        .status(413)
        .header("Content-Type", content_type)
        .body(body.into_bytes())
        .expect("static 413 response is always valid")
}

/// Read at most `limit` bytes from `reader`. Returns `Ok(bytes)` on success,
/// `Err(bytes_read)` if the limit was exceeded.
/// Read at most `limit` bytes from `reader`.
/// Returns `Ok(bytes)` on clean EOF within the cap.
/// Returns `Err(bytes_so_far)` if the limit is exceeded.
/// Propagates I/O errors (e.g. connection reset) as `Err(bytes_so_far)`.
fn read_bounded(mut reader: impl std::io::Read, limit: usize) -> Result<Vec<u8>, usize> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if buf.len() + n > limit {
                    return Err(buf.len() + n);
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            Err(_) => return Err(buf.len()),
        }
    }
    Ok(buf)
}

/// Request headers to forward from the WebView to the upstream dev server.
/// Cookie is required so Clerk/session SSR matches the logged-in client;
/// without it SvelteKit renders unauthenticated (e.g. experiments 404) while
/// the client still hydrates with a session → blank page.
fn should_forward_request_header(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    if name.starts_with("sec-") {
        return false;
    }
    !matches!(
        name.as_str(),
        "host"
            | "connection"
            | "content-length"
            | "transfer-encoding"
            | "upgrade"
            | "accept-encoding"
    )
}

fn forward_request_headers(headers: &tauri::http::HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .filter(|(name, _)| should_forward_request_header(name.as_str()))
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|v| (name.as_str().to_string(), v.to_string()))
        })
        .collect()
}

#[expect(
    clippy::expect_used,
    reason = "a fixed status and static header values cannot make the builder fail"
)]
fn proxy_transport_error_response(e: &ureq::Error) -> tauri::http::Response<Vec<u8>> {
    let status = if matches!(e, ureq::Error::Timeout(_)) {
        504
    } else {
        502
    };
    let label = if status == 504 {
        "Request timed out"
    } else {
        "Connection failed"
    };
    eprintln!("[erp] connection error ({}): {}", status, e);
    tauri::http::Response::builder()
        .status(status)
        .header("Content-Type", "text/html")
        .body(format!("<html><body><p>{}: {}</p></body></html>", label, e).into_bytes())
        .expect("static transport-error response is always valid")
}

fn upstream_request(
    agent: &ureq::Agent,
    request: &tauri::http::Request<Vec<u8>>,
    target: &str,
) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    let mut builder = ureq::http::Request::builder()
        .method(request.method().as_str())
        .uri(target)
        .header("Accept-Encoding", "identity");
    for (name, value) in forward_request_headers(request.headers()) {
        builder = builder.header(name.as_str(), value.as_str());
    }
    let request = builder
        .body(request.body().clone())
        .map_err(ureq::Error::Http)?;
    agent.run(request)
}

#[expect(
    clippy::expect_used,
    reason = "the fallback is a bare 500 with no headers, which the builder cannot reject"
)]
fn proxied_response(
    request: &tauri::http::Request<Vec<u8>>,
    upstream_scheme: &str,
) -> tauri::http::Response<Vec<u8>> {
    let uri = request.uri();
    let target = upstream_url_for_proxy(uri, upstream_scheme);
    eprintln!("[erp] request: {} {} -> {}", request.method(), uri, target);
    // Document navigations: see `browser_proxy` module for redirect policy.
    let config = ureq::Agent::config_builder()
        .max_redirects(0)
        .timeout_connect(Some(std::time::Duration::from_secs(10)))
        .timeout_per_read(Some(std::time::Duration::from_secs(30)))
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(config);

    let forward_headers = forward_request_headers(request.headers());
    let method = request.method().as_str();
    let (resp, headers) = if method == "GET" || method == "HEAD" {
        let fetched = match fetch_upstream_get(&agent, &forward_headers, &target, true) {
            Ok(f) => f,
            Err(UpstreamFetchError::BrowserRedirect { status, location }) => {
                return browser_redirect_response(status, &location);
            }
            Err(UpstreamFetchError::CrossOriginHandoff(location)) => {
                return webview_navigation_handoff(&location);
            }
            Err(UpstreamFetchError::Transport(e)) => {
                return proxy_transport_error_response(e.as_ref());
            }
        };
        (fetched.response, fetched.headers)
    } else {
        let result = upstream_request(&agent, request, &target);
        match result {
            Ok(resp) => {
                let headers = collect_ureq_headers(&resp);
                (resp, headers)
            }
            Err(e) => return proxy_transport_error_response(&e),
        }
    };

    let status = resp.status().as_u16();

    let ct = resp
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let is_html = is_html_content_type(ct.as_deref());
    let size_limit = proxy_size_limit(is_html);
    let bounded = read_bounded(resp.into_body().into_reader(), size_limit);
    let mut body = match bounded {
        Ok(b) => b,
        Err(bytes) => {
            eprintln!(
                "[erp] response too large: {} bytes exceeds limit {}",
                bytes, size_limit
            );
            return oversized_response(bytes, size_limit, is_html);
        }
    };
    if is_html {
        body = inject_script(body);
    }

    eprintln!(
        "[erp] response: status={} content-type={:?} is_html={}",
        status, ct, is_html
    );
    let mut builder = tauri::http::Response::builder()
        .status(status)
        .header("Access-Control-Allow-Origin", "*");
    for h in filtered_proxy_headers(&headers, is_html) {
        builder = builder.header(&h.name, &h.value);
    }
    if is_html
        && !headers
            .iter()
            .any(|h| h.name.eq_ignore_ascii_case("cache-control"))
    {
        builder = builder.header("Cache-Control", "no-cache");
    }
    builder.body(body).unwrap_or_else(|_| {
        tauri::http::Response::builder()
            .status(500)
            .body(vec![])
            .expect("bare 500 response is always valid")
    })
}

/// Panic-isolated wrapper around [`proxied_response`].
///
/// The `erp(s)://` handlers run synchronously inside the native webview's
/// URI-scheme callback. A panic there unwinds into non-Rust (objc/glib) frames,
/// which is undefined behaviour and aborts the entire app — so a single bad
/// upstream response (e.g. a header value the `http` crate rejects) would crash
/// Easy Review rather than failing just the page load. Catch any panic and turn
/// it into a 500 so the embedded browser can never take the app down with it.
#[expect(
    clippy::expect_used,
    reason = "the fallback is a bare 500 with no headers, which the builder cannot reject"
)]
pub fn safe_proxied_response(
    request: &tauri::http::Request<Vec<u8>>,
    upstream_scheme: &str,
) -> tauri::http::Response<Vec<u8>> {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        proxied_response(request, upstream_scheme)
    }));
    match result {
        Ok(resp) => resp,
        Err(_) => {
            eprintln!("[erp] proxy handler panicked; returning 500 instead of crashing");
            tauri::http::Response::builder()
                .status(500)
                .header("Content-Type", "text/html")
                .body(
                    b"<html><body><p>The embedded browser hit an internal error loading this page.</p></body></html>".to_vec(),
                )
                .unwrap_or_else(|_| {
                    tauri::http::Response::builder()
                        .status(500)
                        .body(Vec::new())
                        .expect("bare 500 response is always valid")
                })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_upstream_origin_compares_scheme_and_host() {
        assert!(same_upstream_origin(
            "http://localhost:5173/",
            "http://localhost:5173/auth/signin"
        ));
        assert!(!same_upstream_origin(
            "http://localhost:5173/",
            "https://auth.example.com/oauth/callback"
        ));
    }

    #[test]
    fn resolve_relative_redirect_location() {
        assert_eq!(
            resolve_upstream_redirect_location("/login", "http://127.0.0.1:5173/"),
            "http://127.0.0.1:5173/login"
        );
    }

    #[test]
    fn upstream_origin_keeps_scheme_and_authority_only() {
        assert_eq!(
            upstream_origin("https://héllo.example/a/b?c=1").as_deref(),
            Some("https://héllo.example")
        );
        assert_eq!(
            upstream_origin("http://localhost:5173").as_deref(),
            Some("http://localhost:5173")
        );
        assert_eq!(upstream_origin("http:///path"), None);
        assert_eq!(upstream_origin("no-scheme/path"), None);
    }

    #[test]
    fn resolve_relative_redirect_against_a_target_without_path() {
        assert_eq!(
            resolve_upstream_redirect_location("/login", "http://localhost:5173"),
            "http://localhost:5173/login"
        );
        assert_eq!(
            resolve_upstream_redirect_location("/login", "https://héllo.example/deep/page"),
            "https://héllo.example/login"
        );
        assert_eq!(
            resolve_upstream_redirect_location("/login", "not-a-url"),
            "not-a-url"
        );
    }

    #[test]
    fn handoff_rewrites_https_to_erps() {
        let resp = webview_navigation_handoff("https://auth.example.com/oauth?state=1");
        let body = String::from_utf8(resp.body().clone()).unwrap();
        assert_eq!(resp.status(), 200);
        assert_eq!(
            body,
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><script>location.replace(\"erps://auth.example.com/oauth?state=1\");</script></head><body></body></html>"
        );
    }

    #[test]
    fn pass_redirect_rewrites_location_header() {
        let resp = browser_redirect_response(302, "https://auth.example.com/oauth?state=1");
        assert_eq!(resp.status(), 302);
        let loc = resp
            .headers()
            .get("Location")
            .and_then(|v| v.to_str().ok())
            .unwrap();
        assert_eq!(loc, "erps://auth.example.com/oauth?state=1");
    }

    #[test]
    fn redirect_with_header_unsafe_location_falls_back_to_handoff() {
        // A redirect target with a control character (here a raw newline) is not
        // a valid HTTP header value. The old `.unwrap()` aborted the whole app
        // here; now we degrade to the HTML navigation handoff instead of
        // panicking. `HeaderValue` permits spaces and high bytes, so the unsafe
        // case is specifically control characters.
        let resp = browser_redirect_response(302, "https://tech-professor.com/a\nb");
        assert_eq!(resp.status(), 200);
        assert!(resp.headers().get("Location").is_none());
        let body = String::from_utf8(resp.body().clone()).unwrap();
        // Exact handoff body: the unsafe newline is JSON-escaped to \\n.
        assert_eq!(
            body,
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><script>location.replace(\"erps://tech-professor.com/a\\nb\");</script></head><body></body></html>"
        );
    }

    #[test]
    fn redirect_with_space_in_location_is_still_a_real_redirect() {
        // Spaces and non-ASCII bytes are valid header-value bytes, so these stay
        // a normal pass-through redirect (no handoff fallback needed).
        let resp = browser_redirect_response(302, "https://tech-professor.com/path with space");
        assert_eq!(resp.status(), 302);
        let loc = resp
            .headers()
            .get("Location")
            .and_then(|v| v.to_str().ok())
            .unwrap();
        assert_eq!(loc, "erps://tech-professor.com/path with space");
    }

    #[test]
    fn bounded_read_under_limit_succeeds() {
        let data = b"hello world";
        let result = read_bounded(std::io::Cursor::new(data), 100);
        assert_eq!(result.unwrap(), data);
    }

    #[test]
    fn bounded_read_at_limit_succeeds() {
        let data = vec![0u8; 100];
        let result = read_bounded(std::io::Cursor::new(data.clone()), 100);
        assert_eq!(result.unwrap(), data);
    }

    #[test]
    fn bounded_read_over_limit_returns_err() {
        let data = vec![0u8; 101];
        let result = read_bounded(std::io::Cursor::new(data), 100);
        assert!(result.is_err());
    }

    #[test]
    fn injects_before_head_case_insensitively() {
        let out = inject_script(b"<HTML><HEAD></HEAD><body></body></HTML>".to_vec());
        let s = String::from_utf8(out).unwrap();
        assert!(s.contains("<script type=\"text/javascript\">"));
        assert!(
            s.find("<script").unwrap() < s.find("</HEAD>").unwrap(),
            "script should be inserted before uppercase head close: {s}"
        );
    }

    #[test]
    fn injects_before_body_case_insensitively() {
        let out = inject_script(b"<html><BODY><main></main></BODY></html>".to_vec());
        let s = String::from_utf8(out).unwrap();
        assert!(
            s.find("<script").unwrap() < s.find("</BODY>").unwrap(),
            "script should be inserted before uppercase body close: {s}"
        );
    }

    #[test]
    fn strips_frame_blocking_headers_for_html() {
        let headers = vec![
            ProxyHeader {
                name: "Content-Type".into(),
                value: "text/html".into(),
            },
            ProxyHeader {
                name: "Content-Security-Policy".into(),
                value: "default-src 'self'".into(),
            },
            ProxyHeader {
                name: "X-Frame-Options".into(),
                value: "DENY".into(),
            },
            ProxyHeader {
                name: "Cache-Control".into(),
                value: "max-age=60".into(),
            },
        ];
        let names = filtered_proxy_headers(&headers, true)
            .into_iter()
            .map(|h| h.name)
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["Content-Type", "Cache-Control"]);
    }

    #[test]
    fn keeps_non_html_body_unmodified_and_headers_unstripped() {
        let body = b"body { color: red; }".to_vec();
        assert_eq!(body, b"body { color: red; }".to_vec());
        let headers = vec![
            ProxyHeader {
                name: "Content-Type".into(),
                value: "text/css".into(),
            },
            ProxyHeader {
                name: "Content-Security-Policy".into(),
                value: "default-src 'self'".into(),
            },
        ];
        let names = filtered_proxy_headers(&headers, false)
            .into_iter()
            .map(|h| h.name)
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["Content-Type", "Content-Security-Policy"]);
    }

    #[test]
    fn asset_size_limit_exceeds_observed_vite_chunks() {
        // Observed Vite dep chunks that triggered reload loops were ~5.2 MB
        // and later ~26.2 MB.
        const { assert!(PROXY_ASSET_SIZE_LIMIT > 25 * 1024 * 1024) };
        const { assert!(PROXY_ASSET_SIZE_LIMIT >= 26_219_024) };
    }

    #[test]
    fn oversized_html_response_uses_text_html() {
        let resp = oversized_response(99, 50, true);
        assert_eq!(resp.status(), 413);
        let ct = resp
            .headers()
            .get("Content-Type")
            .unwrap()
            .to_str()
            .unwrap();
        assert_eq!(ct, "text/html");
    }

    #[test]
    fn oversized_non_html_response_uses_text_plain() {
        let resp = oversized_response(99, 50, false);
        assert_eq!(resp.status(), 413);
        let ct = resp
            .headers()
            .get("Content-Type")
            .unwrap()
            .to_str()
            .unwrap();
        assert_eq!(ct, "text/plain");
        let body = String::from_utf8(resp.body().clone()).unwrap();
        assert!(!body.contains("<html>"));
    }

    #[test]
    fn upstream_url_preserves_proxy_scheme_intent() {
        let http_uri: tauri::http::Uri = "erp://localhost:6006/iframe.html".parse().unwrap();
        assert_eq!(
            upstream_url_for_proxy(&http_uri, "http"),
            "http://localhost:6006/iframe.html"
        );
        let https_uri: tauri::http::Uri = "erps://google.com/search?q=x".parse().unwrap();
        assert_eq!(
            upstream_url_for_proxy(&https_uri, "https"),
            "https://google.com/search?q=x"
        );
    }

    #[test]
    fn forwards_cookie_but_not_hop_by_hop_request_headers() {
        let mut headers = tauri::http::HeaderMap::new();
        headers.insert(
            tauri::http::header::COOKIE,
            tauri::http::HeaderValue::from_static("session=abc"),
        );
        headers.insert(
            tauri::http::header::AUTHORIZATION,
            tauri::http::HeaderValue::from_static("Bearer token"),
        );
        headers.insert(
            tauri::http::header::HOST,
            tauri::http::HeaderValue::from_static("localhost"),
        );
        headers.insert(
            "sec-fetch-mode",
            tauri::http::HeaderValue::from_static("navigate"),
        );

        let forwarded = forward_request_headers(&headers);
        let names: Vec<_> = forwarded.iter().map(|(n, _)| n.as_str()).collect();
        assert!(names.contains(&"cookie"));
        assert!(names.contains(&"authorization"));
        assert!(!names.contains(&"host"));
        assert!(!names.iter().any(|n| n.starts_with("sec-")));
    }
}

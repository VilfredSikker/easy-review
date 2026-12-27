use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::Serialize;

use crate::classify::{GhHeaders, GhOutput};
use crate::error::GhError;
use crate::gate::Caller;

pub const RING_LEN: usize = 300;
pub const REPORTED_CALLS: usize = 200;
pub const SAMPLE_LEN: usize = 180;
pub const MINUTE_SECS: u64 = 60;
const HOUR_SECS: u64 = 3600;
const SHAPE_NAMES_MAX: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Ok,
    RateLimited,
    Error,
    Held,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RateHeaders {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reset: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<u64>,
}

impl RateHeaders {
    fn from_headers(block: &GhHeaders) -> Self {
        let number = |name: &str| block.get(name).and_then(|v| v.trim().parse().ok());
        Self {
            resource: block.get("x-ratelimit-resource").map(str::to_string),
            used: number("x-ratelimit-used"),
            remaining: number("x-ratelimit-remaining"),
            reset: number("x-ratelimit-reset"),
            retry_after: number("retry-after"),
        }
    }

    fn graphql_bucket(&self) -> Option<Bucket> {
        if self.resource.as_deref() != Some("graphql") {
            return None;
        }
        let (used, remaining, reset) = (self.used?, self.remaining?, self.reset?);
        Some(Bucket {
            limit: used + remaining,
            used,
            remaining,
            reset,
        })
    }

    fn from_error(error: &GhError) -> Self {
        match error {
            GhError::RateLimited {
                reset_epoch_secs, ..
            } => Self {
                reset: *reset_epoch_secs,
                ..Self::default()
            },
            _ => Self::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CallRecord {
    pub at: u64,
    pub shape: String,
    pub caller: &'static str,
    pub outcome: Outcome,
    pub ms: u64,
    #[serde(flatten)]
    pub rate: RateHeaders,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Bucket {
    pub limit: u64,
    pub used: u64,
    pub remaining: u64,
    pub reset: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RateSample {
    pub at: u64,
    pub calls_since_last: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graphql: Option<Bucket>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub core: Option<Bucket>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search: Option<Bucket>,
}

impl RateSample {
    pub fn parse(at: u64, body: &[u8]) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_slice(body).ok()?;
        let resources = value.get("resources")?;
        let bucket = |name: &str| {
            let b = resources.get(name)?;
            Some(Bucket {
                limit: b.get("limit")?.as_u64()?,
                used: b.get("used")?.as_u64()?,
                remaining: b.get("remaining")?.as_u64()?,
                reset: b.get("reset")?.as_u64()?,
            })
        };
        Some(Self {
            at,
            calls_since_last: 0,
            graphql: bucket("graphql"),
            core: bucket("core"),
            search: bucket("search"),
        })
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Tally {
    pub count: u64,
    pub ok: u64,
    pub rate_limited: u64,
    pub errors: u64,
    pub held: u64,
    pub total_ms: u64,
}

impl Tally {
    fn add(&mut self, outcome: Outcome, ms: u64) {
        self.count += 1;
        self.total_ms += ms;
        match outcome {
            Outcome::Ok => self.ok += 1,
            Outcome::RateLimited => self.rate_limited += 1,
            Outcome::Error => self.errors += 1,
            Outcome::Held => self.held += 1,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ShapeTally {
    pub shape: String,
    pub caller: &'static str,
    #[serde(flatten)]
    pub tally: Tally,
}

#[derive(Debug, Clone, Serialize)]
pub struct UsageReport {
    pub generated_at: u64,
    pub hour_started_at: u64,
    pub top_shapes: Vec<ShapeTally>,
    pub previous_hour_started_at: Option<u64>,
    pub previous_hour_top_shapes: Vec<ShapeTally>,
    pub rate_limit_samples: Vec<RateSample>,
    pub recent_calls: Vec<CallRecord>,
}

type Counts = HashMap<(String, Caller), Tally>;

#[derive(Default)]
struct State {
    hour: u64,
    counts: Counts,
    previous: Option<(u64, Counts)>,
    ring: VecDeque<CallRecord>,
    samples: VecDeque<RateSample>,
    minute_started_at: u64,
    minute: Counts,
    since_sample: u64,
    graphql: Option<Bucket>,
}

#[derive(Default)]
pub(crate) struct Ledger {
    state: Mutex<State>,
    log_calls: AtomicBool,
}

impl Ledger {
    pub(crate) fn set_call_log(&self, on: bool) {
        self.log_calls.store(on, Ordering::Relaxed);
    }

    pub(crate) fn call_log(&self) -> bool {
        self.log_calls.load(Ordering::Relaxed)
    }

    pub(crate) fn record_result(
        &self,
        at: u64,
        args: &[String],
        caller: Caller,
        result: &Result<GhOutput, GhError>,
        ms: u64,
    ) -> Option<String> {
        let (outcome, rate) = match result {
            Ok(output) => (
                Outcome::Ok,
                output
                    .http
                    .as_ref()
                    .map(RateHeaders::from_headers)
                    .unwrap_or_default(),
            ),
            Err(error @ GhError::RateLimited { .. }) => {
                (Outcome::RateLimited, RateHeaders::from_error(error))
            }
            Err(_) => (Outcome::Error, RateHeaders::default()),
        };
        self.record(at, shape(args), caller, outcome, ms, rate)
    }

    pub(crate) fn record_held(
        &self,
        at: u64,
        args: &[String],
        caller: Caller,
        error: &GhError,
    ) -> Option<String> {
        self.record(
            at,
            shape(args),
            caller,
            Outcome::Held,
            0,
            RateHeaders::from_error(error),
        )
    }

    fn record(
        &self,
        at: u64,
        shape: String,
        caller: Caller,
        outcome: Outcome,
        ms: u64,
        rate: RateHeaders,
    ) -> Option<String> {
        let mut state = lock(&self.state);
        let hour = at / HOUR_SECS;
        if hour > state.hour {
            let ended = std::mem::take(&mut state.counts);
            state.previous = (hour == state.hour + 1 && !ended.is_empty())
                .then_some((state.hour * HOUR_SECS, ended));
            state.hour = hour;
        }
        if state.minute.is_empty() {
            state.minute_started_at = at;
        }
        let start = hour * HOUR_SECS;
        let hourly = if hour == state.hour {
            Some(&mut state.counts)
        } else if hour + 1 == state.hour {
            match &mut state.previous {
                Some((at, counts)) if *at == start => Some(counts),
                Some(_) => None,
                previous @ None => Some(&mut previous.insert((start, Counts::new())).1),
            }
        } else {
            None
        };
        if let Some(counts) = hourly {
            counts
                .entry((shape.clone(), caller))
                .or_default()
                .add(outcome, ms);
        }
        state
            .minute
            .entry((shape.clone(), caller))
            .or_default()
            .add(outcome, ms);
        if outcome != Outcome::Held {
            state.since_sample += 1;
        }
        if let Some(bucket) = rate.graphql_bucket() {
            state.graphql = Some(bucket);
        }
        if state.ring.len() == RING_LEN {
            state.ring.pop_front();
        }
        let record = CallRecord {
            at,
            shape,
            caller: caller.name(),
            outcome,
            ms,
            rate,
        };
        let line = self.call_log().then(|| call_line(&record));
        state.ring.push_back(record);
        line
    }

    pub(crate) fn minute_due(&self, now: u64) -> bool {
        let state = lock(&self.state);
        !state.minute.is_empty() && now.saturating_sub(state.minute_started_at) >= MINUTE_SECS
    }

    pub(crate) fn spawned_since_sample(&self) -> bool {
        lock(&self.state).since_sample > 0
    }

    pub(crate) fn close_minute(&self, now: u64, sample: Option<RateSample>) -> Option<String> {
        let mut state = lock(&self.state);
        if state.minute.is_empty() {
            return None;
        }
        let minute = std::mem::take(&mut state.minute);
        let since = state.minute_started_at;
        let sample = sample.map(|mut sample| {
            sample.calls_since_last = std::mem::take(&mut state.since_sample);
            sample
        });
        let previous = state.samples.back().cloned();
        if let Some(bucket) = sample.as_ref().and_then(|sample| sample.graphql) {
            state.graphql = Some(bucket);
        }
        if let Some(sample) = sample.clone() {
            if state.samples.len() == SAMPLE_LEN {
                state.samples.pop_front();
            }
            state.samples.push_back(sample);
        }
        drop(state);
        Some(minute_line(
            now.saturating_sub(since),
            &minute,
            sample.as_ref(),
            previous.as_ref(),
        ))
    }

    pub(crate) fn graphql_left(&self, now: u64) -> Option<Bucket> {
        lock(&self.state)
            .graphql
            .filter(|bucket| bucket.reset > now)
    }

    pub(crate) fn top(&self, now: u64, n: usize) -> String {
        let state = lock(&self.state);
        let (current, _) = hours(&state, now);
        current.map_or_else(|| "none".to_string(), |counts| top_line(counts, n))
    }

    pub(crate) fn report(&self, now: u64) -> UsageReport {
        let state = lock(&self.state);
        let skip = state.ring.len().saturating_sub(REPORTED_CALLS);
        let (current, previous) = hours(&state, now);
        UsageReport {
            generated_at: now,
            hour_started_at: (now / HOUR_SECS).max(state.hour) * HOUR_SECS,
            top_shapes: current.map(sorted).unwrap_or_default(),
            previous_hour_started_at: previous.map(|(at, _)| at),
            previous_hour_top_shapes: previous
                .map(|(_, counts)| sorted(counts))
                .unwrap_or_default(),
            rate_limit_samples: state.samples.iter().cloned().collect(),
            recent_calls: state.ring.iter().skip(skip).cloned().collect(),
        }
    }
}

fn hours(state: &State, now: u64) -> (Option<&Counts>, Option<(u64, &Counts)>) {
    let hour = now / HOUR_SECS;
    let previous = state.previous.as_ref().map(|(at, counts)| (*at, counts));
    if hour <= state.hour {
        (Some(&state.counts), previous)
    } else if hour == state.hour + 1 {
        let ended = (!state.counts.is_empty()).then_some((state.hour * HOUR_SECS, &state.counts));
        (None, ended)
    } else {
        (None, None)
    }
}

fn sorted(counts: &Counts) -> Vec<ShapeTally> {
    let mut rows: Vec<ShapeTally> = counts
        .iter()
        .map(|((shape, caller), tally)| ShapeTally {
            shape: shape.clone(),
            caller: caller.name(),
            tally: *tally,
        })
        .collect();
    rows.sort_by(|a, b| {
        b.tally
            .count
            .cmp(&a.tally.count)
            .then_with(|| a.shape.cmp(&b.shape))
            .then_with(|| a.caller.cmp(b.caller))
    });
    rows
}

fn top_line(counts: &Counts, n: usize) -> String {
    let rows = sorted(counts);
    if rows.is_empty() {
        return "none".to_string();
    }
    rows.iter()
        .take(n)
        .map(|row| format!("{} x{} [{}]", row.shape, row.tally.count, row.caller))
        .collect::<Vec<_>>()
        .join("; ")
}

fn minute_line(
    secs: u64,
    minute: &Counts,
    sample: Option<&RateSample>,
    previous: Option<&RateSample>,
) -> String {
    let total: Tally = minute.values().fold(Tally::default(), |mut sum, t| {
        sum.count += t.count;
        sum.rate_limited += t.rate_limited;
        sum.errors += t.errors;
        sum.held += t.held;
        sum
    });
    let background: u64 = minute
        .iter()
        .filter(|((_, caller), _)| *caller == Caller::Background)
        .map(|(_, t)| t.count)
        .sum();
    let mut line = format!(
        "gh usage: {} calls in {}s (user {}, background {}; rate-limited {}, errors {}, held {}); top: {}",
        total.count,
        secs,
        total.count - background,
        background,
        total.rate_limited,
        total.errors,
        total.held,
        top_line(minute, 5),
    );
    if let Some(sample) = sample {
        for (name, now, before) in [
            ("graphql", sample.graphql, previous.and_then(|p| p.graphql)),
            ("core", sample.core, previous.and_then(|p| p.core)),
        ] {
            let Some(now) = now else { continue };
            line.push_str(&format!(
                "; {name} {}/{} reset {}",
                now.used, now.limit, now.reset
            ));
            if let Some(before) = before.filter(|b| b.reset == now.reset) {
                line.push_str(&format!(" (+{})", now.used.saturating_sub(before.used)));
            }
        }
    }
    line
}

pub(crate) fn call_line(record: &CallRecord) -> String {
    let outcome = match record.outcome {
        Outcome::Ok => "ok",
        Outcome::RateLimited => "rate_limited",
        Outcome::Error => "error",
        Outcome::Held => "held",
    };
    let mut line = format!(
        "gh call at={} caller={} outcome={} ms={} shape={}",
        record.at, record.caller, outcome, record.ms, record.shape
    );
    let rate = &record.rate;
    if let Some(resource) = &rate.resource {
        line.push_str(&format!(" resource={resource}"));
    }
    for (name, value) in [
        ("used", rate.used),
        ("remaining", rate.remaining),
        ("reset", rate.reset),
        ("retry_after", rate.retry_after),
    ] {
        if let Some(value) = value {
            line.push_str(&format!(" {name}={value}"));
        }
    }
    line
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

const BOOLEAN_FLAGS: &[&str] = &[
    "--paginate",
    "--include",
    "-i",
    "--squash",
    "--merge",
    "--rebase",
    "--auto",
    "--admin",
    "--delete-branch",
    "--draft",
    "--web",
    "--name-only",
    "--silent",
    "--slurp",
    "--hostname-only",
];

const KEPT_VALUE_FLAGS: &[&str] = &["--json", "--state", "--limit", "-X", "--method"];

const HEADER_FLAGS: &[&str] = &["-H", "--header"];

const FIELD_FLAGS: &[&str] = &["-f", "-F", "--field", "--raw-field"];

pub(crate) fn shape(args: &[String]) -> String {
    let api = args.first().is_some_and(|arg| arg == "api");
    let mut out: Vec<String> = Vec::new();
    let mut positionals = 0usize;
    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].as_str();
        i += 1;
        if arg.len() > 1 && arg.starts_with('-') {
            let (flag, inline) = match arg.split_once('=') {
                Some((flag, value)) if flag.starts_with("--") => (flag, Some(value)),
                _ => (arg, None),
            };
            if BOOLEAN_FLAGS.contains(&flag) {
                out.push(flag.to_string());
                continue;
            }
            let value = match inline {
                Some(value) => Some(value),
                None if i < args.len() => {
                    i += 1;
                    Some(args[i - 1].as_str())
                }
                None => None,
            };
            let shaped = flag_shape(flag, value);
            if !(shaped.ends_with("[]=<v>") && out.contains(&shaped)) {
                out.push(shaped);
            }
            continue;
        }
        positionals += 1;
        out.push(positional_shape(api, positionals, arg));
    }
    out.join(" ")
}

fn flag_shape(flag: &str, value: Option<&str>) -> String {
    let Some(value) = value else {
        return flag.to_string();
    };
    if KEPT_VALUE_FLAGS.contains(&flag) {
        return format!("{flag} {value}");
    }
    if HEADER_FLAGS.contains(&flag) {
        let name = value.split_once(':').map_or(value, |(name, _)| name).trim();
        return if name.eq_ignore_ascii_case("accept") {
            format!("{flag} {value}")
        } else {
            format!("{flag} {name}:<v>")
        };
    }
    if FIELD_FLAGS.contains(&flag) {
        return match value.split_once('=') {
            Some(("query", query)) => format!("{flag} query={}", graphql_shape(query)),
            Some((key, _)) => format!("{flag} {key}=<v>"),
            None => format!("{flag} <v>"),
        };
    }
    format!("{flag} <v>")
}

fn positional_shape(api: bool, index: usize, arg: &str) -> String {
    if api && index == 2 {
        return endpoint_shape(arg);
    }
    let word = !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_ascii_lowercase() || c == '-' || c == '_');
    if index <= 2 && word {
        arg.to_string()
    } else {
        "<arg>".to_string()
    }
}

pub(crate) fn endpoint_shape(endpoint: &str) -> String {
    if endpoint == "graphql" {
        return endpoint.to_string();
    }
    let (path, query) = match endpoint.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (endpoint, None),
    };
    let mut out: Vec<String> = Vec::new();
    let mut segments = path.trim_start_matches('/').split('/');
    while let Some(segment) = segments.next() {
        match segment {
            "repos" => {
                out.push(segment.to_string());
                if segments.next().is_some() {
                    out.push(":owner".to_string());
                }
                if segments.next().is_some() {
                    out.push(":repo".to_string());
                }
            }
            "contents" | "branches" | "heads" => {
                out.push(segment.to_string());
                if segments.next().is_some() {
                    out.push(
                        if segment == "contents" {
                            ":path"
                        } else {
                            ":branch"
                        }
                        .to_string(),
                    );
                }
                break;
            }
            "users" | "orgs" => {
                out.push(segment.to_string());
                if segments.next().is_some() {
                    out.push(":name".to_string());
                }
            }
            _ => out.push(segment_shape(segment)),
        }
    }
    let mut shaped = out.join("/");
    if let Some(query) = query {
        let keys: Vec<&str> = query
            .split('&')
            .filter_map(|pair| pair.split('=').next())
            .filter(|key| !key.is_empty())
            .collect();
        if !keys.is_empty() {
            shaped.push('?');
            shaped.push_str(&keys.join("&"));
        }
    }
    shaped
}

fn segment_shape(segment: &str) -> String {
    if !segment.is_empty() && segment.chars().all(|c| c.is_ascii_digit()) {
        return ":n".to_string();
    }
    if segment.len() >= 7 && segment.chars().all(|c| c.is_ascii_hexdigit()) {
        return ":sha".to_string();
    }
    segment.to_string()
}

const SKIPPED_NAMES: &[&str] = &["query", "nodes", "edges", "node", "pageInfo"];

pub(crate) fn graphql_shape(query: &str) -> String {
    let mut names: Vec<String> = Vec::new();
    let mutation = query.trim_start().starts_with("mutation");
    let mut depth = 0usize;
    let mut after_on = false;
    let mut chars = query.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            '"' => skip_string(&mut chars),
            _ if depth == 0 && (c.is_ascii_alphabetic() || c == '_') => {
                let mut end = start + c.len_utf8();
                while let Some(&(at, next)) = chars.peek() {
                    if !(next.is_ascii_alphanumeric() || next == '_') {
                        break;
                    }
                    end = at + next.len_utf8();
                    chars.next();
                }
                let name = query.get(start..end).unwrap_or_default();
                let opens = query
                    .get(end..)
                    .and_then(|rest| rest.trim_start().chars().next())
                    .is_some_and(|next| next == '{' || next == '(');
                let skip = after_on || SKIPPED_NAMES.contains(&name) || name == "mutation";
                after_on = name == "on";
                if opens
                    && !skip
                    && names.len() < SHAPE_NAMES_MAX
                    && !names.iter().any(|n| n == name)
                {
                    names.push(name.to_string());
                }
            }
            _ => {}
        }
    }
    let joined = names.join(".");
    if mutation {
        format!("mutation:{joined}")
    } else {
        joined
    }
}

fn skip_string(chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>) {
    let mut escaped = false;
    for (_, c) in chars.by_ref() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| (*arg).to_string()).collect()
    }

    #[test]
    fn a_porcelain_call_keeps_its_subcommand_and_field_list_and_hides_the_rest() {
        let shaped = shape(&args(&[
            "pr",
            "view",
            "2107",
            "--repo",
            "acme/widgets",
            "--json",
            "headRefOid",
            "--jq",
            ".headRefOid",
        ]));
        assert_eq!(
            shaped,
            "pr view <arg> --repo <v> --json headRefOid --jq <v>"
        );
    }

    #[test]
    fn a_pr_list_keeps_state_and_limit() {
        let shaped = shape(&args(&[
            "pr",
            "list",
            "--repo",
            "a/b",
            "--state",
            "open",
            "--json",
            "number,title",
            "--limit",
            "200",
        ]));
        assert_eq!(
            shaped,
            "pr list --repo <v> --state open --json number,title --limit 200"
        );
    }

    #[test]
    fn a_rest_endpoint_loses_owner_repo_numbers_shas_and_query_values() {
        assert_eq!(
            endpoint_shape("repos/acme/widgets/pulls/7/comments?per_page=100"),
            "repos/:owner/:repo/pulls/:n/comments?per_page"
        );
        assert_eq!(
            endpoint_shape("repos/acme/widgets/commits/0123456789abcdef0123456789abcdef01234567/check-runs?per_page=100"),
            "repos/:owner/:repo/commits/:sha/check-runs?per_page"
        );
        assert_eq!(
            endpoint_shape(
                "repos/acme/widgets/contents/.github/pull_request_template.md?ref=feat/x"
            ),
            "repos/:owner/:repo/contents/:path?ref"
        );
        assert_eq!(
            endpoint_shape("repos/acme/widgets/git/refs/heads/feat/secret-name"),
            "repos/:owner/:repo/git/refs/heads/:branch"
        );
        assert_eq!(endpoint_shape("user"), "user");
    }

    #[test]
    fn an_api_call_shapes_its_method_endpoint_and_fields() {
        let shaped = shape(&args(&[
            "api",
            "-X",
            "POST",
            "repos/acme/widgets/issues/9/comments",
            "-f",
            "body=a private comment",
        ]));
        assert_eq!(
            shaped,
            "api -X POST repos/:owner/:repo/issues/:n/comments -f body=<v>"
        );
    }

    #[test]
    fn a_graphql_query_is_named_by_its_selection_path_without_its_arguments() {
        let query = r#"query { repository(owner: "acme", name: "secret") { pullRequest(number: 7) { reviewThreads(first: 100) { nodes { isResolved comments(first: 100) { nodes { databaseId } } } } } } }"#;
        let shaped = shape(&args(&["api", "graphql", "-f", &format!("query={query}")]));
        assert_eq!(
            shaped,
            "api graphql -f query=repository.pullRequest.reviewThreads.comments"
        );
        assert!(!shaped.contains("acme") && !shaped.contains("secret"));
    }

    #[test]
    fn a_mutation_and_its_fragments_are_named_without_type_conditions() {
        let query =
            "mutation($id:ID!){resolveReviewThread(input:{threadId:$id}){thread{isResolved}}}";
        assert_eq!(graphql_shape(query), "mutation:resolveReviewThread.thread");
        let fragment = "query{node(id:$id){... on PullRequest{reviews(first:10){nodes{id}}}}}";
        assert_eq!(graphql_shape(fragment), "reviews");
    }

    fn record(ledger: &Ledger, at: u64, shape: &str, caller: Caller, outcome: Outcome) {
        let _ = ledger.record(
            at,
            shape.to_string(),
            caller,
            outcome,
            5,
            RateHeaders::default(),
        );
    }

    #[test]
    fn the_call_log_switch_gates_the_per_call_line() {
        let ledger = Ledger::default();
        let rate = RateHeaders {
            resource: Some("graphql".into()),
            used: Some(4_990),
            remaining: Some(10),
            reset: Some(1_800_000_000),
            retry_after: None,
        };
        let shaped = "api graphql -f query=repository.pullRequest";
        let off = ledger.record(
            1,
            shaped.into(),
            Caller::Background,
            Outcome::Ok,
            42,
            rate.clone(),
        );
        assert_eq!(off, None);
        ledger.set_call_log(true);
        let on = ledger.record(2, shaped.into(), Caller::Background, Outcome::Ok, 42, rate);
        assert_eq!(
            on.as_deref(),
            Some("gh call at=2 caller=background outcome=ok ms=42 shape=api graphql -f query=repository.pullRequest resource=graphql used=4990 remaining=10 reset=1800000000")
        );
        ledger.set_call_log(false);
        let held = GhError::RateLimited {
            reset_epoch_secs: Some(9),
            kind: crate::RateKind::Exhausted,
            message: String::new(),
        };
        assert_eq!(
            ledger.record_held(3, &args(&["pr", "checks"]), Caller::User, &held),
            None
        );
        assert_eq!(ledger.report(4).recent_calls.len(), 3);
    }

    #[test]
    fn the_report_counts_per_shape_and_caller_and_keeps_the_last_calls() {
        let ledger = Ledger::default();
        for i in 0..(RING_LEN as u64 + 10) {
            record(
                &ledger,
                7_200 + i % 60,
                "pr checks",
                Caller::Background,
                Outcome::Ok,
            );
        }
        record(
            &ledger,
            7_260,
            "pr view",
            Caller::User,
            Outcome::RateLimited,
        );
        record(&ledger, 7_261, "pr view", Caller::Background, Outcome::Held);
        let report = ledger.report(7_300);
        assert_eq!(report.top_shapes[0].shape, "pr checks");
        assert_eq!(report.top_shapes[0].tally.count, RING_LEN as u64 + 10);
        assert_eq!(report.top_shapes.len(), 3);
        assert_eq!(report.recent_calls.len(), REPORTED_CALLS);
        assert_eq!(
            report.recent_calls.last().map(|c| c.outcome),
            Some(Outcome::Held)
        );
        assert_eq!(report.hour_started_at, 7_200);
    }

    #[test]
    fn a_new_hour_moves_the_counts_to_the_previous_hour() {
        let ledger = Ledger::default();
        record(&ledger, 3_700, "pr list", Caller::Background, Outcome::Ok);
        record(&ledger, 7_300, "pr view", Caller::User, Outcome::Ok);
        let report = ledger.report(7_301);
        assert_eq!(report.top_shapes.len(), 1);
        assert_eq!(report.top_shapes[0].shape, "pr view");
        assert_eq!(report.previous_hour_started_at, Some(3_600));
        assert_eq!(report.previous_hour_top_shapes[0].shape, "pr list");
    }

    #[test]
    fn a_call_that_finishes_out_of_order_counts_in_its_own_hour() {
        let ledger = Ledger::default();
        record(&ledger, 3_700, "pr list", Caller::Background, Outcome::Ok);
        record(&ledger, 7_300, "pr view", Caller::User, Outcome::Ok);
        record(&ledger, 7_199, "pr checks", Caller::Background, Outcome::Ok);
        record(&ledger, 100, "pr diff", Caller::User, Outcome::Ok);
        record(&ledger, 7_310, "pr view", Caller::User, Outcome::Ok);
        let report = ledger.report(7_320);
        assert_eq!(report.hour_started_at, 7_200);
        let current: Vec<_> = report
            .top_shapes
            .iter()
            .map(|row| (row.shape.as_str(), row.tally.count))
            .collect();
        assert_eq!(current, [("pr view", 2)]);
        assert_eq!(report.previous_hour_started_at, Some(3_600));
        let previous: Vec<_> = report
            .previous_hour_top_shapes
            .iter()
            .map(|row| row.shape.as_str())
            .collect();
        assert_eq!(previous, ["pr checks", "pr list"]);
        assert_eq!(report.recent_calls.len(), 5);
    }

    #[test]
    fn an_idle_hour_does_not_pass_old_counts_off_as_this_hour() {
        let ledger = Ledger::default();
        record(&ledger, 3_700, "pr list", Caller::Background, Outcome::Ok);
        assert!(ledger.top(3_800, 3).contains("pr list x1"));

        let next = ledger.report(7_300);
        assert_eq!(next.hour_started_at, 7_200);
        assert!(next.top_shapes.is_empty());
        assert_eq!(next.previous_hour_started_at, Some(3_600));
        assert_eq!(next.previous_hour_top_shapes[0].shape, "pr list");
        assert_eq!(ledger.top(7_300, 3), "none");

        let later = ledger.report(11_000);
        assert_eq!(later.hour_started_at, 10_800);
        assert!(later.top_shapes.is_empty());
        assert_eq!(later.previous_hour_started_at, None);
        assert!(later.previous_hour_top_shapes.is_empty());
        assert_eq!(ledger.top(11_000, 3), "none");

        record(&ledger, 11_000, "pr view", Caller::User, Outcome::Ok);
        let rolled = ledger.report(11_001);
        assert_eq!(rolled.top_shapes[0].shape, "pr view");
        assert_eq!(rolled.previous_hour_started_at, None);
    }

    #[test]
    fn a_header_keeps_its_name_and_only_accept_keeps_its_value() {
        let shaped = shape(&args(&[
            "api",
            "-H",
            "Authorization: token secret",
            "-H",
            "Accept: application/vnd.github.v3.diff",
            "--header=X-Custom: private",
            "user",
        ]));
        assert_eq!(
            shaped,
            "api -H Authorization:<v> -H Accept: application/vnd.github.v3.diff --header X-Custom:<v> user"
        );
        assert!(!shaped.contains("secret") && !shaped.contains("private"));
    }

    #[test]
    fn a_minute_closes_once_with_the_points_spent_since_the_last_sample() {
        let ledger = Ledger::default();
        assert!(!ledger.minute_due(100));
        assert_eq!(ledger.close_minute(100, None), None);
        record(&ledger, 100, "pr checks", Caller::Background, Outcome::Ok);
        assert!(!ledger.minute_due(150));
        assert!(ledger.minute_due(160));
        let bucket = |used| Bucket {
            limit: 5_000,
            used,
            remaining: 5_000 - used,
            reset: 9_000,
        };
        let first = RateSample {
            at: 160,
            graphql: Some(bucket(100)),
            ..RateSample::default()
        };
        let line = ledger.close_minute(160, Some(first));
        assert!(
            line.as_deref()
                .is_some_and(|l| l.contains("graphql 100/5000")),
            "{line:?}"
        );
        assert!(!ledger.minute_due(400));
        record(&ledger, 220, "pr checks", Caller::Background, Outcome::Ok);
        record(&ledger, 221, "pr checks", Caller::Background, Outcome::Ok);
        let second = RateSample {
            at: 280,
            graphql: Some(bucket(130)),
            ..RateSample::default()
        };
        let line = ledger.close_minute(280, Some(second)).unwrap_or_default();
        assert!(line.contains("2 calls"), "{line}");
        assert!(line.contains("(+30)"), "{line}");
        let samples = ledger.report(300).rate_limit_samples;
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[1].calls_since_last, 2);
    }

    #[test]
    fn the_graphql_budget_left_is_the_latest_sample_or_header_until_its_reset() {
        let ledger = Ledger::default();
        assert_eq!(ledger.graphql_left(100), None);
        let headers = |resource: &str, used| RateHeaders {
            resource: Some(resource.into()),
            used: Some(used),
            remaining: Some(5_000 - used),
            reset: Some(9_000),
            retry_after: None,
        };
        let _ = ledger.record(
            100,
            "api repos".into(),
            Caller::User,
            Outcome::Ok,
            5,
            headers("core", 4_000),
        );
        assert_eq!(ledger.graphql_left(100), None);
        let _ = ledger.record(
            110,
            "api graphql".into(),
            Caller::Background,
            Outcome::Ok,
            5,
            headers("graphql", 1_000),
        );
        assert_eq!(ledger.graphql_left(110).map(|b| b.remaining), Some(4_000));
        assert_eq!(ledger.graphql_left(110).map(|b| b.limit), Some(5_000));
        let sample = RateSample {
            at: 170,
            graphql: Some(Bucket {
                limit: 5_000,
                used: 4_700,
                remaining: 300,
                reset: 9_000,
            }),
            ..RateSample::default()
        };
        let _ = ledger.close_minute(170, Some(sample));
        assert_eq!(ledger.graphql_left(170).map(|b| b.remaining), Some(300));
        assert_eq!(ledger.graphql_left(9_000), None);
    }

    #[test]
    fn a_rate_limit_sample_parses_the_three_buckets() {
        let body =
            br#"{"resources":{"core":{"limit":5000,"used":92,"remaining":4908,"reset":1800000000},
            "graphql":{"limit":5000,"used":5000,"remaining":0,"reset":1800000100},
            "search":{"limit":30,"used":0,"remaining":30,"reset":1800000060}}}"#;
        let sample = RateSample::parse(10, body).unwrap();
        assert_eq!(sample.graphql.map(|b| b.used), Some(5_000));
        assert_eq!(sample.core.map(|b| b.remaining), Some(4_908));
        assert_eq!(sample.search.map(|b| b.limit), Some(30));
    }
}

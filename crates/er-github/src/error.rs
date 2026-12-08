use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateKind {
    Exhausted,
    SlowDown,
    OverBudget,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GhError {
    NotInstalled,
    Timeout,
    Unauthenticated {
        message: String,
    },
    NotFound {
        message: String,
    },
    Forbidden {
        message: String,
    },
    RateLimited {
        reset_epoch_secs: Option<u64>,
        kind: RateKind,
        message: String,
    },
    TooLarge {
        message: String,
    },
    Conflict {
        message: String,
    },
    Unprocessable {
        message: String,
    },
    Network {
        message: String,
    },
    Tool {
        status: i32,
        stderr: String,
    },
    Local {
        message: String,
    },
}

impl fmt::Display for GhError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInstalled => write!(
                f,
                "GitHub CLI (`gh`) not found on PATH. Install it (https://cli.github.com) \
                 and ensure it is on PATH for GUI apps (e.g. /opt/homebrew/bin)."
            ),
            Self::Timeout => write!(f, "GitHub CLI (`gh`) timed out after 10s."),
            Self::Unauthenticated { message }
            | Self::NotFound { message }
            | Self::Forbidden { message }
            | Self::TooLarge { message }
            | Self::Conflict { message }
            | Self::Unprocessable { message }
            | Self::Network { message }
            | Self::Local { message } => write!(f, "{message}"),
            Self::RateLimited {
                reset_epoch_secs,
                kind,
                ..
            } => rate_limited(f, *kind, *reset_epoch_secs),
            Self::Tool { stderr, .. } if stderr.trim().is_empty() => {
                write!(f, "gh exited with an error")
            }
            Self::Tool { stderr, .. } => write!(f, "{}", stderr.trim()),
        }
    }
}

fn rate_limited(f: &mut fmt::Formatter<'_>, kind: RateKind, reset: Option<u64>) -> fmt::Result {
    match (kind, reset) {
        (RateKind::Exhausted, reset) => match reset.and_then(|at| local_clock(at, "%H:%M")) {
            Some(at) => write!(f, "GitHub rate limit reached, resets at {at}."),
            None => write!(f, "GitHub rate limit reached, try again later."),
        },
        (RateKind::SlowDown, reset) => match reset.and_then(|at| local_clock(at, "%H:%M:%S")) {
            Some(at) => write!(f, "GitHub asked er to slow down, try again after {at}."),
            None => write!(
                f,
                "GitHub asked er to slow down, try again in a minute or two."
            ),
        },
        (RateKind::OverBudget, reset) => match reset.and_then(|at| local_clock(at, "%H:%M:%S")) {
            Some(at) => write!(
                f,
                "Automatic GitHub refreshes are over er's own limit until {at}."
            ),
            None => write!(f, "Automatic GitHub refreshes are over er's own limit."),
        },
    }
}

pub(crate) fn local_clock(epoch_secs: u64, format: &str) -> Option<String> {
    let at = chrono::DateTime::from_timestamp(i64::try_from(epoch_secs).ok()?, 0)?;
    Some(at.with_timezone(&chrono::Local).format(format).to_string())
}

impl std::error::Error for GhError {}

impl From<anyhow::Error> for GhError {
    fn from(error: anyhow::Error) -> Self {
        match error.downcast::<GhError>() {
            Ok(gh) => gh,
            Err(error) => Self::Local {
                message: error.to_string(),
            },
        }
    }
}

use std::fmt;
use std::time::Duration;

pub const REPLY_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceError {
    Disconnected,
    Timeout(Duration),
    Failed(String),
    Stale(String),
    Github(er_github::GhError),
    RoundRefused(crate::review_flow::driver::RoundRefused),
    CostLimit(String),
}

impl fmt::Display for WorkspaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disconnected => write!(f, "workspace actor disconnected"),
            Self::Timeout(timeout) => {
                write!(f, "workspace actor did not reply within {timeout:?}")
            }
            Self::Failed(message) | Self::Stale(message) | Self::CostLimit(message) => {
                write!(f, "{message}")
            }
            Self::Github(error) => write!(f, "{error}"),
            Self::RoundRefused(refused) => write!(f, "{refused}"),
        }
    }
}

impl From<er_github::GhError> for WorkspaceError {
    fn from(error: er_github::GhError) -> Self {
        Self::Github(error)
    }
}

impl std::error::Error for WorkspaceError {}

impl From<WorkspaceError> for er_protocol::ErError {
    fn from(error: WorkspaceError) -> Self {
        use er_protocol::ErErrorKind;

        let kind = match &error {
            WorkspaceError::Disconnected => ErErrorKind::Disconnected,
            WorkspaceError::Timeout(_) => ErErrorKind::Timeout,
            WorkspaceError::Failed(_) | WorkspaceError::RoundRefused(_) => ErErrorKind::Refused,
            WorkspaceError::Stale(_) => ErErrorKind::Stale,
            WorkspaceError::CostLimit(_) => ErErrorKind::CostLimit,
            WorkspaceError::Github(_) => ErErrorKind::Github,
        };
        Self {
            kind,
            message: error.to_string(),
        }
    }
}

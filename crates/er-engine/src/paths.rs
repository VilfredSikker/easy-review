#[derive(Clone, Debug)]
pub enum ErRoot {
    RepoLocal(String),
    Managed {
        agent_dir: String,
        session_dir: String,
    },
}

impl ErRoot {
    pub fn er_dir(&self) -> String {
        match self {
            Self::RepoLocal(repo_root) => format!("{repo_root}/.er"),
            Self::Managed { agent_dir, .. } => agent_dir.clone(),
        }
    }

    pub fn session_path(&self) -> String {
        match self {
            Self::RepoLocal(repo_root) => format!("{repo_root}/.er/session.json"),
            Self::Managed { session_dir, .. } => format!("{session_dir}/session.json"),
        }
    }

    pub fn reviewed_path(&self) -> String {
        match self {
            Self::RepoLocal(repo_root) => format!("{repo_root}/.er/reviewed"),
            Self::Managed { session_dir, .. } => format!("{session_dir}/reviewed"),
        }
    }

    pub fn snapshots_dir(&self) -> String {
        format!("{}/snapshots", self.er_dir())
    }

    pub fn debug_log_path(&self) -> String {
        format!("{}/debug-agent.log", self.er_dir())
    }
}

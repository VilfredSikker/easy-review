use std::sync::Arc;

use crate::{default_handle, FakeGitHub, GitHub};
use er_git::{CliGit, FakeGit, Git};

#[derive(Clone)]
pub struct Ports {
    pub git: Arc<dyn Git>,
    pub github: Arc<dyn GitHub>,
}

impl Ports {
    pub fn cli() -> Self {
        Self {
            git: Arc::new(CliGit),
            github: default_handle(),
        }
    }

    pub fn for_test() -> Self {
        Self {
            git: Arc::new(FakeGit::default()),
            github: Arc::new(FakeGitHub::default()),
        }
    }

    pub fn with_git(git: Arc<dyn Git>) -> Self {
        Self {
            git,
            github: Arc::new(FakeGitHub::default()),
        }
    }

    pub fn with_github(github: Arc<dyn GitHub>) -> Self {
        Self {
            git: Arc::new(FakeGit::default()),
            github,
        }
    }
}

impl Ports {
    #[must_use]
    pub fn background(&self) -> Self {
        Self {
            git: Arc::clone(&self.git),
            github: self.github.background(),
        }
    }
}

impl std::fmt::Debug for Ports {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ports").finish_non_exhaustive()
    }
}

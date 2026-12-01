use std::path::PathBuf;

use clap::Parser;

use crate::report::OutputFormat;
use crate::{Opts, DEFAULT_THRESHOLD};

#[derive(Parser, Debug)]
#[command(name = "er-crap", version, about, long_about = None)]
pub struct Cli {
    #[arg(
        long,
        value_name = "FILE",
        help = "LCOV coverage report (from `cargo llvm-cov --lcov`)"
    )]
    pub lcov: Option<PathBuf>,

    #[arg(
        long,
        value_name = "PATH",
        default_value = ".",
        help = "Root directory(ies) to walk for `.rs` files (repeatable; default `.`). Scope to the crates a coverage run measured so functions outside it are not scored as pessimistically 0%-covered"
    )]
    pub path: Vec<PathBuf>,

    #[arg(
        long,
        default_value_t = DEFAULT_THRESHOLD,
        help = "Score above which a function is flagged as CRAPpy"
    )]
    pub threshold: f64,

    #[arg(
        long,
        help = "Exit 1 when any function exceeds the threshold (CI gate)"
    )]
    pub fail_above: bool,

    #[arg(long, value_enum, default_value_t = OutputFormat::Human, help = "Output format")]
    pub format: OutputFormat,

    #[arg(long, help = "Print only the aggregate summary (human format only)")]
    pub summary: bool,
}

impl From<Cli> for Opts {
    fn from(cli: Cli) -> Self {
        Self {
            lcov_path: cli.lcov,
            path: cli.path,
            threshold: cli.threshold,
            fail_above: cli.fail_above,
            format: cli.format,
            summary: cli.summary,
        }
    }
}

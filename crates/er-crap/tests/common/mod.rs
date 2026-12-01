#![allow(
    dead_code,
    reason = "each test binary uses a different subset of these helpers"
)]
#![expect(
    clippy::unwrap_used,
    reason = "test scaffolding: a fixture that cannot be written must fail the test loudly"
)]

use std::fs;
use std::path::Path;

use er_crap::report::OutputFormat;
use er_crap::Opts;

pub fn write_fixture(dir: &Path, name: &str) {
    let (rs, lcov) = match name {
        "clean" => (
            include_str!("../fixtures/clean.rs"),
            include_str!("../fixtures/clean.lcov"),
        ),
        "crappy" => (
            include_str!("../fixtures/crappy.rs"),
            include_str!("../fixtures/crappy.lcov"),
        ),
        "boundary" => (
            include_str!("../fixtures/boundary.rs"),
            include_str!("../fixtures/boundary.lcov"),
        ),
        _ => panic!("unknown fixture: {name}"),
    };
    fs::write(dir.join(format!("{name}.rs")), rs).unwrap();
    fs::write(dir.join(format!("{name}.lcov")), lcov).unwrap();
}

pub fn opts(dir: &Path, lcov: &str, fail_above: bool) -> Opts {
    Opts {
        lcov_path: Some(dir.join(lcov)),
        path: vec![dir.to_path_buf()],
        threshold: 30.0,
        fail_above,
        format: OutputFormat::Json,
        summary: false,
    }
}

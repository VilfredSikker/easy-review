//! er-tui builds on the service alone: no feature brings a second build back.

#[test]
fn the_manifest_names_no_v1_service_feature() {
    let manifest = include_str!("../Cargo.toml");
    assert!(
        !manifest.contains("v1-service"),
        "er-tui's Cargo.toml names v1-service"
    );
}

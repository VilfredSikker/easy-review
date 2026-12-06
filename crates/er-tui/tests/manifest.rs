//! er-tui builds on the service alone: no feature brings a second build
//! back, and no dependency table of any kind names er-engine.

use toml::Value;

#[test]
fn the_manifest_names_no_v1_service_feature() {
    let manifest = include_str!("../Cargo.toml");
    assert!(
        !manifest.contains("v1-service"),
        "er-tui's Cargo.toml names v1-service"
    );
}

#[test]
fn no_dependency_table_names_er_engine() -> anyhow::Result<()> {
    let manifest: Value = toml::from_str(include_str!("../Cargo.toml"))?;
    let kinds = ["dependencies", "dev-dependencies", "build-dependencies"];
    let mut roots = vec![&manifest];
    if let Some(targets) = manifest.get("target").and_then(Value::as_table) {
        roots.extend(targets.values());
    }
    let engines: Vec<&Value> = roots
        .into_iter()
        .flat_map(|root| {
            kinds
                .iter()
                .filter_map(|kind| root.get(*kind)?.get("er-engine"))
        })
        .collect();
    assert!(engines.is_empty(), "{engines:?}");
    Ok(())
}

//! The service's own graph stays headless: the front ends' `watch` feature is
//! off unless a front end turns it on, and the highlighter is the TUI's own.

use toml::Value;

#[test]
fn no_default_feature_turns_on_a_front_end_effect() -> anyhow::Result<()> {
    let manifest: Value = toml::from_str(include_str!("../Cargo.toml"))?;
    let features = manifest.get("features").and_then(Value::as_table);
    let features = features.ok_or_else(|| anyhow::anyhow!("no [features]"))?;
    let turns_on = features.get("watch").and_then(Value::as_array);
    let turns_on = turns_on.map(Vec::as_slice).unwrap_or_default();
    assert_eq!(
        turns_on,
        [
            Value::from("dep:notify"),
            Value::from("dep:notify-debouncer-mini")
        ],
        "watch"
    );
    assert!(features.get("highlight").is_none(), "{features:?}");
    let defaults = features.get("default").and_then(Value::as_array);
    for feature in defaults.map(Vec::as_slice).unwrap_or_default() {
        let feature = feature.as_str().unwrap_or_default();
        assert!(
            !["watch", "dep:notify", "dep:notify-debouncer-mini"].contains(&feature),
            "default names {feature}"
        );
    }
    for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
        let engine = manifest.get(table).and_then(|deps| deps.get("er-engine"));
        assert!(
            engine.is_none(),
            "er-service depends on er-engine in {table}: {engine:?}"
        );
    }
    Ok(())
}

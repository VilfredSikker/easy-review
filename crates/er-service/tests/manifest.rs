//! The service's own graph stays headless: the front ends' `watch` and
//! `highlight` features are off unless a front end turns them on.

use toml::Value;

#[test]
fn no_default_feature_turns_on_a_front_end_effect() -> anyhow::Result<()> {
    let manifest: Value = toml::from_str(include_str!("../Cargo.toml"))?;
    let features = manifest.get("features").and_then(Value::as_table);
    let features = features.ok_or_else(|| anyhow::anyhow!("no [features]"))?;
    for (name, engine) in [
        ("watch", "er-engine/watch"),
        ("highlight", "er-engine/highlight"),
    ] {
        let turns_on = features.get(name).and_then(Value::as_array);
        let turns_on = turns_on.map(Vec::as_slice).unwrap_or_default();
        assert_eq!(turns_on, [Value::from(engine)], "{name}");
    }
    let defaults = features.get("default").and_then(Value::as_array);
    for feature in defaults.map(Vec::as_slice).unwrap_or_default() {
        let feature = feature.as_str().unwrap_or_default();
        assert!(
            ![
                "watch",
                "highlight",
                "er-engine/watch",
                "er-engine/highlight"
            ]
            .contains(&feature),
            "default names {feature}"
        );
    }
    let engine = manifest
        .get("dependencies")
        .and_then(|deps| deps.get("er-engine"));
    let off = engine.and_then(|engine| engine.get("default-features"));
    assert_eq!(off.and_then(Value::as_bool), Some(false), "{engine:?}");
    Ok(())
}

use er_service::front_end::store_registry::Registry;

pub fn registry() -> Registry {
    let mut registry = er_service::front_end::store_registry::registry();
    #[expect(
        clippy::expect_used,
        reason = "every kind is statically registered once; a duplicate fails the register test"
    )]
    {
        er_service::app_records::register_desktop_kinds(&mut registry)
            .expect("the desktop kinds register once");
    }
    registry
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESKTOP_KINDS: &[(&str, &str)] = &[
        ("gh-status-cache.json", "gh-status-cache"),
        ("inbox.json", "inbox"),
        ("pr-cache.json", "pr-cache"),
    ];

    #[test]
    fn the_desktop_composition_adds_its_three_records() {
        let registry = registry();
        for (file, kind) in er_service::store_registry::expected_kinds() {
            assert_eq!(
                registry.kind_for(std::path::Path::new(file)),
                Some(*kind),
                "{file}"
            );
        }
        for (file, kind) in DESKTOP_KINDS {
            assert_eq!(
                registry.kind_for(std::path::Path::new(file)),
                Some(*kind),
                "{file}"
            );
        }
    }

    #[test]
    fn the_shared_composition_does_not_claim_desktop_kinds() {
        let shared = er_service::store_registry::registry();
        for (file, _) in DESKTOP_KINDS {
            assert_eq!(shared.kind_for(std::path::Path::new(file)), None, "{file}");
        }
    }
}

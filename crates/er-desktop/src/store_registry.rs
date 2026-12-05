//! The desktop's artifact registry: er-service's shared composition plus the three
//! app records this front end alone writes.
//!
//! The three are desktop-only state (D20), so they stay out of the shared er-service
//! composition the TUI and MCP use. er-service holds them and their
//! registration; only this composition calls it.

use er_service::front_end::store_registry::Registry;

/// The registry every desktop store read and write goes through.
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

    /// The desktop-only kinds, as `(file, kind)`.
    const DESKTOP_KINDS: &[(&str, &str)] = &[
        ("gh-status-cache.json", "gh-status-cache"),
        ("inbox.json", "inbox"),
        ("pr-cache.json", "pr-cache"),
    ];

    /// The desktop composition is the shared table plus its three records, and
    /// each kind resolves to its file.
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

    /// The desktop kinds are not in the shared composition: the TUI and MCP
    /// must not claim them.
    #[test]
    fn the_shared_composition_does_not_claim_desktop_kinds() {
        let shared = er_service::store_registry::registry();
        for (file, _) in DESKTOP_KINDS {
            assert_eq!(shared.kind_for(std::path::Path::new(file)), None, "{file}");
        }
    }
}

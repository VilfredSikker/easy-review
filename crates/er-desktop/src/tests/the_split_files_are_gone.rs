use std::path::Path;

#[test]
fn route_helpers_and_page_view_stay_gone() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for gone in ["route_helpers.rs", "route_helpers", "page_view.rs"] {
        assert!(
            !src.join(gone).exists(),
            "src/{gone} is back; put the helper with its caller"
        );
    }
}

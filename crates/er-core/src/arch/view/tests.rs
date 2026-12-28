use super::*;
use serde_json::json;

fn ledger() -> ArchFacts {
    let doc = json!({
        "format": "er-arch/1",
        "repo": { "commit": "4f2c9a1d8e4f2c9a1d8e4f2c9a1d8e4f2c9a1d8e" },
        "model": {
            "source": "declared",
            "layers": ["Front", "Service", "Core"],
            "rules": {
                "ports": { "disk": "core", "service:stripe": "api" },
                "exceptions": [{ "from": "core", "to": "web" }]
            }
        },
        "parts": [
            { "id": "web", "name": "Web app", "layer": "Front", "paths": ["apps/web/**"] },
            { "id": "api", "name": "API service", "layer": "Service", "paths": ["services/api/**", "services/api-sdk/*.ts"] },
            { "id": "core", "name": "ledger-core", "layer": "Core", "paths": ["packages/core/**"] }
        ],
        "externals": [{ "id": "x-disk" }, { "id": "x-svc-stripe", "name": "Stripe" }],
        "files": [
            ["apps/web/main.ts", "web", 40, 0, "", "js"],
            ["services/api/post.ts", "api", 40, 0, "", "js"],
            ["services/api/refund.ts", "api", 40, 0, "", "js"],
            ["services/api/settle.ts", "api", 40, 0, "", "js"],
            ["packages/core/journal.ts", "core", 40, 0, "", "js"],
            ["packages/core/hooks.ts", "core", 40, 0, "", "js"],
            ["packages/core/refund-hooks.ts", "core", 40, 0, "", "js"]
        ],
        "edges": [
            [0, 1, "import", 0, 2, [], [4, 9], 0],
            [1, 4, "import", 0, 3, [], [1, 2, 3], 0],
            [2, 4, "import", 0, 1, [], [5], 0],
            [3, 4, "import", 0, 2, [], [7, 8], 0],
            [3, 4, "import", 1, 4, [], [90], 0],
            [5, 1, "import", 0, 1, [], [12], 0],
            [6, 0, "import", 0, 1, [], [3], 0],
            [1, 0, "ipc", 0, 1, [], [20], 0]
        ]
    });
    ArchFacts::parse(&doc.to_string()).unwrap()
}

fn link<'a>(links: &'a [PartLink], from: &str, to: &str) -> &'a PartLink {
    links
        .iter()
        .find(|link| link.from == from && link.to == to)
        .unwrap()
}

fn site(path: &str, line: u64) -> Site {
    Site {
        path: path.to_string(),
        line,
    }
}

#[test]
fn parts_carry_their_path_globs() {
    let parts = parts(&ledger());
    let api = parts.iter().find(|part| part.id == "api").unwrap();
    assert_eq!(api.paths, ["services/api/**", "services/api-sdk/*.ts"]);
    assert_eq!(api.rank, 1);
}

#[test]
fn a_link_keeps_its_busiest_files_sites_first_and_at_most_five() {
    let links = links(&ledger());
    let down = link(&links, "api", "core");
    assert_eq!(down.references, 6);
    assert_eq!(
        down.sites,
        [
            site("services/api/post.ts", 1),
            site("services/api/settle.ts", 7),
            site("services/api/refund.ts", 5),
            site("services/api/post.ts", 2),
            site("services/api/settle.ts", 8),
        ]
    );
    assert!(!down.sites.contains(&site("services/api/settle.ts", 90)));
    assert_eq!(down.direction, Some(Direction::Down));
    assert!(!down.allowed);
}

#[test]
fn an_upward_link_is_allowed_only_by_an_exception_or_as_a_request() {
    let links = links(&ledger());
    let up = link(&links, "core", "api");
    assert_eq!(up.direction, Some(Direction::Up));
    assert!(!up.allowed);
    assert_eq!(up.sites, [site("packages/core/hooks.ts", 12)]);
    let excepted = link(&links, "core", "web");
    assert_eq!(excepted.direction, Some(Direction::Up));
    assert!(excepted.allowed);
    let request = link(&links, "api", "web");
    assert_eq!(request.direction, Some(Direction::Up));
    assert!(request.allowed);
    assert_eq!(link(&links, "web", "api").direction, Some(Direction::Down));
}

#[test]
fn declared_ports_name_the_outside_system_and_the_part() {
    let facts = ledger();
    assert!(layers_declared(&facts));
    assert_eq!(
        declared_ports(&facts),
        [
            DeclaredPort {
                system: "x-disk".into(),
                part: "core".into(),
            },
            DeclaredPort {
                system: "x-svc-stripe".into(),
                part: "api".into(),
            },
        ]
    );
}

#[test]
fn outside_systems_carry_the_extractors_name_and_skip_a_nameless_one() {
    assert_eq!(
        outside_systems(&ledger()),
        [OutsideSystem {
            id: "x-svc-stripe".into(),
            name: "Stripe".into(),
        }]
    );
}

#[test]
fn a_file_search_puts_name_matches_first_and_says_when_it_cut_the_list() {
    let index = FileIndex::new(&ledger());
    let found = index.find("Refund", 5);
    let paths: Vec<(&str, &str)> = found
        .files
        .iter()
        .map(|hit| (hit.path.as_str(), hit.part.as_str()))
        .collect();
    assert_eq!(
        paths,
        [
            ("services/api/refund.ts", "api"),
            ("packages/core/refund-hooks.ts", "core"),
        ]
    );
    assert!(!found.more);
    let cut = index.find("services/api", 2);
    assert_eq!(cut.files.len(), 2);
    assert!(cut.more);
    assert_eq!(index.find("  ", 5), FileHits::default());
    assert_eq!(index.find("refund", 0), FileHits::default());
}

use super::graph::Graph;
use super::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

const DECLARED: &str = include_str!("fixtures/declared.er-arch.json");
const DECLARED_LABELS: &str = include_str!("fixtures/declared.labels.json");
const INFERRED: &str = include_str!("fixtures/inferred.er-arch.json");
const INFERRED_LABELS: &str = include_str!("fixtures/inferred.labels.json");
const RELEASE: &str = include_str!("fixtures/release.er-arch.json");
const MAIN: &str = include_str!("fixtures/main.er-arch.json");
const PINNED_EXTRACTOR: &str = "2026.12.25.1";

fn parsed(json: &str) -> ArchFacts {
    ArchFacts::parse(json).unwrap()
}

fn folder_paths(folders: &[UnreferencedFolder]) -> Vec<&str> {
    let mut paths: Vec<&str> = folders
        .iter()
        .flat_map(|f| f.files.iter().map(|f| f.path.as_str()))
        .collect();
    paths.sort_unstable();
    paths
}

fn status_name(status: LayeringStatus) -> &'static str {
    match status {
        LayeringStatus::Holds => "holds",
        LayeringStatus::Partly => "partly",
        LayeringStatus::Against => "against",
    }
}

fn labels_of(facts: &ArchFacts) -> Value {
    let found = findings(facts);
    let graph = Graph::new(facts);
    let references: Vec<Value> = graph
        .references
        .iter()
        .map(|r| {
            let direction = match r.direction {
                Direction::Down => "down",
                Direction::Skip => "skip",
                Direction::Side => "side",
                Direction::Up => "up",
            };
            json!({"from": r.from, "to": r.to, "weight": r.weight, "direction": direction,
                   "onPurpose": r.on_purpose, "request": r.request})
        })
        .collect();
    let mut bypasses: Vec<(String, String)> = found
        .port_bypasses
        .iter()
        .map(|b| (graph::top(&b.from).to_string(), b.to.clone()))
        .collect();
    bypasses.sort();
    bypasses.dedup();
    json!({
        "layering": found.layering.map(|l| status_name(l.status)),
        "central": found.central_parts.iter()
            .map(|c| json!({"part": c.part, "tooBig": c.too_big})).collect::<Vec<_>>(),
        "references": references,
        "bypasses": bypasses.iter()
            .map(|(from, to)| json!({"from": from, "to": to})).collect::<Vec<_>>(),
        "dead": folder_paths(&found.unreferenced.dead),
        "checkFirst": folder_paths(&found.unreferenced.check_first),
    })
}

fn sorted_references(mut labels: Value) -> Value {
    if let Some(rows) = labels.get_mut("references").and_then(Value::as_array_mut) {
        rows.sort_by_key(|row| (row["from"].to_string(), row["to"].to_string()));
    }
    labels
}

#[test]
fn the_findings_match_what_the_map_page_labels_on_the_same_facts() {
    for (facts, labels) in [(DECLARED, DECLARED_LABELS), (INFERRED, INFERRED_LABELS)] {
        let expected: Value = serde_json::from_str(labels).unwrap();
        assert_eq!(
            sorted_references(labels_of(&parsed(facts))),
            sorted_references(expected)
        );
    }
}

#[test]
fn the_fixtures_come_from_the_pinned_extractor() {
    for json in [DECLARED, INFERRED, RELEASE, MAIN] {
        assert_eq!(parsed(json).extractor_version, PINNED_EXTRACTOR);
    }
}

#[test]
fn routes_give_each_file_the_part_the_extractor_gave_it() {
    for json in [DECLARED, INFERRED] {
        let facts = parsed(json);
        for file in &facts.files {
            assert_eq!(
                facts.owner_of(&file.path),
                Some(file.part.as_str()),
                "{}",
                file.path
            );
        }
    }
}

#[test]
fn layering_is_judged_on_the_ledger_fixture() {
    let layering = findings(&parsed(DECLARED)).layering.unwrap();
    assert_eq!(layering.status, LayeringStatus::Partly);
    assert!(layering.declared);
    assert!(layering.up_share > 0.02 && layering.up_share <= 0.1);
    assert!(layering.up > 0 && layering.up < layering.references);
    assert_eq!(findings(&parsed(INFERRED)).layering, None);
}

#[test]
fn the_ledger_service_is_central_but_not_too_big() {
    let central = findings(&parsed(DECLARED)).central_parts;
    let [ledger] = central.as_slice() else {
        panic!("{central:?}");
    };
    assert_eq!(ledger.part, "ledger");
    assert!(!ledger.too_big);
    assert!(ledger.reference_share >= 0.25 && ledger.code_share < 0.25);
}

#[test]
fn a_port_bypass_names_the_files_and_honours_path_exceptions_owners_and_tools() {
    let bypasses = findings(&parsed(DECLARED)).port_bypasses;
    let rows: Vec<(&str, &str, &str, Vec<&str>)> = bypasses
        .iter()
        .map(|b| {
            let files = b.files.iter().map(String::as_str).collect();
            (b.from.as_str(), b.to.as_str(), b.port.as_str(), files)
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("cli", "x-disk", "store", vec!["src/cli/run.ts"]),
            ("ledger", "x-disk", "store", vec!["src/ledger/post.ts"]),
            ("ledger", "x-proc-git", "git", vec!["src/ledger/post.ts"]),
            ("web", "x-svc-stripe", "pay", vec!["src/web/main.ts"]),
        ]
    );
}

#[test]
fn unreferenced_folders_split_into_dead_and_check_first() {
    let found = findings(&parsed(DECLARED)).unreferenced;
    let folders = |list: &[UnreferencedFolder]| -> Vec<String> {
        list.iter().map(|f| f.folder.clone()).collect()
    };
    assert_eq!(folders(&found.dead), ["src/ledger"]);
    assert_eq!(
        folders(&found.check_first),
        ["src/core", "src/web", "src/web/legacy", "src/web/routes"]
    );
}

fn facts_of(parts: &[(&str, &str, u64)], edges: &[(usize, Value, &str, u64)]) -> ArchFacts {
    let part_rows: Vec<Value> = parts
        .iter()
        .map(|(id, layer, _)| json!({"id": id, "layer": layer, "paths": [format!("{id}/**")]}))
        .collect();
    let files: Vec<Value> = parts
        .iter()
        .map(|(id, _, lines)| json!([format!("{id}/a.ts"), id, lines, 0, "", "js"]))
        .collect();
    let edges: Vec<Value> = edges
        .iter()
        .map(|(from, to, kind, weight)| json!([from, to, kind, 0, weight]))
        .collect();
    let doc = json!({
        "format": FORMAT,
        "model": {"source": "declared", "layers": ["Top", "Middle", "Bottom"]},
        "parts": part_rows, "files": files, "edges": edges,
    });
    parsed(&doc.to_string())
}

fn layering_of(up: u64, side: u64) -> Option<LayeringStatus> {
    let facts = facts_of(
        &[("a", "Top", 1), ("b", "Bottom", 1), ("c", "Bottom", 1)],
        &[
            (0, json!(1), "import", 100 - up - side),
            (1, json!(0), "import", up),
            (1, json!(2), "import", side),
        ],
    );
    findings(&facts).layering.map(|l| l.status)
}

#[test]
fn layering_thresholds_are_two_percent_up_and_thirty_percent_side() {
    assert_eq!(layering_of(2, 30), Some(LayeringStatus::Holds));
    assert_eq!(layering_of(3, 0), Some(LayeringStatus::Partly));
    assert_eq!(layering_of(0, 31), Some(LayeringStatus::Partly));
    assert_eq!(layering_of(11, 0), Some(LayeringStatus::Against));
}

#[test]
fn events_that_answer_a_command_do_not_count_against_the_layers() {
    let facts = facts_of(
        &[("ui", "Top", 1), ("core", "Bottom", 1)],
        &[(0, json!(1), "ipc", 20), (1, json!(0), "event", 5)],
    );
    let layering = findings(&facts).layering.unwrap();
    assert_eq!(layering.status, LayeringStatus::Holds);
    assert!(layering.up_share.abs() < f64::EPSILON);
    assert_eq!(layering.up, 0);
}

#[test]
fn a_central_part_holding_a_quarter_of_the_code_is_too_big() {
    let parts = [
        ("hub", "Top", 100),
        ("b", "Bottom", 10),
        ("c", "Bottom", 10),
        ("d", "Bottom", 10),
        ("e", "Bottom", 10),
    ];
    let edges: Vec<(usize, Value, &str, u64)> =
        (1..5).map(|to| (0, json!(to), "import", 1)).collect();
    let central = findings(&facts_of(&parts, &edges)).central_parts;
    assert!(matches!(central.as_slice(), [c] if c.too_big && c.reaches == 4));
    assert!(findings(&facts_of(&parts, &edges[..3]))
        .central_parts
        .is_empty());
}

#[test]
fn only_er_arch_files_are_read() {
    assert_eq!(ArchFacts::parse("{}").unwrap_err(), ArchError::Format);
    assert_eq!(
        ArchFacts::parse(r#"{"format":"er-arch/1"}"#).unwrap_err(),
        ArchError::Format
    );
    assert!(matches!(ArchFacts::parse("nope"), Err(ArchError::Json(_))));
    let junk = r#"{"format":"er-arch/1","parts":[1],"files":[1,["a.ts"]],"edges":[[9,0],"x"]}"#;
    assert_eq!(parsed(junk).files.len(), 2);
}

const CHANGE_FACTS: &str = include_str!("fixtures/change.er-arch.json");

fn link(from: &str, to: &str, references: u64) -> PartLink {
    PartLink::bare(from, to, references)
}

fn bare(list: &[PartLink]) -> Vec<PartLink> {
    list.iter()
        .map(|l| PartLink::bare(&l.from, &l.to, l.references))
        .collect()
}

#[test]
fn parts_come_by_layer_with_their_file_counts() {
    let parts = parts(&parsed(DECLARED));
    let layers: Vec<&str> = parts.iter().map(|p| p.layer.as_str()).collect();
    let mut sorted = parts.clone();
    sorted.sort_by_key(|p| p.rank);
    assert_eq!(parts, sorted);
    assert_eq!(layers.first(), Some(&"Front"));
    assert_eq!(layers.last(), Some(&"Core"));
    let invoices = parts.iter().find(|p| p.id == "billing/invoices").unwrap();
    assert_eq!(invoices.layer, "Service");
    assert_eq!(invoices.name, "invoices");
    assert_eq!(invoices.files, 3);
    let inferred = super::parts(&parsed(INFERRED));
    assert_eq!(inferred[0].layer, "Entry points");
    assert_eq!(inferred.last().unwrap().layer, "Foundation");
}

#[test]
fn part_paths_are_keyed_by_the_full_part_id() {
    let paths = part_paths(&parsed(DECLARED));
    assert_eq!(paths["billing/invoices"], ["src/invoices/**"]);
    assert_eq!(paths["web"], ["src/web/**"]);
    assert!(!paths.contains_key("invoices"));
    assert_eq!(paths.len(), parts(&parsed(DECLARED)).len());
}

#[test]
fn links_sum_the_references_between_two_parts() {
    let links = bare(&links(&parsed(CHANGE_FACTS)));
    assert!(links.contains(&link("ledger", "core", 2)));
    assert!(links.contains(&link("ledger", "x-disk", 1)));
    assert!(links.contains(&link("web", "ledger", 1)));
    assert_eq!(pr_change(&parsed(DECLARED)), None);
}

#[test]
fn the_importing_parts_are_every_part_that_reaches_a_touched_one() {
    let links = [
        link("web", "api", 3),
        link("api", "ledger", 2),
        link("cli", "web", 1),
        link("ledger", "core", 4),
        link("store", "core", 1),
    ];
    let touched = ["ledger".to_string()].into_iter().collect();
    let found: Vec<String> = view::dependents(&links, &touched).into_iter().collect();
    assert_eq!(found, ["api", "cli", "web"]);
}

#[test]
fn a_change_block_names_touched_and_importing_parts_and_new_links() {
    let change = pr_change(&parsed(CHANGE_FACTS)).unwrap();
    assert_eq!(change.touched, ["core", "ledger"]);
    assert_eq!(change.importing, ["store", "web"]);
    assert_eq!(bare(&change.new_links), [link("ledger", "x-disk", 1)]);
    assert_eq!(bare(&change.new_bypasses), [link("ledger", "x-disk", 1)]);
    assert_eq!(change.merge_base.len(), 40);
    let parts: Vec<&str> = change.changed.keys().map(String::as_str).collect();
    assert_eq!(parts, change.touched);
    assert!(change.changed.values().all(|paths| !paths.is_empty()));
    assert!(change.changed["ledger"].contains(&"src/ledger/post.ts".to_string()));
}

fn paths(list: &[&str]) -> Vec<String> {
    list.iter().map(ToString::to_string).collect()
}

#[test]
fn changed_paths_land_in_their_parts_with_every_part_that_imports_them() {
    let found = parts_for_paths(
        &parsed(DECLARED),
        &paths(&[
            "src/ledger/post.ts",
            "src/ledger/new_rule.ts",
            "src/invoices/issue.ts",
            "README.md",
        ]),
    );
    let touched: Vec<(&str, Vec<&str>)> = found
        .touched
        .iter()
        .map(|t| {
            (
                t.part.id.as_str(),
                t.paths.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(
        touched,
        [
            (
                "ledger",
                vec!["src/ledger/new_rule.ts", "src/ledger/post.ts"]
            ),
            ("billing/invoices", vec!["src/invoices/issue.ts"]),
        ]
    );
    let importing: Vec<&str> = found.importing.iter().map(|p| p.id.as_str()).collect();
    let links = links(&parsed(DECLARED));
    let touched_ids = ["ledger".to_string(), "billing/invoices".to_string()]
        .into_iter()
        .collect();
    let expected: BTreeSet<String> = view::dependents(&links, &touched_ids);
    assert!(!importing.is_empty());
    assert_eq!(
        importing.iter().copied().collect::<BTreeSet<&str>>(),
        expected.iter().map(String::as_str).collect()
    );
    assert!(importing.iter().all(|id| !touched_ids.contains(*id)));
    assert_eq!(found.unowned, 1);
}

#[test]
fn paths_outside_every_part_touch_nothing() {
    let found = parts_for_paths(&parsed(DECLARED), &paths(&["docs/notes.md"]));
    assert!(found.touched.is_empty());
    assert!(found.importing.is_empty());
    assert_eq!(found.unowned, 1);
}

#[test]
fn main_against_release_names_parts_layers_links_and_bypasses_that_moved() {
    let found = compare(&parsed(RELEASE), &parsed(MAIN));
    assert_eq!(found.parts_added, ["audit"]);
    assert_eq!(found.parts_removed, ["reports"]);
    assert_eq!(
        found.layer_moves,
        [LayerMove {
            part: "core".into(),
            from: "Core".into(),
            to: "Adapters".into(),
        }]
    );
    let ends = |list: &[PartLink]| -> Vec<(String, String)> {
        list.iter()
            .map(|l| (l.from.clone(), l.to.clone()))
            .collect()
    };
    let pairs = |list: &[(&str, &str)]| -> Vec<(String, String)> {
        list.iter()
            .map(|(a, b)| ((*a).to_string(), (*b).to_string()))
            .collect()
    };
    assert_eq!(
        ends(&found.new_links),
        pairs(&[("audit", "store"), ("web", "audit"), ("web", "x-disk")])
    );
    assert_eq!(
        ends(&found.gone_links),
        pairs(&[
            ("ledger", "x-disk"),
            ("reports", "core"),
            ("web", "reports")
        ])
    );
    assert_eq!(bare(&found.new_bypasses), [link("web", "x-disk", 1)]);
    assert_eq!(bare(&found.gone_bypasses), [link("ledger", "x-disk", 1)]);
    assert!(found.new_links.iter().all(|l| l.references > 0));
}

#[test]
fn a_map_compared_with_itself_has_no_differences() {
    assert!(compare(&parsed(MAIN), &parsed(MAIN)).is_empty());
    assert!(compare(&parsed(DECLARED), &parsed(DECLARED)).is_empty());
    let reversed = compare(&parsed(MAIN), &parsed(RELEASE));
    assert_eq!(reversed.parts_added, ["reports"]);
    assert_eq!(reversed.parts_removed, ["audit"]);
}

#[test]
fn a_compare_keeps_the_new_and_gone_parts_with_their_layers() {
    let found = compare(&parsed(RELEASE), &parsed(MAIN));
    let seen = |list: &[PartView]| -> Vec<(String, String, String)> {
        list.iter()
            .map(|part| (part.id.clone(), part.name.clone(), part.layer.clone()))
            .collect()
    };
    assert_eq!(
        seen(&found.new_parts),
        [("audit".into(), "audit".into(), "Service".into())]
    );
    assert_eq!(
        seen(&found.gone_parts),
        [("reports".into(), "reports".into(), "Service".into())]
    );
    assert_eq!(found.gone_parts[0].paths, ["src/reports/**"]);
    assert_eq!(
        found
            .new_sideways
            .iter()
            .map(|l| (l.from.as_str(), l.to.as_str()))
            .collect::<Vec<_>>(),
        [("store", "core")]
    );
    assert!(found.new_upward.is_empty() && found.gone_upward.is_empty());
}

#[test]
fn a_call_that_goes_up_only_at_the_head_is_new_and_only_at_the_base_is_gone() {
    let ends = |list: &[PartLink]| -> Vec<(String, String)> {
        list.iter()
            .map(|l| (l.from.clone(), l.to.clone()))
            .collect()
    };
    let up = compare(&parsed(MAIN), &parsed(DECLARED));
    assert_eq!(ends(&up.new_upward), [("core".into(), "web".into())]);
    assert!(up.gone_upward.is_empty());
    let down = compare(&parsed(DECLARED), &parsed(MAIN));
    assert_eq!(ends(&down.gone_upward), [("core".into(), "web".into())]);
    assert!(down.new_upward.is_empty());
}

#[test]
fn a_folder_nothing_reaches_at_the_head_alone_is_newly_unreferenced() {
    let found = compare(&parsed(MAIN), &parsed(DECLARED));
    let folders: Vec<(&str, bool)> = found
        .new_unreferenced
        .iter()
        .map(|held| (held.folder.folder.as_str(), held.check_first))
        .collect();
    assert!(folders.contains(&("src/ledger", false)), "{folders:?}");
    assert!(folders.contains(&("src/web/legacy", true)), "{folders:?}");
    assert!(compare(&parsed(DECLARED), &parsed(DECLARED))
        .new_unreferenced
        .is_empty());
}

fn ledger_core() -> ArchFacts {
    parsed(&ledger_core_doc().to_string())
}

fn ledger_core_doc() -> Value {
    json!({
        "format": FORMAT,
        "model": {"source": "inferred"},
        "parts": [
            {"id": "api", "paths": ["api/**"]},
            {"id": "core", "paths": ["core/**"]},
            {"id": "store", "paths": ["store/**"]},
        ],
        "files": [
            ["api/a.ts", "api", 10, 0, "", "js"],
            ["core/index.ts", "core", 4, 0, "", "js"],
            ["core/posting/a.ts", "core", 8, 0, "", "js"],
            ["core/posting/b.ts", "core", 6, 0, "", "js"],
            ["core/journal/j.ts", "core", 9, 0, "", "js"],
            ["store/s.ts", "store", 5, 0, "", "js"],
            ["core/posting/a.test.ts", "core", 3, 3, "", "js"],
        ],
        "externals": [{"id": "x-svc-stripe"}],
        "edges": [
            [0, 1, "import", 0, 5, null, [3]],
            [0, 3, "import", 0, 1],
            [1, 2, "import", 0, 3, null, [7, 9]],
            [2, 4, "import", 0, 2],
            [4, 5, "import", 0, 4],
            [3, "x-svc-stripe", "net", 0, 2],
            [6, 2, "import", 1, 9],
        ],
    })
}

#[test]
fn inside_a_part_draws_its_folders_by_depth_from_the_entry_with_the_parts_around_as_doors() {
    let found = inside(&ledger_core(), "core").unwrap();
    assert_eq!(found.folder, "core");
    let rows: Vec<(&str, &str, &str, u64, &str)> = found
        .parts
        .iter()
        .map(|p| {
            let layer = INSIDE_LAYERS[p.rank];
            (
                p.id.as_str(),
                p.name.as_str(),
                p.path.as_str(),
                p.files,
                layer,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("core/index.ts", "index.ts", "core/index.ts", 1, "Entry"),
            (
                "core/journal",
                "journal",
                "core/journal/**",
                1,
                "Deeper inside"
            ),
            (
                "core/posting",
                "posting",
                "core/posting/**",
                2,
                "Used by the entry"
            ),
        ]
    );
    let doors: Vec<(&str, &str)> = found
        .doors
        .iter()
        .map(|d| (d.id.as_str(), INSIDE_LAYERS[d.rank]))
        .collect();
    assert_eq!(
        doors,
        [
            ("api", "Called from"),
            ("store", "Calls into"),
            ("x-svc-stripe", "Calls into")
        ]
    );
    let links: Vec<(&str, &str, u64)> = found
        .links
        .iter()
        .map(|l| (l.from.as_str(), l.to.as_str(), l.references))
        .collect();
    assert_eq!(
        links,
        [
            ("api", "core/index.ts", 5),
            ("api", "core/posting", 1),
            ("core/index.ts", "core/posting", 3),
            ("core/journal", "store", 4),
            ("core/posting", "core/journal", 2),
            ("core/posting", "x-svc-stripe", 2),
        ]
    );
    let sites: Vec<(&str, u64)> = found.links[2]
        .sites
        .iter()
        .map(|s| (s.path.as_str(), s.line))
        .collect();
    assert_eq!(sites, [("core/index.ts", 7), ("core/index.ts", 9)]);
}

#[test]
fn a_part_with_no_files_has_no_inside() {
    assert!(inside(&ledger_core(), "missing").is_none());
}

#[test]
fn an_exception_names_parts_by_their_model_id_and_outside_systems_by_their_kind() {
    let facts = parsed(DECLARED);
    let names = exception_names(&facts, "web", "x-svc-stripe").unwrap();
    assert_eq!(
        (names.from.as_str(), names.to.as_str()),
        ("web", "service:stripe")
    );
    let names = exception_names(&facts, "ledger", "x-disk").unwrap();
    assert_eq!(names.to, "disk");
    assert!(exception_names(&facts, "nowhere", "x-disk").is_none());
    assert!(exception_names(&facts, "web", "x-disk").is_none());
    assert!(exception_names(&facts, "x-svc-stripe", "web").is_none());
}

#[test]
fn an_added_exception_stops_the_map_flagging_that_call() {
    let mut facts = parsed(DECLARED);
    let flagged = |facts: &ArchFacts| {
        findings(facts)
            .port_bypasses
            .iter()
            .any(|b| b.from == "web" && b.to == "x-svc-stripe")
    };
    assert!(flagged(&facts));
    facts.add_exceptions(r#"{"rules": {"exceptions": [{"from": "web", "to": "service:stripe"}]}}"#);
    assert!(!flagged(&facts));
    let call = links(&facts)
        .into_iter()
        .find(|l| l.from == "web" && l.to == "x-svc-stripe")
        .unwrap();
    assert!(call.allowed);
}

fn ported_core() -> Value {
    let mut doc = ledger_core_doc();
    doc["model"] = json!({
        "source": "declared",
        "layers": ["api", "core", "store"],
        "rules": {"ports": {"service:stripe": "store"}},
    });
    for (part, layer) in [(0, "api"), (1, "core"), (2, "store")] {
        doc["parts"][part]["layer"] = json!(layer);
    }
    let edges = doc["edges"].as_array_mut().unwrap();
    edges.push(json!([4, 2, "import", 0, 1, null, [12]]));
    edges.push(json!([5, 1, "import", 0, 2]));
    doc
}

fn rules_of(inside: &Inside) -> Vec<(&str, &str, InsideRule)> {
    inside
        .findings
        .iter()
        .map(|f| (f.from.as_str(), f.to.as_str(), f.rule.clone()))
        .collect()
}

#[test]
fn inside_a_part_a_child_that_skips_a_port_breaks_the_rule_and_a_call_back_toward_the_entry_points_up(
) {
    let found = inside(&parsed(&ported_core().to_string()), "core").unwrap();
    assert_eq!(
        rules_of(&found),
        [
            (
                "core/journal",
                "core/posting",
                InsideRule::Upward { declared: false }
            ),
            (
                "core/posting",
                "x-svc-stripe",
                InsideRule::PortBypass {
                    port: "store".into()
                }
            ),
            (
                "store",
                "core/index.ts",
                InsideRule::Upward { declared: true }
            ),
        ]
    );
    let bypass = &found.findings[1];
    assert_eq!(bypass.files, ["core/posting/b.ts"]);
    let back = found
        .links
        .iter()
        .find(|l| l.from == "core/journal" && l.to == "core/posting")
        .unwrap();
    assert_eq!((back.direction, back.allowed), (Some(Direction::Up), false));
    let down = found
        .links
        .iter()
        .find(|l| l.from == "core/index.ts" && l.to == "core/posting")
        .unwrap();
    assert_eq!(down.direction, Some(Direction::Down));
}

#[test]
fn inside_a_part_an_inferred_map_makes_a_call_from_below_only_point_up() {
    let mut doc = ported_core();
    doc["model"]["source"] = json!("inferred");
    doc["inferredLayers"] = json!(["api", "core", "store"]);
    for part in 0..3 {
        doc["parts"][part]["inferredLayer"] = json!(part);
    }
    let found = inside(&parsed(&doc.to_string()), "core").unwrap();
    assert!(found
        .findings
        .iter()
        .all(|f| f.rule != InsideRule::Upward { declared: true }));
    assert!(
        found.findings.iter().any(|f| f.from == "store"
            && f.to == "core/index.ts"
            && f.rule == InsideRule::Upward { declared: false }),
        "{:?}",
        found.findings
    );
}

#[test]
fn marking_a_call_inside_a_part_names_the_part_and_the_folder_and_clears_its_finding() {
    let mut facts = parsed(&ported_core().to_string());
    let names = exception_names(&facts, "core/posting", "x-svc-stripe").unwrap();
    assert_eq!(
        (
            names.from.as_str(),
            names.to.as_str(),
            names.path.as_deref()
        ),
        ("core", "service:stripe", Some("core/posting/**"))
    );
    assert!(exception_names(&facts, "core/journal", "core/posting").is_none());
    let door = exception_names(&facts, "store", "core/index.ts").unwrap();
    assert_eq!(
        (door.from.as_str(), door.to.as_str(), door.path.as_deref()),
        ("store", "core", None)
    );
    let mark = |names: &ExceptionNames| {
        json!({"rules": {"exceptions": [
            {"from": names.from, "to": names.to, "path": names.path}
        ]}})
        .to_string()
    };
    facts.add_exceptions(&mark(&names));
    facts.add_exceptions(&mark(&door));
    let found = inside(&facts, "core").unwrap();
    assert_eq!(
        found
            .findings
            .iter()
            .map(|f| (f.from.as_str(), f.to.as_str()))
            .collect::<Vec<_>>(),
        [("core/journal", "core/posting")],
        "{:?}",
        found.findings
    );
    assert!(
        found
            .links
            .iter()
            .find(|l| l.from == "core/posting" && l.to == "x-svc-stripe")
            .unwrap()
            .allowed
    );
}

use er_lint_gate::comments::{counted_lines, is_adr_pointer, Lang};

fn lines(src: &str, lang: Lang) -> Vec<usize> {
    counted_lines(src, lang).into_iter().collect()
}

#[test]
fn rust_counts_line_doc_and_block_comments() {
    let src = "//! crate\n/// doc\nfn a() {}\nlet x = 1; // trailing\n/* one\n   two */\n";
    assert_eq!(lines(src, Lang::Rust), vec![1, 2, 4, 5, 6]);
}

#[test]
fn rust_ignores_comment_markers_in_strings_chars_and_lifetimes() {
    let src = concat!(
        "let a = \"http://x\";\n",
        "let b = r#\"/* not */ \"# ;\n",
        "fn f<'a>(x: &'a str) -> char { '/' }\n",
        "let c = b\"//\";\n",
        "let d = '\\'';\n",
    );
    assert!(lines(src, Lang::Rust).is_empty());
}

#[test]
fn rust_nested_block_comments_end_at_the_matching_close() {
    let src = "/* a /* b */ c */ let s = \"/*\";\n// after\n";
    assert_eq!(lines(src, Lang::Rust), vec![1, 2]);
}

#[test]
fn safety_comments_and_their_continuation_are_exempt() {
    let src = "// SAFETY: the pointer\n// is valid here\nunsafe { f() }\n// counted\n";
    assert_eq!(lines(src, Lang::Rust), vec![4]);
}

#[test]
fn adr_pointers_and_tool_directives_are_exempt() {
    let src = concat!(
        "// ADR 0076\n",
        "// eslint-disable-next-line no-console -- why\n",
        "// @ts-expect-error untyped\n",
        "/// <reference types=\"vite/client\" />\n",
        "/** @type {import('x').Y} */\n",
        "// ADR 0076: and an explanation\n",
    );
    assert_eq!(lines(src, Lang::Script), vec![6]);
    assert!(is_adr_pointer("ADR 0038, 0076."));
    assert!(!is_adr_pointer("ADR 76"));
}

#[test]
fn script_ignores_urls_in_strings_templates_and_regexes() {
    let src = concat!(
        "const u = 'https://a';\n",
        "const t = `x ${ y /* in */ } // not`;\n",
        "const r = /\\/\\//g;\n",
        "const q = a / b; // real\n",
    );
    assert_eq!(lines(src, Lang::Script), vec![2, 4]);
}

#[test]
fn svelte_counts_markup_script_and_style_comments() {
    let src = concat!(
        "<script lang=\"ts\">\n",
        "  // s\n",
        "  const u = 'http://x';\n",
        "</script>\n",
        "<!-- m -->\n",
        "<!-- svelte-ignore a11y_click_events_have_key_events -->\n",
        "<a href=\"http://x\">//</a>\n",
        "<style>\n",
        "  /* c */\n",
        "</style>\n",
    );
    assert_eq!(lines(src, Lang::Svelte), vec![2, 5, 9]);
}

#[test]
fn shell_skips_shebang_quotes_parameter_expansion_and_heredocs() {
    let src = concat!(
        "#!/usr/bin/env bash\n",
        "# real\n",
        "echo \"# not\" '# not' $# ${#x}\n",
        "cat <<EOF\n",
        "# heredoc body\n",
        "EOF\n",
        "x=1 # trailing\n",
        "# shellcheck disable=SC2086\n",
    );
    assert_eq!(lines(src, Lang::Shell), vec![2, 7]);
}

#[test]
fn python_skips_strings_and_triple_quoted_blocks() {
    let src = "s = '# no'\n\"\"\"\n# doc\n\"\"\"\n# yes\n";
    assert_eq!(lines(src, Lang::Python), vec![5]);
}

#[test]
fn shell_shifts_inside_arithmetic_open_no_heredoc() {
    let src = concat!(
        "x=$(( y << 3 ))\n",
        "# after a shift\n",
        "z=$(( y << w ))\n",
        "# after a named shift\n",
        "cat <<\\EOF\n",
        "# heredoc body\n",
        "EOF\n",
        "# after the heredoc\n",
    );
    assert_eq!(lines(src, Lang::Shell), vec![2, 4, 8]);
}

#[test]
fn directives_are_exempt_only_in_their_own_language() {
    let rust = "// global lock is held across the await\n// noqa is no directive here\n";
    assert_eq!(lines(rust, Lang::Rust), vec![1, 2]);
    let script = "/* global window */\n// noqa\n";
    assert_eq!(lines(script, Lang::Script), vec![2]);
    let python = "x = 1  # noqa: E501\n# global state\n";
    assert_eq!(lines(python, Lang::Python), vec![2]);
    let shell = "# shellcheck disable=SC2086\n# eslint-disable-next-line\n";
    assert_eq!(lines(shell, Lang::Shell), vec![2]);
}

#[test]
fn an_apostrophe_in_a_plain_yaml_scalar_does_not_hide_later_comments() {
    let yaml = concat!(
        "description: The repository's memory\n",
        "# hidden comment one\n",
        "# hidden comment two\n",
        "name: \"quoted 'inner' #not\"\n",
        "other: it's the bot's turn # trailing\n",
    );
    assert_eq!(lines(yaml, Lang::Yaml), vec![2, 3, 5]);
}

#[test]
fn config_files_count_hash_comments() {
    let yaml = concat!(
        "# top\n",
        "on:\n",
        "  push: # trailing\n",
        "    branches: ['#main', \"#x\"]\n",
        "jobs:\n",
        "  a:\n",
        "    steps:\n",
        "      - run: |\n",
        "          echo \"#not\" # shell comment\n",
    );
    assert_eq!(lines(yaml, Lang::Yaml), vec![1, 3, 9]);
    let pins =
        "- uses: a/b@0123 # v4\n- uses: c/d@4567 # 1.98.0\n- uses: e/f@89ab # pinned for now\n";
    assert_eq!(lines(pins, Lang::Yaml), vec![3]);
    assert_eq!(lines("x = 1 # v4\n", Lang::Toml), vec![1]);
    let toml = "# top\nname = \"a#b\" # trailing\ns = '''\n# in a string\n'''\n";
    assert_eq!(lines(toml, Lang::Toml), vec![1, 2]);
    let just = "# doc\n[doc('Run #1')]\nrun:\n    echo hi # trailing\n";
    assert_eq!(lines(just, Lang::Just), vec![1, 4]);
}

#[test]
fn config_files_and_html_are_recognised_by_path() {
    use std::path::Path;
    assert_eq!(Lang::from_path(Path::new("justfile")), Some(Lang::Just));
    assert_eq!(
        Lang::from_path(Path::new(".github/workflows/ci.yml")),
        Some(Lang::Yaml)
    );
    assert_eq!(Lang::from_path(Path::new("action.yaml")), Some(Lang::Yaml));
    assert_eq!(Lang::from_path(Path::new("Cargo.toml")), Some(Lang::Toml));
    assert_eq!(
        Lang::from_path(Path::new("tools/er-map.html")),
        Some(Lang::Html)
    );
}

#[test]
fn html_counts_markup_script_and_style_comments() {
    let src =
        "<!-- m -->\n<script>\n// s\nconst u = 'http://x';\n</script>\n<style>/* c */</style>\n";
    assert_eq!(lines(src, Lang::Html), vec![1, 3, 6]);
}

#[test]
fn a_file_that_is_not_utf8_is_still_counted() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("scripts")).unwrap();
    std::fs::write(root.path().join("scripts/a.sh"), b"echo \xff\n# counted\n").unwrap();
    let (counts, _) = er_lint_gate::comments::count(root.path()).unwrap();
    assert_eq!(counts["scripts/a.sh"]["comment"].count, 1);
}

#[cfg(unix)]
#[test]
fn a_dangling_symlink_is_skipped() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("scripts")).unwrap();
    std::os::unix::fs::symlink(
        root.path().join("missing.sh"),
        root.path().join("scripts/gone.sh"),
    )
    .unwrap();
    std::fs::write(root.path().join("scripts/a.sh"), "# counted\n").unwrap();
    let (counts, _) = er_lint_gate::comments::count(root.path()).unwrap();
    assert_eq!(counts["scripts/a.sh"]["comment"].count, 1);
    assert!(!counts.contains_key("scripts/gone.sh"));
}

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

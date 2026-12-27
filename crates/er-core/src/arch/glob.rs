const MAX_LEN: usize = 500;

enum Token {
    Skip,
    Any,
    Star,
    One,
    Char(char),
}

fn tokens(glob: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut chars = glob.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' if chars.next_if_eq(&'*').is_some() => {
                if chars.next_if_eq(&'/').is_some() {
                    out.extend([Token::Skip, Token::Any, Token::Char('/')]);
                } else {
                    out.push(Token::Any);
                }
            }
            '*' if matches!(out.last(), Some(Token::Star)) => {}
            '*' => out.push(Token::Star),
            '?' => out.push(Token::One),
            other => out.push(Token::Char(other)),
        }
    }
    out
}

fn mark(states: &mut [bool], at: usize) {
    if let Some(state) = states.get_mut(at) {
        *state = true;
    }
}

fn active(states: &[bool], at: usize) -> bool {
    states.get(at).copied().unwrap_or(false)
}

fn close(tokens: &[Token], states: &mut [bool]) {
    for (k, token) in tokens.iter().enumerate() {
        if !active(states, k) {
            continue;
        }
        match token {
            Token::Star | Token::Any => mark(states, k + 1),
            Token::Skip => {
                mark(states, k + 1);
                mark(states, k + 3);
            }
            Token::One | Token::Char(_) => {}
        }
    }
}

// ADR 0130
pub(super) fn matches(glob: &str, path: &str) -> bool {
    if glob.chars().count() > MAX_LEN {
        return false;
    }
    let tokens = tokens(glob);
    let mut states = vec![false; tokens.len() + 1];
    mark(&mut states, 0);
    close(&tokens, &mut states);
    for c in path.chars() {
        let mut next = vec![false; tokens.len() + 1];
        for (k, token) in tokens.iter().enumerate() {
            if !active(&states, k) {
                continue;
            }
            match token {
                Token::Char(want) if *want == c => mark(&mut next, k + 1),
                Token::One if c != '/' => mark(&mut next, k + 1),
                Token::Star if c != '/' => mark(&mut next, k),
                Token::Any => mark(&mut next, k),
                _ => {}
            }
        }
        if !next.contains(&true) {
            return false;
        }
        close(&tokens, &mut next);
        states = next;
    }
    states.last().copied().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn a_path_glob_means_what_the_map_page_means_by_it() {
        for (glob, path, expected) in [
            ("src/cli/update*.ts", "src/cli/update.ts", true),
            ("src/cli/update*.ts", "src/cli/run.ts", false),
            ("src/*.ts", "src/deep/a.ts", false),
            ("src/**/lib.rs", "src/lib.rs", true),
            ("store/**/lib.rs", "store/a/b/lib.rs", true),
            ("src/**", "src/a/b", true),
            ("a?c", "abc", true),
            ("a?c", "a/c", false),
            ("src/lib", "src/lib/a.ts", false),
            ("r/[id].ts", "r/[id].ts", true),
        ] {
            assert_eq!(matches(glob, path), expected, "{glob} {path}");
        }
    }
}

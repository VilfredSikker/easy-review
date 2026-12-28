const RANGES: &[(char, char)] = &[
    ('\u{00AD}', '\u{00AD}'),
    ('\u{034F}', '\u{034F}'),
    ('\u{0600}', '\u{0605}'),
    ('\u{061C}', '\u{061C}'),
    ('\u{06DD}', '\u{06DD}'),
    ('\u{070F}', '\u{070F}'),
    ('\u{0890}', '\u{0891}'),
    ('\u{08E2}', '\u{08E2}'),
    ('\u{115F}', '\u{1160}'),
    ('\u{17B4}', '\u{17B5}'),
    ('\u{180B}', '\u{180F}'),
    ('\u{200B}', '\u{200F}'),
    ('\u{2028}', '\u{202E}'),
    ('\u{2060}', '\u{206F}'),
    ('\u{3164}', '\u{3164}'),
    ('\u{FE00}', '\u{FE0E}'),
    ('\u{FEFF}', '\u{FEFF}'),
    ('\u{FFA0}', '\u{FFA0}'),
    ('\u{FFF9}', '\u{FFFB}'),
    ('\u{110BD}', '\u{110BD}'),
    ('\u{110CD}', '\u{110CD}'),
    ('\u{13430}', '\u{1343F}'),
    ('\u{1BCA0}', '\u{1BCA3}'),
    ('\u{1D173}', '\u{1D17A}'),
    ('\u{E0000}', '\u{E007F}'),
    ('\u{E0100}', '\u{E01EF}'),
];

pub const EMOJI_SELECTOR: char = '\u{FE0F}';

// ADR 0131
pub fn is_invisible(ch: char) -> bool {
    RANGES.iter().any(|&(low, high)| (low..=high).contains(&ch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separators_fillers_selectors_and_tags_are_invisible() {
        for ch in [
            '\u{00AD}',
            '\u{0600}',
            '\u{1160}',
            '\u{17B4}',
            '\u{180B}',
            '\u{200D}',
            '\u{202E}',
            '\u{2065}',
            '\u{3164}',
            '\u{FE00}',
            '\u{FFA0}',
            '\u{E0041}',
            '\u{E0100}',
        ] {
            assert!(is_invisible(ch), "{ch:?}");
        }
    }

    #[test]
    fn text_and_the_emoji_selector_stay() {
        for ch in ['a', ' ', '\n', '\u{0606}', '\u{2705}', EMOJI_SELECTOR] {
            assert!(!is_invisible(ch), "{ch:?}");
        }
    }
}

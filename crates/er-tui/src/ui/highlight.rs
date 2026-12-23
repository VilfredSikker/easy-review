use super::syntax::Highlighter as SyntaxHighlighter;
use ratatui::style::{Color, Style};
use ratatui::text::Span;

pub struct Highlighter(SyntaxHighlighter);

impl Highlighter {
    pub fn new() -> Self {
        Self(SyntaxHighlighter::new())
    }

    #[cfg(test)]
    pub fn longest_parsed(&self) -> usize {
        self.0.longest_parsed
    }

    #[cfg(test)]
    pub fn bytes_parsed(&self) -> usize {
        self.0.bytes_parsed
    }

    /// Highlight a single line of code, returning styled ratatui Spans.
    /// `base_style` carries the diff row background (add/del colors) which
    /// is preserved — only the foreground is overridden by syntax highlighting.
    pub fn highlight_line<'a>(
        &mut self,
        line: &'a str,
        filename: &str,
        first_line: Option<&str>,
        base_style: Style,
    ) -> Vec<Span<'a>> {
        let theme = super::themes::current().syntect_theme.clone();
        self.0
            .highlight_line(line, filename, first_line, &theme)
            .into_iter()
            .map(|span| {
                if span.color.is_empty() {
                    return Span::styled(span.text, base_style);
                }
                let color = parse_hex_color(&span.color);
                Span::styled(span.text, base_style.fg(color))
            })
            .collect()
    }
}

fn parse_hex_color(hex: &str) -> Color {
    if hex.len() == 7 && hex.starts_with('#') {
        let channel = |range| {
            hex.get(range)
                .and_then(|s| u8::from_str_radix(s, 16).ok())
                .unwrap_or(204)
        };
        Color::Rgb(channel(1..3), channel(3..5), channel(5..7))
    } else {
        Color::Reset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hex_color_reads_rgb() {
        assert_eq!(parse_hex_color("#1a2b3c"), Color::Rgb(0x1a, 0x2b, 0x3c));
        assert_eq!(parse_hex_color("1a2b3c"), Color::Reset);
    }

    #[test]
    fn parse_hex_color_survives_multibyte_input() {
        // 7 bytes, but byte 3 falls inside 'é': slicing [1..3] used to panic.
        assert_eq!(parse_hex_color("#aé123"), Color::Rgb(204, 204, 0x23));
    }

    #[test]
    fn a_line_past_the_limit_is_plain_on_its_row_style() {
        let line = "let x = 1; ".repeat(1_000);
        let row = Style::default().fg(Color::Green).bg(Color::Black);
        let mut highlighter = Highlighter::new();

        let spans = highlighter.highlight_line(&line, "main.rs", None, row);

        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].content, line);
        assert_eq!(spans[0].style, row);
        assert_eq!(highlighter.longest_parsed(), 0);
    }

    #[test]
    fn a_rust_line_takes_more_than_one_colour() {
        let spans = Highlighter::new().highlight_line(
            "fn main() { let x = 1; }",
            "main.rs",
            None,
            Style::default(),
        );
        let mut colours: Vec<Option<Color>> = spans.iter().map(|span| span.style.fg).collect();
        colours.dedup();
        assert!(colours.len() > 1, "{spans:?}");
    }
}

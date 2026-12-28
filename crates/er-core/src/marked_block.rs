pub fn last_marked_block<'a>(reply: &'a str, begin: &str, end: &str) -> Option<&'a str> {
    let (_, rest) = reply.rsplit_once(begin)?;
    let (body, _) = rest.split_once(end)?;
    Some(body)
}

#[cfg(test)]
mod tests {
    use super::last_marked_block;

    #[test]
    fn the_last_block_wins_over_an_earlier_one() {
        let reply = "<<\nfirst\n>>\nthen\n<<\nsecond\n>>\n";
        assert_eq!(
            last_marked_block(reply, "<<", ">>").map(str::trim),
            Some("second")
        );
    }

    #[test]
    fn an_unclosed_last_block_is_no_block() {
        assert_eq!(
            last_marked_block("<<\nfirst\n>>\n<<\nopen", "<<", ">>"),
            None
        );
    }
}

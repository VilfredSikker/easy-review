pub(crate) fn requests(query: &str) -> u64 {
    let bytes = query.as_bytes();
    let mut stack: Vec<u64> = vec![1];
    let mut pending: Option<u64> = None;
    let mut total = 0u64;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => {
                let end = closing_paren(bytes, i);
                pending = query
                    .get(i + 1..end)
                    .and_then(page_size)
                    .filter(|_| next_is_brace(bytes, end + 1));
                i = end + 1;
                continue;
            }
            b'{' => {
                let parent: u64 = stack.iter().product();
                match pending.take() {
                    Some(size) => {
                        total += parent;
                        stack.push(size);
                    }
                    None => stack.push(1),
                }
            }
            b'}' => {
                stack.pop();
            }
            _ => {}
        }
        i += 1;
    }
    total
}

pub(crate) fn points(query: &str) -> u64 {
    let requests = requests(query);
    ((requests + 50) / 100).max(1)
}

fn closing_paren(bytes: &[u8], open: usize) -> usize {
    let mut depth = 0usize;
    for (offset, b) in bytes[open..].iter().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return open + offset;
                }
            }
            _ => {}
        }
    }
    bytes.len() - 1
}

fn next_is_brace(bytes: &[u8], from: usize) -> bool {
    bytes[from..]
        .iter()
        .find(|b| !b.is_ascii_whitespace())
        .is_some_and(|b| *b == b'{')
}

fn page_size(args: &str) -> Option<u64> {
    ["first:", "last:"].iter().find_map(|key| {
        let compact: String = args.chars().filter(|c| !c.is_whitespace()).collect();
        let start = compact.find(key)? + key.len();
        let digits: String = compact
            .get(start..)?
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        digits.parse().ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_documented_example_costs_fifty_one() {
        let query = "query { viewer { login repositories(first: 100) { edges { node { id issues(first: 50) { edges { node { id labels(first: 60) { edges { node { id name } } } } } } } } } } }";
        assert_eq!(requests(query), 5101);
        assert_eq!(points(query), 51);
    }

    #[test]
    fn a_query_with_no_connection_costs_the_minimum() {
        assert_eq!(requests("query { viewer { login } }"), 0);
        assert_eq!(points("query { viewer { login } }"), 1);
    }

    #[test]
    fn variable_declarations_are_not_connections() {
        let query = "query($owner:String!,$after:String){repository(owner:$owner){pullRequests(first:100,after:$after){nodes{labels(first:10){nodes{name}}}}}}";
        assert_eq!(requests(query), 101);
    }
}

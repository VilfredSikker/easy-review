pub enum Node {
    Object(Object),
    Array(Array),
    Text(String),
    Other,
}

pub struct Object {
    pub open: usize,
    pub members: Vec<(String, Node, usize)>,
}

pub struct Array {
    pub open: usize,
    pub items: Vec<Node>,
    ends: Vec<usize>,
}

pub trait Container {
    fn open(&self) -> usize;
    fn last_end(&self) -> Option<usize>;
}

impl Container for Object {
    fn open(&self) -> usize {
        self.open
    }

    fn last_end(&self) -> Option<usize> {
        self.members.last().map(|(_, _, end)| *end)
    }
}

impl Container for Array {
    fn open(&self) -> usize {
        self.open
    }

    fn last_end(&self) -> Option<usize> {
        self.ends.last().copied()
    }
}

impl Object {
    pub fn member(&self, key: &str) -> Option<&Node> {
        self.members
            .iter()
            .rev()
            .find(|(name, ..)| name == key)
            .map(|(_, node, _)| node)
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        match self.member(key)? {
            Node::Text(text) => Some(text),
            _ => None,
        }
    }
}

struct Scanner<'a> {
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
}

const DEPTH: usize = 64;

pub fn document(text: &str) -> Result<Node, String> {
    let mut scanner = Scanner {
        text,
        bytes: text.as_bytes(),
        at: 0,
    };
    let node = scanner.value(0)?;
    scanner.space()?;
    if scanner.at < scanner.bytes.len() {
        return Err("it holds more than one JSON value".into());
    }
    Ok(node)
}

impl Scanner<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn space(&mut self) -> Result<(), String> {
        loop {
            match (self.peek(), self.bytes.get(self.at + 1).copied()) {
                (Some(b' ' | b'\t' | b'\n' | b'\r'), _) => self.at += 1,
                (Some(b'/'), Some(b'/')) => {
                    while self.peek().is_some_and(|c| c != b'\n') {
                        self.at += 1;
                    }
                }
                (Some(b'/'), Some(b'*')) => {
                    let close = self
                        .text
                        .get(self.at + 2..)
                        .and_then(|rest| rest.find("*/"))
                        .ok_or("a comment is never closed")?;
                    self.at += close + 4;
                }
                _ => return Ok(()),
            }
        }
    }

    fn value(&mut self, depth: usize) -> Result<Node, String> {
        if depth > DEPTH {
            return Err("it nests too deeply".into());
        }
        self.space()?;
        match self.peek() {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => self.string().map(Node::Text),
            Some(_) => {
                let start = self.at;
                while self
                    .peek()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || b"+-.".contains(&c))
                {
                    self.at += 1;
                }
                if self.at == start {
                    return Err("it is not JSON".into());
                }
                Ok(Node::Other)
            }
            None => Err("it ends early".into()),
        }
    }

    fn string(&mut self) -> Result<String, String> {
        let start = self.at;
        self.at += 1;
        loop {
            match self.peek() {
                Some(b'"') => break,
                Some(b'\\') => self.at += 2,
                Some(_) => self.at += 1,
                None => return Err("a string is never closed".into()),
            }
        }
        self.at += 1;
        let quoted = self
            .text
            .get(start..self.at)
            .ok_or("a string is not valid")?;
        serde_json::from_str(quoted).map_err(|_| "a string is not valid".into())
    }

    fn after_item(&mut self, close: u8) -> Result<bool, String> {
        self.space()?;
        match self.peek() {
            Some(b',') => {
                self.at += 1;
                self.space()?;
                if self.peek() == Some(close) {
                    self.at += 1;
                    return Ok(true);
                }
                Ok(false)
            }
            Some(c) if c == close => {
                self.at += 1;
                Ok(true)
            }
            _ => Err("a comma is missing".into()),
        }
    }

    fn object(&mut self, depth: usize) -> Result<Node, String> {
        let open = self.at;
        self.at += 1;
        let mut members = Vec::new();
        self.space()?;
        if self.peek() == Some(b'}') {
            self.at += 1;
            return Ok(Node::Object(Object { open, members }));
        }
        loop {
            self.space()?;
            if self.peek() != Some(b'"') {
                return Err("a key is not a string".into());
            }
            let key = self.string()?;
            self.space()?;
            if self.peek() != Some(b':') {
                return Err("a colon is missing".into());
            }
            self.at += 1;
            let node = self.value(depth + 1)?;
            members.push((key, node, self.at));
            if self.after_item(b'}')? {
                return Ok(Node::Object(Object { open, members }));
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Node, String> {
        let open = self.at;
        self.at += 1;
        let (mut items, mut ends) = (Vec::new(), Vec::new());
        self.space()?;
        if self.peek() == Some(b']') {
            self.at += 1;
            return Ok(Node::Array(Array { open, items, ends }));
        }
        loop {
            items.push(self.value(depth + 1)?);
            ends.push(self.at);
            if self.after_item(b']')? {
                return Ok(Node::Array(Array { open, items, ends }));
            }
        }
    }
}

pub fn without_comments(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match (bytes[at], bytes.get(at + 1).copied()) {
            (b'"', _) => {
                let start = at;
                at += 1;
                while at < bytes.len() && bytes[at] != b'"' {
                    at += if bytes[at] == b'\\' { 2 } else { 1 };
                }
                at = (at + 1).min(bytes.len());
                out.extend_from_slice(&bytes[start..at]);
            }
            (b'/', Some(b'/')) => {
                while at < bytes.len() && bytes[at] != b'\n' {
                    at += 1;
                }
            }
            (b'/', Some(b'*')) => {
                at = text
                    .get(at + 2..)
                    .and_then(|rest| rest.find("*/"))
                    .map_or(bytes.len(), |end| at + end + 4);
            }
            (b',', _) => {
                let next = bytes[at + 1..]
                    .iter()
                    .find(|c| !c.is_ascii_whitespace())
                    .copied();
                if !matches!(next, Some(b'}' | b']')) {
                    out.push(b',');
                }
                at += 1;
            }
            (c, _) => {
                out.push(c);
                at += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

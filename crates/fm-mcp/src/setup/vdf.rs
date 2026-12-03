//! Steam's KeyValues text format (`.vdf`, `.acf`): quoted keys, quoted values and braces.
//!
//! Only what Steam's own library, manifest and local config files use is read: `//` comments,
//! `\"` and `\\` escapes, and nested objects. Keys are compared without case, as Steam does.

/// One value in a KeyValues document.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Text(String),
    Object(Vec<(String, Node)>),
}

impl Node {
    /// The child under `key`, compared without case.
    pub fn get(&self, key: &str) -> Option<&Node> {
        match self {
            Node::Object(entries) => entries
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(key))
                .map(|(_, node)| node),
            Node::Text(_) => None,
        }
    }

    /// The node at a path of keys.
    pub fn at(&self, path: &[&str]) -> Option<&Node> {
        path.iter().try_fold(self, |node, key| node.get(key))
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Node::Text(text) => Some(text),
            Node::Object(_) => None,
        }
    }

    pub fn entries(&self) -> &[(String, Node)] {
        match self {
            Node::Object(entries) => entries,
            Node::Text(_) => &[],
        }
    }
}

/// Parse a whole document into one object holding its top-level entries.
pub fn parse(source: &str) -> Result<Node, String> {
    let tokens = tokenize(source)?;
    let mut position = 0;
    let entries = object(&tokens, &mut position, false)?;
    Ok(Node::Object(entries))
}

#[derive(Debug, PartialEq)]
enum Token {
    Text(String),
    Open,
    Close,
}

fn tokenize(source: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => tokens.push(Token::Open),
            '}' => tokens.push(Token::Close),
            '"' => {
                let mut text = String::new();
                loop {
                    match chars.next() {
                        Some('\\') => match chars.next() {
                            Some('n') => text.push('\n'),
                            Some('t') => text.push('\t'),
                            Some(other) => text.push(other),
                            None => return Err("an escape at the end of the file".into()),
                        },
                        Some('"') => break,
                        Some(other) => text.push(other),
                        None => return Err("a quoted string is never closed".into()),
                    }
                }
                tokens.push(Token::Text(text));
            }
            '/' if chars.peek() == Some(&'/') => {
                for next in chars.by_ref() {
                    if next == '\n' {
                        break;
                    }
                }
            }
            c if c.is_whitespace() => {}
            other => {
                // An unquoted token: read up to whitespace or a brace.
                let mut text = String::from(other);
                while let Some(&next) = chars.peek() {
                    if next.is_whitespace() || next == '{' || next == '}' || next == '"' {
                        break;
                    }
                    text.push(next);
                    chars.next();
                }
                tokens.push(Token::Text(text));
            }
        }
    }
    Ok(tokens)
}

fn object(
    tokens: &[Token],
    position: &mut usize,
    nested: bool,
) -> Result<Vec<(String, Node)>, String> {
    let mut entries = Vec::new();
    loop {
        match tokens.get(*position) {
            None if nested => return Err("an object is never closed".into()),
            None => return Ok(entries),
            Some(Token::Close) if nested => {
                *position += 1;
                return Ok(entries);
            }
            Some(Token::Close) => return Err("a closing brace with no object open".into()),
            Some(Token::Open) => return Err("an object with no key".into()),
            Some(Token::Text(key)) => {
                *position += 1;
                let value = match tokens.get(*position) {
                    Some(Token::Text(text)) => {
                        *position += 1;
                        Node::Text(text.clone())
                    }
                    Some(Token::Open) => {
                        *position += 1;
                        Node::Object(object(tokens, position, true)?)
                    }
                    _ => return Err(format!("the key {key:?} has no value")),
                };
                entries.push((key.clone(), value));
            }
        }
    }
}

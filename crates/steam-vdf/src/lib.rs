//! A minimal parser for Valve's "text VDF" format (also called KeyValues) -
//! the classic `"key" "value"` / `"key" { ... }` quoted-string format used
//! throughout the Steam client, including the `app_info.buffer` field
//! returned by `CMsgClientPICSProductInfoResponse` (confirmed as *text*
//! VDF, not the separate binary-KeyValues format, by reading
//! `SteamApps/Callbacks.cs`'s `TryReadTextBuffer` -> `KeyValue.ReadAsText`
//! in SteamKit2 - see steam-content's pics.rs).
//!
//! This is deliberately small: just enough to walk the structure of an
//! app-info blob (`depots.<id>.manifests.public.gid`, and friends), not a
//! general-purpose or fully spec-compliant VDF library. No existing crate
//! was vetted for this at the time it was written, so it's hand-rolled.

use std::fmt;
use thiserror::Error;

/// A parsed VDF value: either a leaf string, or a nested object made of
/// ordered `(key, value)` pairs.
///
/// Pairs are kept in a `Vec` rather than a map because VDF allows (and
/// Steam's own files occasionally contain) duplicate keys at the same
/// level - collapsing them into a map would silently drop data.
#[derive(Debug, Clone, PartialEq)]
pub enum Vdf {
    Str(String),
    Obj(Vec<(String, Vdf)>),
}

impl Vdf {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Vdf::Str(s) => Some(s),
            Vdf::Obj(_) => None,
        }
    }

    pub fn as_obj(&self) -> Option<&[(String, Vdf)]> {
        match self {
            Vdf::Obj(pairs) => Some(pairs),
            Vdf::Str(_) => None,
        }
    }

    /// Look up a direct child by key, case-insensitively (Steam's own VDF
    /// files are inconsistent about key casing between tools). Returns the
    /// *first* match if the key repeats.
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        self.as_obj()?
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v)
    }

    /// Walk a dotted path of keys (e.g. `"depots.2347770.manifests.public.gid"`),
    /// looking up each segment case-insensitively.
    pub fn path(&self, dotted_path: &str) -> Option<&Vdf> {
        let mut node = self;
        for segment in dotted_path.split('.') {
            node = node.get(segment)?;
        }
        Some(node)
    }
}

#[derive(Debug, Error)]
pub enum VdfError {
    #[error("unexpected end of input while {context}")]
    UnexpectedEof { context: &'static str },
    #[error("expected '{{' to open a block at byte offset {offset}, found {found:?}")]
    ExpectedOpenBrace { offset: usize, found: char },
    #[error("expected a key or '}}' at byte offset {offset}, found {found:?}")]
    ExpectedKeyOrClose { offset: usize, found: char },
    #[error("unterminated quoted string starting at byte offset {offset}")]
    UnterminatedString { offset: usize },
}

/// Parse a complete text-VDF document: `"root_key" { ... }`.
///
/// Returns the root key together with its value (almost always an
/// [`Vdf::Obj`]). Steam's own app-info buffers are a single root key
/// (`"appinfo"` or the app's own numeric id, depending on which tool wrote
/// it) wrapping everything else.
pub fn parse(input: &str) -> Result<(String, Vdf), VdfError> {
    let mut p = Parser::new(input);
    p.skip_trivia();
    let key = p.expect_string("reading the root key")?;
    p.skip_trivia();
    let value = p.parse_value()?;
    Ok((key, value))
}

struct Parser<'a> {
    chars: std::iter::Peekable<std::str::CharIndices<'a>>,
    input: &'a str,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            chars: input.char_indices().peekable(),
            input,
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.chars.peek().map(|&(_, c)| c)
    }

    fn peek_offset(&mut self) -> usize {
        self.chars
            .peek()
            .map(|&(i, _)| i)
            .unwrap_or(self.input.len())
    }

    fn bump(&mut self) -> Option<char> {
        self.chars.next().map(|(_, c)| c)
    }

    /// Skip whitespace, `//` line comments, and NUL padding bytes
    /// (app-info buffers are occasionally NUL-terminated).
    fn skip_trivia(&mut self) {
        loop {
            match self.peek() {
                Some(c) if c.is_whitespace() || c == '\0' => {
                    self.bump();
                }
                Some('/') => {
                    // Only treat as a comment if followed by a second '/';
                    // a lone '/' is not valid VDF syntax anyway, so either
                    // way we don't want to loop forever on it.
                    let mut lookahead = self.chars.clone();
                    lookahead.next();
                    if matches!(lookahead.peek(), Some(&(_, '/'))) {
                        for c in self.chars.by_ref() {
                            if c.1 == '\n' {
                                break;
                            }
                        }
                    } else {
                        break;
                    }
                }
                _ => break,
            }
        }
    }

    /// Reads one quoted or unquoted token. Steam's app-info is always
    /// quoted in practice, but bare (unquoted) tokens are valid VDF too, so
    /// both are supported.
    fn read_token(&mut self, context: &'static str) -> Result<String, VdfError> {
        match self.peek() {
            None => Err(VdfError::UnexpectedEof { context }),
            Some('"') => {
                let start = self.peek_offset();
                self.bump(); // opening quote
                let mut out = String::new();
                loop {
                    match self.bump() {
                        None => return Err(VdfError::UnterminatedString { offset: start }),
                        Some('"') => break,
                        Some('\\') => match self.bump() {
                            Some('n') => out.push('\n'),
                            Some('t') => out.push('\t'),
                            Some('\\') => out.push('\\'),
                            Some('"') => out.push('"'),
                            Some(other) => out.push(other),
                            None => return Err(VdfError::UnterminatedString { offset: start }),
                        },
                        Some(c) => out.push(c),
                    }
                }
                Ok(out)
            }
            Some(_) => {
                let mut out = String::new();
                while let Some(c) = self.peek() {
                    if c.is_whitespace() || c == '{' || c == '}' {
                        break;
                    }
                    out.push(c);
                    self.bump();
                }
                if out.is_empty() {
                    Err(VdfError::UnexpectedEof { context })
                } else {
                    Ok(out)
                }
            }
        }
    }

    fn expect_string(&mut self, context: &'static str) -> Result<String, VdfError> {
        self.read_token(context)
    }

    /// Skip an optional `[$WINDOWS]`/`[$OSX]`/... platform conditional that
    /// may follow a key-value pair. We don't evaluate these (the content
    /// system doesn't need platform filtering for the fields it reads) -
    /// just discard them so they don't get mistaken for the next key.
    fn skip_conditional(&mut self) {
        self.skip_trivia();
        if self.peek() == Some('[') {
            while let Some(c) = self.bump() {
                if c == ']' {
                    break;
                }
            }
        }
    }

    fn parse_value(&mut self) -> Result<Vdf, VdfError> {
        self.skip_trivia();
        if self.peek() == Some('{') {
            self.bump();
            let obj = self.parse_object_body()?;
            Ok(Vdf::Obj(obj))
        } else {
            let s = self.read_token("reading a value")?;
            Ok(Vdf::Str(s))
        }
    }

    fn parse_object_body(&mut self) -> Result<Vec<(String, Vdf)>, VdfError> {
        let mut pairs = Vec::new();
        loop {
            self.skip_trivia();
            match self.peek() {
                None => {
                    return Err(VdfError::UnexpectedEof {
                        context: "reading an object body",
                    })
                }
                Some('}') => {
                    self.bump();
                    break;
                }
                Some(_) => {
                    let key = self.read_token("reading a key")?;
                    let value = self.parse_value()?;
                    self.skip_conditional();
                    pairs.push((key, value));
                }
            }
        }
        Ok(pairs)
    }
}

impl fmt::Display for Vdf {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Vdf::Str(s) => write!(f, "{s:?}"),
            Vdf::Obj(pairs) => {
                write!(f, "{{ ")?;
                for (k, v) in pairs {
                    write!(f, "{k:?}: {v}, ")?;
                }
                write!(f, "}}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flat_pairs() {
        let (key, value) = parse(r#""root" { "a" "1" "b" "2" }"#).unwrap();
        assert_eq!(key, "root");
        assert_eq!(value.get("a").unwrap().as_str(), Some("1"));
        assert_eq!(value.get("b").unwrap().as_str(), Some("2"));
    }

    #[test]
    fn parses_nested_objects_and_dotted_path() {
        let vdf = r#"
            "appinfo"
            {
                "depots"
                {
                    "2347770"
                    {
                        "manifests"
                        {
                            "public"
                            {
                                "gid" "7395850285422660701"
                            }
                        }
                    }
                }
            }
        "#;
        let (key, value) = parse(vdf).unwrap();
        assert_eq!(key, "appinfo");
        let gid = value
            .path("depots.2347770.manifests.public.gid")
            .and_then(Vdf::as_str)
            .unwrap();
        assert_eq!(gid, "7395850285422660701");
    }

    #[test]
    fn handles_escapes_and_comments() {
        let vdf = "\"root\"\n{\n  // a comment\n  \"name\" \"line1\\nline2 \\\"quoted\\\"\"\n}";
        let (_, value) = parse(vdf).unwrap();
        assert_eq!(
            value.get("name").unwrap().as_str(),
            Some("line1\nline2 \"quoted\"")
        );
    }

    #[test]
    fn skips_platform_conditionals() {
        let vdf = r#""root" { "os" "windows" [$WINDOWS] "other" "1" }"#;
        let (_, value) = parse(vdf).unwrap();
        assert_eq!(value.get("os").unwrap().as_str(), Some("windows"));
        assert_eq!(value.get("other").unwrap().as_str(), Some("1"));
    }

    #[test]
    fn lookups_are_case_insensitive() {
        let (_, value) = parse(r#""Root" { "Common" { "Name" "Foo" } }"#).unwrap();
        assert_eq!(
            value.path("common.name").and_then(Vdf::as_str),
            Some("Foo")
        );
    }

    #[test]
    fn preserves_duplicate_keys_in_order() {
        let (_, value) = parse(r#""root" { "x" "1" "x" "2" }"#).unwrap();
        let pairs = value.as_obj().unwrap();
        let xs: Vec<_> = pairs
            .iter()
            .filter(|(k, _)| k == "x")
            .map(|(_, v)| v.as_str().unwrap())
            .collect();
        assert_eq!(xs, vec!["1", "2"]);
    }

    #[test]
    fn trailing_nul_padding_is_ignored() {
        let vdf = "\"root\" { \"a\" \"1\" }\0\0\0";
        let (_, value) = parse(vdf).unwrap();
        assert_eq!(value.get("a").unwrap().as_str(), Some("1"));
    }
}

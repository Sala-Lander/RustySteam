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
    #[error("invalid binary VDF at byte offset {offset}: {reason}")]
    Binary { offset: usize, reason: &'static str },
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

/// Parse Valve's binary KeyValues format into the same [`Vdf`] tree that
/// [`parse`] returns: nested blocks and strings. Scalar types (numbers,
/// pointers, colors, wide strings) become their text form, because the
/// binary KeyValues this workspace reads - Steam's user-stats achievement
/// schema - keeps every field it needs in strings and nested blocks.
///
/// The document is one nested block (usually with an empty root key) that
/// holds the top-level pairs; the returned object is that block's content.
pub fn parse_binary(data: &[u8]) -> Result<Vdf, VdfError> {
    let mut p = BinaryParser { data, pos: 0 };
    let ty = p.byte()?;
    if ty != 0x00 {
        return Err(VdfError::Binary {
            offset: p.pos.saturating_sub(1),
            reason: "a binary VDF document must start with a nested block",
        });
    }
    let root_key = p.cstring()?;
    let pairs = p.object()?;
    // A document that starts straight with `stats { ... }` has no outer root
    // block: keep the key so lookups for `stats` still work.
    if root_key.eq_ignore_ascii_case("stats") && !pairs.iter().any(|(key, _)| key.eq_ignore_ascii_case("stats")) {
        return Ok(Vdf::Obj(vec![(root_key, Vdf::Obj(pairs))]));
    }
    Ok(Vdf::Obj(pairs))
}

struct BinaryParser<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> BinaryParser<'a> {
    fn byte(&mut self) -> Result<u8, VdfError> {
        let byte = *self
            .data
            .get(self.pos)
            .ok_or(VdfError::UnexpectedEof { context: "reading binary VDF" })?;
        self.pos += 1;
        Ok(byte)
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], VdfError> {
        let end = self
            .pos
            .checked_add(count)
            .filter(|end| *end <= self.data.len())
            .ok_or(VdfError::UnexpectedEof { context: "reading binary VDF" })?;
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    /// A NUL-terminated UTF-8 string.
    fn cstring(&mut self) -> Result<String, VdfError> {
        let rest = &self.data[self.pos..];
        let Some(end) = rest.iter().position(|byte| *byte == 0) else {
            return Err(VdfError::UnexpectedEof { context: "reading a binary VDF string" });
        };
        let text = String::from_utf8_lossy(&rest[..end]).into_owned();
        self.pos += end + 1;
        Ok(text)
    }

    fn object(&mut self) -> Result<Vec<(String, Vdf)>, VdfError> {
        let mut pairs = Vec::new();
        loop {
            let ty = self.byte()?;
            if ty == 0x08 {
                break;
            }
            let key = self.cstring()?;
            let value = self.value(ty)?;
            pairs.push((key, value));
        }
        Ok(pairs)
    }

    fn value(&mut self, ty: u8) -> Result<Vdf, VdfError> {
        match ty {
            0x00 => Ok(Vdf::Obj(self.object()?)),
            0x01 => Ok(Vdf::Str(self.cstring()?)),
            0x02 => {
                let bytes = self.take(4)?;
                Ok(Vdf::Str(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]).to_string()))
            }
            0x03 => {
                let bytes = self.take(4)?;
                let value = f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                Ok(Vdf::Str(value.to_string()))
            }
            0x04 => {
                let bytes = self.take(4)?;
                Ok(Vdf::Str(format!("0x{:08x}", u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))))
            }
            0x05 => {
                // Wide string: NUL-terminated UTF-16LE.
                let mut units = Vec::new();
                loop {
                    let bytes = self.take(2)?;
                    let unit = u16::from_le_bytes([bytes[0], bytes[1]]);
                    if unit == 0 {
                        break;
                    }
                    units.push(unit);
                }
                Ok(Vdf::Str(String::from_utf16_lossy(&units)))
            }
            0x06 => {
                let bytes = self.take(4)?;
                Ok(Vdf::Str(format!("{:08x}", u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))))
            }
            0x07 => {
                let bytes = self.take(8)?;
                Ok(Vdf::Str(u64::from_le_bytes(bytes.try_into().unwrap_or([0; 8])).to_string()))
            }
            0x0A => {
                let bytes = self.take(8)?;
                Ok(Vdf::Str(i64::from_le_bytes(bytes.try_into().unwrap_or([0; 8])).to_string()))
            }
            _ => Err(VdfError::Binary {
                offset: self.pos.saturating_sub(1),
                reason: "unknown binary VDF value type",
            }),
        }
    }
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

/// Render `value` (almost always a [`Vdf::Obj`]) back into text VDF, under
/// `root_key`, matching the exact on-disk formatting real Steam itself
/// writes: one literal tab character per nesting level, a tab (not a
/// space) between a same-line key and its value, and the opening/closing
/// `{`/`}` of a nested object each on their own line at the owning key's
/// indent depth. Confirmed byte-for-byte (`od -c`) against a real
/// `libraryfolders.vdf` fixture bundled with the `keyvalues-parser` crate
/// (`LovecraftianHorror/vdf-rs`, `keyvalues-serde/examples/libraryfolders.vdf`) -
/// every line is `{tabs}"key"\t"value"\n` or `{tabs}"key"\n{tabs}{\n...{tabs}}\n`,
/// and the file ends with exactly one trailing newline after the final `}`.
///
/// This is the writer side of this module's hand-rolled, intentionally
/// small VDF support (see module docs for why no existing crate was used),
/// needed now that `steam-install`'s `acf` module writes real
/// `appmanifest_<id>.acf` files rather than only ever parsing VDF that
/// Steam itself produced.
pub fn write(root_key: &str, value: &Vdf) -> String {
    let mut out = String::new();
    write_quoted_key(&mut out, root_key);
    out.push('\n');
    write_value(&mut out, value, 0);
    out.push('\n');
    out
}

fn write_quoted_key(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
}

fn write_value(out: &mut String, value: &Vdf, depth: usize) {
    match value {
        // A bare top-level string value (no real appmanifest needs this -
        // the root is always an object - but handled so `write` never
        // panics on an unusual tree).
        Vdf::Str(s) => write_quoted_key(out, s),
        Vdf::Obj(pairs) => {
            out.push_str(&"\t".repeat(depth));
            out.push_str("{\n");
            for (key, child) in pairs {
                out.push_str(&"\t".repeat(depth + 1));
                write_quoted_key(out, key);
                match child {
                    Vdf::Str(s) => {
                        out.push('\t');
                        write_quoted_key(out, s);
                        out.push('\n');
                    }
                    Vdf::Obj(_) => {
                        out.push('\n');
                        write_value(out, child, depth + 1);
                    }
                }
            }
            out.push_str(&"\t".repeat(depth));
            out.push('}');
            // A nested object's closing brace needs its own newline too,
            // except the very last one (the root's), which `write` itself
            // appends - handled by always adding it here and letting
            // `write` add exactly one more after the top-level call.
            if depth > 0 {
                out.push('\n');
            }
        }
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

    /// Build a binary-KV schema blob: nested blocks are `0x00 key\0 ... 0x08`,
    /// strings are `0x01 key\0 value\0`.
    fn binary_schema() -> Vec<u8> {
        let mut data = Vec::new();
        data.push(0x00); // root block, empty key
        data.push(0x00);
        data.push(0x00); // stats block
        data.extend_from_slice(b"stats\0");
        data.push(0x00); // stat "4"
        data.extend_from_slice(b"4\0");
        data.push(0x00); // bits
        data.extend_from_slice(b"bits\0");
        data.push(0x00); // bit "0"
        data.extend_from_slice(b"0\0");
        data.push(0x01);
        data.extend_from_slice(b"name\0");
        data.extend_from_slice(b"ACH_FIRST\0");
        data.push(0x00); // display
        data.extend_from_slice(b"display\0");
        data.push(0x00); // name
        data.extend_from_slice(b"name\0");
        data.push(0x01);
        data.extend_from_slice(b"english\0");
        data.extend_from_slice(b"First!\0");
        data.push(0x08); // end display/name
        data.push(0x08); // end display
        data.push(0x08); // end bit 0
        data.push(0x08); // end bits
        data.push(0x08); // end stat 4
        data.push(0x08); // end stats
        data.push(0x08); // end root
        data
    }

    #[test]
    fn parses_binary_kv_schema() {
        let root = parse_binary(&binary_schema()).expect("binary schema should parse");
        let name = root
            .path("stats.4.bits.0.name")
            .and_then(Vdf::as_str)
            .unwrap_or("");
        assert_eq!(name, "ACH_FIRST");
        let display = root
            .path("stats.4.bits.0.display.name.english")
            .and_then(Vdf::as_str)
            .unwrap_or("");
        assert_eq!(display, "First!");
    }

    #[test]
    fn parses_binary_kv_scalars() {
        let mut data = Vec::new();
        data.push(0x00);
        data.push(0x00);
        data.push(0x02);
        data.extend_from_slice(b"hidden\0");
        data.extend_from_slice(&1i32.to_le_bytes());
        data.push(0x07);
        data.extend_from_slice(b"big\0");
        data.extend_from_slice(&42u64.to_le_bytes());
        data.push(0x08);
        data.push(0x08);
        let root = parse_binary(&data).expect("scalar schema should parse");
        assert_eq!(root.get("hidden").and_then(Vdf::as_str), Some("1"));
        assert_eq!(root.get("big").and_then(Vdf::as_str), Some("42"));
    }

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

    #[test]
    fn write_matches_real_steam_formatting_byte_for_byte() {
        // Matches the exact bytes of a real libraryfolders.vdf fixture
        // (od -c'd against keyvalues-parser's bundled example): one tab
        // per depth, tab (not space) between a same-line key and value,
        // braces on their own line, one trailing newline.
        let value = Vdf::Obj(vec![(
            "0".to_string(),
            Vdf::Obj(vec![("path".to_string(), Vdf::Str("C:\\Steam".to_string()))]),
        )]);
        let rendered = write("libraryfolders", &value);
        assert_eq!(
            rendered,
            "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\"C:\\\\Steam\"\n\t}\n}\n"
        );
    }

    #[test]
    fn write_then_parse_round_trips() {
        let original = Vdf::Obj(vec![
            ("appid".to_string(), Vdf::Str("440".to_string())),
            (
                "InstalledDepots".to_string(),
                Vdf::Obj(vec![(
                    "441".to_string(),
                    Vdf::Obj(vec![
                        ("manifest".to_string(), Vdf::Str("123456".to_string())),
                        ("size".to_string(), Vdf::Str("789".to_string())),
                    ]),
                )]),
            ),
        ]);
        let rendered = write("AppState", &original);
        let (key, parsed) = parse(&rendered).unwrap();
        assert_eq!(key, "AppState");
        assert_eq!(parsed, original);
    }

    #[test]
    fn write_escapes_quotes_and_backslashes_in_keys_and_values() {
        let value = Vdf::Obj(vec![("na\"me".to_string(), Vdf::Str("C:\\Games\\Foo".to_string()))]);
        let rendered = write("root", &value);
        assert_eq!(rendered, "\"root\"\n{\n\t\"na\\\"me\"\t\"C:\\\\Games\\\\Foo\"\n}\n");
        // and it parses back to the original, unescaped values
        let (_, parsed) = parse(&rendered).unwrap();
        assert_eq!(parsed.get("na\"me").unwrap().as_str(), Some("C:\\Games\\Foo"));
    }
}

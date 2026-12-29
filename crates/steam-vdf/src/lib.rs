use std::fmt;
use thiserror::Error;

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

    pub fn get(&self, key: &str) -> Option<&Vdf> {
        self.as_obj()?
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v)
    }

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

pub fn parse(input: &str) -> Result<(String, Vdf), VdfError> {
    let mut p = Parser::new(input);
    p.skip_trivia();
    let key = p.expect_string("reading the root key")?;
    p.skip_trivia();
    let value = p.parse_value()?;
    Ok((key, value))
}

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

    fn skip_trivia(&mut self) {
        loop {
            match self.peek() {
                Some(c) if c.is_whitespace() || c == '\0' => {
                    self.bump();
                }
                Some('/') => {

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

    fn read_token(&mut self, context: &'static str) -> Result<String, VdfError> {
        match self.peek() {
            None => Err(VdfError::UnexpectedEof { context }),
            Some('"') => {
                let start = self.peek_offset();
                self.bump();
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

    fn binary_schema() -> Vec<u8> {
        let mut data = Vec::new();
        data.push(0x00);
        data.push(0x00);
        data.push(0x00);
        data.extend_from_slice(b"stats\0");
        data.push(0x00);
        data.extend_from_slice(b"4\0");
        data.push(0x00);
        data.extend_from_slice(b"bits\0");
        data.push(0x00);
        data.extend_from_slice(b"0\0");
        data.push(0x01);
        data.extend_from_slice(b"name\0");
        data.extend_from_slice(b"ACH_FIRST\0");
        data.push(0x00);
        data.extend_from_slice(b"display\0");
        data.push(0x00);
        data.extend_from_slice(b"name\0");
        data.push(0x01);
        data.extend_from_slice(b"english\0");
        data.extend_from_slice(b"First!\0");
        data.push(0x08);
        data.push(0x08);
        data.push(0x08);
        data.push(0x08);
        data.push(0x08);
        data.push(0x08);
        data.push(0x08);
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

        let (_, parsed) = parse(&rendered).unwrap();
        assert_eq!(parsed.get("na\"me").unwrap().as_str(), Some("C:\\Games\\Foo"));
    }
}

#[cfg(test)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;

    fn any_vdf() -> impl Strategy<Value = Vdf> {
        let leaf = any::<String>().prop_map(Vdf::Str);
        leaf.prop_recursive(4, 32, 5, |inner| {
            prop::collection::vec((any::<String>(), inner), 0..5).prop_map(Vdf::Obj)
        })
    }

    proptest! {
        #[test]
        fn write_then_parse_gives_the_same_tree(value in any_vdf()) {
            let text = write("root", &value);
            let (key, parsed) = parse(&text).unwrap();
            prop_assert_eq!(key, "root");
            prop_assert_eq!(parsed, value);
        }

        #[test]
        fn text_parse_never_panics(input in any::<String>()) {
            let _ = parse(&input);
        }

        #[test]
        fn binary_parse_never_panics(data in prop::collection::vec(any::<u8>(), 0..512)) {
            let _ = parse_binary(&data);
        }
    }
}

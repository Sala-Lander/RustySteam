//! Turn Steam Store BBCode and HTML descriptions into clean text for iced.

/// Strip HTML tags, BBCode tags and decode the common HTML entities.
pub fn clean_text(input: &str) -> String {
    let without_html = strip_html(input);
    let without_bbcode = strip_bbcode(&without_html);
    let decoded = decode_entities(&without_bbcode);
    tidy_lines(&decoded)
}

fn strip_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find('<') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        // A '<' with no '>' is literal text.
        let Some(end) = after.find('>') else {
            out.push_str(&rest[pos..]);
            return out;
        };
        let tag = &after[..end];
        let trimmed = tag.trim_start();
        let closing = trimmed.starts_with('/');
        let name: String = trimmed
            .trim_start_matches('/')
            .chars()
            .take_while(|ch| ch.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        let self_closing = tag.trim_end().ends_with('/');
        match name.as_str() {
            "br" => {
                // A closing tag such as </br> adds no extra line.
                if !closing {
                    push_break(&mut out);
                }
            }
            "p" | "div" | "li" | "ul" | "ol" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" => {
                push_break(&mut out);
                // Only an opening <li> gets a bullet. A closing </li> only
                // starts a new line, so there are no empty bullets.
                if name == "li" && !closing {
                    out.push_str("• ");
                }
            }
            "script" | "style" | "svg" if !closing && !self_closing => {
                // Drop the element's text too, up to its closing tag.
                let remainder = &after[end + 1..];
                let lower = remainder.to_ascii_lowercase();
                let close = format!("</{name}");
                if let Some(close_pos) = lower.find(&close) {
                    if let Some(gt) = remainder[close_pos..].find('>') {
                        rest = &remainder[close_pos + gt + 1..];
                        continue;
                    }
                }
                // No closing tag: the rest of the text belongs to the element.
                return out;
            }
            _ => {}
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Start a new line, unless the text already ends with a line break (or is
/// still empty). This keeps `<li>...</li><li>...` on clean separate lines
/// without empty lines between the items.
fn push_break(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

fn strip_bbcode(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'[' {
            // Copy one full UTF-8 char.
            if let Some(ch) = input[i..].chars().next() {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
            continue;
        }
        let Some(rel_end) = lower[i..].find(']') else {
            out.push('[');
            i += 1;
            continue;
        };
        let end = i + rel_end;
        let tag = &lower[i + 1..end];
        let tag_trim = tag.trim();
        let tag_name: String = tag_trim
            .trim_start_matches('/')
            .split(|c: char| c == '=' || c.is_whitespace())
            .next()
            .unwrap_or("")
            .to_string();
        match tag_name.as_str() {
            "img" => {
                // Drop the image tag and everything up to its closing tag.
                if let Some(close_rel) = lower[end..].find("[/img]") {
                    i = end + close_rel + "[/img]".len();
                } else if let Some(close_rel) = lower[end..].find("[/IMG]") {
                    i = end + close_rel + "[/IMG]".len();
                } else {
                    i = end + 1;
                }
                continue;
            }
            "br" => {
                out.push('\n');
                i = end + 1;
                continue;
            }
            "*" => {
                out.push('\n');
                out.push_str("• ");
                i = end + 1;
                continue;
            }
            "b" | "i" | "u" | "s" | "url" | "list" | "olist" | "quote" | "code" | "spoiler" | "h1" | "h2" | "h3"
            | "h4" | "h5" | "h6" | "table" | "tr" | "td" | "th" | "noparse" | "center" | "color" | "size" | "font"
            | "highlight" | "previewyoutube" | "video" | "hr" | "p" | "o" => {
                if tag_name == "hr" || tag_name == "p" {
                    out.push('\n');
                }
                i = end + 1;
                continue;
            }
            _ => {}
        }
        // Unknown bracket text (for example [PC] in a game title): keep it.
        out.push('[');
        i += 1;
    }
    out
}

pub(crate) fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        let Some(semi) = after.find(';').filter(|&idx| idx <= 12) else {
            out.push('&');
            rest = after;
            continue;
        };
        let entity = &after[..semi];
        let decoded = match entity.to_ascii_lowercase().as_str() {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" | "#x27" => Some('\''),
            "nbsp" | "#160" | "#xa0" => Some(' '),
            "hellip" | "#8230" => Some('…'),
            "mdash" | "#8212" => Some('—'),
            "ndash" | "#8211" => Some('–'),
            "rsquo" | "#8217" => Some('’'),
            "lsquo" | "#8216" => Some('‘'),
            "ldquo" | "#8220" => Some('“'),
            "rdquo" | "#8221" => Some('”'),
            "copy" | "#169" => Some('©'),
            "reg" | "#174" => Some('®'),
            "trade" | "#8482" => Some('™'),
            _ => {
                if let Some(hex) = entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X")) {
                    u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
                } else if let Some(dec) = entity.strip_prefix('#') {
                    dec.parse::<u32>().ok().and_then(char::from_u32)
                } else {
                    None
                }
            }
        };
        match decoded {
            Some(ch) => {
                out.push(ch);
                rest = &after[semi + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn tidy_lines(input: &str) -> String {
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = Vec::new();
    for raw_line in normalized.split('\n') {
        // Keep intentional indentation out; collapse runs of spaces and tabs.
        let mut line = String::new();
        let mut last_space = false;
        for ch in raw_line.chars() {
            let ch = if ch == '\t' { ' ' } else { ch };
            if ch == ' ' {
                if !last_space {
                    line.push(' ');
                }
                last_space = true;
            } else {
                line.push(ch);
                last_space = false;
            }
        }
        let line = line.trim().to_string();
        // Drop a bullet with no text behind it (for example from an empty <li>).
        if line == "•" {
            continue;
        }
        if line.is_empty() {
            if !lines.is_empty() && lines.last().map(|l| !l.is_empty()).unwrap_or(false) {
                lines.push(String::new());
            }
        } else {
            lines.push(line);
        }
    }
    while lines.last().map(|line| line.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    lines.join("\n")
}

/// Shorten clean text for a card without cutting a word in the middle.
pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut cut = String::new();
    for ch in text.chars().take(max_chars) {
        cut.push(ch);
    }
    if let Some(pos) = cut.rfind(' ') {
        if pos > max_chars / 2 {
            cut.truncate(pos);
        }
    }
    cut.push('…');
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_html_and_entities() {
        let raw = "<strong>Minimum:</strong><br><ul class=\"bb_ul\"><li>OS: Windows 7<br></li></ul>&quot;Hi&quot; &amp; bye";
        let clean = clean_text(raw);
        assert!(clean.contains("Minimum:"));
        assert!(clean.contains("• OS: Windows 7"));
        assert!(clean.contains("\"Hi\" & bye"));
        assert!(!clean.contains("<"));
    }

    #[test]
    fn a_list_gets_one_bullet_per_item_and_no_empty_bullets() {
        let raw = "<ul><li>Requires a 64-bit processor</li><li>OS: Windows 10</li></ul>";
        let clean = clean_text(raw);
        assert_eq!(clean, "• Requires a 64-bit processor\n• OS: Windows 10");
        assert!(!clean.lines().any(|line| line.trim() == "•"));
    }

    #[test]
    fn drops_script_and_style_text() {
        let raw = "Before<script>var hidden = 1;</script>Middle<style>.x { color: red; }</style>After<br/>End";
        assert_eq!(clean_text(raw), "BeforeMiddleAfter\nEnd");
    }

    #[test]
    fn strips_bbcode_and_images() {
        let raw = "[b]Update[/b] [img]https://example.com/a.png[/img] Read [url=https://example.com]more[/url] [list][*]One[*]Two[/list]";
        let clean = clean_text(raw);
        assert!(clean.contains("Update"));
        assert!(clean.contains("Read more"));
        assert!(clean.contains("• One"));
        assert!(clean.contains("• Two"));
        assert!(!clean.contains("example.com/a.png"));
        assert!(!clean.contains("[url"));
    }
}

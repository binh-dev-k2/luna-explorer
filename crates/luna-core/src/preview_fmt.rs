//! Readable text/markup formatting for previews: JSON/XML pretty-printer and Markdown layout.

/// Formats JSON cleanly when `src` looks like a JSON object or array and parses cleanly.
pub fn format_json_pretty(src: &str) -> Option<String> {
    let trimmed = src.trim();
    if !(trimmed.starts_with('{') || trimmed.starts_with('[')) {
        return None;
    }
    let mut out = String::with_capacity(trimmed.len() + trimmed.len() / 4);
    let mut stack: Vec<char> = Vec::new();
    let mut chars = trimmed.chars().peekable();
    let mut in_str = false;
    let mut escape = false;
    let mut empty_container = false;

    let push_indent = |buf: &mut String, depth: usize| {
        for _ in 0..depth {
            buf.push_str("  ");
        }
    };

    while let Some(ch) = chars.next() {
        if in_str {
            out.push(ch);
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_str = false;
                empty_container = false;
            }
            continue;
        }
        match ch {
            '"' => {
                in_str = true;
                empty_container = false;
                out.push('"');
            }
            '{' | '[' => {
                empty_container = true;
                out.push(ch);
                stack.push(if ch == '{' { '}' } else { ']' });
                while chars.peek().is_some_and(|c| c.is_whitespace()) {
                    chars.next();
                }
                if !matches!(chars.peek(), Some('}' | ']')) {
                    out.push('\n');
                    push_indent(&mut out, stack.len());
                }
            }
            '}' | ']' => {
                let expected = stack.pop()?;
                if expected != ch {
                    return None;
                }
                if !empty_container {
                    out.push('\n');
                    push_indent(&mut out, stack.len());
                }
                empty_container = false;
                out.push(ch);
            }
            ',' => {
                empty_container = false;
                out.push(',');
                out.push('\n');
                push_indent(&mut out, stack.len());
            }
            ':' => {
                empty_container = false;
                out.push_str(": ");
            }
            c if c.is_whitespace() => {}
            c => {
                empty_container = false;
                out.push(c);
            }
        }
    }
    (!in_str && stack.is_empty()).then_some(out)
}

/// Indents nested XML/SVG/HTML tags while keeping short leaf `<tag>text</tag>` on one line.
pub fn format_xml_pretty(src: &str) -> Option<String> {
    let trimmed = src.trim();
    if !trimmed.starts_with('<') {
        return None;
    }
    let mut tokens: Vec<String> = Vec::new();
    let mut i = 0usize;
    let bytes = trimmed.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let end = trimmed[i..].find('>')?;
            tokens.push(trimmed[i..=i + end].trim().to_owned());
            i += end + 1;
        } else {
            let end = trimmed[i..].find('<').unwrap_or(trimmed.len() - i);
            let txt = trimmed[i..i + end].trim();
            if !txt.is_empty() {
                tokens.push(txt.to_owned());
            }
            i += end;
        }
    }
    if tokens.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(trimmed.len() + 64);
    let mut depth = 0usize;
    let mut idx = 0usize;
    while idx < tokens.len() {
        let tok = &tokens[idx];
        let is_close = tok.starts_with("</");
        let is_meta = tok.starts_with("<?") || tok.starts_with("<!");
        let is_self = tok.ends_with("/>");
        if is_close {
            depth = depth.saturating_sub(1);
        }
        for _ in 0..depth {
            out.push_str("  ");
        }
        out.push_str(tok);
        let inline_close = !is_close
            && !is_meta
            && !is_self
            && tok.starts_with('<')
            && idx + 2 < tokens.len()
            && !tokens[idx + 1].starts_with('<')
            && tokens[idx + 1].len() <= 80
            && tokens[idx + 2].starts_with("</");
        if inline_close {
            out.push_str(&tokens[idx + 1]);
            out.push_str(&tokens[idx + 2]);
            out.push('\n');
            idx += 3;
            continue;
        }
        out.push('\n');
        if tok.starts_with('<') && !is_close && !is_meta && !is_self {
            depth += 1;
        }
        idx += 1;
    }
    Some(out.trim_end().to_owned())
}

/// Renders Markdown cleanly for monospace/plain text preview panes (headings, lists, quotes, links).
pub fn format_markdown_readable(src: &str) -> String {
    let mut out = Vec::new();
    let mut in_code = false;
    for raw in src.lines() {
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            out.push("────────────────────────".to_owned());
            continue;
        }
        if in_code {
            out.push(format!("  {raw}"));
            continue;
        }
        if matches!(trimmed, "---" | "***" | "___") {
            out.push("────────────────────────────────".to_owned());
            continue;
        }
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) && trimmed.as_bytes().get(hashes) == Some(&b' ') {
            let title = clean_md_inline(trimmed[hashes + 1..].trim());
            out.push(if hashes == 1 {
                title.to_uppercase()
            } else {
                format!("▸ {title}")
            });
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("> ") {
            out.push(format!("│ {}", clean_md_inline(rest)));
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            let indent = raw.len() - trimmed.len();
            let pad = " ".repeat(indent);
            out.push(format!("{pad}• {}", clean_md_inline(rest)));
            continue;
        }
        out.push(clean_md_inline(raw));
    }
    out.join("\n")
}

fn clean_md_inline(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '[' {
            if let Some(close_b) = chars[i + 1..].iter().position(|&c| c == ']') {
                let end_b = i + 1 + close_b;
                if chars.get(end_b + 1) == Some(&'(') {
                    if let Some(close_p) = chars[end_b + 2..].iter().position(|&c| c == ')') {
                        let label: String = chars[i + 1..end_b].iter().collect();
                        let url: String = chars[end_b + 2..end_b + 2 + close_p].iter().collect();
                        out.push_str(&format!("{label} ({url})"));
                        i = end_b + 2 + close_p + 1;
                        continue;
                    }
                }
            }
        }
        if chars[i] == '`' {
            i += 1;
            continue;
        }
        if chars.get(i..i + 2) == Some(&['*', '*']) || chars.get(i..i + 2) == Some(&['_', '_']) {
            i += 2;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

pub fn format_text_preview(ext: &str, raw: &str, pretty: bool, markdown: bool) -> String {
    let ext = ext.to_ascii_lowercase();
    if pretty && ext == "json" {
        if let Some(f) = format_json_pretty(raw) {
            return f;
        }
    }
    if pretty && matches!(ext.as_str(), "xml" | "svg" | "xaml" | "csproj" | "config") {
        if let Some(f) = format_xml_pretty(raw) {
            return f;
        }
    }
    if markdown && matches!(ext.as_str(), "md" | "markdown") {
        return format_markdown_readable(raw);
    }
    raw.to_owned()
}

pub fn is_office_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "doc" | "docx" | "xls" | "xlsx" | "xlsm" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "rtf"
    )
}

pub fn is_video_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "mp4" | "mkv" | "mov" | "avi" | "wmv" | "webm" | "m4v" | "mpg" | "mpeg" | "3gp"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_formats_valid_json_and_rejects_broken_json() {
        let formatted = format_json_pretty(r#"{"a":1,"b":[true,"hi"]}"#).unwrap();
        assert_eq!(
            formatted,
            "{\n  \"a\": 1,\n  \"b\": [\n    true,\n    \"hi\"\n  ]\n}"
        );
        assert!(format_json_pretty("{broken").is_none());
        assert!(format_json_pretty("plain text").is_none());
    }

    #[test]
    fn pretty_formats_xml_with_inline_leaf() {
        let formatted =
            format_xml_pretty("<root><item id=\"1\">hello</item><empty/></root>").unwrap();
        assert_eq!(
            formatted,
            "<root>\n  <item id=\"1\">hello</item>\n  <empty/>\n</root>"
        );
    }

    #[test]
    fn formats_markdown_readable_or_leaves_raw_when_disabled() {
        let raw = "# Title\n- **Bold** [Link](https://example.com)\n> quote";
        let md = format_text_preview("md", raw, false, true);
        assert!(md.contains("TITLE"));
        assert!(md.contains("• Bold Link (https://example.com)"));
        assert!(md.contains("│ quote"));
        assert_eq!(format_text_preview("md", raw, false, false), raw);
    }
}

//! Pure-Rust editor, HTML export, and batch assembly helpers for `frmMain`.

use crate::assembler::assemble;
use crate::gui::frm_main::tokenize_8086_for_highlight;
use std::path::Path;

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Exports 8086 assembly source into a standalone syntax-highlighted HTML document.
pub fn export_source_to_html(source: &str, title: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let spans = tokenize_8086_for_highlight(source);
    let mut body = String::with_capacity(source.len() * 2);
    let mut cursor = 0usize;

    for (start, end, tag) in spans {
        if start > cursor && cursor < chars.len() {
            let plain: String = chars[cursor..start.min(chars.len())].iter().collect();
            body.push_str(&html_escape(&plain));
        }
        if end > start && end <= chars.len() {
            let seg: String = chars[start..end].iter().collect();
            body.push_str("<span class=\"tok-");
            body.push_str(tag);
            body.push_str("\">");
            body.push_str(&html_escape(&seg));
            body.push_str("</span>");
            cursor = end;
        }
    }
    if cursor < chars.len() {
        let tail: String = chars[cursor..].iter().collect();
        body.push_str(&html_escape(&tail));
    }

    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>{}</title>\n<style>\nbody{{background:#f4f4f2;color:#111;font-family:{};padding:24px;}}\npre{{background:#fff;border:1px solid #888;padding:16px;overflow:auto;line-height:1.45;font-size:13px;font-family:{};}}\n.tok-inst{{color:#0000cc;font-weight:bold;}}\n.tok-reg{{color:#880000;font-weight:bold;}}\n.tok-num{{color:#007755;}}\n.tok-str{{color:#aa5500;}}\n.tok-comment{{color:#666666;font-style:italic;}}\n</style>\n</head>\n<body>\n<h3>{}</h3>\n<pre>{}</pre>\n</body>\n</html>\n",
        html_escape(title),
        crate::platform::mono_font_css(),
        crate::platform::mono_font_css(),
        html_escape(title),
        body
    )
}

/// Finds the next occurrence of `needle` starting at `from_char` (wrapping around once).
/// Returns `(start_char_offset, end_char_offset)`.
pub fn find_next_char_range(
    text: &str,
    needle: &str,
    from_char: usize,
    case_sensitive: bool,
) -> Option<(usize, usize)> {
    if needle.is_empty() {
        return None;
    }
    let hay = if case_sensitive {
        text.to_string()
    } else {
        text.to_lowercase()
    };
    let pat = if case_sensitive {
        needle.to_string()
    } else {
        needle.to_lowercase()
    };
    let pat_chars = needle.chars().count();
    let total_chars = text.chars().count();
    let from_char = from_char.min(total_chars);

    let from_byte = hay
        .char_indices()
        .nth(from_char)
        .map(|(idx, _)| idx)
        .unwrap_or(hay.len());

    let found_byte = hay[from_byte..]
        .find(&pat)
        .map(|rel| from_byte + rel)
        .or_else(|| hay[..from_byte].find(&pat));

    found_byte.map(|b| {
        let start_c = hay[..b].chars().count();
        (start_c, start_c + pat_chars)
    })
}

/// Replaces all occurrences of `needle` with `replacement`.
pub fn replace_all_text(
    text: &str,
    needle: &str,
    replacement: &str,
    case_sensitive: bool,
) -> (String, usize) {
    if needle.is_empty() {
        return (text.to_string(), 0);
    }
    if case_sensitive {
        let count = text.matches(needle).count();
        return (text.replace(needle, replacement), count);
    }
    let hay_lower = text.to_lowercase();
    let pat_lower = needle.to_lowercase();
    if hay_lower.len() != text.len() {
        // Fallback for non-1:1 Unicode case folding: exact char-by-char scan
        let count = text.matches(needle).count();
        return (text.replace(needle, replacement), count);
    }
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut count = 0;
    while let Some(rel) = hay_lower[i..].find(&pat_lower) {
        let idx = i + rel;
        out.push_str(&text[i..idx]);
        out.push_str(replacement);
        i = idx + pat_lower.len();
        count += 1;
    }
    out.push_str(&text[i..]);
    (out, count)
}

/// Comments (`; `) or uncomments lines in `[start_line, end_line]` (0-based inclusive).
pub fn comment_lines(text: &str, start_line: usize, end_line: usize, add_comment: bool) -> String {
    let trailing_nl = text.ends_with('\n');
    let lo = start_line.min(end_line);
    let hi = start_line.max(end_line);
    let mut lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    for (idx, line) in lines.iter_mut().enumerate() {
        if idx < lo || idx > hi {
            continue;
        }
        if add_comment {
            *line = format!("; {}", line);
        } else {
            let trimmed = line.trim_start();
            let ws_len = line.len() - trimmed.len();
            if let Some(rest) = trimmed.strip_prefix("; ") {
                *line = format!("{}{}", &line[..ws_len], rest);
            } else if let Some(rest) = trimmed.strip_prefix(';') {
                *line = format!("{}{}", &line[..ws_len], rest);
            }
        }
    }
    let mut out = lines.join("\n");
    if trailing_nl && !out.is_empty() {
        out.push('\n');
    }
    out
}

/// Assembles all `.asm` files inside `dir` and returns `(filename, ok, bytes, detail)`.
pub fn batch_assemble_dir(dir: &Path) -> Result<Vec<(String, bool, usize, String)>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("read dir: {}", e))?;
    let mut paths: Vec<_> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("asm"))
        })
        .collect();
    paths.sort();

    let mut report = Vec::with_capacity(paths.len());
    for p in paths {
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match std::fs::read_to_string(&p) {
            Ok(src) => {
                let res = assemble(&src);
                if res.ok {
                    report.push((
                        name,
                        true,
                        res.binary.len(),
                        format!("OK ({})", res.format.as_str().to_uppercase()),
                    ));
                } else {
                    let msg = res
                        .errors
                        .first()
                        .map(|e| format!("L{}: {}", e.line, e.message))
                        .unwrap_or_else(|| "Unknown error".into());
                    report.push((name, false, 0, msg));
                }
            }
            Err(e) => report.push((name, false, 0, format!("Read error: {}", e))),
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_export_highlights_opcodes_and_escapes() {
        let html = export_source_to_html("mov ax, 1 ; <ok>\n", "test.asm");
        assert!(html.contains("<span class=\"tok-inst\">mov</span>"));
        assert!(html.contains("<span class=\"tok-reg\">ax</span>"));
        assert!(html.contains("&lt;ok&gt;"));
    }

    #[test]
    fn find_and_replace_wraps_and_counts() {
        let src = "mov ax, bx\nMOV CX, ax\n";
        assert_eq!(find_next_char_range(src, "mov", 1, false), Some((11, 14)));
        assert_eq!(find_next_char_range(src, "mov", 12, false), Some((0, 3)));
        let (rep, n) = replace_all_text(src, "ax", "dx", false);
        assert_eq!(n, 2);
        assert_eq!(rep, "mov dx, bx\nMOV CX, dx\n");
    }

    #[test]
    fn comment_and_uncomment_lines_roundtrip() {
        let src = "org 100h\nmov ax, 1\nret\n";
        let c = comment_lines(src, 1, 2, true);
        assert_eq!(c, "org 100h\n; mov ax, 1\n; ret\n");
        let u = comment_lines(&c, 1, 2, false);
        assert_eq!(u, src);
    }
}

use regex::{Regex, RegexBuilder};

fn split_lines_preserve(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return vec![""];
    }
    text.split('\n').collect()
}

pub fn line_col_from_char_offset(text: &str, char_offset: usize) -> (usize, usize) {
    let mut line = 1usize;
    let mut col = 1usize;
    for (i, ch) in text.chars().enumerate() {
        if i >= char_offset {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

pub fn duplicate_line(text: &str, line_1based: usize) -> String {
    let mut lines: Vec<String> = split_lines_preserve(text).into_iter().map(String::from).collect();
    let idx = line_1based.saturating_sub(1).min(lines.len().saturating_sub(1));
    let dup = lines[idx].clone();
    lines.insert(idx + 1, dup);
    lines.join("\n")
}

pub fn move_lines_up(text: &str, start_line: usize, end_line: usize) -> Option<(String, usize, usize)> {
    let mut lines: Vec<String> = split_lines_preserve(text).into_iter().map(String::from).collect();
    let s = start_line.saturating_sub(1);
    let e = end_line.saturating_sub(1).min(lines.len().saturating_sub(1));
    if s == 0 || s > e || e >= lines.len() {
        return None;
    }
    let above = lines.remove(s - 1);
    lines.insert(e, above);
    Some((lines.join("\n"), start_line - 1, end_line - 1))
}

pub fn move_lines_down(text: &str, start_line: usize, end_line: usize) -> Option<(String, usize, usize)> {
    let mut lines: Vec<String> = split_lines_preserve(text).into_iter().map(String::from).collect();
    let s = start_line.saturating_sub(1);
    let e = end_line.saturating_sub(1).min(lines.len().saturating_sub(1));
    if s > e || e + 1 >= lines.len() {
        return None;
    }
    let below = lines.remove(e + 1);
    lines.insert(s, below);
    Some((lines.join("\n"), start_line + 1, end_line + 1))
}

pub fn delete_line(text: &str, line_1based: usize) -> String {
    let mut lines: Vec<String> = split_lines_preserve(text).into_iter().map(String::from).collect();
    if lines.len() <= 1 {
        return String::new();
    }
    let idx = line_1based.saturating_sub(1).min(lines.len() - 1);
    lines.remove(idx);
    lines.join("\n")
}

pub fn join_lines(text: &str, line_1based: usize) -> String {
    let mut lines: Vec<String> = split_lines_preserve(text).into_iter().map(String::from).collect();
    let idx = line_1based.saturating_sub(1);
    if idx + 1 >= lines.len() {
        return text.to_string();
    }
    let next = lines.remove(idx + 1);
    let trimmed_next = next.trim_start();
    if !lines[idx].ends_with(' ') && !lines[idx].is_empty() && !trimmed_next.is_empty() {
        lines[idx].push(' ');
    }
    lines[idx].push_str(trimmed_next);
    lines.join("\n")
}

pub fn indent_lines(text: &str, start_line: usize, end_line: usize, tab_size: usize) -> String {
    let pad = " ".repeat(tab_size.max(1));
    let mut lines: Vec<String> = split_lines_preserve(text).into_iter().map(String::from).collect();
    let s = start_line.saturating_sub(1);
    let e = end_line.saturating_sub(1).min(lines.len().saturating_sub(1));
    for line in &mut lines[s..=e] {
        line.insert_str(0, &pad);
    }
    lines.join("\n")
}

pub fn outdent_lines(text: &str, start_line: usize, end_line: usize, tab_size: usize) -> String {
    let mut lines: Vec<String> = split_lines_preserve(text).into_iter().map(String::from).collect();
    let s = start_line.saturating_sub(1);
    let e = end_line.saturating_sub(1).min(lines.len().saturating_sub(1));
    for line in &mut lines[s..=e] {
        if line.starts_with('\t') {
            line.remove(0);
        } else {
            let spaces = line.chars().take(tab_size).take_while(|&c| c == ' ').count();
            line.drain(..spaces);
        }
    }
    lines.join("\n")
}

pub fn toggle_comment_lines(text: &str, start_line: usize, end_line: usize) -> String {
    let mut lines: Vec<String> = split_lines_preserve(text).into_iter().map(String::from).collect();
    let s = start_line.saturating_sub(1);
    let e = end_line.saturating_sub(1).min(lines.len().saturating_sub(1));
    if s > e {
        return text.to_string();
    }
    let all_commented = lines[s..=e]
        .iter()
        .filter(|l| !l.trim().is_empty())
        .all(|l| l.trim_start().starts_with(';'));
    for line in &mut lines[s..=e] {
        if all_commented {
            let trimmed = line.trim_start();
            if trimmed.starts_with(';') {
                let ws = line.len() - trimmed.len();
                let remove_len = if trimmed.starts_with("; ") { 2 } else { 1 };
                line.drain(ws..ws + remove_len);
            }
        } else if !line.trim().is_empty() {
            line.insert_str(0, "; ");
        }
    }
    lines.join("\n")
}

pub fn find_matching_bracket(text: &str, char_offset: usize) -> Option<usize> {
    let chars: Vec<char> = text.chars().collect();
    let ch = *chars.get(char_offset)?;
    let (open, close, forward) = match ch {
        '(' => ('(', ')', true),
        '[' => ('[', ']', true),
        '{' => ('{', '}', true),
        ')' => ('(', ')', false),
        ']' => ('[', ']', false),
        '}' => ('{', '}', false),
        _ => return None,
    };
    let mut depth = 0i32;
    if forward {
        for (i, &c) in chars.iter().enumerate().skip(char_offset) {
            if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
    } else {
        for i in (0..=char_offset).rev() {
            let c = chars[i];
            if c == close {
                depth += 1;
            } else if c == open {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
    }
    None
}

fn build_search_regex(
    pattern: &str,
    case_sensitive: bool,
    use_regex: bool,
    whole_word: bool,
) -> Result<Regex, String> {
    if pattern.is_empty() {
        return Err("Empty search pattern".into());
    }
    let mut pat = if use_regex {
        pattern.to_string()
    } else {
        regex::escape(pattern)
    };
    if whole_word {
        pat = format!(r"\b(?:{})\b", pat);
    }
    RegexBuilder::new(&pat)
        .case_insensitive(!case_sensitive)
        .multi_line(true)
        .build()
        .map_err(|e| format!("Invalid regex: {}", e))
}

fn byte_to_char_idx(text: &str, byte_idx: usize) -> usize {
    text[..byte_idx.min(text.len())].chars().count()
}

pub fn find_all_matches(
    text: &str,
    pattern: &str,
    case_sensitive: bool,
    use_regex: bool,
    whole_word: bool,
) -> Result<Vec<(usize, usize)>, String> {
    let re = build_search_regex(pattern, case_sensitive, use_regex, whole_word)?;
    Ok(re
        .find_iter(text)
        .filter(|m| m.end() > m.start())
        .map(|m| (byte_to_char_idx(text, m.start()), byte_to_char_idx(text, m.end())))
        .collect())
}

pub fn replace_all_matches(
    text: &str,
    pattern: &str,
    replacement: &str,
    case_sensitive: bool,
    use_regex: bool,
    whole_word: bool,
) -> Result<(String, usize), String> {
    let re = build_search_regex(pattern, case_sensitive, use_regex, whole_word)?;
    let count = re.find_iter(text).count();
    let out = if use_regex {
        re.replace_all(text, replacement).into_owned()
    } else {
        re.replace_all(text, regex::NoExpand(replacement)).into_owned()
    };
    Ok((out, count))
}

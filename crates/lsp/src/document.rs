use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use retroproc_core::assembler::assemble;
use retroproc_core::types::AssemblerResult;
use lsp_types::{Position, Range, TextDocumentContentChangeEvent, Uri};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionEncoding {
    Utf8,
    Utf16,
}

impl Default for PositionEncoding {
    fn default() -> Self {
        Self::Utf16
    }
}

#[derive(Debug, Clone)]
pub struct Document {
    pub uri: Uri,
    pub version: i32,
    pub text: String,
    cached_assembly: Option<AssemblerResult>,
}

impl Document {
    pub fn new(uri: Uri, version: i32, text: String) -> Self {
        Self {
            uri,
            version,
            text,
            cached_assembly: None,
        }
    }

    pub fn assembly(&mut self) -> &AssemblerResult {
        if self.cached_assembly.is_none() {
            let res = assemble(&self.text);
            self.cached_assembly = Some(res);
        }
        self.cached_assembly.as_ref().expect("cached assembly")
    }

    pub fn apply_changes(
        &mut self,
        version: i32,
        changes: Vec<TextDocumentContentChangeEvent>,
        encoding: PositionEncoding,
    ) {
        self.version = version;
        for change in changes {
            match change.range {
                Some(range) => {
                    let start = position_to_offset(&self.text, range.start, encoding);
                    let end = position_to_offset(&self.text, range.end, encoding);
                    let (lo, hi) = if start <= end {
                        (start, end)
                    } else {
                        (end, start)
                    };
                    self.text.replace_range(lo..hi, &change.text);
                }
                None => {
                    self.text = change.text;
                }
            }
        }
        self.cached_assembly = None;
    }
}

#[derive(Debug, Default)]
pub struct DocumentStore {
    docs: HashMap<Uri, Document>,
}

impl DocumentStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open(&mut self, uri: Uri, version: i32, text: String) -> &mut Document {
        self.docs
            .insert(uri.clone(), Document::new(uri.clone(), version, text));
        self.docs.get_mut(&uri).expect("just inserted")
    }

    pub fn change(
        &mut self,
        uri: &Uri,
        version: i32,
        changes: Vec<TextDocumentContentChangeEvent>,
        encoding: PositionEncoding,
    ) -> Option<&mut Document> {
        let doc = self.docs.get_mut(uri)?;
        doc.apply_changes(version, changes, encoding);
        Some(doc)
    }

    pub fn close(&mut self, uri: &Uri) {
        self.docs.remove(uri);
    }

    pub fn get(&self, uri: &Uri) -> Option<&Document> {
        self.docs.get(uri)
    }

    pub fn get_mut(&mut self, uri: &Uri) -> Option<&mut Document> {
        self.docs.get_mut(uri)
    }
}

/// Returns the byte offset in `text` corresponding to `pos` under `encoding`.
pub fn position_to_offset(text: &str, pos: Position, encoding: PositionEncoding) -> usize {
    let target_line = pos.line as usize;
    let mut line_idx = 0usize;
    let mut line_start = 0usize;

    for (idx, b) in text.bytes().enumerate() {
        if line_idx == target_line {
            break;
        }
        if b == b'\n' {
            line_idx += 1;
            line_start = idx + 1;
        }
    }

    if line_idx < target_line {
        return text.len();
    }

    let rest = &text[line_start..];
    let line_end_rel = rest.find('\n').unwrap_or(rest.len());
    let mut line_slice = &rest[..line_end_rel];
    if let Some(stripped) = line_slice.strip_suffix('\r') {
        line_slice = stripped;
    }

    let col = pos.character as usize;
    let rel_bytes = match encoding {
        PositionEncoding::Utf8 => {
            let mut clamped = col.min(line_slice.len());
            while clamped > 0 && !line_slice.is_char_boundary(clamped) {
                clamped -= 1;
            }
            clamped
        }
        PositionEncoding::Utf16 => {
            let mut utf16_count = 0usize;
            let mut byte_pos = 0usize;
            for ch in line_slice.chars() {
                let len16 = ch.len_utf16();
                if utf16_count + len16 > col {
                    break;
                }
                utf16_count += len16;
                byte_pos += ch.len_utf8();
            }
            byte_pos
        }
    };

    line_start + rel_bytes
}

/// Returns the LSP `Position` for a byte `offset` in `text` under `encoding`.
pub fn offset_to_position(text: &str, offset: usize, encoding: PositionEncoding) -> Position {
    let clamped = offset.min(text.len());
    let prefix = &text[..clamped];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() as u32;
    let line_start = prefix.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line_prefix = &text[line_start..clamped];
    let character = match encoding {
        PositionEncoding::Utf8 => line_prefix.len() as u32,
        PositionEncoding::Utf16 => line_prefix.chars().map(|c| c.len_utf16() as u32).sum(),
    };
    Position::new(line, character)
}

/// Converts a 0-based byte column on a given line into an LSP `character` under `encoding`.
pub fn byte_col_to_lsp_col(line_text: &str, byte_col: usize, encoding: PositionEncoding) -> u32 {
    let line_clean = line_text.strip_suffix('\r').unwrap_or(line_text);
    let mut clamped = byte_col.min(line_clean.len());
    while clamped > 0 && !line_clean.is_char_boundary(clamped) {
        clamped -= 1;
    }
    match encoding {
        PositionEncoding::Utf8 => clamped as u32,
        PositionEncoding::Utf16 => line_clean[..clamped]
            .chars()
            .map(|c| c.len_utf16() as u32)
            .sum(),
    }
}

pub fn make_range(
    text: &str,
    start_byte: usize,
    end_byte: usize,
    encoding: PositionEncoding,
) -> Range {
    Range::new(
        offset_to_position(text, start_byte, encoding),
        offset_to_position(text, end_byte, encoding),
    )
}

pub fn uri_to_path(uri: &Uri) -> Option<PathBuf> {
    let raw = uri.as_str();
    let rest = raw.strip_prefix("file://")?;
    let decoded = percent_decode(rest);
    // Windows drive letter: file:///C:/path -> /C:/path -> C:/path
    let normalized = if decoded.starts_with('/')
        && decoded.as_bytes().get(2) == Some(&b':')
        && decoded
            .as_bytes()
            .get(1)
            .is_some_and(|b| b.is_ascii_alphabetic())
    {
        &decoded[1..]
    } else {
        decoded.as_str()
    };
    Some(PathBuf::from(normalized))
}

pub fn path_to_uri(path: &Path) -> Option<Uri> {
    let s = path.to_str()?;
    let slash = s.replace('\\', "/");
    let encoded = percent_encode_path(&slash);
    let uri_str = if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else if encoded.as_bytes().get(1) == Some(&b':')
        && encoded
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic())
    {
        format!("file:///{encoded}")
    } else {
        format!("file:///{encoded}")
    };
    Uri::from_str(&uri_str).ok()
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn percent_encode_path(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'~'
            | b'/'
            | b':' => out.push(b as char),
            _ => {
                out.push('%');
                out.push(hex_char(b >> 4));
                out.push(hex_char(b & 0x0F));
            }
        }
    }
    out
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn hex_char(v: u8) -> char {
    match v {
        0..=9 => (b'0' + v) as char,
        10..=15 => (b'A' + (v - 10)) as char,
        _ => '0',
    }
}

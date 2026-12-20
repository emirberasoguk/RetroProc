//! File encodings (UTF-8, CP437, Windows-1254) and line endings.
//!
//! A file is decoded to text with `\n` line ends. `FileMeta` remembers how it came from disk, so
//! an unchanged file is written back byte for byte and a changed one keeps its encoding and
//! line ending.

use std::path::Path;
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Cp437,
    Windows1254,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eol {
    Lf,
    Crlf,
}

impl Encoding {
    pub const ALL: [Encoding; 4] = [Encoding::Utf8, Encoding::Utf8Bom, Encoding::Cp437, Encoding::Windows1254];

    pub fn label(self) -> &'static str {
        match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf8Bom => "UTF-8 BOM",
            Encoding::Cp437 => "CP437",
            Encoding::Windows1254 => "Windows-1254",
        }
    }
}

impl Eol {
    pub fn label(self) -> &'static str {
        match self {
            Eol::Lf => "LF",
            Eol::Crlf => "CRLF",
        }
    }
}

const BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

/// CP437 bytes 0x80..=0xFF.
const CP437_HIGH: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', //
    'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', '¢', '£', '¥', '₧', 'ƒ', //
    'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '⌐', '¬', '½', '¼', '¡', '«', '»', //
    '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕', '╣', '║', '╗', '╝', '╜', '╛', '┐', //
    '└', '┴', '┬', '├', '─', '┼', '╞', '╟', '╚', '╔', '╩', '╦', '╠', '═', '╬', '╧', //
    '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘', '┌', '█', '▄', '▌', '▐', '▀', //
    'α', 'ß', 'Γ', 'π', 'Σ', 'σ', 'µ', 'τ', 'Φ', 'Θ', 'Ω', 'δ', '∞', 'φ', 'ε', '∩', //
    '≡', '±', '≥', '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²', '■', '\u{a0}',
];

/// Windows-1254 bytes 0x80..=0x9F; the undefined ones map to the same C1 code point so they
/// survive a round trip.
const CP1254_C1: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', '\u{8e}', '\u{8f}', //
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', '\u{9e}', 'Ÿ',
];

fn decode_single(bytes: &[u8], enc: Encoding) -> String {
    bytes
        .iter()
        .map(|&b| match (enc, b) {
            (_, 0..=0x7F) => b as char,
            (Encoding::Cp437, _) => CP437_HIGH[(b - 0x80) as usize],
            (_, 0x80..=0x9F) => CP1254_C1[(b - 0x80) as usize],
            (_, 0xD0) => 'Ğ',
            (_, 0xDD) => 'İ',
            (_, 0xDE) => 'Ş',
            (_, 0xF0) => 'ğ',
            (_, 0xFD) => 'ı',
            (_, 0xFE) => 'ş',
            _ => b as char, // Latin-1 range
        })
        .collect()
}

fn encode_char(c: char, enc: Encoding) -> Option<u8> {
    if (c as u32) < 0x80 {
        return Some(c as u8);
    }
    (0x80..=0xFFu16).map(|b| b as u8).find(|&b| decode_single(&[b], enc).starts_with(c))
}

/// Decodes `bytes` as `enc`. Bytes of a single-byte encoding always decode.
pub fn decode_as(bytes: &[u8], enc: Encoding) -> Result<String, String> {
    match enc {
        Encoding::Utf8 => String::from_utf8(bytes.to_vec()).map_err(|e| e.to_string()),
        Encoding::Utf8Bom => {
            String::from_utf8(bytes.strip_prefix(&BOM).unwrap_or(bytes).to_vec()).map_err(|e| e.to_string())
        }
        _ => Ok(decode_single(bytes, enc)),
    }
}

/// What a file looked like on disk.
#[derive(Debug, Clone)]
pub struct FileMeta {
    pub encoding: Encoding,
    pub eol: Eol,
    /// Both line ends were found; saving a changed file writes only `eol`.
    pub mixed_eol: bool,
    /// Bytes as read or last written, and the text they decode to.
    raw: Option<Vec<u8>>,
    pristine: String,
    mtime: Option<SystemTime>,
}

impl Default for FileMeta {
    fn default() -> Self {
        Self { encoding: Encoding::Utf8, eol: Eol::Lf, mixed_eol: false, raw: None, pristine: String::new(), mtime: None }
    }
}

/// Counts `\r\n` and bare `\n`.
fn count_eols(text: &str) -> (usize, usize) {
    let crlf = text.matches("\r\n").count();
    (crlf, text.matches('\n').count() - crlf)
}

impl FileMeta {
    /// Reads `path`: the text (line ends as `\n`) and how it was stored. Bytes that are not
    /// UTF-8 are taken as Windows-1254.
    pub fn read(path: &Path) -> Result<(String, Self), String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        let enc = if bytes.starts_with(&BOM) && std::str::from_utf8(&bytes[3..]).is_ok() {
            Encoding::Utf8Bom
        } else if std::str::from_utf8(&bytes).is_ok() {
            Encoding::Utf8
        } else {
            Encoding::Windows1254
        };
        Ok(Self::from_bytes(bytes, enc, mtime))
    }

    /// Decodes `bytes` as `enc` (single-byte encodings and valid UTF-8 never fail).
    pub fn from_bytes(bytes: Vec<u8>, enc: Encoding, mtime: Option<SystemTime>) -> (String, Self) {
        let decoded = decode_as(&bytes, enc).unwrap_or_else(|_| decode_single(&bytes, Encoding::Windows1254));
        let (crlf, lf) = count_eols(&decoded);
        let eol = if crlf > lf { Eol::Crlf } else { Eol::Lf };
        let text = if eol == Eol::Crlf { decoded.replace("\r\n", "\n") } else { decoded };
        let meta = Self {
            encoding: enc,
            eol,
            mixed_eol: crlf > 0 && lf > 0,
            raw: Some(bytes),
            pristine: text.clone(),
            mtime,
        };
        (text, meta)
    }

    /// Writes the next save in `encoding` and `eol`; the original bytes are no longer reused.
    pub fn convert(&mut self, encoding: Encoding, eol: Eol) {
        self.encoding = encoding;
        self.eol = eol;
        self.mixed_eol = false;
        self.raw = None;
    }

    /// Same file, other encoding. `None` when the bytes are not valid in it (UTF-8).
    pub fn reinterpret(&self, enc: Encoding) -> Option<(String, Self)> {
        let bytes = self.raw.clone()?;
        decode_as(&bytes, enc).ok()?;
        Some(Self::from_bytes(bytes, enc, self.mtime))
    }

    /// Characters of `text` the encoding cannot hold, each once.
    pub fn unrepresentable(&self, text: &str) -> Vec<char> {
        let mut bad = Vec::new();
        if matches!(self.encoding, Encoding::Cp437 | Encoding::Windows1254) {
            for c in text.chars() {
                if c != '\n' && c != '\r' && encode_char(c, self.encoding).is_none() && !bad.contains(&c) {
                    bad.push(c);
                }
            }
        }
        bad
    }

    /// The bytes to write. The unchanged text gives back the original bytes. Characters the
    /// encoding cannot hold become `?`; ask the user first (`unrepresentable`).
    pub fn to_bytes(&self, text: &str) -> Vec<u8> {
        if let (Some(raw), true) = (&self.raw, text == self.pristine) {
            return raw.clone();
        }
        let text = if self.eol == Eol::Crlf { text.replace("\r\n", "\n").replace('\n', "\r\n") } else { text.to_string() };
        match self.encoding {
            Encoding::Utf8 => text.into_bytes(),
            Encoding::Utf8Bom => [&BOM[..], text.as_bytes()].concat(),
            enc => text.chars().map(|c| encode_char(c, enc).unwrap_or(b'?')).collect(),
        }
    }

    /// After a successful write of `bytes` for `text` to `path`.
    pub fn note_saved(&mut self, path: &Path, bytes: Vec<u8>, text: &str) {
        self.raw = Some(bytes);
        self.pristine = text.to_string();
        self.mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    }

    /// Has the file at `path` changed since it was read or written here?
    pub fn external_change(&self, path: &Path) -> ExternalChange {
        let Ok(meta) = std::fs::metadata(path) else {
            return if self.raw.is_some() { ExternalChange::Deleted } else { ExternalChange::None };
        };
        let Some(raw) = &self.raw else {
            return ExternalChange::None;
        };
        if meta.modified().ok() == self.mtime && meta.len() == raw.len() as u64 {
            return ExternalChange::None;
        }
        match std::fs::read(path) {
            Ok(now) if now == *raw => ExternalChange::None,
            _ => ExternalChange::Modified,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalChange {
    None,
    Modified,
    Deleted,
}

/// Copies the current file at `path` into `dir` as `<name>.<unix seconds>.bak`, keeping the
/// newest `keep` copies of that name. A missing file needs no backup.
pub fn backup_file(path: &Path, dir: &Path, keep: usize) -> std::io::Result<()> {
    if !path.is_file() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let secs = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut stamp = secs;
    while dir.join(format!("{name}.{stamp}.bak")).exists() {
        stamp += 1;
    }
    std::fs::copy(path, dir.join(format!("{name}.{stamp}.bak")))?;
    let prefix = format!("{name}.");
    let mut old: Vec<(u64, std::path::PathBuf)> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let f = e.file_name().to_string_lossy().into_owned();
            let n = f.strip_prefix(&prefix)?.strip_suffix(".bak")?.parse::<u64>().ok()?;
            Some((n, e.path()))
        })
        .collect();
    old.sort();
    while old.len() > keep {
        let (_, p) = old.remove(0);
        let _ = std::fs::remove_file(p);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("emu8086-enc-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Every encoding and line end: open, save unchanged = same bytes; edit and save keeps both.
    #[test]
    fn round_trips_every_encoding_and_eol() {
        let cases: Vec<(Encoding, &str)> = vec![
            (Encoding::Utf8, "; çğıöşü İ\nmov ax, 1\n"),
            (Encoding::Utf8Bom, "; çğıöşü\nmov ax, 1\n"),
            (Encoding::Cp437, "; ┌─┐ é ñ ░\nmov ax, 1\n"),
            (Encoding::Windows1254, "; çğıöşü ĞİŞ €\nmov ax, 1\n"),
        ];
        for (enc, text) in cases {
            for eol in [Eol::Lf, Eol::Crlf] {
                let src = if eol == Eol::Crlf { text.replace('\n', "\r\n") } else { text.to_string() };
                // Build the on-disk bytes with the encoding under test.
                let meta = FileMeta { encoding: enc, eol: Eol::Lf, ..Default::default() };
                let disk = meta.to_bytes(&src);
                let (decoded, m) = FileMeta::from_bytes(disk.clone(), enc, None);
                assert_eq!(decoded, text, "{enc:?} {eol:?}");
                assert_eq!(m.eol, eol);
                assert_eq!(m.to_bytes(&decoded), disk, "unchanged file differs: {enc:?} {eol:?}");
                let edited = format!("{decoded}nop\n");
                let out = m.to_bytes(&edited);
                let (again, m2) = FileMeta::from_bytes(out, enc, None);
                assert_eq!((again, m2.eol), (edited, eol));
            }
        }
    }

    #[test]
    fn mixed_line_ends_are_kept_when_unchanged() {
        let disk = b"a\r\nb\r\nc\nd\r\n".to_vec();
        let (text, m) = FileMeta::from_bytes(disk.clone(), Encoding::Utf8, None);
        assert!(m.mixed_eol);
        assert_eq!(m.to_bytes(&text), disk);
    }

    #[test]
    fn detects_encoding_from_file() {
        let d = tmp("detect");
        let cases: [(&[u8], Encoding); 4] = [
            (b"mov ax, 1\n", Encoding::Utf8),
            (b"\xEF\xBB\xBF; \xC3\xA7\n", Encoding::Utf8Bom),
            (b"; \xFD\xFE\xF0\n", Encoding::Windows1254),
            (b"; \xC3\xA7\n", Encoding::Utf8),
        ];
        for (i, (bytes, enc)) in cases.iter().enumerate() {
            let p = d.join(format!("f{i}.asm"));
            std::fs::write(&p, bytes).unwrap();
            let (text, m) = FileMeta::read(&p).unwrap();
            assert_eq!(m.encoding, *enc);
            assert_eq!(m.to_bytes(&text), *bytes);
        }
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn reinterpret_switches_encoding() {
        let (text, m) = FileMeta::from_bytes(vec![0xB3, 0xC4], Encoding::Windows1254, None);
        assert_eq!(text, "\u{b3}\u{c4}");
        let (text, m2) = m.reinterpret(Encoding::Cp437).unwrap();
        assert_eq!(text, "│─");
        assert_eq!(m2.to_bytes(&text), vec![0xB3, 0xC4]);
        assert!(m.reinterpret(Encoding::Utf8).is_none());
    }

    #[test]
    fn unrepresentable_characters_are_reported_not_lost() {
        let (_, m) = FileMeta::from_bytes(b"x".to_vec(), Encoding::Windows1254, None);
        assert_eq!(m.unrepresentable("ş ı ö → ┌ → "), vec!['→', '┌']);
        let (_, m) = FileMeta::from_bytes(b"x".to_vec(), Encoding::Cp437, None);
        assert_eq!(m.unrepresentable("ş é"), vec!['ş']);
        let (_, m) = FileMeta::from_bytes(b"x".to_vec(), Encoding::Utf8, None);
        assert!(m.unrepresentable("→ş").is_empty());
    }

    #[test]
    fn all_single_byte_values_round_trip() {
        let all: Vec<u8> = (0..=255u8).collect();
        for enc in [Encoding::Cp437, Encoding::Windows1254] {
            let (text, m) = FileMeta::from_bytes(all.clone(), enc, None);
            let edited = format!("{text}x");
            let mut want = all.clone();
            want.push(b'x');
            assert_eq!(m.to_bytes(&edited), want, "{enc:?}");
        }
    }

    #[test]
    fn detects_external_changes_and_keeps_backups() {
        let d = tmp("ext");
        let p = d.join("a.asm");
        std::fs::write(&p, "one\n").unwrap();
        let (text, mut m) = FileMeta::read(&p).unwrap();
        assert_eq!(m.external_change(&p), ExternalChange::None);
        // A different length, so the change shows even when both writes share one mtime tick.
        std::fs::write(&p, "second\n").unwrap();
        assert_eq!(m.external_change(&p), ExternalChange::Modified);
        let bytes = m.to_bytes(&text);
        std::fs::write(&p, &bytes).unwrap();
        m.note_saved(&p, bytes, &text);
        assert_eq!(m.external_change(&p), ExternalChange::None);
        std::fs::remove_file(&p).unwrap();
        assert_eq!(m.external_change(&p), ExternalChange::Deleted);
        std::fs::write(&p, "x").unwrap();
        let bk = d.join("bk");
        for _ in 0..4 {
            backup_file(&p, &bk, 2).unwrap();
        }
        assert_eq!(std::fs::read_dir(&bk).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(d);
    }
}

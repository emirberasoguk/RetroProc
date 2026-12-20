//! A small log file for problem reports: `retroproc.log` in the settings folder.
//!
//! It never holds program text or file contents, and the home folder is written as `~`, so the
//! file can be sent to someone else as it is.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// A full file moves to `retroproc.log.1`, so at most twice this stays on disk.
const MAX_BYTES: u64 = 128 * 1024;

static LOCK: Mutex<()> = Mutex::new(());

pub fn path() -> PathBuf {
    crate::platform::config_dir().join("retroproc.log")
}

/// Adds one line. Problems with the log itself are ignored.
pub fn write(message: &str) {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    append(&path(), message, MAX_BYTES);
}

fn append(path: &Path, message: &str, max: u64) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > max) {
        let _ = std::fs::rename(path, path.with_extension("log.1"));
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let line = redact(&message.replace(['\n', '\r'], " "));
        let _ = writeln!(f, "{} {line}", timestamp(SystemTime::now()));
    }
}

/// Logs the start and, from now on, where the program crashed. The panic text stays out: it may
/// quote the program being edited.
pub fn start() {
    write(&format!("start {}", system_line()));
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(at) = info.location() {
            write(&format!("crash at {}:{}", at.file(), at.line()));
        }
        previous(info);
    }));
}

pub fn system_line() -> String {
    format!("v{} {} {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH)
}

/// Text for a problem report: `facts` and the end of the log.
pub fn report(facts: &[(&str, String)]) -> String {
    let mut out = format!("retroproc {}\n", system_line());
    for (name, value) in facts {
        out.push_str(&format!("{name}: {value}\n"));
    }
    out.push_str("--- log ---\n");
    let log = std::fs::read_to_string(path()).unwrap_or_default();
    let lines: Vec<&str> = log.lines().collect();
    for l in &lines[lines.len().saturating_sub(30)..] {
        out.push_str(l);
        out.push('\n');
    }
    redact(&out)
}

/// Replaces the home folder, also with the other kind of slashes, by `~`.
fn redact(text: &str) -> String {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default();
    redact_home(text, &home)
}

fn redact_home(text: &str, home: &str) -> String {
    let home = home.trim_end_matches(['/', '\\']);
    if home.len() < 2 {
        return text.to_string();
    }
    text.replace(home, "~").replace(&home.replace('\\', "/"), "~")
}

/// `2026-12-20 04:05:06Z`, without a date library.
fn timestamp(t: SystemTime) -> String {
    let secs = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, s) = ((secs / 86400) as i64, secs % 86400);
    // Civil date from days since 1970 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn dates() {
        let at = |s| timestamp(UNIX_EPOCH + Duration::from_secs(s));
        assert_eq!(at(0), "1970-01-01 00:00:00Z");
        assert_eq!(at(1_709_210_096), "2024-02-29 12:34:56Z");
        assert_eq!(at(1_798_761_599), "2026-12-31 23:59:59Z");
    }

    #[test]
    fn home_folder_is_hidden() {
        assert_eq!(redact_home("open /home/ada/x.asm", "/home/ada"), "open ~/x.asm");
        assert_eq!(redact_home(r"C:\Users\ada\x C:/Users/ada/y", r"C:\Users\ada\"), r"~\x ~/y");
        assert_eq!(redact_home("/a", "/"), "/a");
    }

    #[test]
    fn size_stays_limited() {
        let dir = std::env::temp_dir().join(format!("retroproc-log-{}", std::process::id()));
        let file = dir.join("retroproc.log");
        for i in 0..200 {
            append(&file, &format!("line {i}\nnext"), 1000);
        }
        let sizes =
            (std::fs::metadata(&file).unwrap().len(), std::fs::metadata(dir.join("retroproc.log.1")).unwrap().len());
        let last = std::fs::read_to_string(&file).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(sizes.0 < 1100 && sizes.1 < 1100, "{sizes:?}");
        assert!(last.ends_with("line 199 next\n"));
    }
}

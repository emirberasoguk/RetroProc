//! Cross-platform OS directories, font selection, persistent AppConfig,
//! example discovery, FASM executable lookup, and keyboard modifier helpers
//! for Linux (Debian/Ubuntu, Fedora, Arch, openSUSE), Windows, and macOS.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub syntax_highlighting: bool,
    pub auto_open_devices: bool,
    pub output_dir: String,
    pub recent_files: Vec<String>,
    pub cli_args: String,
    pub fasm_path: String,
    pub projects_dir: String,
    /// UI language: "en", "tr" or empty (follow the system locale).
    pub language: String,
    /// Open the Welcome window at startup.
    pub show_welcome: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            syntax_highlighting: true,
            auto_open_devices: true,
            output_dir: String::new(),
            recent_files: Vec::new(),
            cli_args: String::new(),
            fasm_path: String::new(),
            projects_dir: String::new(),
            language: String::new(),
            show_welcome: true,
        }
    }
}

impl AppConfig {
    pub fn load() -> Self {
        let path = config_file_path();
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<Self>(&text) {
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = config_file_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("create config dir: {}", e))?;
        }
        let json =
            serde_json::to_string_pretty(self).map_err(|e| format!("serialize config: {}", e))?;
        std::fs::write(&path, json).map_err(|e| format!("write {}: {}", path.display(), e))
    }

    pub fn push_recent(&mut self, file_path: &str) {
        let trimmed = file_path.trim();
        if trimmed.is_empty() {
            return;
        }
        self.recent_files.retain(|p| p != trimmed);
        self.recent_files.insert(0, trimmed.to_string());
        if self.recent_files.len() > 10 {
            self.recent_files.truncate(10);
        }
    }
}

/// Cross-platform monospace font family for Cairo canvases and CSS.
/// Cairo's toy font API (`cairo_select_font_face`) does not evaluate CSS fallback lists.
pub const fn mono_font_family() -> &'static str {
    if cfg!(target_os = "windows") {
        "Consolas"
    } else if cfg!(target_os = "macos") {
        "Menlo"
    } else {
        "DejaVu Sans Mono"
    }
}

/// Cross-platform UI sans font family.
pub const fn ui_font_css() -> &'static str {
    if cfg!(target_os = "windows") {
        "\"Tahoma\", \"MS Sans Serif\", sans-serif"
    } else if cfg!(target_os = "macos") {
        "\"Helvetica Neue\", \"Tahoma\", sans-serif"
    } else {
        "\"Tahoma\", \"MS Sans Serif\", \"DejaVu Sans\", sans-serif"
    }
}

/// Cross-platform monospace CSS fallback stack.
pub const fn mono_font_css() -> &'static str {
    if cfg!(target_os = "windows") {
        "\"Consolas\", \"Courier New\", monospace"
    } else if cfg!(target_os = "macos") {
        "\"Menlo\", \"Courier New\", monospace"
    } else {
        "\"DejaVu Sans Mono\", \"Courier New\", monospace"
    }
}

/// Checks whether the primary shortcut modifier is held (Ctrl on Linux/Windows,
/// Ctrl or Cmd/Meta on macOS Quartz).
pub const fn is_primary_mod(gdk_state: u32) -> bool {
    const GDK_CONTROL_MASK: u32 = 1 << 2;
    const GDK_META_MASK: u32 = 1 << 28;
    const GDK_SUPER_MASK: u32 = 1 << 26;
    if cfg!(target_os = "macos") {
        (gdk_state & (GDK_CONTROL_MASK | GDK_META_MASK | GDK_SUPER_MASK)) != 0
    } else {
        (gdk_state & GDK_CONTROL_MASK) != 0
    }
}

pub fn config_dir() -> PathBuf {
    let dir = config_dir_at();
    if std::env::var_os("RETROPROC_CONFIG_DIR").is_none() {
        move_old_dir(&dir);
    }
    dir
}

fn config_dir_at() -> PathBuf {
    // Separate settings for side-by-side test installs (see install-test.sh).
    if let Some(p) = std::env::var_os("RETROPROC_CONFIG_DIR").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(p) = std::env::var_os("APPDATA") {
            return PathBuf::from(p).join("retroproc");
        }
        if let Some(p) = std::env::var_os("USERPROFILE") {
            return PathBuf::from(p)
                .join("AppData")
                .join("Roaming")
                .join("retroproc");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(p) = std::env::var_os("HOME") {
            return PathBuf::from(p)
                .join("Library")
                .join("Application Support")
                .join("retroproc");
        }
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        if let Some(p) = std::env::var_os("XDG_CONFIG_HOME") {
            if !p.is_empty() {
                return PathBuf::from(p).join("retroproc");
            }
        }
        if let Some(p) = std::env::var_os("HOME") {
            return PathBuf::from(p).join(".config").join("retroproc");
        }
    }
    std::env::temp_dir().join("retroproc-config")
}

pub fn data_dir() -> PathBuf {
    let dir = data_dir_at();
    move_old_dir(&dir);
    dir
}

/// Versions before the RetroProc name kept settings and data in an `emu8086-native` folder next to
/// the new one. Moves it over once, so nothing is lost after the rename.
fn move_old_dir(dir: &std::path::Path) {
    if dir.exists() || dir.file_name().is_none_or(|n| n != "retroproc") {
        return;
    }
    if let Some(old) = dir.parent().map(|p| p.join("emu8086-native")).filter(|o| o.is_dir()) {
        let _ = std::fs::rename(old, dir);
    }
}

fn data_dir_at() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(p) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(p).join("retroproc");
        }
        return config_dir();
    }
    #[cfg(target_os = "macos")]
    {
        return config_dir();
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        if let Some(p) = std::env::var_os("XDG_DATA_HOME") {
            if !p.is_empty() {
                return PathBuf::from(p).join("retroproc");
            }
        }
        if let Some(p) = std::env::var_os("HOME") {
            return PathBuf::from(p)
                .join(".local")
                .join("share")
                .join("retroproc");
        }
        std::env::temp_dir().join("retroproc-data")
    }
}

pub fn config_file_path() -> PathBuf {
    config_dir().join("config.json")
}

pub fn floppy_image_path() -> PathBuf {
    data_dir().join("FLOPPY_0.img")
}

pub fn vdrive_dir() -> PathBuf {
    data_dir().join("vdrive")
}

/// Resolves candidate directories containing `.asm` examples across Linux/Windows/macOS.
pub fn candidate_examples_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(env_dir) = std::env::var_os("EMU8086_EXAMPLES_DIR") {
        dirs.push(PathBuf::from(env_dir));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            dirs.push(parent.join("examples"));
            dirs.push(parent.join("..").join("examples"));
            dirs.push(parent.join("..").join("Resources").join("examples"));
            dirs.push(
                parent
                    .join("..")
                    .join("share")
                    .join("retroproc")
                    .join("examples"),
            );
        }
    }
    if cfg!(not(target_os = "windows")) {
        dirs.push(PathBuf::from("/usr/share/retroproc/examples"));
        dirs.push(PathBuf::from("/usr/local/share/retroproc/examples"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("examples"));
    }
    dirs
}

/// Discovers up to 100 `.asm` example files from the first populated candidate directory.
pub fn discover_example_files() -> Vec<(String, PathBuf)> {
    for dir in candidate_examples_dirs() {
        if !dir.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut found: Vec<(String, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                if p.is_file()
                    && p.extension()
                        .and_then(|s| s.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("asm"))
                {
                    let name = p
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    Some((name, p))
                } else {
                    None
                }
            })
            .collect();
        found.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
        if !found.is_empty() {
            found.truncate(100);
            return found;
        }
    }
    Vec::new()
}

/// Finds a FASM binary (`fasm`, `FASM.EXE`, or `fasmg`) on Linux, Windows, or macOS.
pub fn find_fasm_executable(configured: &str) -> Option<PathBuf> {
    let trimmed = configured.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.is_file() {
            return Some(p);
        }
    }

    let names: &[&str] = if cfg!(target_os = "windows") {
        &["FASM.EXE", "fasm.exe", "fasmg.exe"]
    } else if cfg!(target_os = "macos") {
        &["fasm", "fasmg"]
    } else {
        &["fasm", "fasmg"]
    };

    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            for name in names {
                let cand = parent.join(name);
                if cand.is_file() {
                    return Some(cand);
                }
                let res_cand = parent.join("..").join("Resources").join(name);
                if res_cand.is_file() {
                    return Some(res_cand);
                }
            }
        }
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for name in names {
                let cand = dir.join(name);
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }

    None
}

/// Resolves an output directory, falling back to a writable default directory if empty.
pub fn effective_output_dir(cfg: &AppConfig, source_path: Option<&Path>) -> PathBuf {
    let trimmed = cfg.output_dir.trim();
    if !trimmed.is_empty() {
        return PathBuf::from(trimmed);
    }
    if let Some(src) = source_path {
        if let Some(parent) = src.parent() {
            if !parent.as_os_str().is_empty() {
                return parent.to_path_buf();
            }
        }
    }
    data_dir().join("output")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_config_without_language_loads() {
        let cfg: AppConfig = serde_json::from_str(r#"{"output_dir":"/x","recent_files":[]}"#).unwrap();
        assert_eq!(cfg.language, "");
        let cfg: AppConfig = serde_json::from_str(r#"{"language":"tr"}"#).unwrap();
        assert_eq!(cfg.language, "tr");
    }

    #[test]
    fn old_config_without_projects_dir_loads() {
        let cfg: AppConfig = serde_json::from_str(r#"{"output_dir":"/x","recent_files":[]}"#).unwrap();
        assert_eq!(cfg.output_dir, "/x");
        assert!(cfg.projects_dir.is_empty());
    }

    #[test]
    fn recent_files_deduplicates_and_caps_at_10() {
        let mut cfg = AppConfig::default();
        for i in 0..15 {
            cfg.push_recent(&format!("/tmp/file_{}.asm", i));
        }
        assert_eq!(cfg.recent_files.len(), 10);
        assert_eq!(cfg.recent_files[0], "/tmp/file_14.asm");
        cfg.push_recent("/tmp/file_5.asm");
        assert_eq!(cfg.recent_files[0], "/tmp/file_5.asm");
        assert_eq!(
            cfg.recent_files
                .iter()
                .filter(|p| *p == "/tmp/file_5.asm")
                .count(),
            1
        );
    }

    #[test]
    fn platform_dirs_and_fonts_are_non_empty() {
        assert!(!mono_font_family().is_empty());
        assert!(!ui_font_css().is_empty());
        assert!(!mono_font_css().is_empty());
        assert!(config_file_path().ends_with("config.json"));
        assert!(floppy_image_path().ends_with("FLOPPY_0.img"));
    }

    #[test]
    fn primary_modifier_accepts_ctrl() {
        assert!(is_primary_mod(1 << 2));
        assert!(!is_primary_mod(0));
    }

    #[test]
    fn old_emu8086_native_folder_moves_to_retroproc_once() {
        let root = std::env::temp_dir().join(format!("retroproc-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("emu8086-native")).unwrap();
        std::fs::write(root.join("emu8086-native").join("config.json"), "{}").unwrap();
        let new = root.join("retroproc");
        move_old_dir(&new);
        assert!(new.join("config.json").exists());
        assert!(!root.join("emu8086-native").exists());
        // An existing new folder is never replaced.
        std::fs::create_dir_all(root.join("emu8086-native")).unwrap();
        move_old_dir(&new);
        assert!(root.join("emu8086-native").exists() && new.join("config.json").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}

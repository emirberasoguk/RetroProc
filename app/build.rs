//! Cross-platform GTK3 native library search path discovery via pkg-config
//! (supports Linux /usr/lib, Windows MSYS2 /ucrt64/lib, and macOS Homebrew /opt/homebrew/lib).

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=PKG_CONFIG_PATH");
    println!("cargo:rerun-if-env-changed=GTK_LIB_DIR");

    if std::env::var("CARGO_FEATURE_GTK_GUI").is_err() {
        return;
    }

    if let Ok(dir) = std::env::var("GTK_LIB_DIR") {
        if !dir.trim().is_empty() {
            println!("cargo:rustc-link-search=native={}", dir.trim());
        }
    }

    if let Ok(out) = Command::new("pkg-config")
        .args(["--libs-only-L", "gtk+-3.0"])
        .output()
    {
        if out.status.success() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            for tok in stdout.split_whitespace() {
                if let Some(dir) = tok.strip_prefix("-L") {
                    if !dir.is_empty() {
                        println!("cargo:rustc-link-search=native={}", dir);
                    }
                }
            }
        }
    }
}

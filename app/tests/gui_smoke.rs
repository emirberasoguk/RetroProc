//! The main window, driven for real. GTK wants the main thread (macOS insists), so this test has its own `main`.
//! Without a display it is skipped, unless `RETROPROC_REQUIRE_GUI` is set, as in CI.
//! `cargo test --release --test gui_smoke -- --measure` prints timings for large files instead.

fn main() {
    let dir = std::env::temp_dir().join(format!("emu8086-smoke-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp folder");
    // Never the user's own settings.
    std::env::set_var("RETROPROC_CONFIG_DIR", dir.join("config"));
    let result = run(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    match result {
        Some(Ok(())) => {}
        None if std::env::var_os("RETROPROC_REQUIRE_GUI").is_none() => println!("skipped: no display"),
        other => {
            eprintln!("GUI smoke test failed: {other:?}");
            std::process::exit(1);
        }
    }
}

#[cfg(feature = "gtk-gui")]
fn run(dir: &std::path::Path) -> Option<Result<(), String>> {
    use retroproc_core::gui::smoke;
    if std::env::args().any(|a| a == "--measure") {
        return smoke::measure(dir).then_some(Ok(()));
    }
    smoke::run(dir)
}

#[cfg(not(feature = "gtk-gui"))]
fn run(_dir: &std::path::Path) -> Option<Result<(), String>> {
    None
}

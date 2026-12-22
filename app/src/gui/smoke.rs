//! Drives the real main window: open, edit, save, find, undo, zoom, tabs, emulate.
//! Used by `tests/gui_smoke.rs`; needs a display.

use super::frm_main::{execute_editor_command, on_open_recent, save_tab};
use super::gtk_ffi::*;
use super::{ext, with_app, with_app_mut, NativeGuiApp, APP};
use std::path::Path;
use std::time::{Duration, Instant};

/// False without a display.
fn start() -> bool {
    unsafe {
        let (mut argc, mut argv) = (0, std::ptr::null_mut());
        if gtk_init_check(&mut argc, &mut argv) == GFALSE {
            return false;
        }
        super::win95_theme::install_win95_theme();
        let app = NativeGuiApp::new();
        app.main_win.win.present();
        super::frm_main::init_keyboard(&app.main_win);
        APP.with(|cell| *cell.borrow_mut() = Some(app));
        ext::init();
        flush_gtk_events();
    }
    true
}

fn get<T>(f: impl FnOnce(&NativeGuiApp) -> T) -> T {
    let mut out = None;
    with_app(|a| out = Some(f(a)));
    out.expect("the app is in use")
}

fn text() -> String {
    unsafe { get_text_view_text(get(|a| a.main_win.editor_tv)) }
}

fn command(id: &str) {
    with_app_mut(|a| unsafe {
        execute_editor_command(a, id);
    });
    unsafe { flush_gtk_events() };
}

/// Opens `path` the way the recent files menu does.
fn open(path: &Path) {
    with_app_mut(|a| a.config.recent_files = vec![path.to_string_lossy().into_owned()]);
    unsafe { on_open_recent(std::ptr::null_mut(), std::ptr::null_mut()) };
}

/// Types at the end of the text. The app must not be borrowed: the change handlers need it.
fn type_at_end(s: &str) {
    unsafe {
        let buf = gtk_text_view_get_buffer(get(|a| a.main_win.editor_tv));
        let mut end = GtkTextIter::default();
        gtk_text_buffer_get_end_iter(buf, &mut end);
        gtk_text_buffer_insert(buf, &mut end, cstr(s).as_ptr(), -1);
    }
}

fn put_cursor(offset: usize) {
    unsafe {
        let buf = gtk_text_view_get_buffer(get(|a| a.main_win.editor_tv));
        let mut it = GtkTextIter::default();
        gtk_text_buffer_get_iter_at_offset(buf, &mut it, offset as libc::c_int);
        gtk_text_buffer_select_range(buf, &it, &it);
    }
}

fn selected() -> String {
    unsafe {
        let buf = gtk_text_view_get_buffer(get(|a| a.main_win.editor_tv));
        let (mut a, mut b) = (GtkTextIter::default(), GtkTextIter::default());
        if gtk_text_buffer_get_selection_bounds(buf, &mut a, &mut b) == 0 {
            return String::new();
        }
        let (a, b) = (gtk_text_iter_get_offset(&a) as usize, gtk_text_iter_get_offset(&b) as usize);
        text().chars().skip(a).take(b - a).collect()
    }
}

fn check(what: &str, ok: bool) -> Result<(), String> {
    println!("{} {what}", if ok { "ok  " } else { "FAIL" });
    ok.then_some(()).ok_or_else(|| what.to_string())
}

/// `None` without a display, else the result. Files are written into `dir`.
pub fn run(dir: &Path) -> Option<Result<(), String>> {
    start().then(|| steps(dir))
}

fn steps(dir: &Path) -> Result<(), String> {
    const SRC: &str = "org 100h\nmov ax, 1\nret\n";
    let (win, editor) = get(|a| (a.main_win.win.window, a.main_win.editor_tv));
    check("the editor has the keyboard at the start", unsafe { gtk_window_get_focus(win) } == editor)?;
    let file = dir.join("smoke.asm");
    std::fs::write(&file, SRC).map_err(|e| e.to_string())?;

    open(&file);
    unsafe { flush_gtk_events() };
    check("open shows the file", text() == SRC)?;

    type_at_end("nop\n");
    unsafe { flush_gtk_events() };
    let changed = format!("{SRC}nop\n");
    check("typing changes the text", text() == changed && get(|a| a.main_win.tabs.active().is_dirty()))?;
    let idx = get(|a| a.main_win.tabs.active_idx);
    check("save succeeds", unsafe { save_tab(idx, false) })?;
    check("save writes the file", std::fs::read_to_string(&file).is_ok_and(|s| s == changed))?;
    check("a saved tab is clean", !get(|a| a.main_win.tabs.active().is_dirty()))?;

    unsafe { set_entry_text(get(|a| a.main_win.find_entry), "ax") };
    command("edit.findNext");
    check("find selects the match", selected() == "ax")?;

    command("edit.undo");
    check("undo takes the typing back", text() == SRC)?;
    command("edit.redo");
    check("redo brings it again", text() == changed)?;

    let zoom = || get(|a| a.main_win.settings.zoom_percent);
    let before = zoom();
    command("view.zoomIn");
    check("zoom in", zoom() > before)?;
    command("view.zoomReset");

    let tabs = || get(|a| a.main_win.tabs.tabs.len());
    let before = tabs();
    command("tab.new");
    check("new tab", tabs() == before + 1 && text() != changed)?;
    open(&file);
    unsafe { flush_gtk_events() };
    check("an open file is shown again, not twice", tabs() == before + 1 && text() == changed)?;

    let outside = format!("{changed}; outside\n");
    std::fs::write(&file, &outside).map_err(|e| e.to_string())?;
    open(&file);
    unsafe { flush_gtk_events() };
    let clean = !get(|a| a.main_win.tabs.active().is_dirty());
    check("opening an open file again shows what changed on disk", text() == outside && clean)?;

    std::fs::write(&file, &changed).map_err(|e| e.to_string())?;
    let path = file.to_string_lossy().into_owned();
    check("a change on disk is noticed", super::disk_watch::changed_tab().is_some())?;
    super::disk_watch::mark_asked(&path);
    check("the same change is asked about once", super::disk_watch::changed_tab().is_none())?;
    unsafe { super::disk_watch::reload(&path) };
    check("reload shows the file", text() == changed && !get(|a| a.main_win.tabs.active().is_dirty()))?;
    command("edit.undo");
    check("undo takes the reload back", text() == outside)?;
    command("edit.redo");

    let before = text();
    type_at_end("\nson:MOV Ax , [ BX ]\n\n\n\n");
    let messy = text();
    command("asm.format");
    check("format writes tidy code", text().contains("\nson:\n    mov     ax, [bx]\n") && text() != messy)?;
    command("edit.undo");
    check("one undo takes the format back", text() == messy)?;
    command("edit.undo");
    check("and the next one the typing", text() == before)?;

    const NAMES: &str = "org 100h\ncall topla\njmp son\ntopla proc\nret\ntopla endp\nson: ret\n";
    std::fs::write(&file, NAMES).map_err(|e| e.to_string())?;
    open(&file);
    unsafe { flush_gtk_events() };
    put_cursor(NAMES.find("topla").unwrap_or(0) + 2);
    command("lsp.rename");
    let key = |kv: u32, c: Option<char>| unsafe { super::nav_rename::press(kv, false, false, c) };
    for c in "ekle".chars() {
        key(c as u32, Some(c));
    }
    check("F2 renames every use while typing", text() == NAMES.replace("topla", "ekle"))?;
    check("Enter ends the rename", key(0xFF0D, None) && !key('x' as u32, Some('x')))?;
    command("edit.undo");
    check("one undo takes the rename back", text() == NAMES)?;
    command("lsp.rename");
    key(0xFF08, None);
    check("the name can be emptied", text() == NAMES.replace("topla", ""))?;
    check("Esc brings the old name back", key(0xFF1B, None) && text() == NAMES)?;
    unsafe {
        let buf = gtk_text_view_get_buffer(editor);
        super::frm_main::select_lines(buf, 2, 3);
    }
    command("edit.toggleComment");
    command("edit.toggleComment");
    check("commenting twice keeps the lines", text() == NAMES)?;

    command("build.compileAndEmulate");
    check("emulate opens the emulator", unsafe { get(|a| a.emu_win.win.is_visible()) })?;
    let f5 = || unsafe { super::frm_main::run_shortcut(0xFFC2, 0) };
    f5();
    check("F5 runs the open program", get(|a| a.cpu.has_ended()))?;
    type_at_end("nop\n");
    f5();
    check("F5 compiles a changed program", get(|a| a.cpu.status == crate::types::CpuStatus::Ready))?;

    let module = |id: &str| unsafe {
        ext::run(id);
        flush_gtk_events();
    };
    command("tab.new");
    with_app_mut(|a| unsafe { a.main_win.set_editor_source("org 100h\nmov ax, 5\nout 199, ax\nret\n", true) });
    let hint = || {
        let mut shown = false;
        with_app_mut(|a| shown = a.debug_ext.device_hint().is_some_and(|h| unsafe { h.is_shown() }));
        shown
    };
    let led = || get(|a| unsafe { a.dev_wins.is_device_visible(crate::devices::VirtualDeviceId::LedDisplay) });
    command("build.compileAndEmulate");
    check("a program that uses a port offers the device window", hint() && !led())?;
    unsafe { super::device_hint::on_open(std::ptr::null_mut(), std::ptr::null_mut()) };
    check("the offer opens the window and goes away", led() && !hint())?;
    module("debug.stepInto");
    check("a step runs one instruction", get(|a| a.cpu.regs.ax) == 5)?;
    module("debug.stepBack");
    check("step back takes it back", get(|a| a.cpu.regs.ip) == 0x100)?;
    customize_parts()?;
    tutorial_steps()
}

/// Every part of the Customize window can be turned off, stays off when its window comes to the
/// front, and comes back.
fn customize_parts() -> Result<(), String> {
    use super::customize;
    let widget = |key: &str| {
        get(|a| a.main_win.parts.iter().chain(&a.emu_win.parts).find(|(k, _)| *k == key).map(|(_, w)| *w))
    };
    let set = |key: &str, on: Option<bool>| unsafe {
        with_app_mut(|a| {
            match on {
                Some(on) => a.main_win.settings.toggles.insert(key.into(), on),
                None => a.main_win.settings.toggles.remove(key),
            };
            customize::apply(a);
        });
        with_app(|a| {
            a.main_win.win.present();
            a.emu_win.win.present();
        });
        flush_gtk_events();
    };
    let mut wrong = Vec::new();
    for p in customize::parts() {
        let Some(w) = widget(p.key) else {
            wrong.push(p.key);
            continue;
        };
        let shown = || unsafe { gtk_widget_get_visible(w) != 0 };
        let before = shown();
        set(p.key, Some(!p.default));
        let changed = shown();
        set(p.key, None);
        if before != p.default || changed == p.default || shown() != p.default {
            wrong.push(p.key);
        }
    }
    println!("{wrong:?}");
    check("each button and area can be turned off and on", wrong.is_empty())?;
    set("emu.step", Some(false));
    let step_btn = widget("emu.step").unwrap();
    unsafe {
        ext::run("help.tutorial");
        flush_gtk_events();
    }
    check("the tutorial shows the buttons it needs", unsafe { gtk_widget_get_visible(step_btn) } != 0)?;
    set("emu.step", None);
    unsafe {
        ext::run("view.customize");
        flush_gtk_events();
    }
    check("the Customize window opens", get(|a| customize::windows(a).is_some_and(|w| unsafe { w.is_visible() })))?;
    with_app(|a| unsafe { customize::windows(a).unwrap().hide() });
    Ok(())
}

/// Does what each step asks for, then goes through the tutorial again with "Skip This Step".
fn tutorial_steps() -> Result<(), String> {
    let settle = || unsafe { flush_gtk_events() };
    let at = |n: usize| get(|a| a.tutorial.step) == Some(n);
    let edit = |from: &str, to: &str| unsafe {
        let changed = text().replacen(from, to, 1);
        set_text_view_text(get(|a| a.main_win.editor_tv), &changed);
        with_app_mut(|a| super::frm_main::run_live_editor_check_app(a));
        flush_gtk_events();
    };
    let module = |id: &str| unsafe {
        ext::run(id);
        flush_gtk_events();
    };
    unsafe { super::welcome::open() };
    settle();
    let welcome = || get(|a| unsafe { a.welcome.as_ref().is_some_and(|w| w.win.is_visible()) });
    check("the Welcome window opens", welcome())?;
    module("help.tutorial");
    check("the tutorial starts and closes it", at(0) && !welcome())?;
    edit("\n\n", "\nmov ax, 50\n");
    check("another number is not enough", at(0))?;
    edit("50", "5");
    check("writing the instruction is step 1", at(1))?;
    with_app_mut(|a| unsafe { a.compile_current(false) });
    settle();
    check("compiling is step 2, and the error is added", at(2) && text().contains("mov bl, 300"))?;
    edit("300", "30");
    check("fixing the error is step 3", at(3))?;
    command("build.compileAndEmulate");
    check("emulating is step 4", at(4))?;
    module("debug.stepInto");
    check("stepping is step 5", at(5))?;
    module("debug.stepInto");
    check("the second instruction is step 6", at(6))?;
    module("debug.stepBack");
    check("stepping back is step 7", at(7))?;
    put_cursor(text().find("ret").unwrap_or(0));
    module("debug.toggleBreakpoint");
    check("a breakpoint alone is not enough", at(7))?;
    module("debug.run");
    check("stopping at it is step 8", at(8))?;
    edit("ret", "out 199, ax\nret");
    command("build.compileAndEmulate");
    check("the device needs the program to run", at(8))?;
    module("debug.run");
    let since = Instant::now();
    while at(8) && since.elapsed() < Duration::from_secs(5) {
        settle();
        std::thread::sleep(Duration::from_millis(20));
    }
    check("the LED display is step 9, after a moment to look at it", at(9) && since.elapsed().as_secs() >= 2)?;
    edit("ret", "mov ah, 0Eh\nmov al, 'A'\nint 10h\nret");
    command("build.compileAndEmulate");
    module("debug.run");
    check("the letter on the screen is step 10", at(10) && get(|a| unsafe { a.screen_win.win.is_visible() }))?;

    module("help.tutorial");
    for n in 0..10 {
        check(&format!("step {} can be skipped", n + 1), at(n))?;
        unsafe { super::tutorial::on_skip(std::ptr::null_mut(), std::ptr::null_mut()) };
        settle();
    }
    check("skipping reaches the end", at(10))
}

/// Handles everything GTK has to do right now and returns how long it took.
fn settle(since: Instant) -> Duration {
    unsafe {
        while gtk_events_pending() != 0 {
            gtk_main_iteration_do(GFALSE);
        }
    }
    since.elapsed()
}

/// Prints how long opening and typing take with files of 10 000 and 100 000 lines.
pub fn measure(dir: &Path) -> bool {
    if !start() {
        return false;
    }
    for lines in [1_000usize, 10_000, 100_000] {
        // One instruction in eight lines, so the program fits in a segment.
        let src: String = (0..lines)
            .map(|i| if i % 8 == 0 { format!("    mov ax, {}   ; line {i}\n", i % 1000) } else { format!("; comment {i}\n") })
            .collect();
        let file = dir.join(format!("lines{lines}.asm"));
        std::fs::write(&file, src).expect("test file");
        let t = Instant::now();
        open(&file);
        let opened = settle(t);
        unsafe { flush_gtk_events() };
        let mut keys: Vec<Duration> = (0..20)
            .map(|_| {
                let t = Instant::now();
                type_at_end("x");
                settle(t)
            })
            .collect();
        keys.sort();
        // Long files are checked after a pause, outside the key presses above.
        let t = Instant::now();
        with_app_mut(|a| unsafe { crate::gui::frm_main::run_live_editor_check_app(a) });
        let check = settle(t);
        println!(
            "{lines:>7} lines: open {opened:.0?}, key median {:.1?}, worst {:.1?}, full check {check:.1?}",
            keys[10], keys[19]
        );
    }
    true
}

//! 8086 help for students and assembly views: linter, hints, bytes, symbols, listing.
//! The functions here are called from `gui/ext.rs`.

use crate::gui::ext::{self, Cmd, Toggle};
use crate::gui::gtk_ffi::*;
use crate::gui::win95_theme::Win95Window;
use crate::gui::{asm_access, asm_edit, asm_gtk, asm_gutter, asm_views, with_app, with_app_mut, NativeGuiApp};
use crate::knowledge::Locale;
use crate::lint::{self, Lint};
use crate::types::AssemblerResult;
use crate::{assist, log};
use serde_json::Value;

const fn cmd(id: &'static str, title: &'static str, keys: &'static str, menu: &'static str) -> Cmd {
    Cmd { id, title, keys, menu }
}

pub const COMMANDS: &[Cmd] = &[
    cmd("asm.format", "Format Code", "alt+shift+f", "Edit"),
    cmd("asm.snippet", "Insert Snippet...", "", "Edit"),
    cmd("asm.signature", "Parameter Help", "ctrl+shift+space", "Edit"),
    cmd("asm.symbols", "Symbol Table", "", "View"),
    cmd("asm.listing", "Listing", "", "View"),
    cmd("asm.macro", "Show Macro Expansion", "", "View"),
    cmd("asm.include", "Open Include File", "", "View"),
    cmd("asm.bytes", "Addresses and Bytes On/Off", "", "View"),
    cmd("asm.hints", "Hints at Line Ends On/Off", "", "View"),
    cmd("asm.focus_menu", "Go to the Menu Bar", "", ""),
    cmd("asm.copy_diagnostics", "Copy Diagnostic Information", "", "Help"),
];

pub const TOGGLES: &[Toggle] = &[
    Toggle { key: "asm.lint", label: "Warn about common 8086 mistakes", default: true },
    Toggle { key: "asm.snippets", label: "Expand snippet words with Tab", default: true },
    Toggle { key: "asm.signature_auto", label: "Show parameter help while typing", default: false },
    Toggle { key: "asm.bytes", label: "Show addresses and bytes next to the code", default: false },
    Toggle { key: "asm.hints", label: "Show number conversions and INT functions at line ends", default: false },
    Toggle { key: "asm.contrast", label: "High contrast colors", default: false },
];

const LINT_TAG: &std::ffi::CStr = c"asm_lint";

#[derive(Default)]
pub struct State {
    /// Warnings of the last check, without the line being edited.
    pub lints: Vec<Lint>,
    pub views: Option<asm_views::Views>,
    pub snippets: Option<asm_edit::SnippetWindow>,
}

impl State {
    pub fn windows(&self) -> Vec<&Win95Window> {
        let mut v = Vec::new();
        if let Some(x) = &self.views {
            v.extend([&x.symbols, &x.listing, &x.macros]);
        }
        v.extend(self.snippets.as_ref().map(|s| &s.win));
        v
    }
}

fn on_window_state() {
    unsafe {
        with_app(|a| a.refresh_taskbar());
    }
}

pub unsafe fn init(app: &mut NativeGuiApp) {
    let editor = app.main_win.editor_tv;
    let yellow = asm_gtk::GdkRGBA { red: 0.72, green: 0.5, blue: 0.0, alpha: 1.0 };
    gtk_text_buffer_create_tag(
        gtk_text_view_get_buffer(editor),
        LINT_TAG.as_ptr(),
        c"underline".as_ptr(),
        4 as libc::c_int, // PANGO_UNDERLINE_ERROR
        c"underline-rgba".as_ptr(),
        &yellow as *const asm_gtk::GdkRGBA,
        std::ptr::null::<libc::c_char>(),
    );
    app.asm_ext.views = Some(asm_views::Views::new(editor, Some(on_window_state)));
    app.asm_ext.snippets = Some(asm_edit::SnippetWindow::new(Some(on_window_state)));
    asm_gutter::init(app);
    asm_edit::init(app);
    asm_access::init(app);
    sync(app);
}

/// Brings the views in line with the settings, which the Options window may have changed.
unsafe fn sync(app: &NativeGuiApp) {
    asm_access::set_contrast(ext::enabled(app, "asm.contrast"));
    let font = app.main_win.settings.effective_font_px() as f64;
    asm_gutter::sync(ext::enabled(app, "asm.bytes"), ext::enabled(app, "asm.hints"), font);
}

pub unsafe fn run(id: &str) -> bool {
    match id {
        "asm.format" => asm_edit::format_document(),
        "asm.snippet" => asm_edit::open_snippets(),
        "asm.signature" => asm_edit::show_signature(),
        "asm.symbols" => asm_views::open(true),
        "asm.listing" => asm_views::open(false),
        "asm.macro" => asm_views::show_macro(),
        "asm.include" => asm_edit::open_include(),
        "asm.bytes" | "asm.hints" => with_app_mut(|app| {
            let on = !ext::enabled(app, id);
            app.main_win.settings.toggles.insert(id.to_string(), on);
            crate::gui::frm_main::run_live_editor_check_app(app);
        }),
        "asm.focus_menu" => {
            let mut menu = None;
            with_app(|a| menu = asm_access::focus_menu_bar(a));
            if let Some(m) = menu {
                asm_gtk::gtk_menu_shell_select_first(m, GFALSE);
            }
        }
        "asm.copy_diagnostics" => with_app(|app| {
            asm_gtk::set_clipboard(&diagnostics(app));
            set_label_text(
                app.main_win.status_lbl,
                &crate::i18n::t("Diagnostic information copied. It holds no program text."),
            );
        }),
        _ => return false,
    }
    true
}

/// Facts for a problem report. No program text, no file names.
unsafe fn diagnostics(app: &NativeGuiApp) -> String {
    let on: Vec<&str> = ext::toggles().filter(|t| ext::enabled(app, t.key) != t.default).map(|t| t.key).collect();
    log::report(&[
        (
            "gtk",
            format!(
                "{}.{}.{}",
                asm_gtk::gtk_get_major_version(),
                asm_gtk::gtk_get_minor_version(),
                asm_gtk::gtk_get_micro_version()
            ),
        ),
        ("session", std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "-".into())),
        ("language", crate::i18n::code(crate::i18n::lang()).to_string()),
        ("language server", if app.main_win.lsp_client.is_some() { "running" } else { "not running" }.to_string()),
        ("tabs", app.main_win.tabs.tabs.len().to_string()),
        ("changed settings", if on.is_empty() { "-".into() } else { on.join(", ") }),
    ])
}

pub unsafe fn key_press(ev: *mut GdkEventKey) -> bool {
    asm_edit::key_press(ev)
}

pub unsafe fn text_changed(_app: &mut NativeGuiApp) {}

pub unsafe fn after_check(app: &mut NativeGuiApp, src: &str, asm: &AssemblerResult) {
    sync(app);
    let (bytes, hints) = (ext::enabled(app, "asm.bytes"), ext::enabled(app, "asm.hints"));
    let warn = ext::enabled(app, "asm.lint");
    let found = if warn || hints { lint::analyze(src, asm) } else { Default::default() };
    if bytes {
        asm_gutter::set_bytes(assist::bytes_per_line(asm));
    }
    if hints {
        asm_gutter::set_hints(assist::line_hints(src, &found.services, Locale::current()));
    }
    let buf = gtk_text_view_get_buffer(app.main_win.editor_tv);
    let cursor_line = gtk_text_iter_get_line(&asm_gtk::cursor_iter(buf)) as usize + 1;
    app.asm_ext.lints = if warn { found.lints } else { Vec::new() };
    // Like errors: not while the line is being written.
    app.asm_ext.lints.retain(|l| l.line != cursor_line);
    show_lints(app, buf, src);
    if let Some(v) = app.asm_ext.views.as_mut() {
        v.refresh(asm);
    }
}

unsafe fn show_lints(app: &NativeGuiApp, buf: *mut GtkTextBuffer, src: &str) {
    if app.asm_ext.lints.is_empty() {
        return;
    }
    let lines: Vec<&str> = src.lines().collect();
    let mut text = String::new();
    for l in &app.asm_ext.lints {
        let mut a = GtkTextIter::default();
        gtk_text_buffer_get_iter_at_line(buf, &mut a, l.line as libc::c_int - 1);
        let indent = lines.get(l.line - 1).map_or(0, |t| t.chars().take_while(|c| c.is_whitespace()).count());
        let start = gtk_text_iter_get_offset(&a) + indent as libc::c_int;
        gtk_text_buffer_get_iter_at_offset(buf, &mut a, start);
        let mut b = asm_gtk::copy_iter(&a);
        gtk_text_iter_forward_to_line_end(&mut b);
        gtk_text_buffer_apply_tag_by_name(buf, LINT_TAG.as_ptr(), &a, &b);
        text.push_str(&crate::i18n::tf("Line {}: [warning] {}", &[&l.line.to_string(), &l.message()]));
        text.push('\n');
    }
    let out = gtk_text_view_get_buffer(app.main_win.output_tv);
    let mut end = GtkTextIter::default();
    gtk_text_buffer_get_end_iter(out, &mut end);
    gtk_text_buffer_insert(out, &mut end, cstr(&text).as_ptr(), -1);
}

pub unsafe fn cursor_moved(app: &mut NativeGuiApp) {
    sync(app);
    asm_edit::refresh_signature(app);
    asm_views::follow_cursor();
}

pub unsafe fn tab_shown(app: &mut NativeGuiApp) {
    sync(app);
    asm_edit::forget_position();
}

pub unsafe fn cpu_refreshed(_app: &mut NativeGuiApp) {}

pub fn save(_app: &NativeGuiApp) -> Value {
    Value::Null
}

pub unsafe fn load(_app: &mut NativeGuiApp, _v: &Value) {}

//! Settings, appearance and everyday editing.
//! The functions here are called from `gui/ext.rs`.

use crate::gui::edit_gtk::*;
use crate::gui::ext::{Cmd, Toggle};
use crate::gui::frm_main::MainWindow;
use crate::gui::gtk_ffi::*;
use crate::gui::win95_theme::Win95Window;
use crate::gui::{with_app, with_app_mut, NativeGuiApp};
use crate::types::AssemblerResult;
use retroproc_editor::editing::{self, Edit, Transform};
use retroproc_editor::encoding::{Encoding, Eol};
use serde_json::Value;

pub const COMMANDS: &[Cmd] = &[
    Cmd { id: "edit.blockComment", title: "Comment Block", keys: "ctrl+shift+/", menu: "Edit/Lines" },
    Cmd { id: "edit.expandSelection", title: "Expand Selection", keys: "alt+shift+right", menu: "Edit/Selection" },
    Cmd { id: "edit.shrinkSelection", title: "Shrink Selection", keys: "alt+shift+left", menu: "Edit/Selection" },
    Cmd { id: "edit.upperCase", title: "Uppercase", keys: "", menu: "Edit/Selection" },
    Cmd { id: "edit.lowerCase", title: "Lowercase", keys: "", menu: "Edit/Selection" },
    Cmd { id: "edit.swapCase", title: "Swap Case", keys: "", menu: "Edit/Selection" },
    Cmd { id: "edit.sortLines", title: "Sort Lines", keys: "", menu: "Edit/Lines" },
    Cmd { id: "edit.sortLinesDesc", title: "Sort Lines Descending", keys: "", menu: "Edit/Lines" },
    Cmd { id: "edit.trimTrailing", title: "Trim Trailing Whitespace", keys: "", menu: "Edit/Lines" },
    Cmd { id: "view.fontLarger", title: "Increase Font Size", keys: "", menu: "View/Zoom" },
    Cmd { id: "view.fontSmaller", title: "Decrease Font Size", keys: "", menu: "View/Zoom" },
    Cmd { id: "view.fontReset", title: "Reset Font Size", keys: "", menu: "View/Zoom" },
    Cmd { id: "view.zen", title: "Zen Mode", keys: "f11", menu: "View" },
    Cmd { id: "view.shortcuts", title: "Keyboard Shortcuts...", keys: "", menu: "View" },
    Cmd { id: "tab.moveLeft", title: "Move Tab Left", keys: "", menu: "View/Tabs" },
    Cmd { id: "tab.moveRight", title: "Move Tab Right", keys: "", menu: "View/Tabs" },
    Cmd { id: "tab.togglePin", title: "Pin or Unpin Tab", keys: "", menu: "View/Tabs" },
    Cmd { id: "tab.closeOthers", title: "Close Other Tabs", keys: "", menu: "View/Tabs" },
    Cmd { id: "file.reopenEncoding", title: "Reopen with Encoding...", keys: "", menu: "File" },
    Cmd { id: "file.saveEncoding", title: "Save with Encoding and Line Ending...", keys: "", menu: "File" },
];

pub const TOGGLES: &[Toggle] = &[
    Toggle { key: "auto_close_brackets", label: "Close brackets and quotes automatically", default: true },
    Toggle { key: "smart_indent", label: "Indent after labels and PROC", default: true },
    Toggle { key: "confirm_large_paste", label: "Ask before pasting very large text", default: true },
    Toggle { key: "backup_on_save", label: "Keep a backup copy when saving", default: true },
    Toggle { key: "relative_line_numbers", label: "Relative line numbers", default: false },
    Toggle { key: "indent_guides", label: "Indentation guides", default: false },
    Toggle { key: "show_encoding_status", label: "Show encoding and line ending in the status bar", default: true },
];

#[derive(Default)]
pub struct State {
    /// Widgets hidden by zen mode, shown again when it ends.
    zen_hidden: Vec<*mut GtkWidget>,
    pub zen: bool,
    /// (before, after) of the selection growing steps, for shrinking back.
    grown: Vec<((usize, usize), (usize, usize))>,
    pub keys_win: Option<crate::gui::edit_keys::KeysWindow>,
}

impl State {
    pub fn windows(&self) -> Vec<&Win95Window> {
        self.keys_win.iter().map(|k| &k.win).collect()
    }
}

/// Whether a module toggle is on, for code that only has the main window.
pub fn on(mw: &MainWindow, key: &str) -> bool {
    let default = crate::gui::ext::toggles().find(|t| t.key == key).is_some_and(|t| t.default);
    mw.settings.toggles.get(key).copied().unwrap_or(default)
}

pub unsafe fn init(app: &mut NativeGuiApp) {
    install_overlay(app.main_win.editor_tv);
    let tv = app.main_win.editor_tv;
    connect_signal(
        tv,
        "paste-clipboard",
        std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(on_paste_clipboard),
        std::ptr::null_mut(),
    );
    connect_signal(
        tv,
        "button-release-event",
        std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, *mut libc::c_void, gpointer) -> gboolean, GCallback>(on_middle_click),
        std::ptr::null_mut(),
    );
    apply_view(&app.main_win);
    apply_keymap(app);
}

/// Puts the settings that are not plain CSS on screen: overlay, gutter, relative numbers.
pub unsafe fn apply_view(mw: &MainWindow) {
    let st = &mw.settings;
    set_overlay(Overlay {
        cursor: st.cursor_style,
        ruler: st.ruler_column,
        guides: on(mw, "indent_guides"),
        tab_size: st.tab_size,
    });
    let gutter = gtk_widget_get_parent(mw.line_num_tv);
    if !gutter.is_null() {
        if st.line_numbers {
            gtk_widget_show(gutter);
        } else {
            gtk_widget_hide(gutter);
        }
    }
    gtk_text_view_set_wrap_mode(mw.editor_tv, if st.word_wrap { GTK_WRAP_WORD_CHAR } else { GTK_WRAP_NONE });
    crate::gui::frm_main::RELATIVE_LINE.with(|r| r.set(None));
    if on(mw, "relative_line_numbers") {
        crate::gui::frm_main::RELATIVE_LINE.with(|r| r.set(Some(cursor_line(mw))));
    }
    crate::gui::frm_main::refresh_line_numbers(mw.line_num_tv, &get_text_view_text(mw.editor_tv));
    gtk_widget_queue_draw(mw.editor_tv);
}

unsafe fn cursor_line(mw: &MainWindow) -> usize {
    let buf = gtk_text_view_get_buffer(mw.editor_tv);
    let mut it = GtkTextIter::default();
    gtk_text_buffer_get_iter_at_mark(buf, &mut it, gtk_text_buffer_get_insert(buf));
    gtk_text_iter_get_line(&it) as usize + 1
}

// ---- Keymap: defaults plus the user's overrides, in the trie, the palette and the menus ----

/// Entries of every command, with the user's changes applied.
pub fn key_entries(settings: &retroproc_editor::EditorSettings, registry: &retroproc_editor::CommandRegistry) -> Vec<retroproc_editor::keymap::KeyEntry> {
    use retroproc_editor::keymap;
    let defaults = keymap::default_entries(crate::gui::ext::commands().map(|c| (c.id, c.keys)));
    let ids: Vec<&'static str> = registry.list().iter().map(|m| m.id).collect();
    keymap::apply_overrides(defaults, &settings.keymap, &ids)
}

pub fn default_key_entries(registry: &retroproc_editor::CommandRegistry) -> Vec<retroproc_editor::keymap::KeyEntry> {
    key_entries(&Default::default(), registry)
}

/// Rebuilds the key trie, the palette labels and the menu labels from the settings.
pub unsafe fn apply_keymap(app: &mut NativeGuiApp) {
    use retroproc_editor::keymap;
    let entries = key_entries(&app.main_win.settings, &app.main_win.commands);
    app.main_win.keymap = keymap::build_trie(&entries);
    let metas: Vec<_> = app.main_win.commands.list().into_iter().cloned().collect();
    for mut m in metas {
        m.shortcut_label = keymap::menu_label(&entries, m.id).unwrap_or_default();
        app.main_win.commands.register(m);
    }
    relabel_menus(app);
}

/// Menu items end with their default shortcut, "Undo (Ctrl+Z)"; swap it for the current one.
unsafe fn relabel_menus(app: &NativeGuiApp) {
    use retroproc_editor::keymap;
    let defaults = default_key_entries(&app.main_win.commands);
    let now = key_entries(&app.main_win.settings, &app.main_win.commands);
    let bar = {
        let kids = gtk_container_get_children(app.main_win.win.content_box);
        let first = if kids.is_null() { std::ptr::null_mut() } else { (*kids).data as *mut GtkWidget };
        if !kids.is_null() {
            g_list_free(kids);
        }
        first
    };
    if bar.is_null() {
        return;
    }
    unsafe fn walk(shell: *mut GtkWidget, defaults: &[keymap::KeyEntry], now: &[keymap::KeyEntry]) {
        let kids = gtk_container_get_children(shell);
        let mut cur = kids;
        while !cur.is_null() {
            let item = (*cur).data as *mut GtkWidget;
            let sub = gtk_menu_item_get_submenu(item);
            if !sub.is_null() {
                walk(sub, defaults, now);
            } else {
                let p = gtk_menu_item_get_label(item);
                if !p.is_null() {
                    let label = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
                    if let Some(new) = relabeled(&label, defaults, now) {
                        gtk_menu_item_set_label(item, cstr_raw(&new).as_ptr());
                    }
                }
            }
            cur = (*cur).next;
        }
        if !kids.is_null() {
            g_list_free(kids);
        }
    }
    walk(bar, &defaults, &now);
}

fn cstr_raw(s: &str) -> std::ffi::CString {
    std::ffi::CString::new(s.replace('\0', "")).unwrap_or_default()
}

/// "Undo (Ctrl+Z)" -> "Undo (Ctrl+Q)" when Undo was moved; `None` when nothing changes.
pub fn relabeled(
    label: &str,
    defaults: &[retroproc_editor::keymap::KeyEntry],
    now: &[retroproc_editor::keymap::KeyEntry],
) -> Option<String> {
    use retroproc_editor::keymap;
    let open = label.rfind(" (")?;
    let inner = label[open + 2..].strip_suffix(')')?;
    let ks = keymap::parse_keys(inner)?;
    // Only labels that really are a shortcut: a modifier, or a function key.
    if !(ks.ctrl || ks.alt || ks.shift || ks.key.starts_with('f') && ks.key.len() > 1) {
        return None;
    }
    let command = defaults.iter().find(|e| e.keys == ks)?.command;
    if now.iter().any(|e| e.command == command && e.keys == ks) {
        return None; // still bound; commands with several keys keep the one the menu shows
    }
    let new = keymap::menu_label(now, command);
    let base = &label[..open];
    let out = match new {
        Some(n) => format!("{base} ({n})"),
        None => base.to_string(),
    };
    (out != label).then_some(out)
}

// ---- Commands ----

pub unsafe fn run(id: &str) -> bool {
    if !COMMANDS.iter().any(|c| c.id == id) {
        return false;
    }
    match id {
        "view.fontLarger" | "view.fontSmaller" | "view.fontReset" => with_app_mut(|app| {
            let st = &mut app.main_win.settings;
            match id {
                "view.fontLarger" => st.font_larger(),
                "view.fontSmaller" => st.font_smaller(),
                _ => st.font_reset(),
            }
            app.main_win.apply_zoom_css();
            app.main_win.update_editor_status();
        }),
        "view.zen" => toggle_zen(),
        "view.shortcuts" => crate::gui::edit_keys::open(),
        "edit.blockComment" => with_app_mut(|app| {
            let (s, e, _) = selection(&app.main_win);
            let src = get_text_view_text(app.main_win.editor_tv);
            let first = retroproc_editor::ops::line_col_from_char_offset(&src, s).0;
            let end = if e > s { e - 1 } else { e };
            let last = retroproc_editor::ops::line_col_from_char_offset(&src, end).0;
            let new = editing::comment_lines(&src, first, last);
            crate::gui::frm_main::replace_text_command(app, &new, s);
            if e > s {
                crate::gui::frm_main::select_lines(gtk_text_view_get_buffer(app.main_win.editor_tv), first, last);
            }
        }),
        "edit.upperCase" => transform_selection(Transform::Upper, false),
        "edit.lowerCase" => transform_selection(Transform::Lower, false),
        "edit.swapCase" => transform_selection(Transform::SwapCase, false),
        "edit.sortLines" => transform_selection(Transform::SortLines, true),
        "edit.sortLinesDesc" => transform_selection(Transform::SortLinesDesc, true),
        "edit.trimTrailing" => transform_selection(Transform::TrimTrailing, true),
        "edit.expandSelection" | "edit.shrinkSelection" => with_app_mut(|app| grow_or_shrink(app, id == "edit.expandSelection")),
        "tab.moveLeft" | "tab.moveRight" => with_app_mut(|app| {
            let idx = app.main_win.tabs.active_idx;
            if app.main_win.tabs.move_tab(idx, if id == "tab.moveLeft" { -1 } else { 1 }).is_some() {
                app.main_win.rebuild_tab_bar();
            }
        }),
        "tab.togglePin" => with_app_mut(|app| {
            let idx = app.main_win.tabs.active_idx;
            app.main_win.tabs.toggle_pin(idx);
            app.main_win.rebuild_tab_bar();
        }),
        "tab.closeOthers" => close_other_tabs(),
        "file.reopenEncoding" => reopen_with_encoding(),
        "file.saveEncoding" => save_with_encoding(),
        _ => return false,
    }
    true
}

/// `(start, end, cursor)` as character offsets; `start <= end`.
unsafe fn selection(mw: &MainWindow) -> (usize, usize, usize) {
    let buf = gtk_text_view_get_buffer(mw.editor_tv);
    let mut cur = GtkTextIter::default();
    gtk_text_buffer_get_iter_at_mark(buf, &mut cur, gtk_text_buffer_get_insert(buf));
    let c = gtk_text_iter_get_offset(&cur).max(0) as usize;
    let (mut a, mut b) = (GtkTextIter::default(), GtkTextIter::default());
    if gtk_text_buffer_get_selection_bounds(buf, &mut a, &mut b) != 0 {
        (gtk_text_iter_get_offset(&a).max(0) as usize, gtk_text_iter_get_offset(&b).max(0) as usize, c)
    } else {
        (c, c, c)
    }
}

unsafe fn select_range(mw: &MainWindow, anchor: usize, head: usize) {
    let buf = gtk_text_view_get_buffer(mw.editor_tv);
    let (mut a, mut h) = (GtkTextIter::default(), GtkTextIter::default());
    gtk_text_buffer_get_iter_at_offset(buf, &mut a, anchor as libc::c_int);
    gtk_text_buffer_get_iter_at_offset(buf, &mut h, head as libc::c_int);
    gtk_text_buffer_select_range(buf, &h, &a);
}

fn char_slice(s: &str, from: usize, to: usize) -> String {
    s.chars().skip(from).take(to.saturating_sub(from)).collect()
}

unsafe fn transform_selection(t: Transform, lines: bool) {
    with_app_mut(|app| {
        let src = get_text_view_text(app.main_win.editor_tv);
        let (mut s, mut e, _) = selection(&app.main_win);
        let n = src.chars().count();
        if lines {
            // Whole lines of the selection; the whole file without one.
            if s == e {
                (s, e) = (0, n);
            } else {
                let chars: Vec<char> = src.chars().collect();
                while s > 0 && chars[s - 1] != '\n' {
                    s -= 1;
                }
                while e < n && chars[e] != '\n' {
                    e += 1;
                }
            }
        } else if s == e {
            return;
        }
        let new_part = editing::transform(&char_slice(&src, s, e), t);
        let new = format!("{}{}{}", char_slice(&src, 0, s), new_part, char_slice(&src, e, n));
        crate::gui::frm_main::replace_text_command(app, &new, s + new_part.chars().count());
        select_range(&app.main_win, s, s + new_part.chars().count());
    });
}

unsafe fn grow_or_shrink(app: &mut NativeGuiApp, grow: bool) {
    let (s, e, _) = selection(&app.main_win);
    if grow {
        let src = get_text_view_text(app.main_win.editor_tv);
        if let Some(next) = editing::expand_selection(&src, (s, e)) {
            app.edit_ext.grown.push(((s, e), next));
            select_range(&app.main_win, next.0, next.1);
        }
    } else if let Some(&(before, after)) = app.edit_ext.grown.last() {
        if after == (s, e) {
            app.edit_ext.grown.pop();
            select_range(&app.main_win, before.0, before.1);
        } else {
            app.edit_ext.grown.clear();
        }
    }
}

// ---- Zen mode ----

unsafe fn toggle_zen() {
    with_app_mut(|app| {
        let win = app.main_win.win.window;
        if app.edit_ext.zen {
            app.edit_ext.zen = false;
            for w in std::mem::take(&mut app.edit_ext.zen_hidden) {
                gtk_widget_show(w);
            }
            crate::gui::customize::apply(app);
            gtk_window_unfullscreen(win);
        } else {
            app.edit_ext.zen = true;
            gtk_window_fullscreen(win);
            hide_chrome(app);
        }
    });
}

/// Hides everything in the main window except the editor row (its gutter box stays as it is).
unsafe fn hide_chrome(app: &mut NativeGuiApp) {
    let kids = gtk_container_get_children(app.main_win.win.content_box);
    let mut cur = kids;
    while !cur.is_null() {
        let w = (*cur).data as *mut GtkWidget;
        if gtk_widget_is_ancestor(app.main_win.editor_tv, w) == 0 && gtk_widget_get_visible(w) != 0 {
            gtk_widget_hide(w);
            if !app.edit_ext.zen_hidden.contains(&w) {
                app.edit_ext.zen_hidden.push(w);
            }
        }
        cur = (*cur).next;
    }
    if !kids.is_null() {
        g_list_free(kids);
    }
}

// ---- Tabs, encodings ----

unsafe fn close_other_tabs() {
    let (ids, keep) = {
        let mut r = (Vec::new(), 0);
        with_app(|app| {
            let keep = app.main_win.tabs.active_idx;
            r = (app.main_win.tabs.others_to_close(keep), app.main_win.tabs.active().id);
        });
        r
    };
    for id in ids {
        let mut info: Option<(usize, bool, String, *mut GtkWindow)> = None;
        with_app(|app| {
            if let Some(i) = app.main_win.tabs.tabs.iter().position(|t| t.id == id) {
                let t = &app.main_win.tabs.tabs[i];
                info = Some((i, t.is_dirty(), t.title.clone(), app.main_win.win.window));
            }
        });
        let Some((i, dirty, title, parent)) = info else { continue };
        if dirty {
            match crate::gui::session::ask_save_one(parent, &title) {
                crate::gui::session::SAVE => {
                    if !crate::gui::frm_main::save_tab(i, false) {
                        return;
                    }
                }
                crate::gui::session::DISCARD => {}
                _ => return,
            }
        }
        with_app_mut(|app| {
            app.main_win.tabs.close_by_id(id);
        });
    }
    with_app_mut(|app| {
        if let Some(i) = app.main_win.tabs.tabs.iter().position(|t| t.id == keep) {
            app.main_win.tabs.active_idx = i;
        }
        crate::gui::frm_main::load_active_tab_into_view(app);
    });
}

unsafe fn reopen_with_encoding() {
    let mut info: Option<(*mut GtkWindow, bool, bool)> = None;
    with_app(|app| {
        let t = app.main_win.tabs.active();
        info = Some((app.main_win.win.window, t.is_dirty(), t.path.is_some()));
    });
    let Some((parent, dirty, has_path)) = info else { return };
    if !has_path || dirty {
        show_error_dialog(parent, "Reopen with Encoding", "Save the file first; only a saved file can be read again with another encoding.");
        return;
    }
    let choice = ask_dialog(
        parent,
        "Reopen with Encoding",
        "Read the file again as:",
        &[("UTF-8", 1), ("CP437", 2), ("Windows-1254", 3), ("Cancel", GTK_RESPONSE_CANCEL)],
    );
    let enc = match choice {
        1 => Encoding::Utf8,
        2 => Encoding::Cp437,
        3 => Encoding::Windows1254,
        _ => return,
    };
    with_app_mut(|app| {
        let tab = app.main_win.tabs.active_mut();
        let Some(path) = tab.path.clone() else { return };
        // Read from disk: the stored bytes may be older than the file.
        let Ok((_, disk)) = retroproc_editor::FileMeta::read(std::path::Path::new(&path)) else { return };
        match disk.reinterpret(enc) {
            Some((text, meta)) => {
                tab.file = meta;
                tab.apply_text_replace(&text, 0, false);
                tab.mark_saved(None, None);
                crate::gui::frm_main::load_active_tab_into_view(app);
                crate::gui::frm_main::lsp_notify_change(app);
            }
            None => show_error_dialog(parent, "Reopen with Encoding", "The file is not valid UTF-8."),
        }
    });
}

unsafe fn save_with_encoding() {
    let mut parent = std::ptr::null_mut();
    with_app(|app| parent = app.main_win.win.window);
    let enc = match ask_dialog(
        parent,
        "Save with Encoding and Line Ending",
        "Encoding of the saved file:",
        &[("UTF-8", 1), ("UTF-8 BOM", 2), ("CP437", 3), ("Windows-1254", 4), ("Cancel", GTK_RESPONSE_CANCEL)],
    ) {
        1 => Encoding::Utf8,
        2 => Encoding::Utf8Bom,
        3 => Encoding::Cp437,
        4 => Encoding::Windows1254,
        _ => return,
    };
    let eol = match ask_dialog(
        parent,
        "Save with Encoding and Line Ending",
        "Line ending of the saved file:",
        &[("LF", 1), ("CRLF", 2), ("Cancel", GTK_RESPONSE_CANCEL)],
    ) {
        1 => Eol::Lf,
        2 => Eol::Crlf,
        _ => return,
    };
    let mut idx = 0;
    with_app_mut(|app| {
        idx = app.main_win.tabs.active_idx;
        let tab = app.main_win.tabs.active_mut();
        tab.file.convert(enc, eol);
        tab.mark_dirty();
        app.main_win.rebuild_tab_bar();
        app.main_win.update_editor_status();
    });
    // The save dialog or the characters check follows when the file is saved.
    crate::gui::frm_main::save_tab(idx, false);
}

// ---- Typing: pairs, indent, paste ----

const GDK_CONTROL: u32 = 1 << 2;
const GDK_ALT: u32 = 1 << 3;
const GDK_MOD5: u32 = 1 << 7;

pub unsafe fn key_press(ev: *mut GdkEventKey) -> bool {
    let (kv, st) = ((*ev).keyval, (*ev).state);
    // Esc leaves zen mode.
    if kv == 0xFF1B {
        let mut zen = false;
        with_app(|app| zen = app.edit_ext.zen);
        if zen {
            toggle_zen();
            return true;
        }
    }
    if kv == 0xFF63 {
        // Insert flips INS/OVR after this handler; show it once that happened.
        g_idle_add(on_status_idle, std::ptr::null_mut());
        return false;
    }
    let ctrl = st & GDK_CONTROL != 0;
    let alt = st & GDK_ALT != 0;
    // AltGr is Ctrl+Alt on Windows and Mod5 on X11: both type a character.
    let altgr = ctrl && alt || st & GDK_MOD5 != 0;
    if ctrl && !altgr || alt && !altgr {
        return false;
    }
    let mut edit: Option<Edit> = None;
    with_app(|app| {
        let mw = &app.main_win;
        let (s, e, c) = selection(mw);
        let text = get_text_view_text(mw.editor_tv);
        let pair = on(mw, "auto_close_brackets");
        match kv {
            0xFF0D | 0xFF8D if mw.settings.auto_indent && !ctrl && !alt => {
                let chars: Vec<char> = text.chars().collect();
                let from = chars[..s.min(chars.len())].iter().rposition(|&ch| ch == '\n').map_or(0, |i| i + 1);
                let line: String = chars[from..s.min(chars.len())].iter().collect();
                let indent = editing::next_line_indent(&line, mw.settings.tab_size, mw.settings.use_spaces, on(mw, "smart_indent"));
                let ins = format!("\n{indent}");
                let n = s + ins.chars().count();
                edit = Some(Edit { start: s, end: e, text: ins, select: (n, n) });
            }
            0xFF08 if pair && s == e && st & 1 == 0 => edit = editing::backspace_pair(&text, c),
            _ if pair => {
                if let Some(ch) = typed_char(ev) {
                    edit = editing::auto_pair(&text, (s, e), ch);
                }
            }
            _ => {}
        }
    });
    match edit {
        Some(e) => {
            apply_edit(&e);
            true
        }
        None => false,
    }
}

/// Makes the edit in the text view as one action: one undo step, one recorded change.
unsafe fn apply_edit(e: &Edit) {
    let mut view = std::ptr::null_mut();
    with_app(|app| view = app.main_win.editor_tv);
    if view.is_null() {
        return;
    }
    let buf = gtk_text_view_get_buffer(view);
    crate::gui::frm_main::set_editor_guard(true);
    gtk_text_buffer_begin_user_action(buf);
    let (mut a, mut b) = (GtkTextIter::default(), GtkTextIter::default());
    if e.end > e.start {
        gtk_text_buffer_get_iter_at_offset(buf, &mut a, e.start as libc::c_int);
        gtk_text_buffer_get_iter_at_offset(buf, &mut b, e.end as libc::c_int);
        gtk_text_buffer_delete(buf, &mut a, &mut b);
    }
    if !e.text.is_empty() {
        gtk_text_buffer_get_iter_at_offset(buf, &mut a, e.start as libc::c_int);
        let c = cstr_raw(&e.text);
        gtk_text_buffer_insert(buf, &mut a, c.as_ptr(), -1);
    }
    gtk_text_buffer_end_user_action(buf);
    crate::gui::frm_main::set_editor_guard(false);
    let (mut anchor, mut head) = (GtkTextIter::default(), GtkTextIter::default());
    gtk_text_buffer_get_iter_at_offset(buf, &mut anchor, e.select.0 as libc::c_int);
    gtk_text_buffer_get_iter_at_offset(buf, &mut head, e.select.1 as libc::c_int);
    gtk_text_buffer_select_range(buf, &head, &anchor);
    crate::gui::frm_main::editor_buffer_changed(buf);
}

/// Asks before a very large paste. True = go ahead.
unsafe fn confirm_paste(selection: &str) -> bool {
    let mut limit_kb = 0;
    let mut parent = std::ptr::null_mut();
    with_app(|app| {
        if on(&app.main_win, "confirm_large_paste") {
            limit_kb = app.main_win.settings.large_paste_kb;
        }
        parent = app.main_win.win.window;
    });
    if limit_kb == 0 {
        return true;
    }
    let Some(text) = clipboard_text(selection) else { return true };
    if text.len() as u64 <= limit_kb as u64 * 1024 {
        return true;
    }
    ask_dialog(
        parent,
        "Paste",
        &format!("Paste {} KiB of text?", text.len() / 1024),
        &[("Paste", 1), ("Cancel", GTK_RESPONSE_CANCEL)],
    ) == 1
}

/// Ctrl+V, the context menu and Shift+Insert.
unsafe extern "C" fn on_paste_clipboard(tv: *mut GtkWidget, _d: gpointer) {
    if !confirm_paste("CLIPBOARD") {
        g_signal_stop_emission_by_name(tv, cstr("paste-clipboard").as_ptr());
    }
}

/// Middle click pastes the primary selection without the paste-clipboard signal.
unsafe extern "C" fn on_middle_click(_tv: *mut GtkWidget, ev: *mut libc::c_void, _d: gpointer) -> gboolean {
    let button = (*(ev as *const GdkEventButton)).button;
    if button == 2 && !confirm_paste("PRIMARY") {
        return GTRUE;
    }
    GFALSE
}

unsafe extern "C" fn on_status_idle(_d: gpointer) -> gboolean {
    with_app(|app| app.main_win.update_editor_status());
    GFALSE
}

// ---- Hooks ----

pub unsafe fn text_changed(app: &mut NativeGuiApp) {
    app.edit_ext.grown.clear();
    keep_zen(app);
}

pub unsafe fn after_check(_app: &mut NativeGuiApp, _src: &str, _asm: &AssemblerResult) {}

pub unsafe fn cursor_moved(app: &mut NativeGuiApp) {
    let mw = &app.main_win;
    if mw.settings.cursor_style != retroproc_editor::CursorStyle::Bar {
        gtk_widget_queue_draw(mw.editor_tv);
    }
    if on(mw, "relative_line_numbers") {
        let line = cursor_line(mw);
        if crate::gui::frm_main::RELATIVE_LINE.with(|r| r.replace(Some(line))) != Some(line) {
            crate::gui::frm_main::refresh_line_numbers(mw.line_num_tv, &get_text_view_text(mw.editor_tv));
        }
    }
}

pub unsafe fn tab_shown(app: &mut NativeGuiApp) {
    app.edit_ext.grown.clear();
    keep_zen(app);
    if on(&app.main_win, "relative_line_numbers") {
        cursor_moved(app);
    }
}

/// Other code shows its widgets again now and then; zen mode hides them once more.
unsafe fn keep_zen(app: &mut NativeGuiApp) {
    if app.edit_ext.zen {
        hide_chrome(app);
    }
}

pub unsafe fn cpu_refreshed(_app: &mut NativeGuiApp) {}

/// Pinned tabs are kept by file path.
pub fn save(app: &NativeGuiApp) -> Value {
    let pinned: Vec<&str> = app.main_win.tabs.tabs.iter().filter(|t| t.pinned).filter_map(|t| t.path.as_deref()).collect();
    serde_json::json!({ "pinned": pinned })
}

pub unsafe fn load(app: &mut NativeGuiApp, v: &Value) {
    let pinned: Vec<&str> = v["pinned"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    if pinned.is_empty() {
        return;
    }
    let tabs = &mut app.main_win.tabs;
    let active_id = tabs.active().id;
    for p in &pinned {
        if let Some(i) = tabs.tabs.iter().position(|t| t.path.as_deref() == Some(*p) && !t.pinned) {
            tabs.toggle_pin(i);
        }
    }
    if let Some(i) = tabs.tabs.iter().position(|t| t.id == active_id) {
        tabs.active_idx = i;
    }
    app.main_win.rebuild_tab_bar();
}

/// Extra parts of the status bar, each starting with "  |  ".
pub unsafe fn status_parts(mw: &MainWindow) -> String {
    let mut out = String::new();
    if on(mw, "show_encoding_status") {
        let f = &mw.tabs.active().file;
        out.push_str(&format!("  |  {}  |  {}{}", f.encoding.label(), f.eol.label(), if f.mixed_eol { "*" } else { "" }));
    }
    let ins = if gtk_text_view_get_overwrite(mw.editor_tv) != 0 { "OVR" } else { "INS" };
    out.push_str(&format!("  |  {ins}"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use retroproc_editor::CommandRegistry;

    #[test]
    fn menu_labels_follow_the_keymap() {
        let reg = CommandRegistry::default_ide_registry();
        let defaults = default_key_entries(&reg);
        let mut st = retroproc_editor::EditorSettings::default();
        st.keymap.insert("edit.undo".into(), vec!["ctrl+q".into()]);
        st.keymap.insert("edit.joinLines".into(), vec![]);
        let now = key_entries(&st, &reg);
        assert_eq!(relabeled("Undo (Ctrl+Z)", &defaults, &now).as_deref(), Some("Undo (Ctrl+Q)"));
        assert_eq!(relabeled("Join Lines (Ctrl+J)", &defaults, &now).as_deref(), Some("Join Lines"));
        assert_eq!(relabeled("Redo (Ctrl+Y)", &defaults, &now), None);
        assert_eq!(relabeled("Exit", &defaults, &now), None);
        assert_eq!(relabeled("(empty)", &defaults, &now), None);
        assert_eq!(relabeled("Compile & Emulate (F5)", &defaults, &now), None);
    }

    #[test]
    fn module_default_keys_do_not_clash_with_each_other() {
        let reg = CommandRegistry::default_ide_registry();
        let mut all = default_key_entries(&reg);
        // Add the commands of this module to the registry the way the app does.
        let mut r2 = reg;
        for c in COMMANDS {
            r2.register(retroproc_editor::CommandMeta { id: c.id, title: c.title.into(), category: c.menu.into(), shortcut_label: String::new() });
        }
        all = key_entries(&Default::default(), &r2);
        let ours: Vec<_> = COMMANDS.iter().map(|c| c.id).collect();
        for (k, ids) in retroproc_editor::keymap::conflicts(&all) {
            assert!(!ids.iter().any(|i| ours.contains(i)), "{k} is shared by {ids:?}");
        }
    }
}

//! Search, navigation and the LSP features of the editor.
//! The functions here are called from `gui/ext.rs`; the features live in the `nav_*` modules.

use crate::gui::debug_list::LineMap;
use crate::gui::ext::{Cmd, Toggle};
use crate::gui::gtk_ffi::*;
use crate::gui::nav_gtk::*;
use crate::gui::nav_list::{Mark, Row};
use crate::gui::win95_theme::Win95Window;
use crate::gui::{nav_actions, nav_complete, nav_gutter, nav_lsp, nav_panels, nav_rename, nav_search, with_app_mut, NativeGuiApp};
use crate::types::AssemblerResult;
use retroproc_editor::nav::{LineEdit, Loc, NavHistory};
use retroproc_editor::tabs::EditorTab;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

const fn cmd(id: &'static str, title: &'static str, keys: &'static str, menu: &'static str) -> Cmd {
    Cmd { id, title, keys, menu }
}

pub const COMMANDS: &[Cmd] = &[
    cmd("nav.quickOpen", "Quick Open...", "ctrl+p", "Edit/Go"),
    cmd("nav.searchProject", "Search in Files...", "ctrl+shift+f", "Edit"),
    cmd("nav.projectSymbols", "Symbols in All Files...", "ctrl+shift+y", "Edit/Go"),
    cmd("nav.codeAction", "Quick Fix...", "alt+enter", "Edit"),
    cmd("nav.references", "Find References", "shift+f12", "Edit/Go"),
    cmd("nav.back", "Go Back", "alt+left", "Edit/Go"),
    cmd("nav.forward", "Go Forward", "alt+right", "Edit/Go"),
    cmd("nav.toggleBookmark", "Toggle Bookmark", "ctrl+shift+b", "Edit/Go"),
    cmd("nav.nextBookmark", "Next Bookmark", "alt+pagedown", "Edit/Go"),
    cmd("nav.prevBookmark", "Previous Bookmark", "alt+pageup", "Edit/Go"),
    cmd("nav.problems", "Problems", "ctrl+shift+m", "View"),
    cmd("nav.bookmarks", "Bookmarks", "", "Edit/Go"),
    cmd("nav.toggleFold", "Fold or Open Block", "ctrl+shift+l", "View/Folding"),
    cmd("nav.foldAll", "Fold All Blocks", "", "View/Folding"),
    cmd("nav.unfoldAll", "Open All Blocks", "", "View/Folding"),
    cmd("lsp.restart", "Restart Language Server", "", ""),
];

const fn toggle(key: &'static str, label: &'static str) -> Toggle {
    Toggle { key, label, default: true }
}

pub const TOGGLES: &[Toggle] = &[
    toggle("nav.autocomplete", "Complete words while typing"),
    toggle("nav.hover", "Show help when the mouse rests on a word"),
    toggle("nav.semantic", "Colour labels, procedures, macros and data"),
    toggle("nav.gutter", "Show marks and fold boxes beside the line numbers"),
];

#[derive(Default)]
pub struct State {
    pub lsp: nav_lsp::State,
    pub popup: nav_complete::Popup,
    pub acts: nav_actions::State,
    pub gutter: nav_gutter::State,
    pub panels: Option<nav_panels::Panels>,
    pub search: Option<nav_search::Search>,
    pub names: nav_rename::State,
    pub history: NavHistory,
    /// 0-based lines by file key (see `key_of`)
    pub bookmarks: BTreeMap<String, BTreeSet<usize>>,
    /// First lines of the folded blocks by file key
    pub folds: BTreeMap<String, BTreeSet<usize>>,
    /// Characters that "In selection" limits find and replace to
    pub find_range: Option<(usize, usize)>,
    /// Counts the texts shown so far, so results for older text can be told apart
    pub rev: usize,
    /// The program moves the cursor; the history waits for the end.
    pub quiet: bool,
    /// Key and text of each tab when it was last looked at
    seen: HashMap<usize, (String, String)>,
    shown_tab: usize,
}

impl State {
    pub fn windows(&self) -> Vec<&Win95Window> {
        let panels = self.panels.iter().flat_map(|p| [&p.problems, &p.outline, &p.results, &p.preview]);
        let search = self.search.iter().flat_map(|s| [&s.quick, &s.project]);
        panels.chain(search).map(|p| &p.win).collect()
    }
}

/// Names a tab in bookmarks, folds and the history: its path, or `#id` when it was never saved.
pub fn key_of(tab: &EditorTab) -> String {
    tab.path.clone().unwrap_or_else(|| format!("#{}", tab.id))
}

/// File name or tab title of a key.
pub fn title_of(key: &str, app: &NativeGuiApp) -> String {
    if let Some(t) = app.main_win.tabs.tabs.iter().find(|t| key_of(t) == key) {
        return t.title.clone();
    }
    std::path::Path::new(key).file_name().map_or(key.to_string(), |n| n.to_string_lossy().into_owned())
}

/// A window of this module was opened, closed or minimised. The taskbar is rebuilt from the main
/// loop, since most windows open while the app is borrowed.
pub fn windows_changed() {
    unsafe extern "C" fn refresh(_d: gpointer) -> gboolean {
        crate::gui::on_window_state_changed();
        GFALSE
    }
    unsafe { g_idle_add(refresh, std::ptr::null_mut()) };
}

pub unsafe fn init(app: &mut NativeGuiApp) {
    app.nav_ext.rev = 1;
    app.nav_ext.panels = Some(nav_panels::build());
    app.nav_ext.search = Some(nav_search::build());
    nav_gutter::init(app);
    nav_complete::init(app);
    on_tooltip(app.main_win.editor_tv, nav_actions::on_hover, std::ptr::null_mut());
    on_press(app.main_win.editor_tv, on_editor_press, std::ptr::null_mut());
    if let Some(client) = &app.main_win.lsp_client {
        nav_lsp::attach(client);
    }
    note_text(app);
}

/// Ctrl+click goes to the definition.
unsafe extern "C" fn on_editor_press(tv: *mut GtkWidget, ev: *mut GdkEventButton, _d: gpointer) -> gboolean {
    with_app_mut(|app| {
        nav_complete::hide(app);
        nav_rename::leave(app);
    });
    if (*ev).button != 1 || (*ev).event_type != GDK_BUTTON_PRESS || (*ev).state & CTRL == 0 {
        return GFALSE;
    }
    let (mut x, mut y) = (0, 0);
    gtk_text_view_window_to_buffer_coords(tv, GTK_TEXT_WINDOW_TEXT, (*ev).x as i32, (*ev).y as i32, &mut x, &mut y);
    let mut it = GtkTextIter::default();
    gtk_text_view_get_iter_at_location(tv, &mut it, x, y);
    gtk_text_buffer_select_range(gtk_text_view_get_buffer(tv), &it, &it);
    with_app_mut(|app| nav_actions::definition(app));
    GTRUE
}

pub unsafe fn run(id: &str) -> bool {
    match id {
        "nav.quickOpen" => nav_search::open_quick(""),
        "nav.projectSymbols" => nav_search::open_quick("#"),
        "nav.searchProject" => nav_search::open_project(),
        "nav.codeAction" => with_app_mut(|app| nav_actions::code_actions(app)),
        "nav.references" => with_app_mut(|app| nav_actions::references(app)),
        "nav.back" => travel(false),
        "nav.forward" => travel(true),
        "nav.problems" => with_app_mut(|app| nav_panels::open_problems(app)),
        "nav.toggleBookmark" => with_app_mut(|app| toggle_bookmark(app)),
        "nav.nextBookmark" => next_bookmark(true),
        "nav.prevBookmark" => next_bookmark(false),
        "nav.bookmarks" => with_app_mut(|app| list_bookmarks(app)),
        "nav.toggleFold" => with_app_mut(|app| nav_gutter::toggle_at_cursor(app)),
        "nav.foldAll" => with_app_mut(|app| nav_gutter::fold_all(app, true)),
        "nav.unfoldAll" => with_app_mut(|app| nav_gutter::fold_all(app, false)),
        "lsp.restart" => with_app_mut(|app| nav_lsp::restart(app)),
        _ => return false,
    }
    true
}

pub unsafe fn key_press(ev: *mut GdkEventKey) -> bool {
    if nav_rename::key_press(ev) {
        return true;
    }
    if nav_complete::key_press((*ev).keyval, (*ev).state) {
        return true;
    }
    // Copy, cut and typing over a selection must see the lines hidden inside it.
    with_app_mut(|app| open_selected_folds(app));
    false
}

unsafe fn open_selected_folds(app: &mut NativeGuiApp) {
    if let Some((a, b)) = selection(app) {
        let buf = gtk_text_view_get_buffer(app.main_win.editor_tv);
        let line = |o| gtk_text_iter_get_line(&iter_at(buf, o)).max(0) as usize;
        nav_gutter::open_between(app, line(a), line(b));
    }
}

// ---- Following the text ----

/// Compares the active tab with how it was last seen and moves everything that is tied to its
/// lines. It runs first in every hook, since each kind of change reaches a different one.
unsafe fn note_text(app: &mut NativeGuiApp) {
    let tab = app.main_win.tabs.active();
    let (id, key, text) = (tab.id, key_of(tab), tab.text());
    let open: Vec<usize> = app.main_win.tabs.tabs.iter().map(|t| t.id).collect();
    let st = &mut app.nav_ext;
    if st.shown_tab != id {
        st.shown_tab = id;
        st.rev += 1;
        st.find_range = None;
        st.acts.hover.clear();
        st.acts.problems.clear();
    }
    let seen = st.seen.remove(&id);
    if let Some((old_key, old)) = &seen {
        if *old_key != key {
            st.history.rename_key(old_key, &key);
            if old_key.starts_with('#') {
                // Saved for the first time
                for map in [&mut st.bookmarks, &mut st.folds] {
                    if let Some(lines) = map.remove(old_key) {
                        map.insert(key.clone(), lines);
                    }
                }
            }
        }
        if let Some(edit) = LineEdit::between(old, &text) {
            st.rev += 1;
            st.acts.hover.clear();
            st.history.edited(&key, edit);
            st.acts.problems.retain_mut(|p| edit.map(p.line).map(|l| p.line = l).is_some());
            for marks in [&mut st.bookmarks, &mut st.folds] {
                if let Some(lines) = marks.get_mut(&key).filter(|l| !l.is_empty()) {
                    let map = LineMap::new(old, &text);
                    *lines = lines.iter().filter_map(|l| Some(map.get(l + 1)? - 1)).collect();
                }
            }
            st.find_range = st.find_range.and_then(|r| shift_range(old, &text, r));
        }
    }
    let st = &mut app.nav_ext;
    if seen.is_none() {
        // The file may have become shorter since the layout was saved.
        let lines = text.split('\n').count();
        for map in [&mut st.bookmarks, &mut st.folds] {
            if let Some(m) = map.get_mut(&key) {
                m.retain(|l| *l < lines);
            }
        }
    }
    st.seen.retain(|id, _| open.contains(id));
    st.seen.insert(id, (key, text));
}

/// Moves a range of characters with an edit; `None` when the edit crosses one of its ends.
fn shift_range(old: &str, new: &str, (a, b): (usize, usize)) -> Option<(usize, usize)> {
    let (o, n): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let pre = o.iter().zip(&n).take_while(|(x, y)| x == y).count();
    let max = o.len().min(n.len()) - pre;
    let post = o.iter().rev().zip(n.iter().rev()).take(max).take_while(|(x, y)| x == y).count();
    let (end, grow) = (o.len() - post, n.len() as isize - o.len() as isize);
    let moved = |v: usize| (v as isize + grow).max(0) as usize;
    if pre >= b {
        Some((a, b))
    } else if end <= a {
        Some((moved(a), moved(b)))
    } else if pre >= a && end <= b {
        Some((a, moved(b)))
    } else {
        None
    }
}

pub unsafe fn text_changed(app: &mut NativeGuiApp) {
    let typed = typed_char(app);
    note_text(app);
    let line = cursor_line(app);
    nav_gutter::open_at(app, line);
    let text = app.main_win.tabs.active().text();
    nav_complete::on_edit(app, &text, typed);
    visit(app);
}

/// The character before the cursor when the last change inserted just that one.
unsafe fn typed_char(app: &NativeGuiApp) -> Option<char> {
    let tab = app.main_win.tabs.active();
    let old = &app.nav_ext.seen.get(&tab.id)?.1;
    let off = cursor_offset(app);
    if tab.doc.len_chars() != old.chars().count() + 1 || off == 0 {
        return None;
    }
    Some(tab.doc.char(off - 1))
}

pub unsafe fn after_check(app: &mut NativeGuiApp, _src: &str, _asm: &AssemblerResult) {
    note_text(app);
    nav_actions::collect_problems(app, true);
    nav_actions::request_colours(app);
    nav_rename::after_check(app);
    nav_gutter::apply(app);
    nav_gutter::refresh(app);
    nav_panels::refresh(app);
}

pub unsafe fn cursor_moved(app: &mut NativeGuiApp) {
    let line = cursor_line(app);
    nav_gutter::open_at(app, line);
    if nav_complete::cursor_left(app) {
        nav_complete::hide(app);
    }
    visit(app);
}

pub unsafe fn tab_shown(app: &mut NativeGuiApp) {
    nav_complete::hide(app);
    note_text(app);
    nav_lsp::close_unused(app);
    let line = cursor_line(app);
    nav_gutter::open_at(app, line);
    nav_panels::refresh(app);
    visit(app);
}

pub unsafe fn cpu_refreshed(_app: &mut NativeGuiApp) {}

// ---- Back and forward ----

pub unsafe fn visit(app: &mut NativeGuiApp) {
    if app.nav_ext.quiet {
        return;
    }
    let tab = app.main_win.tabs.active();
    let (key, it) = (key_of(tab), cursor_iter(app.main_win.editor_tv));
    let line = gtk_text_iter_get_line(&it).max(0) as usize;
    let start = iter_at_line(gtk_text_view_get_buffer(app.main_win.editor_tv), line);
    let col = (gtk_text_iter_get_offset(&it) - gtk_text_iter_get_offset(&start)).max(0) as usize;
    app.nav_ext.history.visit(Loc { key, line, col });
}

unsafe fn travel(forward: bool) {
    // Places in closed tabs that were never saved are skipped.
    loop {
        let mut loc = None;
        with_app_mut(|app| loc = app.nav_ext.history.go(forward));
        match loc {
            Some(l) if nav_actions::goto(&l) => return,
            Some(_) => {}
            None => return,
        }
    }
}

// ---- Bookmarks ----

unsafe fn toggle_bookmark(app: &mut NativeGuiApp) {
    let line = cursor_line(app);
    let set = app.nav_ext.bookmarks.entry(key_of(app.main_win.tabs.active())).or_default();
    if !set.remove(&line) {
        set.insert(line);
    }
    crate::gui::debug_ext::refresh_margin(app);
}

/// The next bookmark after (or before) `line`, going around at the end.
fn neighbour(set: &BTreeSet<usize>, line: usize, forward: bool) -> Option<usize> {
    if forward {
        set.range(line + 1..).next().or(set.first()).copied()
    } else {
        set.range(..line).next_back().or(set.last()).copied()
    }
}

unsafe fn next_bookmark(forward: bool) {
    let mut target = None;
    with_app_mut(|app| {
        let key = key_of(app.main_win.tabs.active());
        let line = cursor_line(app);
        target = app.nav_ext.bookmarks.get(&key).and_then(|b| neighbour(b, line, forward)).map(|line| Loc { key, line, col: 0 });
        if target.is_none() {
            set_label_text(app.main_win.status_lbl, "This file has no bookmarks (Ctrl+Shift+B sets one)");
        }
    });
    if let Some(loc) = target {
        nav_actions::goto(&loc);
    }
}

unsafe fn list_bookmarks(app: &mut NativeGuiApp) {
    let mut rows = Vec::new();
    for (key, lines) in &app.nav_ext.bookmarks {
        let tab = app.main_win.tabs.tabs.iter().find(|t| key_of(t) == *key);
        let text = tab.map(|t| t.text()).or_else(|| crate::gui::frm_main::read_asm_file(key).ok()).unwrap_or_default();
        let all: Vec<&str> = text.split('\n').collect();
        rows.extend(lines.iter().map(|l| Row {
            text: format!("{}:{}", title_of(key, app), l + 1),
            detail: all.get(*l).map_or(String::new(), |t| t.trim().to_string()),
            mark: Mark::Bookmark,
            loc: Some(Loc { key: key.clone(), line: *l, col: 0 }),
            ..Default::default()
        }));
    }
    let status = crate::i18n::tf("{} bookmarks", &[&rows.len().to_string()]);
    nav_panels::show_results(app, "Bookmarks", rows, &status);
}

// ---- Layout file ----

/// Only saved files are kept: the `#id` of a new tab means nothing after a restart.
pub fn save(app: &NativeGuiApp) -> Value {
    let keep = |m: &BTreeMap<String, BTreeSet<usize>>| {
        m.iter().filter(|(k, v)| !k.starts_with('#') && !v.is_empty()).map(|(k, v)| (k.clone(), json!(v))).collect::<serde_json::Map<_, _>>()
    };
    json!({ "bookmarks": keep(&app.nav_ext.bookmarks), "folds": keep(&app.nav_ext.folds) })
}

pub unsafe fn load(app: &mut NativeGuiApp, v: &Value) {
    let read = |v: &Value| -> BTreeMap<String, BTreeSet<usize>> {
        let lines = |v: &Value| v.as_array().into_iter().flatten().filter_map(|n| n.as_u64().map(|n| n as usize)).collect();
        v.as_object().into_iter().flatten().map(|(k, v)| (k.clone(), lines(v))).collect()
    };
    app.nav_ext.bookmarks = read(&v["bookmarks"]);
    app.nav_ext.folds = read(&v["folds"]);
    // The restored tabs are looked at again, now with their marks.
    app.nav_ext.seen.clear();
    note_text(app);
    nav_gutter::apply(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_range_follows_edits() {
        let r = Some((3, 6));
        assert_eq!(shift_range("abcdefgh", "Xabcdefgh", (3, 6)), Some((4, 7)));
        assert_eq!(shift_range("abcdefgh", "abcdeXfgh", (3, 6)), Some((3, 7)));
        assert_eq!(shift_range("abcdefgh", "abcdefg", (3, 6)), r);
        assert_eq!(shift_range("abcdefgh", "abfgh", (3, 6)), None);
    }

    #[test]
    fn bookmarks_go_around() {
        let set = BTreeSet::from([2, 7]);
        assert_eq!(neighbour(&set, 2, true), Some(7));
        assert_eq!(neighbour(&set, 7, true), Some(2));
        assert_eq!(neighbour(&set, 2, false), Some(7));
        assert_eq!(neighbour(&BTreeSet::new(), 2, true), None);
    }
}

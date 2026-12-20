//! The popup at the cursor: completion while typing, and the list of quick fixes.
//! It never takes the focus; `key_press` gives it the keys while it is open.

use crate::asm_scan::{self, SymKind};
use crate::gui::gtk_ffi::*;
use crate::gui::nav_gtk::*;
use crate::gui::nav_list::{draw_mark, Mark};
use crate::gui::nav_lsp::{self, Want};
use crate::gui::{with_app, with_app_mut, NativeGuiApp};
use retroproc_editor::nav::fuzzy_score;
use retroproc_editor::EditSource;
use libc::c_int;
use serde_json::Value;
use std::cell::Cell;

const ROWS: usize = 9;
const ROW_H: f64 = 18.0;
const WIDTH: c_int = 430;
/// A popup opens by itself after this many letters.
const MIN_PREFIX: usize = 2;

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub label: String,
    /// Text to insert; a snippet may hold `$1` and `${1:name}`.
    pub insert: String,
    pub snippet: bool,
    pub detail: String,
    pub mark: Mark,
    /// Index into `State::fixes` when this is a quick fix.
    pub fix: Option<usize>,
}

#[derive(Default)]
pub struct Popup {
    win: *mut GtkWidget,
    canvas: *mut GtkWidget,
    /// All items for the word at `anchor`; `shown` are the ones that match, best first.
    items: Vec<Item>,
    shown: Vec<Item>,
    sel: usize,
    /// Offset of the start of the word being completed.
    anchor: usize,
    prefix: String,
    open: bool,
    /// The user moved in the list, so Enter means the list even for an empty or numeric word.
    moved: bool,
    lower: bool,
}

thread_local! {
    static ACCEPTING: Cell<bool> = const { Cell::new(false) };
}

pub unsafe fn init(app: &mut NativeGuiApp) {
    let win = gtk_window_new(GTK_WINDOW_POPUP);
    gtk_window_set_transient_for(win, app.main_win.win.window);
    gtk_window_set_resizable(win, GFALSE);
    let canvas = gtk_drawing_area_new();
    gtk_container_add(win, canvas);
    on_draw(canvas, draw, std::ptr::null_mut());
    on_press(canvas, on_popup_press, std::ptr::null_mut());
    app.nav_ext.popup.win = win;
    app.nav_ext.popup.canvas = canvas;
    connect_signal(
        app.main_win.editor_tv,
        "focus-out-event",
        std::mem::transmute::<KeyPress, GCallback>(on_focus_out),
        std::ptr::null_mut(),
    );
}

unsafe extern "C" fn on_focus_out(_w: *mut GtkWidget, _ev: *mut GdkEventKey, _d: gpointer) -> gboolean {
    with_app_mut(|app| {
        hide(app);
        crate::gui::nav_rename::leave(app);
    });
    GFALSE
}

pub unsafe fn hide(app: &mut NativeGuiApp) {
    nav_lsp::cancel(app, |w| matches!(w, Want::Completion { .. } | Want::CodeAction));
    let p = &mut app.nav_ext.popup;
    if p.open {
        p.open = false;
        gtk_widget_hide(p.win);
    }
    p.items.clear();
}

pub fn is_open(app: &NativeGuiApp) -> bool {
    app.nav_ext.popup.open
}

/// Whether the open popup no longer belongs to the place of the cursor.
pub unsafe fn cursor_left(app: &NativeGuiApp) -> bool {
    let p = &app.nav_ext.popup;
    let off = cursor_offset(app);
    p.open && (off < p.anchor || off > p.anchor + p.prefix.chars().count() + 1)
}

/// Word before the cursor: (offset of its start, the letters, the line up to the word).
unsafe fn word_before(app: &NativeGuiApp, text: &str) -> (usize, String, String) {
    let off = cursor_offset(app);
    let (_, line, col) = line_at(text, off);
    let before: Vec<char> = line.chars().take(col).collect();
    let n = before.iter().rev().take_while(|c| asm_scan::is_ident(**c)).count();
    let cut = before.len() - n;
    (off - n, before[cut..].iter().collect(), before[..cut].iter().collect())
}

/// Whether the text before the cursor asks for numbers: `int |`, `out |`, `mov ah, |`.
fn wants_number(before: &str) -> bool {
    let up = before.to_ascii_uppercase();
    let mut words = up.split([' ', '\t', ',']).filter(|w| !w.is_empty() && !w.ends_with(':'));
    match (words.next(), words.next(), words.next()) {
        (Some("INT" | "OUT"), None, _) => up.ends_with([' ', '\t']),
        (Some("MOV"), Some("AH"), None) | (Some("IN"), Some(_), None) => up.trim_end().ends_with(','),
        _ => false,
    }
}

/// False inside a comment or an open string.
fn in_code(before: &str) -> bool {
    let mut quote = None;
    for c in before.chars() {
        match quote {
            Some(q) if q == c => quote = None,
            Some(_) => {}
            None if c == ';' => return false,
            None if c == '\'' || c == '"' => quote = Some(c),
            None => {}
        }
    }
    quote.is_none()
}

/// After an edit: `typed` is the character when exactly one was inserted.
pub unsafe fn on_edit(app: &mut NativeGuiApp, text: &str, typed: Option<char>) {
    if ACCEPTING.with(|a| a.get()) {
        return;
    }
    let (anchor, prefix, before) = word_before(app, text);
    let p = &app.nav_ext.popup;
    if p.open && p.anchor == anchor && !p.items.is_empty() && p.items[0].fix.is_none() {
        refilter(app, prefix);
        return;
    }
    hide(app);
    if !crate::gui::ext::enabled(app, "nav.autocomplete") || !in_code(&before) {
        return;
    }
    let word = typed.is_some_and(asm_scan::is_ident)
        && prefix.chars().count() >= MIN_PREFIX
        && prefix.starts_with(asm_scan::is_ident_start);
    let number = typed.is_some_and(|c| c == ' ' || c == ',' || c.is_ascii_digit()) && wants_number(&before);
    if word || number {
        ask(app, text, false);
    }
}

/// Ctrl+Space
pub unsafe fn trigger(app: &mut NativeGuiApp) {
    let text = app.main_win.tabs.active().text();
    hide(app);
    if in_code(&word_before(app, &text).2) {
        ask(app, &text, true);
    }
}

unsafe fn ask(app: &mut NativeGuiApp, text: &str, manual: bool) {
    let params = nav_lsp::position(app, text, cursor_offset(app));
    if !nav_lsp::ask(app, Want::Completion { manual }, "textDocument/completion", params) {
        let items = local_items(app, text);
        show(app, items, manual);
    }
}

/// `None`: no server or no answer in time.
pub unsafe fn answered(app: &mut NativeGuiApp, manual: bool, res: Option<Value>) {
    let items = match res {
        Some(v) => v.as_array().or(v["items"].as_array()).map(|a| a.iter().filter_map(parse_item).collect()).unwrap_or_default(),
        None => {
            let text = app.main_win.tabs.active().text();
            local_items(app, &text)
        }
    };
    show(app, items, manual);
}

fn parse_item(v: &Value) -> Option<Item> {
    let label = v["label"].as_str()?.to_string();
    let insert = v["textEdit"]["newText"].as_str().or(v["insertText"].as_str()).unwrap_or(&label).to_string();
    Some(Item {
        insert,
        snippet: v["insertTextFormat"] == 2,
        detail: v["detail"].as_str().unwrap_or("").to_string(),
        mark: match v["kind"].as_u64() {
            Some(3) => Mark::Letter('F', (0.5, 0.0, 0.63)),
            Some(6) => Mark::Letter('V', (0.0, 0.37, 0.53)),
            Some(21 | 20) => Mark::Letter('#', (0.37, 0.37, 0.0)),
            Some(9) => Mark::Letter('S', (0.3, 0.3, 0.3)),
            Some(15) => Mark::Letter('T', (0.0, 0.45, 0.2)),
            Some(18) => Mark::Letter('L', (0.5, 0.0, 0.63)),
            _ => Mark::Letter('K', (0.0, 0.0, 0.7)),
        },
        fix: None,
        label,
    })
}

/// Completion without a server: the program's own names and the 8086 words.
fn local_items(app: &NativeGuiApp, text: &str) -> Vec<Item> {
    let item = |label: &str, detail: &str, mark| Item {
        label: label.into(),
        insert: label.into(),
        snippet: false,
        detail: detail.into(),
        mark,
        fix: None,
    };
    let offset = unsafe { cursor_offset(app) };
    let (_, line, col) = line_at(text, offset);
    let before: String = line.chars().take(col).collect();
    if wants_number(before.trim_end_matches(|c: char| c.is_ascii_alphanumeric())) {
        return Vec::new();
    }
    let mut out: Vec<Item> = Vec::new();
    for s in asm_scan::scan(text) {
        if !out.iter().any(|i| i.label.eq_ignore_ascii_case(&s.name)) {
            out.push(item(&s.name, s.kind.name(), sym_mark(s.kind)));
        }
    }
    out.extend(crate::gui::frm_main::highlighted_words().map(|w| item(w, "", Mark::Letter('K', (0.0, 0.0, 0.7)))));
    out
}

pub fn sym_mark(kind: SymKind) -> Mark {
    match kind {
        SymKind::Segment => Mark::Letter('S', (0.3, 0.3, 0.3)),
        SymKind::Proc => Mark::Letter('P', (0.5, 0.0, 0.63)),
        SymKind::Macro => Mark::Letter('M', (0.63, 0.0, 0.35)),
        SymKind::Label => Mark::Letter('L', (0.5, 0.0, 0.63)),
        SymKind::Data => Mark::Letter('V', (0.0, 0.37, 0.53)),
        SymKind::Const => Mark::Letter('#', (0.37, 0.37, 0.0)),
    }
}

/// Items matching `prefix`, best first.
fn rank(items: &[Item], prefix: &str) -> Vec<Item> {
    let mut scored: Vec<(i32, &Item)> = items
        .iter()
        .filter_map(|i| {
            let s = fuzzy_score(prefix, &i.label)?;
            // Letters spread over the word match too much for short words.
            (prefix.is_empty() || s > 100 || prefix.len() > 2).then_some((s, i))
        })
        .collect();
    // Stable: equal scores keep the server's order, where the program's own names come first.
    scored.sort_by_key(|(s, _)| -*s);
    scored.into_iter().map(|(_, i)| i.clone()).collect()
}

/// `${1:name}` -> `name`, `$1` -> nothing. Also gives where the cursor goes.
fn expand_snippet(s: &str) -> (String, Option<usize>) {
    let mut out = String::new();
    let (mut first, mut end) = (None, None);
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\\' => out.extend(it.next()),
            '$' if it.peek().is_some_and(|c| c.is_ascii_digit() || *c == '{') => {
                let brace = it.next_if_eq(&'{').is_some();
                let mut num = String::new();
                while let Some(d) = it.next_if(|c| c.is_ascii_digit()) {
                    num.push(d);
                }
                let here = out.chars().count();
                match num.as_str() {
                    "0" => end = Some(here),
                    "1" if first.is_none() => first = Some(here),
                    _ => {}
                }
                if brace {
                    it.next_if_eq(&':');
                    for c in it.by_ref().take_while(|c| *c != '}') {
                        out.push(c);
                    }
                }
            }
            c => out.push(c),
        }
    }
    (out, first.or(end))
}

unsafe fn show(app: &mut NativeGuiApp, mut items: Vec<Item>, manual: bool) {
    let text = app.main_win.tabs.active().text();
    let (anchor, prefix, _) = word_before(app, &text);
    let names = asm_scan::scan(&text);
    let letters = |f: fn(&char) -> bool| text.lines().map(|l| l.split(';').next().unwrap_or("").chars().filter(f).count()).sum::<usize>();
    let lower = if prefix.chars().any(|c| c.is_alphabetic()) {
        !prefix.chars().any(char::is_uppercase)
    } else {
        letters(char::is_ascii_lowercase) >= letters(char::is_ascii_uppercase)
    };
    for i in &mut items {
        // 8086 words follow the writer's case; names keep theirs, and so do numbers such as 4Ch.
        let own = names.iter().any(|s| s.name == i.label);
        if lower && !own && !i.snippet && i.insert.starts_with(|c: char| c.is_ascii_alphabetic()) {
            i.insert = i.insert.to_ascii_lowercase();
            i.label = i.label.to_ascii_lowercase();
        }
    }
    let p = &mut app.nav_ext.popup;
    p.items = items;
    p.anchor = anchor;
    p.moved = manual;
    p.lower = lower;
    refilter(app, prefix);
}

/// The quick fixes at the cursor.
pub unsafe fn show_fixes(app: &mut NativeGuiApp, titles: Vec<String>) {
    hide(app);
    let items: Vec<Item> = titles
        .into_iter()
        .enumerate()
        .map(|(n, t)| Item {
            label: crate::i18n::t_dyn(&t).into_owned(),
            insert: String::new(),
            snippet: false,
            detail: String::new(),
            mark: Mark::Letter('!', (0.0, 0.45, 0.2)),
            fix: Some(n),
        })
        .collect();
    let offset = cursor_offset(app);
    let p = &mut app.nav_ext.popup;
    p.shown = items.clone();
    p.items = items;
    p.anchor = offset;
    p.moved = true;
    p.sel = 0;
    place(app);
}

unsafe fn refilter(app: &mut NativeGuiApp, prefix: String) {
    let p = &mut app.nav_ext.popup;
    p.shown = rank(&p.items, &prefix);
    p.sel = 0;
    // A finished word needs no popup, and Enter after it must start a new line.
    let complete = !p.moved && p.shown.iter().any(|i| i.label.eq_ignore_ascii_case(&prefix));
    let nothing = p.shown.is_empty();
    p.prefix = prefix;
    if nothing || complete {
        if p.open {
            p.open = false;
            gtk_widget_hide(p.win);
        }
        if nothing {
            p.items.clear();
        }
        return;
    }
    place(app);
}

unsafe fn place(app: &mut NativeGuiApp) {
    let tv = app.main_win.editor_tv;
    let p = &mut app.nav_ext.popup;
    let it = iter_at(gtk_text_view_get_buffer(tv), p.anchor);
    let mut r = GdkRectangle::default();
    gtk_text_view_get_iter_location(tv, &it, &mut r);
    let (mut x, mut y, mut ox, mut oy) = (0, 0, 0, 0);
    gtk_text_view_buffer_to_window_coords(tv, GTK_TEXT_WINDOW_TEXT, r.x, r.y, &mut x, &mut y);
    let win = gtk_text_view_get_window(tv, GTK_TEXT_WINDOW_TEXT);
    if win.is_null() {
        return;
    }
    gdk_window_get_origin(win, &mut ox, &mut oy);
    let h = (p.shown.len().min(ROWS) as f64 * ROW_H) as c_int + 2;
    let (sw, sh) = screen_work_area();
    let below = oy + y + r.height + 2;
    let top = if below + h > sh { oy + y - h - 2 } else { below };
    gtk_widget_set_size_request(p.canvas, WIDTH, h);
    gtk_window_resize(p.win, WIDTH, h);
    gtk_window_move(p.win, (ox + x - 20).clamp(0, (sw - WIDTH).max(0)), top.max(0));
    p.open = true;
    gtk_widget_show_all(p.win);
    gtk_widget_queue_draw(p.canvas);
}

fn first_shown(p: &Popup) -> usize {
    p.sel.saturating_sub(ROWS - 1)
}

unsafe extern "C" fn draw(_w: *mut GtkWidget, cr: *mut cairo_t, _d: gpointer) -> gboolean {
    with_app(|app| {
        let p = &app.nav_ext.popup;
        let font = crate::platform::mono_font_family();
        let h = p.shown.len().min(ROWS) as f64 * ROW_H + 2.0;
        cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
        cairo_rectangle(cr, 0.0, 0.0, WIDTH as f64, h);
        cairo_fill(cr);
        for (row, i) in p.shown.iter().enumerate().skip(first_shown(p)).take(ROWS) {
            let y = 1.0 + (row - first_shown(p)) as f64 * ROW_H;
            let on = row == p.sel;
            if on {
                cairo_set_source_rgb(cr, 0.0, 0.0, 0.5);
                cairo_rectangle(cr, 1.0, y, WIDTH as f64 - 2.0, ROW_H);
                cairo_fill(cr);
            }
            draw_mark(cr, i.mark, 4.0, y + 3.5);
            cairo_set_font(cr, font, 12.0, true);
            let c = if on { 1.0 } else { 0.0 };
            cairo_set_source_rgb(cr, c, c, c);
            cairo_text(cr, 20.0, y + 13.0, &i.label);
            let x = 20.0 + crate::gui::nav_list::text_width(cr, &i.label).max(90.0) + 12.0;
            cairo_set_font(cr, font, 10.5, false);
            let c = if on { 0.85 } else { 0.4 };
            cairo_set_source_rgb(cr, c, c, c);
            cairo_text(cr, x, y + 13.0, &i.detail);
        }
        cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
        cairo_set_line_width(cr, 1.0);
        cairo_rectangle(cr, 0.5, 0.5, WIDTH as f64 - 1.0, h - 1.0);
        cairo_stroke(cr);
    });
    GFALSE
}

unsafe extern "C" fn on_popup_press(_w: *mut GtkWidget, ev: *mut GdkEventButton, _d: gpointer) -> gboolean {
    with_app_mut(|app| {
        let p = &mut app.nav_ext.popup;
        p.sel = first_shown(p) + ((*ev).y / ROW_H) as usize;
    });
    accept();
    GTRUE
}

/// Keys while the popup is open. The app is not borrowed. True when the key was used.
pub unsafe fn key_press(keyval: u32, state: u32) -> bool {
    let mut used = false;
    let mut take = false;
    with_app_mut(|app| {
        if !app.nav_ext.popup.open {
            return;
        }
        // Modifier keys alone change nothing.
        if (0xFFE1..=0xFFEE).contains(&keyval) || keyval == 0xFE03 {
            return;
        }
        let p = &mut app.nav_ext.popup;
        let last = p.shown.len().saturating_sub(1);
        if state & (CTRL | ALT) != 0 {
            hide(app);
            return;
        }
        let to = match keyval {
            0xFF1B => {
                hide(app);
                used = true;
                return;
            }
            0xFF52 => if p.sel == 0 { last } else { p.sel - 1 },
            0xFF54 => if p.sel == last { 0 } else { p.sel + 1 },
            0xFF55 => p.sel.saturating_sub(ROWS),
            0xFF56 => (p.sel + ROWS).min(last),
            0xFF09 => {
                (used, take) = (true, true);
                return;
            }
            0xFF0D | 0xFF8D => {
                // `mov ah, 4` + Enter is a number the user finished, not a wish for `40h`.
                if p.moved || p.prefix.starts_with(asm_scan::is_ident_start) {
                    (used, take) = (true, true);
                } else {
                    hide(app);
                }
                return;
            }
            0xFF50 | 0xFF51 | 0xFF53 | 0xFF57 => {
                hide(app);
                return;
            }
            _ => return,
        };
        p.sel = to;
        p.moved = true;
        gtk_widget_queue_draw(p.canvas);
        used = true;
    });
    if take {
        accept();
    }
    used
}

/// Puts the selected item in the text. The app is not borrowed.
unsafe fn accept() {
    let mut chosen = None;
    with_app_mut(|app| {
        let p = &app.nav_ext.popup;
        chosen = p.shown.get(p.sel).cloned().map(|i| (i, p.anchor, app.main_win.editor_tv));
        hide(app);
    });
    let Some((item, anchor, tv)) = chosen else { return };
    if let Some(n) = item.fix {
        crate::gui::nav_actions::apply_fix(n);
        return;
    }
    let buf = gtk_text_view_get_buffer(tv);
    let (text, cursor) = if item.snippet { expand_snippet(&item.insert) } else { (item.insert, None) };
    ACCEPTING.with(|a| a.set(true));
    gtk_text_buffer_begin_user_action(buf);
    let (mut s, mut e) = (iter_at(buf, anchor), cursor_iter(tv));
    gtk_text_buffer_delete(buf, &mut s, &mut e);
    gtk_text_buffer_insert(buf, &mut s, cstr(&text).as_ptr(), -1);
    gtk_text_buffer_end_user_action(buf);
    if let Some(c) = cursor {
        let it = iter_at(buf, anchor + c);
        gtk_text_buffer_select_range(buf, &it, &it);
    }
    ACCEPTING.with(|a| a.set(false));
    with_app_mut(|app| {
        app.main_win.tabs.active_mut().recording.relabel_action(EditSource::Completion);
        app.history_win.refresh(&app.main_win.tabs);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_contexts() {
        for yes in ["int ", "  son: INT ", "mov ah, ", "mov ah,", "out ", "in al, "] {
            assert!(wants_number(yes), "{yes:?}");
        }
        for no in ["int", "mov al, ", "mov ", "mov ah", "out 4, ", "print ", ""] {
            assert!(!wants_number(no), "{no:?}");
        }
    }

    #[test]
    fn no_completion_in_comments_and_strings() {
        assert!(in_code("mov al, 'a' "));
        assert!(!in_code("msg db 'mo") && !in_code("nop ; mo") && in_code("db ';' "));
    }

    #[test]
    fn snippets_lose_their_placeholders() {
        assert_eq!(expand_snippet("${1:name} proc\n  $0\nret"), ("name proc\n  \nret".into(), Some(0)));
        assert_eq!(expand_snippet("a\\$1 $2 $0b"), ("a$1  b".into(), Some(5)));
        assert_eq!(expand_snippet("msg db 'x$'"), ("msg db 'x$'".into(), None));
    }

    #[test]
    fn ranking() {
        let items: Vec<Item> = ["COUNT", "ADD", "counter", "CMP", "DEC"]
            .iter()
            .map(|l| parse_item(&serde_json::json!({ "label": l })).unwrap())
            .collect();
        let names = |p: &str| rank(&items, p).into_iter().map(|i| i.label).collect::<Vec<_>>();
        assert_eq!(names("cou"), ["COUNT", "counter"]);
        assert_eq!(names("d"), ["DEC", "ADD"]);
        assert_eq!(names("").len(), 5);
    }
}

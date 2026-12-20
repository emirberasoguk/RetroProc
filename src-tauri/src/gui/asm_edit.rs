//! Writing 8086 code: formatter, snippets with places to fill in, parameter help, include files.

use crate::assembler::emu8086_inc::EMU8086_INC_SOURCE;
use crate::assembler::lexer::strip_comments;
use crate::gui::asm_gtk::*;
use crate::gui::frm_main::{load_active_tab_into_view, lsp_notify_open, read_asm_file};
use crate::gui::gtk_ffi::*;
use crate::gui::win95_theme::Win95Window;
use crate::gui::{ext, with_app, with_app_mut, NativeGuiApp};
use crate::i18n::{t, tf};
use crate::knowledge::Locale;
use crate::snippets::{expand, Snippet, SNIPPETS};
use crate::{assist, format, snippets};
use libc::{c_int, c_void};
use std::cell::{Cell, RefCell};

const KEY_TAB: u32 = 0xFF09;
const KEY_ESCAPE: u32 = 0xFF1B;
/// Shift, Ctrl, Alt.
const MODIFIERS: u32 = 1 | 4 | 8;

// ---- Formatter ----

pub unsafe fn format_document() {
    with_app_mut(|app| {
        let src = get_text_view_text(app.main_win.editor_tv);
        let done = format::format(&src, app.main_win.settings.tab_size.clamp(1, 16) as usize);
        if done == src {
            set_label_text(app.main_win.status_lbl, &t("The code is already formatted."));
            return;
        }
        let buf = gtk_text_view_get_buffer(app.main_win.editor_tv);
        let cursor = moved_cursor(&src, &done, gtk_text_iter_get_offset(&cursor_iter(buf)).max(0) as usize);
        app.main_win.tabs.active_mut().apply_text_replace(&done, cursor, false);
        load_active_tab_into_view(app);
        lsp_notify_open(app);
        ext::text_changed(app);
        set_label_text(app.main_win.status_lbl, &t("Code formatted (one Undo takes it back)."));
    });
}

/// The same place in the formatted text: same line, behind as many visible characters.
fn moved_cursor(old: &str, new: &str, cursor: usize) -> usize {
    let before: String = old.chars().take(cursor).collect();
    let line = before.matches('\n').count();
    let visible = before.rsplit('\n').next().unwrap_or("").chars().filter(|c| !c.is_whitespace()).count();
    let start: usize = new.split('\n').take(line).map(|l| l.chars().count() + 1).sum();
    let text = new.split('\n').nth(line).unwrap_or("");
    let mut seen = 0;
    let column = text
        .chars()
        .take_while(|c| {
            let go_on = seen < visible;
            seen += !c.is_whitespace() as usize;
            go_on
        })
        .count();
    start + column
}

// ---- Snippets ----

#[derive(Default)]
struct Stops {
    buf: *mut GtkTextBuffer,
    marks: Vec<(*mut c_void, *mut c_void)>,
    at: usize,
}

impl Stops {
    unsafe fn clear(&mut self) {
        for (a, b) in self.marks.drain(..) {
            gtk_text_buffer_delete_mark(self.buf, a);
            gtk_text_buffer_delete_mark(self.buf, b);
        }
        self.at = 0;
    }
}

thread_local! {
    static STOPS: RefCell<Stops> = RefCell::new(Stops { buf: std::ptr::null_mut(), marks: Vec::new(), at: 0 });
}

/// Replaces `from..to` (characters) by the snippet and selects the first place to fill in.
unsafe fn insert_at(buf: *mut GtkTextBuffer, from: c_int, to: c_int, s: &Snippet) {
    let (mut text, stops) = expand(s.body);
    let (mut a, mut b) = (GtkTextIter::default(), GtkTextIter::default());
    gtk_text_buffer_get_iter_at_offset(buf, &mut b, to);
    gtk_text_buffer_get_end_iter(buf, &mut a);
    // The line break behind the replaced text ends the last line.
    if gtk_text_iter_get_offset(&b) < gtk_text_iter_get_offset(&a) && text.ends_with('\n') {
        text.pop();
    }
    gtk_text_buffer_begin_user_action(buf);
    gtk_text_buffer_get_iter_at_offset(buf, &mut a, from);
    gtk_text_buffer_get_iter_at_offset(buf, &mut b, to);
    gtk_text_buffer_delete(buf, &mut a, &mut b);
    gtk_text_buffer_get_iter_at_offset(buf, &mut a, from);
    gtk_text_buffer_insert(buf, &mut a, cstr(&text).as_ptr(), -1);
    gtk_text_buffer_end_user_action(buf);

    let chars = |byte: usize| text[..byte.min(text.len())].chars().count() as c_int;
    STOPS.with(|st| {
        let mut st = st.borrow_mut();
        st.clear();
        st.buf = buf;
        for (start, end) in stops {
            gtk_text_buffer_get_iter_at_offset(buf, &mut a, from + chars(start));
            gtk_text_buffer_get_iter_at_offset(buf, &mut b, from + chars(end));
            let ma = gtk_text_buffer_create_mark(buf, std::ptr::null(), &a, GTRUE);
            let mb = gtk_text_buffer_create_mark(buf, std::ptr::null(), &b, GFALSE);
            st.marks.push((ma, mb));
        }
    });
    next_stop();
}

/// Selects the next place of the last snippet. False when there is none, or the cursor has left.
unsafe fn next_stop() -> bool {
    let mut range = None;
    STOPS.with(|st| {
        let mut st = st.borrow_mut();
        let Some(&(a, b)) = st.marks.get(st.at) else { return };
        let iter = |m| {
            let mut it = GtkTextIter::default();
            gtk_text_buffer_get_iter_at_mark(st.buf, &mut it, m);
            it
        };
        if st.at > 0 {
            let lines = st.marks.iter().flat_map(|&(a, b)| [a, b]).map(|m| gtk_text_iter_get_line(&iter(m)));
            let (lo, hi) = lines.fold((c_int::MAX, 0), |(lo, hi), l| (lo.min(l), hi.max(l)));
            if !(lo..=hi).contains(&gtk_text_iter_get_line(&cursor_iter(st.buf))) {
                st.clear();
                return;
            }
        }
        range = Some((st.buf, iter(a), iter(b)));
        st.at += 1;
        if st.at == st.marks.len() {
            st.clear();
        }
    });
    // Outside the borrow: the selection signal runs editor code.
    let Some((buf, a, b)) = range else { return false };
    gtk_text_buffer_select_range(buf, &b, &a);
    true
}

/// Tab behind a snippet word that is alone on its line.
unsafe fn expand_word() -> bool {
    let mut editor = std::ptr::null_mut();
    with_app(|a| {
        if ext::enabled(a, "asm.snippets") {
            editor = a.main_win.editor_tv;
        }
    });
    if editor.is_null() {
        return false;
    }
    let buf = gtk_text_view_get_buffer(editor);
    let (mut a, mut b) = (GtkTextIter::default(), GtkTextIter::default());
    if gtk_text_buffer_get_selection_bounds(buf, &mut a, &mut b) == GTRUE {
        return false;
    }
    let it = cursor_iter(buf);
    let line = gtk_text_iter_get_line(&it);
    let text = get_text_view_text(editor);
    let line_text = text.split('\n').nth(line as usize).unwrap_or("");
    gtk_text_buffer_get_iter_at_line(buf, &mut a, line);
    let start = gtk_text_iter_get_offset(&a);
    let column = (gtk_text_iter_get_offset(&it) - start) as usize;
    let word = line_text.trim();
    let word_end = line_text.trim_end().chars().count();
    let Some(s) = SNIPPETS.iter().find(|s| s.prefix.eq_ignore_ascii_case(word)).filter(|_| column == word_end) else {
        return false;
    };
    insert_at(buf, start, start + line_text.trim_end_matches('\r').chars().count() as c_int, s);
    true
}

pub struct SnippetWindow {
    pub win: Win95Window,
    tv: *mut GtkWidget,
}

impl SnippetWindow {
    pub unsafe fn new(on_state_change: Option<fn()>) -> Self {
        let win = Win95Window::new("asm_snippets", "Insert Snippet", 460, 420, false, on_state_change);
        let (sw, tv, store) = new_table(
            &[G_TYPE_STRING, G_TYPE_STRING, G_TYPE_INT],
            &[
                Column { title: "Type this", source: 0, sort: 0, width: 90, mono: true },
                Column { title: "Inserts", source: 1, sort: 1, width: 330, mono: false },
            ],
        );
        for (i, s) in SNIPPETS.iter().enumerate() {
            gtk_list_store_insert_with_values(
                store,
                std::ptr::null_mut(),
                -1,
                0 as c_int,
                cstr(s.prefix).as_ptr(),
                1 as c_int,
                cstr(&t(s.title)).as_ptr(),
                2 as c_int,
                i as c_int,
                -1 as c_int,
            );
        }
        connect_signal(
            tv,
            "row-activated",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer, gpointer, gpointer), GCallback>(
                on_snippet_activated,
            ),
            std::ptr::null_mut(),
        );
        let tip = new_label("In the editor: type the word on an empty line and press Tab.");
        gtk_label_set_xalign(tip, 0.0);
        gtk_box_pack_start(win.content_box, tip, GFALSE, GFALSE, 4);
        gtk_box_pack_start(win.content_box, sw, GTRUE, GTRUE, 2);
        let row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        let b = new_button("Insert");
        on_signal(b, "clicked", on_snippet_insert);
        gtk_box_pack_start(row, b, GFALSE, GFALSE, 2);
        gtk_box_pack_start(win.content_box, row, GFALSE, GFALSE, 2);
        Self { win, tv }
    }
}

pub unsafe fn open_snippets() {
    with_app(|a| {
        if let Some(w) = &a.asm_ext.snippets {
            w.win.present();
            select_row(w.tv, 0);
            gtk_widget_grab_focus(w.tv);
            a.refresh_taskbar();
        }
    });
}

unsafe extern "C" fn on_snippet_activated(_tv: *mut GtkWidget, _p: gpointer, _c: gpointer, data: gpointer) {
    on_snippet_insert(std::ptr::null_mut(), data);
}

unsafe extern "C" fn on_snippet_insert(_w: *mut GtkWidget, _data: gpointer) {
    let mut chosen = None;
    with_app(|a| {
        if let Some(w) = &a.asm_ext.snippets {
            if let Some(i) = selected_int(w.tv, 2) {
                w.win.hide();
                chosen = Some((i as usize, a.main_win.editor_tv));
            }
        }
        a.refresh_taskbar();
    });
    let Some((i, editor)) = chosen else { return };
    insert_from_window(&SNIPPETS[i], editor);
    gtk_widget_grab_focus(editor);
}

/// A whole program goes into a new tab unless the current one is empty; a piece goes to the
/// cursor line if that is empty, otherwise below it.
unsafe fn insert_from_window(s: &Snippet, editor: *mut GtkWidget) {
    if s.program && !get_text_view_text(editor).trim().is_empty() {
        with_app_mut(|app| {
            app.current_file = None;
            app.main_win.tabs.new_tab(&format!("{}.asm", s.prefix), None, "");
            load_active_tab_into_view(app);
            lsp_notify_open(app);
        });
    }
    let buf = gtk_text_view_get_buffer(editor);
    let line = gtk_text_iter_get_line(&cursor_iter(buf));
    let text = get_text_view_text(editor);
    let lines: Vec<&str> = text.split('\n').collect();
    let current = lines.get(line as usize).copied().unwrap_or("");
    let mut a = GtkTextIter::default();
    gtk_text_buffer_get_iter_at_line(buf, &mut a, line);
    let start = gtk_text_iter_get_offset(&a);
    let len = current.chars().count() as c_int;
    if current.trim().is_empty() {
        return insert_at(buf, start, start + len, s);
    }
    gtk_text_buffer_begin_user_action(buf);
    gtk_text_buffer_get_iter_at_offset(buf, &mut a, start + len);
    gtk_text_buffer_insert(buf, &mut a, c"\n".as_ptr(), -1);
    insert_at(buf, start + len + 1, start + len + 1, s);
    gtk_text_buffer_end_user_action(buf);
}

// ---- Parameter help ----

#[derive(Clone, Copy)]
struct Popup {
    popover: *mut GtkWidget,
    label: *mut GtkWidget,
    /// Line it belongs to; leaving the line closes it.
    line: Option<c_int>,
}

thread_local! {
    static POPUP: Cell<Option<Popup>> = const { Cell::new(None) };
}

pub unsafe fn init(app: &NativeGuiApp) {
    let popover = gtk_popover_new(app.main_win.editor_tv);
    gtk_popover_set_modal(popover, GFALSE);
    gtk_popover_set_position(popover, 2); // GTK_POS_TOP
    let label = new_label("");
    gtk_label_set_xalign(label, 0.0);
    gtk_widget_set_margin_start(label, 6);
    gtk_widget_set_margin_end(label, 6);
    gtk_container_add(popover, label);
    gtk_widget_show(label);
    POPUP.with(|p| p.set(Some(Popup { popover, label, line: None })));
}

unsafe fn hide_signature() -> bool {
    let Some(p) = POPUP.with(|p| p.get()).filter(|p| p.line.is_some()) else { return false };
    POPUP.with(|c| c.set(Some(Popup { line: None, ..p })));
    gtk_popover_popdown(p.popover);
    true
}

pub unsafe fn show_signature() {
    with_app(|app| {
        if !update_signature(app, true) {
            set_label_text(
                app.main_win.status_lbl,
                &t("Parameter help: put the cursor behind an instruction or macro name."),
            );
        }
    });
}

/// Follows the cursor while the popup is open, or opens it while typing if that is turned on.
pub unsafe fn refresh_signature(app: &NativeGuiApp) {
    let open = POPUP.with(|p| p.get()).and_then(|p| p.line);
    if open.is_some() || ext::enabled(app, "asm.signature_auto") {
        update_signature(app, open.is_none());
    }
}

unsafe fn update_signature(app: &NativeGuiApp, opening: bool) -> bool {
    let Some(p) = POPUP.with(|p| p.get()) else { return false };
    let editor = app.main_win.editor_tv;
    let it = cursor_iter(gtk_text_view_get_buffer(editor));
    let line = gtk_text_iter_get_line(&it);
    let src = get_text_view_text(editor);
    let offset = gtk_text_iter_get_offset(&it).max(0) as usize;
    let end = src.char_indices().nth(offset).map_or(src.len(), |(i, _)| i);
    let before = src[..end].rsplit('\n').next().unwrap_or("");
    let help =
        if opening || p.line == Some(line) { assist::signature_at(&src, before, Locale::current()) } else { None };
    let Some(help) = help else {
        hide_signature();
        return false;
    };
    gtk_label_set_markup(p.label, cstr(&signature_markup(&help)).as_ptr());
    gtk_popover_set_pointing_to(p.popover, &cursor_rect(editor));
    gtk_popover_popup(p.popover);
    POPUP.with(|c| c.set(Some(Popup { line: Some(line), ..p })));
    true
}

/// The form in use with the current operand in bold, how many others there are, and the doc.
fn signature_markup(h: &assist::SignatureHelp) -> String {
    let form = &h.forms[h.active_form];
    let mut s = String::from("<tt>");
    match h.params(h.active_form).get(h.active_param) {
        Some(&(a, b)) => s.push_str(&format!(
            "{}<b><u>{}</u></b>{}",
            escape_markup(&form[..a]),
            escape_markup(&form[a..b]),
            escape_markup(&form[b..])
        )),
        None => s.push_str(&escape_markup(form)),
    }
    s.push_str("</tt>");
    if h.forms.len() > 1 {
        let others: Vec<&str> = h
            .forms
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != h.active_form)
            .map(|(_, f)| f.split_once(' ').map_or("", |(_, p)| p))
            .filter(|f| !f.is_empty())
            .collect();
        s.push_str(&format!("\n<small>{}</small>", escape_markup(&tf("also: {}", &[&others.join("  |  ")]))));
    }
    if !h.doc.is_empty() {
        s.push_str(&format!("\n{}", escape_markup(&h.doc.replace('`', ""))));
    }
    s
}

// ---- Include files ----

/// Name in `include 'name'`.
fn include_name(line: &str) -> Option<String> {
    let code = strip_comments(line).trim();
    let rest = code.get(..7).filter(|w| w.eq_ignore_ascii_case("include")).map(|_| &code[7..])?;
    let name = rest.trim().trim_matches(['\'', '"']).trim();
    (rest.starts_with([' ', '\t', '\'', '"']) && !name.is_empty()).then(|| name.to_string())
}

/// Opens the file of the include line at the cursor, or else of the first one.
pub unsafe fn open_include() {
    let mut problem = None;
    with_app_mut(|app| {
        let parent = app.main_win.win.window;
        let src = get_text_view_text(app.main_win.editor_tv);
        let line = gtk_text_iter_get_line(&cursor_iter(gtk_text_view_get_buffer(app.main_win.editor_tv))) as usize;
        let Some(name) = src.lines().nth(line).and_then(include_name).or_else(|| src.lines().find_map(include_name))
        else {
            problem = Some((parent, t("The program has no include line.").into_owned()));
            return;
        };
        let path = app
            .main_win
            .tabs
            .active()
            .path
            .as_ref()
            .and_then(|p| std::path::Path::new(p).parent())
            .map(|d| d.join(&name));
        match path.filter(|p| p.is_file()) {
            Some(p) => {
                let p = p.to_string_lossy().into_owned();
                match read_asm_file(&p) {
                    Ok(text) => {
                        app.main_win.tabs.open_or_focus(&p, &name, &text);
                    }
                    Err(e) => {
                        problem = Some((parent, e));
                        return;
                    }
                }
            }
            None if name.eq_ignore_ascii_case("emu8086.inc") => {
                let tabs = &mut app.main_win.tabs;
                // Built into the assembler: shown as a copy, at most once.
                match tabs.tabs.iter().position(|t| t.path.is_none() && t.title == "emu8086.inc") {
                    Some(i) => tabs.active_idx = i,
                    None => {
                        tabs.new_tab("emu8086.inc", None, EMU8086_INC_SOURCE.trim_start());
                    }
                }
                app.current_file = None;
            }
            None => {
                problem = Some((parent, tf("{} was not found next to the program.", &[&name])));
                return;
            }
        }
        load_active_tab_into_view(app);
        lsp_notify_open(app);
    });
    if let Some((parent, text)) = problem {
        crate::gui::win95_dialogs::show_info_dialog(parent, "Open Include File", &text);
    }
}

// ---- Keys ----

pub unsafe fn key_press(ev: *mut GdkEventKey) -> bool {
    let (key, plain) = ((*ev).keyval, (*ev).state & MODIFIERS == 0);
    match key {
        KEY_ESCAPE if plain => {
            STOPS.with(|s| s.borrow_mut().clear());
            hide_signature()
        }
        KEY_TAB if plain => next_stop() || expand_word(),
        _ => false,
    }
}

/// Another text is in the editor: places and popups of the old one are gone.
pub unsafe fn forget_position() {
    STOPS.with(|s| {
        if let Ok(mut s) = s.try_borrow_mut() {
            s.clear();
        }
    });
    hide_signature();
}

/// For the test run of the window.
pub unsafe fn insert_by_word(word: &str, editor: *mut GtkWidget) {
    if let Some(s) = snippets::SNIPPETS.iter().find(|s| s.prefix == word) {
        insert_from_window(s, editor);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_stays_behind_the_same_text() {
        let old = "org 100h\nmov ax,5;ğ x\nret";
        let new = format::format(old, 4);
        let at = |needle: &str, text: &str| text[..text.find(needle).unwrap()].chars().count();
        for needle in ["ax,", ",5", "5", "ğ", "x\n"] {
            let moved = moved_cursor(old, &new, at(needle, old));
            let rest: String = new.chars().skip(moved).filter(|c| !c.is_whitespace()).collect();
            assert!(rest.starts_with(needle.trim()), "{needle}: {rest}");
        }
        assert_eq!(moved_cursor(old, &new, old.chars().count()), new.chars().count());
    }

    #[test]
    fn include_lines() {
        assert_eq!(include_name("include 'emu8086.inc' ; x").as_deref(), Some("emu8086.inc"));
        assert_eq!(include_name(" INCLUDE \"a b.inc\"").as_deref(), Some("a b.inc"));
        assert_eq!(include_name("include lib.asm").as_deref(), Some("lib.asm"));
        for no in ["included 'x'", "include", "mov ax, 1", "; include 'x'", "ünclude 'x'"] {
            assert_eq!(include_name(no), None, "{no}");
        }
    }

    #[test]
    fn signature_text_is_valid_markup() {
        let h = assist::signature_at("", "mov ds, ", Locale::En).unwrap();
        let m = signature_markup(&h);
        assert!(m.contains("<tt>MOV sreg, <b><u>reg16</u></b></tt>"), "{m}");
        assert!(!m.contains('`'));
    }
}

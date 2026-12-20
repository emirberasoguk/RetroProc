//! GTK functions and text buffer helpers used only by the `nav_*` modules.

use crate::gui::gtk_ffi::*;
use crate::gui::NativeGuiApp;
use libc::{c_char, c_double, c_int, c_uint, c_void};

pub const GTK_WINDOW_POPUP: c_int = 1;
pub const GTK_TEXT_WINDOW_WIDGET: c_int = 1;
pub const GTK_TEXT_WINDOW_TEXT: c_int = 2;
pub const CTRL: c_uint = 1 << 2;
pub const ALT: c_uint = 1 << 3;
pub const SHIFT: c_uint = 1;

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct GdkRectangle {
    pub x: c_int,
    pub y: c_int,
    pub width: c_int,
    pub height: c_int,
}

#[link(name = "gtk-3")]
extern "C" {
    pub fn gtk_text_view_get_iter_location(tv: *mut GtkWidget, iter: *const GtkTextIter, rect: *mut GdkRectangle);
    pub fn gtk_text_view_get_visible_rect(tv: *mut GtkWidget, rect: *mut GdkRectangle);
    pub fn gtk_text_view_get_line_at_y(tv: *mut GtkWidget, iter: *mut GtkTextIter, y: c_int, top: *mut c_int);
    pub fn gtk_text_view_get_line_yrange(tv: *mut GtkWidget, iter: *const GtkTextIter, y: *mut c_int, h: *mut c_int);
    pub fn gtk_text_view_buffer_to_window_coords(tv: *mut GtkWidget, win: c_int, bx: c_int, by: c_int, x: *mut c_int, y: *mut c_int);
    pub fn gtk_text_view_window_to_buffer_coords(tv: *mut GtkWidget, win: c_int, x: c_int, y: c_int, bx: *mut c_int, by: *mut c_int);
    pub fn gtk_text_view_get_iter_at_location(tv: *mut GtkWidget, iter: *mut GtkTextIter, x: c_int, y: c_int) -> gboolean;
    pub fn gtk_text_view_get_window(tv: *mut GtkWidget, win: c_int) -> *mut GdkWindow;
    pub fn gtk_text_iter_forward_line(iter: *mut GtkTextIter) -> gboolean;
    pub fn gtk_text_buffer_get_char_count(buf: *mut GtkTextBuffer) -> c_int;
    pub fn gtk_text_buffer_get_tag_table(buf: *mut GtkTextBuffer) -> *mut c_void;
    pub fn gtk_text_tag_table_lookup(table: *mut c_void, name: *const c_char) -> *mut GtkTextTag;
    pub fn gtk_text_tag_table_foreach(table: *mut c_void, f: unsafe extern "C" fn(*mut GtkTextTag, gpointer), data: gpointer);
    pub fn gtk_text_buffer_remove_tag(buf: *mut GtkTextBuffer, tag: *mut GtkTextTag, s: *const GtkTextIter, e: *const GtkTextIter);
    pub fn gtk_widget_set_has_tooltip(w: *mut GtkWidget, on: gboolean);
    pub fn gtk_widget_trigger_tooltip_query(w: *mut GtkWidget);
    pub fn gtk_tooltip_set_markup(tip: *mut c_void, markup: *const c_char);
    pub fn gtk_widget_translate_coordinates(a: *mut GtkWidget, b: *mut GtkWidget, x: c_int, y: c_int, bx: *mut c_int, by: *mut c_int) -> gboolean;
    pub fn gtk_widget_has_focus(w: *mut GtkWidget) -> gboolean;
    pub fn gtk_window_set_transient_for(w: *mut GtkWidget, parent: *mut GtkWidget);
    pub fn gtk_scrolled_window_get_hadjustment(sw: *mut GtkWidget) -> *mut c_void;
    pub fn gtk_widget_set_visible(w: *mut GtkWidget, visible: gboolean);
    pub fn gtk_widget_set_no_show_all(w: *mut GtkWidget, on: gboolean);
}

#[link(name = "gdk-3")]
extern "C" {
    pub fn gdk_window_get_origin(w: *mut GdkWindow, x: *mut c_int, y: *mut c_int) -> c_int;
}

#[link(name = "cairo")]
extern "C" {
    pub fn cairo_clip_extents(cr: *mut cairo_t, x1: *mut c_double, y1: *mut c_double, x2: *mut c_double, y2: *mut c_double);
    pub fn cairo_close_path(cr: *mut cairo_t);
}

pub type Draw = unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean;
pub type Press = unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventButton, gpointer) -> gboolean;
pub type KeyPress = unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventKey, gpointer) -> gboolean;
pub type Tooltip = unsafe extern "C" fn(*mut GtkWidget, c_int, c_int, gboolean, *mut c_void, gpointer) -> gboolean;
pub type Click = unsafe extern "C" fn(*mut GtkWidget, gpointer);

pub unsafe fn on_click(w: *mut GtkWidget, signal: &str, f: Click, data: gpointer) {
    connect_signal(w, signal, std::mem::transmute::<Click, GCallback>(f), data);
}

pub unsafe fn on_press(w: *mut GtkWidget, f: Press, data: gpointer) {
    gtk_widget_add_events(w, GDK_BUTTON_PRESS_MASK);
    connect_signal(w, "button-press-event", std::mem::transmute::<Press, GCallback>(f), data);
}

pub unsafe fn on_key(w: *mut GtkWidget, f: KeyPress, data: gpointer) {
    gtk_widget_add_events(w, GDK_KEY_PRESS_MASK);
    connect_signal(w, "key-press-event", std::mem::transmute::<KeyPress, GCallback>(f), data);
}

pub unsafe fn on_draw(w: *mut GtkWidget, f: Draw, data: gpointer) {
    connect_signal(w, "draw", std::mem::transmute::<Draw, GCallback>(f), data);
}

pub unsafe fn on_tooltip(w: *mut GtkWidget, f: Tooltip, data: gpointer) {
    gtk_widget_set_has_tooltip(w, GTRUE);
    connect_signal(w, "query-tooltip", std::mem::transmute::<Tooltip, GCallback>(f), data);
}

/// Every text view signal below must run with the app not borrowed, so the text view is fetched
/// first and used after the borrow ended.
pub fn editor_tv() -> *mut GtkWidget {
    let mut tv = std::ptr::null_mut();
    crate::gui::with_app(|app| tv = app.main_win.editor_tv);
    tv
}

pub unsafe fn cursor_iter(tv: *mut GtkWidget) -> GtkTextIter {
    let buf = gtk_text_view_get_buffer(tv);
    let mut it = GtkTextIter::default();
    gtk_text_buffer_get_iter_at_mark(buf, &mut it, gtk_text_buffer_get_insert(buf));
    it
}

pub unsafe fn cursor_offset(app: &NativeGuiApp) -> usize {
    gtk_text_iter_get_offset(&cursor_iter(app.main_win.editor_tv)).max(0) as usize
}

pub unsafe fn cursor_line(app: &NativeGuiApp) -> usize {
    gtk_text_iter_get_line(&cursor_iter(app.main_win.editor_tv)).max(0) as usize
}

/// Selected characters as (start, end).
pub unsafe fn selection(app: &NativeGuiApp) -> Option<(usize, usize)> {
    let (mut a, mut b) = (GtkTextIter::default(), GtkTextIter::default());
    let buf = gtk_text_view_get_buffer(app.main_win.editor_tv);
    (gtk_text_buffer_get_selection_bounds(buf, &mut a, &mut b) != 0)
        .then(|| (gtk_text_iter_get_offset(&a).max(0) as usize, gtk_text_iter_get_offset(&b).max(0) as usize))
}

/// The whole text. Hidden (folded) text belongs to it; `get_text_view_text` leaves that out.
pub unsafe fn full_text(buf: *mut GtkTextBuffer) -> String {
    let (mut s, mut e) = (GtkTextIter::default(), GtkTextIter::default());
    gtk_text_buffer_get_start_iter(buf, &mut s);
    gtk_text_buffer_get_end_iter(buf, &mut e);
    let p = gtk_text_buffer_get_text(buf, &s, &e, GTRUE);
    if p.is_null() {
        return String::new();
    }
    let text = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
    g_free(p as gpointer);
    text
}

pub unsafe fn iter_at(buf: *mut GtkTextBuffer, offset: usize) -> GtkTextIter {
    let mut it = GtkTextIter::default();
    gtk_text_buffer_get_iter_at_offset(buf, &mut it, offset as c_int);
    it
}

pub unsafe fn iter_at_line(buf: *mut GtkTextBuffer, line: usize) -> GtkTextIter {
    let mut it = GtkTextIter::default();
    gtk_text_buffer_get_iter_at_line(buf, &mut it, line as c_int);
    it
}

/// (0-based line, text of the line, column) of a character offset.
pub fn line_at(text: &str, offset: usize) -> (usize, &str, usize) {
    let mut left = offset;
    let mut last = (0, "", 0);
    for (n, l) in text.split('\n').enumerate() {
        let len = l.chars().count();
        if left <= len {
            return (n, l, left);
        }
        left -= len + 1;
        last = (n, l, len);
    }
    last
}

/// Character offset of a 0-based line and column, kept inside the line.
pub fn offset_of(text: &str, line: usize, col: usize) -> usize {
    let mut off = 0;
    for (n, l) in text.split('\n').enumerate() {
        let len = l.chars().count();
        if n == line {
            return off + col.min(len);
        }
        off += len + 1;
    }
    off.saturating_sub(1)
}

/// Start and end columns of the word at `col`.
pub fn word_at(line: &str, col: usize) -> Option<(usize, usize)> {
    let c: Vec<char> = line.chars().collect();
    let is = |i: usize| c.get(i).is_some_and(|c| crate::asm_scan::is_ident(*c));
    let mut s = col.min(c.len());
    let mut e = s;
    while s > 0 && is(s - 1) {
        s -= 1;
    }
    while is(e) {
        e += 1;
    }
    (s < e).then_some((s, e))
}

pub fn slice(line: &str, range: (usize, usize)) -> String {
    line.chars().skip(range.0).take(range.1 - range.0).collect()
}

/// Text for Pango markup.
pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Simple markdown (`**bold**`, `` `code` ``, `*(note)*`) as Pango markup.
pub fn md_to_markup(md: &str) -> String {
    let mut out = String::new();
    let (mut bold, mut code) = (false, false);
    let mut it = md.trim().replace("*(", "(").replace(")*", ")").chars().collect::<Vec<_>>().into_iter().peekable();
    while let Some(c) = it.next() {
        match c {
            '*' if it.peek() == Some(&'*') => {
                it.next();
                bold = !bold;
                out.push_str(if bold { "<b>" } else { "</b>" });
            }
            '`' => {
                code = !code;
                out.push_str(if code { "<tt>" } else { "</tt>" });
            }
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
    if code {
        out.push_str("</tt>");
    }
    if bold {
        out.push_str("</b>");
    }
    out.replace("\n\n", "\n").replace("\n- ", "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_and_lines() {
        let t = "ab\nşü\n";
        assert_eq!(line_at(t, 4), (1, "şü", 1));
        assert_eq!(line_at(t, 6), (2, "", 0));
        assert_eq!(line_at(t, 99), (2, "", 0));
        assert_eq!(offset_of(t, 1, 1), 4);
        assert_eq!(offset_of(t, 1, 50), 5);
        assert_eq!(offset_of(t, 9, 0), 6);
    }

    #[test]
    fn words() {
        assert_eq!(word_at("mov ax, son", 9), Some((8, 11)));
        assert_eq!(word_at("mov ax, son", 3), Some((0, 3)));
        assert_eq!(word_at("a  b", 2), None);
        assert_eq!(slice("şmov", (1, 4)), "mov");
    }

    #[test]
    fn markup_is_escaped_and_balanced() {
        assert_eq!(md_to_markup("**`AX`** *(R)*\n\na < b & `c"), "<b><tt>AX</tt></b> (R)\na &lt; b &amp; <tt>c</tt>");
    }
}

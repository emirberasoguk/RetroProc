//! GTK functions only the 8086 help and assembly views need, with thin wrappers.

use crate::gui::gtk_ffi::*;
use libc::{c_char, c_int, c_uint, c_void};

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct GdkRectangle {
    pub x: c_int,
    pub y: c_int,
    pub width: c_int,
    pub height: c_int,
}

#[repr(C)]
pub struct GdkRGBA {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
    pub alpha: f64,
}

pub const G_TYPE_INT: usize = 6 << 2;
pub const G_TYPE_STRING: usize = 16 << 2;
const G_CONNECT_AFTER: c_int = 1;
const GTK_TEXT_WINDOW_WIDGET: c_int = 1;

extern "C" {
    pub fn gtk_widget_set_no_show_all(w: *mut GtkWidget, v: gboolean);
    pub fn gtk_widget_set_visible(w: *mut GtkWidget, v: gboolean);
    pub fn gtk_scrollable_get_vadjustment(w: *mut GtkWidget) -> *mut c_void;

    fn gtk_text_view_get_visible_rect(tv: *mut GtkWidget, r: *mut GdkRectangle);
    fn gtk_text_view_get_line_at_y(tv: *mut GtkWidget, it: *mut GtkTextIter, y: c_int, top: *mut c_int);
    fn gtk_text_view_get_line_yrange(tv: *mut GtkWidget, it: *const GtkTextIter, y: *mut c_int, h: *mut c_int);
    fn gtk_text_view_get_iter_location(tv: *mut GtkWidget, it: *const GtkTextIter, r: *mut GdkRectangle);
    fn gtk_text_view_buffer_to_window_coords(
        tv: *mut GtkWidget,
        win: c_int,
        bx: c_int,
        by: c_int,
        wx: *mut c_int,
        wy: *mut c_int,
    );
    fn gtk_text_iter_forward_line(it: *mut GtkTextIter) -> gboolean;
    fn gtk_text_iter_ends_line(it: *const GtkTextIter) -> gboolean;
    fn gtk_text_buffer_place_cursor(buf: *mut GtkTextBuffer, it: *const GtkTextIter);
    pub fn gtk_text_buffer_create_mark(
        buf: *mut GtkTextBuffer,
        name: *const c_char,
        it: *const GtkTextIter,
        left_gravity: gboolean,
    ) -> *mut c_void;
    pub fn gtk_text_buffer_delete_mark(buf: *mut GtkTextBuffer, mark: *mut c_void);

    pub fn gtk_list_store_newv(n: c_int, types: *mut usize) -> *mut c_void;
    pub fn gtk_list_store_clear(store: *mut c_void);
    pub fn gtk_list_store_insert_with_values(store: *mut c_void, it: *mut GtkTreeIter, pos: c_int, ...);
    fn gtk_tree_view_new_with_model(model: *mut c_void) -> *mut GtkWidget;
    pub fn gtk_tree_view_set_model(tv: *mut GtkWidget, model: *mut c_void);
    fn gtk_tree_view_column_new_with_attributes(title: *const c_char, cell: *mut c_void, ...) -> *mut c_void;
    fn gtk_tree_view_column_set_sort_column_id(col: *mut c_void, id: c_int);
    fn gtk_tree_view_column_set_resizable(col: *mut c_void, v: gboolean);
    fn gtk_tree_view_column_set_sizing(col: *mut c_void, v: c_int);
    fn gtk_tree_view_column_set_fixed_width(col: *mut c_void, v: c_int);
    fn gtk_tree_view_append_column(tv: *mut GtkWidget, col: *mut c_void) -> c_int;
    fn gtk_tree_view_set_fixed_height_mode(tv: *mut GtkWidget, v: gboolean);
    pub fn gtk_tree_view_set_search_column(tv: *mut GtkWidget, col: c_int);
    fn gtk_cell_renderer_text_new() -> *mut c_void;
    fn g_object_set(obj: *mut c_void, name: *const c_char, ...);
    pub fn g_object_unref(obj: *mut c_void);
    pub fn gtk_tree_view_get_selection(tv: *mut GtkWidget) -> *mut c_void;
    fn gtk_tree_selection_get_selected(sel: *mut c_void, model: *mut *mut c_void, it: *mut GtkTreeIter) -> gboolean;
    fn gtk_tree_model_get(model: *mut c_void, it: *mut GtkTreeIter, ...);
    fn gtk_tree_path_new_from_indices(first: c_int, ...) -> *mut c_void;
    fn gtk_tree_path_free(p: *mut c_void);
    fn gtk_tree_view_set_cursor(tv: *mut GtkWidget, path: *mut c_void, col: *mut c_void, edit: gboolean);
    fn gtk_tree_view_scroll_to_cell(
        tv: *mut GtkWidget,
        path: *mut c_void,
        col: *mut c_void,
        align: gboolean,
        row_align: f32,
        col_align: f32,
    );

    pub fn gtk_popover_new(relative_to: *mut GtkWidget) -> *mut GtkWidget;
    pub fn gtk_popover_set_pointing_to(p: *mut GtkWidget, r: *const GdkRectangle);
    pub fn gtk_popover_set_modal(p: *mut GtkWidget, v: gboolean);
    pub fn gtk_popover_set_position(p: *mut GtkWidget, pos: c_int);
    pub fn gtk_popover_popup(p: *mut GtkWidget);
    pub fn gtk_popover_popdown(p: *mut GtkWidget);
    pub fn gtk_label_set_max_width_chars(l: *mut GtkWidget, n: c_int);
    pub fn gtk_label_set_markup(l: *mut GtkWidget, m: *const c_char);

    fn gtk_clipboard_get_default(display: *mut c_void) -> *mut c_void;
    fn gdk_display_get_default() -> *mut c_void;
    fn gtk_clipboard_set_text(cb: *mut c_void, text: *const c_char, len: c_int);

    pub fn gtk_menu_shell_select_first(shell: *mut GtkWidget, search_sensitive: gboolean);
    pub fn gtk_get_major_version() -> c_uint;
    pub fn gtk_get_minor_version() -> c_uint;
    pub fn gtk_get_micro_version() -> c_uint;
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GtkTreeIter {
    stamp: c_int,
    data: [*mut c_void; 3],
}

impl Default for GtkTreeIter {
    fn default() -> Self {
        Self { stamp: 0, data: [std::ptr::null_mut(); 3] }
    }
}

pub unsafe fn connect_after(w: *mut c_void, signal: &str, cb: GCallback, data: gpointer) {
    g_signal_connect_data(w as _, cstr(signal).as_ptr(), cb, data, std::ptr::null_mut(), G_CONNECT_AFTER);
}

pub type DrawFn = unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean;
pub type ClickFn = unsafe extern "C" fn(*mut GtkWidget, gpointer);
pub type KeyFn = unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventKey, gpointer) -> gboolean;

pub unsafe fn on_draw(w: *mut GtkWidget, cb: DrawFn) {
    connect_after(w as _, "draw", std::mem::transmute::<DrawFn, GCallback>(cb), std::ptr::null_mut());
}

pub unsafe fn on_signal(w: *mut c_void, signal: &str, cb: ClickFn) {
    connect_signal(w as _, signal, std::mem::transmute::<ClickFn, GCallback>(cb), std::ptr::null_mut());
}

pub unsafe fn on_key(w: *mut GtkWidget, cb: KeyFn) {
    connect_after(w as _, "key-press-event", std::mem::transmute::<KeyFn, GCallback>(cb), std::ptr::null_mut());
}

// ---- Text view geometry ----

/// A line on the screen: 0-based number, top and height in widget coordinates.
pub struct ScreenLine {
    pub line: usize,
    pub y: i32,
    pub height: i32,
    /// Where the text of the line ends.
    pub text_end: i32,
}

/// The lines in view, taken from the text view itself, so hidden (folded) lines are left out.
pub unsafe fn lines_in_view(tv: *mut GtkWidget) -> Vec<ScreenLine> {
    let mut r = GdkRectangle::default();
    gtk_text_view_get_visible_rect(tv, &mut r);
    let mut it = GtkTextIter::default();
    gtk_text_view_get_line_at_y(tv, &mut it, r.y, std::ptr::null_mut());
    let mut out = Vec::new();
    loop {
        let (mut y, mut h) = (0, 0);
        gtk_text_view_get_line_yrange(tv, &it, &mut y, &mut h);
        if y > r.y + r.height {
            break;
        }
        if h > 0 {
            let mut end = copy_iter(&it);
            if gtk_text_iter_ends_line(&end) == GFALSE {
                gtk_text_iter_forward_to_line_end(&mut end);
            }
            let mut at = GdkRectangle::default();
            gtk_text_view_get_iter_location(tv, &end, &mut at);
            let (mut wx, mut wy) = (0, 0);
            gtk_text_view_buffer_to_window_coords(tv, GTK_TEXT_WINDOW_WIDGET, at.x, y, &mut wx, &mut wy);
            out.push(ScreenLine { line: gtk_text_iter_get_line(&it).max(0) as usize, y: wy, height: h, text_end: wx });
        }
        if gtk_text_iter_forward_line(&mut it) == GFALSE {
            break;
        }
    }
    out
}

/// Text iterators are plain values in GTK.
pub unsafe fn copy_iter(it: &GtkTextIter) -> GtkTextIter {
    std::ptr::read(it)
}

pub unsafe fn cursor_iter(buf: *mut GtkTextBuffer) -> GtkTextIter {
    let mut it = GtkTextIter::default();
    gtk_text_buffer_get_iter_at_mark(buf, &mut it, gtk_text_buffer_get_insert(buf));
    it
}

/// Rectangle of the cursor in widget coordinates.
pub unsafe fn cursor_rect(tv: *mut GtkWidget) -> GdkRectangle {
    let it = cursor_iter(gtk_text_view_get_buffer(tv));
    let mut r = GdkRectangle::default();
    gtk_text_view_get_iter_location(tv, &it, &mut r);
    let (mut x, mut y) = (0, 0);
    gtk_text_view_buffer_to_window_coords(tv, GTK_TEXT_WINDOW_WIDGET, r.x, r.y, &mut x, &mut y);
    GdkRectangle { x, y, width: 1, height: r.height }
}

/// Moves the cursor to the start of a 0-based line and shows it.
pub unsafe fn go_to_line(tv: *mut GtkWidget, line: usize) {
    let buf = gtk_text_view_get_buffer(tv);
    let mut it = GtkTextIter::default();
    gtk_text_buffer_get_iter_at_line(buf, &mut it, line as c_int);
    gtk_text_buffer_place_cursor(buf, &it);
    gtk_text_view_scroll_to_mark(tv, gtk_text_buffer_get_insert(buf), 0.1, GFALSE, 0.0, 0.0);
}

// ---- Tables ----

pub struct Column {
    pub title: &'static str,
    /// Column of the list store to show.
    pub source: c_int,
    /// Column of the list store to sort by, -1 for none.
    pub sort: c_int,
    pub width: c_int,
    pub mono: bool,
}

/// A keyboard-friendly table in a scrolled box. Returns (box, tree view, list store).
pub unsafe fn new_table(types: &[usize], columns: &[Column]) -> (*mut GtkWidget, *mut GtkWidget, *mut c_void) {
    let mut types = types.to_vec();
    let store = gtk_list_store_newv(types.len() as c_int, types.as_mut_ptr());
    let tv = gtk_tree_view_new_with_model(store);
    for c in columns {
        let cell = gtk_cell_renderer_text_new();
        if c.mono {
            g_object_set(cell, c"family".as_ptr(), c"monospace".as_ptr(), std::ptr::null_mut::<c_char>());
        }
        let col = gtk_tree_view_column_new_with_attributes(
            cstr_t(c.title).as_ptr(),
            cell,
            c"text".as_ptr(),
            c.source,
            std::ptr::null_mut::<c_char>(),
        );
        gtk_tree_view_column_set_sizing(col, 2); // GTK_TREE_VIEW_COLUMN_FIXED
        gtk_tree_view_column_set_fixed_width(col, c.width);
        gtk_tree_view_column_set_resizable(col, GTRUE);
        if c.sort >= 0 {
            gtk_tree_view_column_set_sort_column_id(col, c.sort);
        }
        gtk_tree_view_append_column(tv, col);
    }
    // Needs fixed columns; keeps long listings fast.
    gtk_tree_view_set_fixed_height_mode(tv, GTRUE);
    let sw = gtk_scrolled_window_new(std::ptr::null_mut(), std::ptr::null_mut());
    gtk_scrolled_window_set_policy(sw, GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
    add_class(sw, "win95-sunken");
    gtk_container_add(sw, tv);
    (sw, tv, store)
}

/// An integer cell of the selected row.
pub unsafe fn selected_int(tv: *mut GtkWidget, column: c_int) -> Option<i32> {
    let (mut model, mut it) = (std::ptr::null_mut(), GtkTreeIter::default());
    if gtk_tree_selection_get_selected(gtk_tree_view_get_selection(tv), &mut model, &mut it) == GFALSE {
        return None;
    }
    let mut v: c_int = 0;
    gtk_tree_model_get(model, &mut it, column, &mut v as *mut c_int, -1 as c_int);
    Some(v)
}

pub unsafe fn select_row(tv: *mut GtkWidget, row: usize) {
    let path = gtk_tree_path_new_from_indices(row as c_int, -1 as c_int);
    gtk_tree_view_set_cursor(tv, path, std::ptr::null_mut(), GFALSE);
    gtk_tree_path_free(path);
}

/// Puts a row at the top of the visible part.
pub unsafe fn scroll_to_row(tv: *mut GtkWidget, row: usize) {
    let path = gtk_tree_path_new_from_indices(row as c_int, -1 as c_int);
    gtk_tree_view_scroll_to_cell(tv, path, std::ptr::null_mut(), GTRUE, 0.0, 0.0);
    gtk_tree_path_free(path);
}

pub unsafe fn set_clipboard(text: &str) {
    gtk_clipboard_set_text(gtk_clipboard_get_default(gdk_display_get_default()), cstr(text).as_ptr(), -1);
}

pub fn escape_markup(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

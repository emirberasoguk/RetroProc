//! GTK calls and drawing used by the settings and editing module (`edit_ext`).
//! Kept out of `gtk_ffi.rs`, which is shared.

use crate::gui::gtk_ffi::*;
use retroproc_editor::CursorStyle;
use libc::{c_char, c_double, c_int, c_uint};
use std::cell::{Cell, RefCell};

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
    pub fn gtk_notebook_new() -> *mut GtkWidget;
    pub fn gtk_notebook_append_page(nb: *mut GtkWidget, child: *mut GtkWidget, label: *mut GtkWidget) -> c_int;
    pub fn gtk_spin_button_new_with_range(min: c_double, max: c_double, step: c_double) -> *mut GtkWidget;
    pub fn gtk_spin_button_get_value(w: *mut GtkWidget) -> c_double;
    pub fn gtk_spin_button_set_value(w: *mut GtkWidget, v: c_double);
    pub fn gtk_text_view_set_pixels_above_lines(tv: *mut GtkTextView, px: c_int);
    pub fn gtk_text_view_set_pixels_below_lines(tv: *mut GtkTextView, px: c_int);
    pub fn gtk_text_view_get_overwrite(tv: *mut GtkTextView) -> gboolean;
    pub fn gtk_text_view_get_iter_location(tv: *mut GtkTextView, iter: *const GtkTextIter, rect: *mut GdkRectangle);
    pub fn gtk_text_view_get_visible_rect(tv: *mut GtkTextView, rect: *mut GdkRectangle);
    pub fn gtk_text_view_get_line_at_y(tv: *mut GtkTextView, iter: *mut GtkTextIter, y: c_int, line_top: *mut c_int);
    pub fn gtk_text_view_get_line_yrange(tv: *mut GtkTextView, iter: *const GtkTextIter, y: *mut c_int, h: *mut c_int);
    pub fn gtk_text_view_buffer_to_window_coords(
        tv: *mut GtkTextView,
        win: c_int,
        bx: c_int,
        by: c_int,
        wx: *mut c_int,
        wy: *mut c_int,
    );
    pub fn gtk_text_iter_forward_to_line_end(iter: *mut GtkTextIter) -> gboolean;
    pub fn gtk_text_iter_forward_line(iter: *mut GtkTextIter) -> gboolean;
    pub fn gtk_widget_has_focus(w: *mut GtkWidget) -> gboolean;
    pub fn gtk_widget_is_ancestor(w: *mut GtkWidget, ancestor: *mut GtkWidget) -> gboolean;
    pub fn gtk_widget_create_pango_layout(w: *mut GtkWidget, text: *const c_char) -> *mut libc::c_void;
    pub fn gtk_menu_item_get_label(w: *mut GtkWidget) -> *const c_char;
    pub fn gtk_menu_item_set_label(w: *mut GtkWidget, label: *const c_char);
    pub fn gtk_menu_item_get_submenu(w: *mut GtkWidget) -> *mut GtkWidget;
    pub fn gtk_window_fullscreen(w: *mut GtkWindow);
    pub fn gtk_window_unfullscreen(w: *mut GtkWindow);
    pub fn gtk_window_set_modal(w: *mut GtkWindow, modal: gboolean);
    pub fn gtk_window_set_transient_for(w: *mut GtkWindow, parent: *mut GtkWindow);
    pub fn gtk_clipboard_get(selection: *mut libc::c_void) -> *mut libc::c_void;
    pub fn gtk_clipboard_wait_for_text(clip: *mut libc::c_void) -> *mut c_char;
    pub fn gtk_widget_get_parent(w: *mut GtkWidget) -> *mut GtkWidget;
    pub fn gtk_label_set_line_wrap(label: *mut GtkWidget, wrap: gboolean);
    pub fn gtk_scrolled_window_set_min_content_height(sw: *mut GtkWidget, h: c_int);
}

#[link(name = "gdk-3")]
extern "C" {
    pub fn gdk_keyval_to_unicode(keyval: c_uint) -> c_uint;
    pub fn gdk_atom_intern(name: *const c_char, only_if_exists: gboolean) -> *mut libc::c_void;
}

#[link(name = "gobject-2.0")]
extern "C" {
    pub fn g_object_unref(o: *mut libc::c_void);
    pub fn g_signal_stop_emission_by_name(o: *mut libc::c_void, name: *const c_char);
}

#[link(name = "pango-1.0")]
extern "C" {
    pub fn pango_layout_get_pixel_size(layout: *mut libc::c_void, w: *mut c_int, h: *mut c_int);
}

pub const GTK_TEXT_WINDOW_TEXT: c_int = 2;

/// Extra space above and below each line, in pixels.
pub unsafe fn set_line_spacing(tv: *mut GtkWidget, px: i32) {
    gtk_text_view_set_pixels_above_lines(tv, px / 2);
    gtk_text_view_set_pixels_below_lines(tv, px - px / 2);
}

/// Text on the clipboard, if any.
pub unsafe fn clipboard_text(selection: &str) -> Option<String> {
    let clip = gtk_clipboard_get(gdk_atom_intern(cstr(selection).as_ptr(), GFALSE));
    let p = gtk_clipboard_wait_for_text(clip);
    if p.is_null() {
        return None;
    }
    let s = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
    g_free(p as gpointer);
    Some(s)
}

/// The character of a key press, if it types one (AltGr included).
pub unsafe fn typed_char(ev: *const GdkEventKey) -> Option<char> {
    char::from_u32(gdk_keyval_to_unicode((*ev).keyval)).filter(|c| !c.is_control())
}

// ---- Overlay: block / underline cursor, ruler column, indent guides ----

#[derive(Clone, Copy)]
pub struct Overlay {
    pub cursor: CursorStyle,
    pub ruler: u32,
    pub guides: bool,
    pub tab_size: usize,
}

thread_local! {
    static OVERLAY: Cell<Overlay> = const { Cell::new(Overlay { cursor: CursorStyle::Bar, ruler: 0, guides: false, tab_size: 4 }) };
    static CHAR_W: RefCell<(String, i32)> = const { RefCell::new((String::new(), 0)) };
}

pub fn set_overlay(o: Overlay) {
    OVERLAY.with(|c| c.set(o));
}

/// Connects the overlay to the editor, drawn after the text.
pub unsafe fn install_overlay(tv: *mut GtkWidget) {
    g_signal_connect_data(
        tv,
        cstr("draw").as_ptr(),
        std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean, GCallback>(on_draw),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        1, // G_CONNECT_AFTER
    );
}

unsafe fn char_width(tv: *mut GtkWidget) -> i32 {
    let layout = gtk_widget_create_pango_layout(tv, cstr("MMMMMMMMMM").as_ptr());
    let (mut w, mut h) = (0, 0);
    pango_layout_get_pixel_size(layout, &mut w, &mut h);
    g_object_unref(layout);
    (w / 10).max(1)
}

unsafe extern "C" fn on_draw(tv: *mut GtkWidget, cr: *mut cairo_t, _data: gpointer) -> gboolean {
    let o = OVERLAY.with(|c| c.get());
    if o.cursor == CursorStyle::Bar && o.ruler == 0 && !o.guides {
        return GFALSE;
    }
    let cw = char_width(tv);
    let buf = gtk_text_view_get_buffer(tv);
    let to_win = |bx: i32, by: i32| {
        let (mut wx, mut wy) = (0, 0);
        gtk_text_view_buffer_to_window_coords(tv, GTK_TEXT_WINDOW_TEXT, bx, by, &mut wx, &mut wy);
        (wx, wy)
    };
    let mut vis = GdkRectangle::default();
    gtk_text_view_get_visible_rect(tv, &mut vis);
    // Where column 0 is: the left margin plus the scroll offset.
    let mut line_start = GtkTextIter::default();
    gtk_text_buffer_get_iter_at_line(buf, &mut line_start, 0);
    let mut r0 = GdkRectangle::default();
    gtk_text_view_get_iter_location(tv, &line_start, &mut r0);
    let (x0, _) = to_win(r0.x, 0);
    cairo_save(cr);
    cairo_set_line_width(cr, 1.0);
    if o.ruler > 0 {
        let x = x0 as f64 + (o.ruler as i32 * cw) as f64 + 0.5;
        cairo_set_source_rgba(cr, 0.5, 0.5, 0.5, 0.55);
        cairo_move_to(cr, x, 0.0);
        cairo_line_to(cr, x, vis.height as f64);
        cairo_stroke(cr);
    }
    if o.guides {
        let mut iter = GtkTextIter::default();
        let mut top = 0;
        gtk_text_view_get_line_at_y(tv, &mut iter, vis.y, &mut top);
        let mut line = gtk_text_iter_get_line(&iter);
        cairo_set_source_rgba(cr, 0.5, 0.5, 0.5, 0.35);
        loop {
            gtk_text_buffer_get_iter_at_line(buf, &mut iter, line);
            let (mut y, mut h) = (0, 0);
            gtk_text_view_get_line_yrange(tv, &iter, &mut y, &mut h);
            if y > vis.y + vis.height || gtk_text_iter_get_line(&iter) != line {
                break;
            }
            let mut end = GtkTextIter::default();
            gtk_text_buffer_get_iter_at_line(buf, &mut end, line);
            gtk_text_iter_forward_to_line_end(&mut end);
            let p = gtk_text_buffer_get_text(buf, &iter, &end, GFALSE);
            if !p.is_null() {
                let text = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
                g_free(p as gpointer);
                let cols = text
                    .chars()
                    .take_while(|c| *c == ' ' || *c == '\t')
                    .map(|c| if c == '\t' { o.tab_size } else { 1 })
                    .sum::<usize>();
                let (_, wy) = to_win(0, y);
                let mut k = o.tab_size.max(1);
                while k < cols {
                    let x = (x0 + (k as i32) * cw) as f64 + 0.5;
                    cairo_move_to(cr, x, wy as f64);
                    cairo_line_to(cr, x, (wy + h) as f64);
                    k += o.tab_size.max(1);
                }
                cairo_stroke(cr);
            }
            line += 1;
        }
    }
    if o.cursor != CursorStyle::Bar && gtk_widget_has_focus(tv) != 0 {
        let mut it = GtkTextIter::default();
        gtk_text_buffer_get_iter_at_mark(buf, &mut it, gtk_text_buffer_get_insert(buf));
        let mut r = GdkRectangle::default();
        gtk_text_view_get_iter_location(tv, &it, &mut r);
        let (wx, wy) = to_win(r.x, r.y);
        cairo_set_source_rgba(cr, 0.0, 0.0, 0.0, 0.55);
        if o.cursor == CursorStyle::Block {
            cairo_rectangle(cr, wx as f64, wy as f64, cw as f64, r.height as f64);
        } else {
            cairo_rectangle(cr, wx as f64, (wy + r.height - 2) as f64, cw as f64, 2.0);
        }
        cairo_fill(cr);
    }
    cairo_restore(cr);
    GFALSE
}

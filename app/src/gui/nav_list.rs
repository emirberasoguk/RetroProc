//! The list drawn in the navigation windows: rows with a marker, a tree indent and a grey detail.

use crate::gui::gtk_ffi::*;
use crate::gui::nav_gtk::*;
use crate::gui::win95_theme::Win95Window;
use retroproc_editor::nav::Loc;
use libc::{c_double, c_int, c_void};
use std::cell::{Cell, RefCell};

pub const ROW_H: f64 = 19.0;
/// The canvas is one X window, which cannot be taller than 32767 pixels.
pub const MAX_ROWS: usize = 1700;
const CHAR_W: f64 = 7.3;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Mark {
    #[default]
    None,
    Error,
    Warning,
    Bookmark,
    /// A letter on a coloured square.
    Letter(char, (f64, f64, f64)),
}

#[derive(Debug, Clone, Default)]
pub struct Row {
    pub text: String,
    pub detail: String,
    pub mark: Mark,
    pub depth: usize,
    /// `Some(open)` for a row with children.
    pub open: Option<bool>,
    /// Errors inside a closed or open block, shown as a badge.
    pub errors: usize,
    pub bold: bool,
    pub loc: Option<Loc>,
    /// Free for the window that owns the list.
    pub id: String,
}

pub struct List {
    pub sw: *mut GtkWidget,
    pub canvas: *mut GtkWidget,
    rows: RefCell<Vec<Row>>,
    sel: Cell<usize>,
    /// Runs when a row is chosen. The app is not borrowed.
    pick: unsafe fn(&Row),
    /// Runs when the box of a row with children is clicked.
    toggle: unsafe fn(&Row),
}

pub unsafe fn no_toggle(_row: &Row) {}

impl List {
    /// The list lives as long as the program, like the windows.
    pub unsafe fn new(pick: unsafe fn(&Row), toggle: unsafe fn(&Row)) -> &'static List {
        let sw = gtk_scrolled_window_new(std::ptr::null_mut(), std::ptr::null_mut());
        gtk_scrolled_window_set_policy(sw, GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
        add_class(sw, "win95-sunken");
        let canvas = gtk_drawing_area_new();
        gtk_widget_set_can_focus(canvas, GTRUE);
        gtk_container_add(sw, canvas);
        let list: &'static List = Box::leak(Box::new(List {
            sw,
            canvas,
            rows: RefCell::new(Vec::new()),
            sel: Cell::new(0),
            pick,
            toggle,
        }));
        let data = list as *const List as gpointer;
        on_draw(canvas, draw, data);
        on_press(canvas, press, data);
        list
    }

    pub unsafe fn set_rows(&self, mut rows: Vec<Row>) {
        rows.truncate(MAX_ROWS);
        let chars = rows.iter().map(|r| r.text.chars().count() + r.detail.chars().count() + r.depth * 3 + 10).max();
        let w = (chars.unwrap_or(0).min(400) as f64 * CHAR_W) as c_int;
        gtk_widget_set_size_request(self.canvas, w, (rows.len() as f64 * ROW_H) as c_int + 4);
        self.sel.set(self.sel.get().min(rows.len().saturating_sub(1)));
        *self.rows.borrow_mut() = rows;
        gtk_widget_queue_draw(self.canvas);
    }

    pub fn len(&self) -> usize {
        self.rows.borrow().len()
    }

    pub unsafe fn select(&self, idx: usize) {
        let idx = idx.min(self.len().saturating_sub(1));
        self.sel.set(idx);
        let adj = gtk_scrolled_window_get_vadjustment(self.sw);
        let (top, page) = (gtk_adjustment_get_value(adj), gtk_adjustment_get_page_size(adj));
        let y = idx as f64 * ROW_H;
        if y < top || page < ROW_H {
            gtk_adjustment_set_value(adj, y);
        } else if y + ROW_H > top + page {
            gtk_adjustment_set_value(adj, y + ROW_H - page);
        }
        gtk_widget_queue_draw(self.canvas);
    }

    fn row(&self, idx: usize) -> Option<Row> {
        self.rows.borrow().get(idx).cloned()
    }

    pub unsafe fn pick_selected(&self) {
        if let Some(r) = self.row(self.sel.get()) {
            (self.pick)(&r);
        }
    }

    /// Moves with the arrow keys; true when the key was used.
    pub unsafe fn key(&self, keyval: u32) -> bool {
        let page = (gtk_adjustment_get_page_size(gtk_scrolled_window_get_vadjustment(self.sw)) / ROW_H) as usize;
        let sel = self.sel.get();
        let to = match keyval {
            0xFF52 => sel.saturating_sub(1),
            0xFF54 => sel + 1,
            0xFF55 => sel.saturating_sub(page.max(1)),
            0xFF56 => sel + page.max(1),
            0xFF51 | 0xFF53 if gtk_widget_has_focus(self.canvas) != 0 => {
                if let Some(r) = self.row(sel).filter(|r| r.open == Some(keyval == 0xFF51)) {
                    (self.toggle)(&r);
                }
                return true;
            }
            _ => return false,
        };
        self.select(to);
        true
    }
}

/// Escape closes, the arrows move in the list, Enter picks. With `enter_in_entry` false, Enter in
/// an entry is left to the entry.
pub unsafe fn connect_window_keys(win: &Win95Window, list: &'static List, enter_in_entry: bool) {
    let f = if enter_in_entry { window_key_any } else { window_key_list };
    on_key(win.window, f, list as *const List as gpointer);
}

unsafe extern "C" fn window_key_any(w: *mut GtkWidget, ev: *mut GdkEventKey, data: gpointer) -> gboolean {
    window_key(w, ev, data, true)
}

unsafe extern "C" fn window_key_list(w: *mut GtkWidget, ev: *mut GdkEventKey, data: gpointer) -> gboolean {
    window_key(w, ev, data, false)
}

unsafe fn window_key(w: *mut GtkWidget, ev: *mut GdkEventKey, data: gpointer, enter_any: bool) -> gboolean {
    let list = &*(data as *const List);
    match (*ev).keyval {
        0xFF1B => {
            gtk_widget_hide(w);
            crate::gui::nav_ext::windows_changed();
            GTRUE
        }
        0xFF0D | 0xFF8D if enter_any || gtk_widget_has_focus(list.canvas) != 0 => {
            list.pick_selected();
            GTRUE
        }
        k if (*ev).state & (CTRL | ALT) == 0 && list.key(k) => GTRUE,
        _ => GFALSE,
    }
}

unsafe extern "C" fn press(_w: *mut GtkWidget, ev: *mut GdkEventButton, data: gpointer) -> gboolean {
    let list = &*(data as *const List);
    if (*ev).button != 1 || (*ev).event_type != GDK_BUTTON_PRESS {
        return GFALSE;
    }
    gtk_widget_grab_focus(list.canvas);
    let idx = ((*ev).y / ROW_H) as usize;
    let Some(row) = list.row(idx) else { return GTRUE };
    list.sel.set(idx);
    gtk_widget_queue_draw(list.canvas);
    let x = 4.0 + row.depth as f64 * 16.0;
    if row.open.is_some() && ((*ev).x < x + 14.0 || row.loc.is_none()) {
        (list.toggle)(&row);
    } else {
        (list.pick)(&row);
    }
    GTRUE
}

pub unsafe fn draw_mark(cr: *mut cairo_t, mark: Mark, x: f64, y: f64) {
    match mark {
        Mark::None => {}
        Mark::Error => {
            cairo_set_source_rgb(cr, 0.8, 0.0, 0.0);
            cairo_arc(cr, x + 5.5, y + 5.5, 5.5, 0.0, std::f64::consts::TAU);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
            cairo_set_line_width(cr, 1.6);
            for (a, b) in [(3.2, 7.8), (7.8, 3.2)] {
                cairo_move_to(cr, x + 3.2, y + a);
                cairo_line_to(cr, x + 7.8, y + b);
            }
            cairo_stroke(cr);
        }
        Mark::Warning => {
            cairo_set_source_rgb(cr, 0.95, 0.75, 0.0);
            cairo_move_to(cr, x + 5.5, y);
            cairo_line_to(cr, x + 11.5, y + 11.0);
            cairo_line_to(cr, x - 0.5, y + 11.0);
            cairo_close_path(cr);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
            cairo_rectangle(cr, x + 4.8, y + 3.5, 1.5, 4.0);
            cairo_rectangle(cr, x + 4.8, y + 8.3, 1.5, 1.5);
            cairo_fill(cr);
        }
        Mark::Bookmark => {
            cairo_set_source_rgb(cr, 0.06, 0.3, 0.8);
            cairo_move_to(cr, x + 2.0, y);
            cairo_line_to(cr, x + 9.0, y);
            cairo_line_to(cr, x + 9.0, y + 11.0);
            cairo_line_to(cr, x + 5.5, y + 7.5);
            cairo_line_to(cr, x + 2.0, y + 11.0);
            cairo_close_path(cr);
            cairo_fill(cr);
        }
        Mark::Letter(c, (r, g, b)) => {
            cairo_set_source_rgb(cr, r, g, b);
            cairo_rectangle(cr, x, y, 11.0, 11.0);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
            cairo_set_font(cr, crate::platform::mono_font_family(), 10.0, true);
            cairo_text(cr, x + 2.5, y + 9.2, &c.to_string());
        }
    }
}

/// The [+] / [-] box of trees and folds.
pub unsafe fn draw_box(cr: *mut cairo_t, x: f64, y: f64, open: bool) {
    cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
    cairo_rectangle(cr, x + 0.5, y + 0.5, 8.0, 8.0);
    cairo_fill(cr);
    cairo_set_source_rgb(cr, 0.4, 0.4, 0.4);
    cairo_set_line_width(cr, 1.0);
    cairo_rectangle(cr, x + 0.5, y + 0.5, 8.0, 8.0);
    cairo_stroke(cr);
    cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
    cairo_rectangle(cr, x + 2.0, y + 4.0, 5.0, 1.0);
    if !open {
        cairo_rectangle(cr, x + 4.0, y + 2.0, 1.0, 5.0);
    }
    cairo_fill(cr);
}

pub unsafe fn text_width(cr: *mut cairo_t, text: &str) -> f64 {
    let mut ext = cairo_text_extents_t::default();
    cairo_text_extents(cr, cstr(text).as_ptr(), &mut ext);
    ext.x_advance
}

unsafe extern "C" fn draw(w: *mut GtkWidget, cr: *mut cairo_t, data: gpointer) -> gboolean {
    let list = &*(data as *const List);
    let width = gtk_widget_get_allocated_width(w) as f64;
    let height = gtk_widget_get_allocated_height(w) as f64;
    cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
    cairo_rectangle(cr, 0.0, 0.0, width, height);
    cairo_fill(cr);
    let (mut x1, mut y1, mut x2, mut y2): (c_double, c_double, c_double, c_double) = (0.0, 0.0, 0.0, 0.0);
    cairo_clip_extents(cr, &mut x1, &mut y1, &mut x2, &mut y2);
    let first = (y1 / ROW_H).max(0.0) as usize;
    let last = (y2 / ROW_H).max(0.0) as usize + 1;
    let font = crate::platform::mono_font_family();
    let rows = list.rows.borrow();
    for (idx, row) in rows.iter().enumerate().take(last).skip(first) {
        let y = idx as f64 * ROW_H;
        let selected = idx == list.sel.get();
        if selected {
            cairo_set_source_rgb(cr, 0.0, 0.0, 0.5);
            cairo_rectangle(cr, 0.0, y, width, ROW_H);
            cairo_fill(cr);
        }
        let mut x = 4.0 + row.depth as f64 * 16.0;
        if let Some(open) = row.open {
            draw_box(cr, x, y + 5.0, open);
        }
        x += 14.0;
        if row.mark != Mark::None {
            draw_mark(cr, row.mark, x, y + 4.0);
            x += 16.0;
        }
        cairo_set_font(cr, font, 12.0, row.bold);
        let on = if selected { 1.0 } else { 0.0 };
        cairo_set_source_rgb(cr, on, on, on);
        cairo_text(cr, x, y + 13.5, &row.text);
        x += text_width(cr, &row.text) + 12.0;
        if row.errors > 0 {
            draw_mark(cr, Mark::Error, x, y + 4.0);
            x += 14.0;
            cairo_set_source_rgb(cr, if selected { 1.0 } else { 0.8 }, on, on);
            cairo_text(cr, x, y + 13.5, &row.errors.to_string());
            x += 20.0;
        }
        let grey = if selected { 0.85 } else { 0.4 };
        cairo_set_font(cr, font, 11.0, false);
        cairo_set_source_rgb(cr, grey, grey, grey);
        cairo_text(cr, x, y + 13.5, &row.detail);
    }
    GFALSE
}

/// A window with a message line and the list, used by the panels. `top` is packed above the list.
pub unsafe fn list_window(
    id: &str,
    title: &str,
    size: (c_int, c_int),
    top: &[*mut c_void],
    list: &'static List,
) -> (Win95Window, *mut GtkWidget) {
    let win = Win95Window::new(id, title, size.0, size.1, false, Some(crate::gui::nav_ext::windows_changed));
    for w in top {
        gtk_box_pack_start(win.content_box, *w, GFALSE, GFALSE, 2);
    }
    gtk_box_pack_start(win.content_box, list.sw, GTRUE, GTRUE, 2);
    let status = new_label("");
    add_class(status, "win95-status");
    gtk_label_set_xalign(status, 0.0);
    gtk_box_pack_start(win.content_box, status, GFALSE, GFALSE, 2);
    (win, status)
}

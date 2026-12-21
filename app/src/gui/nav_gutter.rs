//! The fold boxes right of the line numbers, and the error, warning and bookmark marks that the
//! breakpoint margin (`debug_ext`) draws.
//!
//! A fold hides the lines between the first and the last line of a block with an `invisible` tag.
//! The tag is only a view: the text stays in the buffer and must be read with hidden text included.

use crate::asm_scan;
use crate::gui::gtk_ffi::*;
use crate::gui::nav_ext::key_of;
use crate::gui::nav_gtk::*;
use crate::gui::nav_list::{draw_box, Mark};
use crate::gui::{debug_ext, nav_actions, with_app, with_app_mut, NativeGuiApp};
use libc::{c_int, c_void};

const WIDTH: c_int = 14;
const BOX_X: f64 = 2.0;

pub struct State {
    pub canvas: *mut GtkWidget,
    /// Blocks of the active tab as (first, last) line, for the text of `nav_ext.rev`
    blocks: Vec<(usize, usize)>,
    blocks_rev: usize,
}

impl Default for State {
    fn default() -> Self {
        Self { canvas: std::ptr::null_mut(), blocks: Vec::new(), blocks_rev: usize::MAX }
    }
}

pub unsafe fn init(app: &mut NativeGuiApp) {
    let canvas = gtk_drawing_area_new();
    gtk_widget_set_size_request(canvas, WIDTH, -1);
    // Packed from the end, so the first child is the rightmost one.
    gtk_box_pack_end(app.main_win.gutter_box, canvas, GFALSE, GFALSE, 0);
    gtk_box_reorder_child(app.main_win.gutter_box, canvas, 0);
    on_draw(canvas, draw, std::ptr::null_mut());
    on_press(canvas, press, std::ptr::null_mut());
    app.nav_ext.gutter.canvas = canvas;
    for tv in [app.main_win.editor_tv, app.main_win.line_num_tv] {
        gtk_text_buffer_create_tag(
            gtk_text_view_get_buffer(tv),
            cstr("fold").as_ptr(),
            cstr("invisible").as_ptr(),
            GTRUE as libc::c_int,
            std::ptr::null::<libc::c_char>(),
        );
    }
    let adj = gtk_scrollable_get_vadjustment(app.main_win.editor_tv);
    for signal in ["value-changed", "changed"] {
        on_click(adj, signal, on_scrolled, std::ptr::null_mut());
    }
}

#[link(name = "gtk-3")]
extern "C" {
    fn gtk_scrollable_get_vadjustment(w: *mut GtkWidget) -> *mut c_void;
    fn gtk_box_reorder_child(b: *mut GtkWidget, child: *mut GtkWidget, position: c_int);
}

unsafe extern "C" fn on_scrolled(_adj: *mut GtkWidget, _d: gpointer) {
    with_app(|app| gtk_widget_queue_draw(app.nav_ext.gutter.canvas));
}

/// Shows or hides the fold boxes by their setting.
pub unsafe fn refresh(app: &mut NativeGuiApp) {
    let on = marks_on(app);
    let canvas = app.nav_ext.gutter.canvas;
    if (gtk_widget_get_visible(canvas) != 0) != on {
        gtk_widget_set_visible(canvas, if on { GTRUE } else { GFALSE });
    }
    gtk_widget_queue_draw(canvas);
    debug_ext::refresh_margin(app);
}

pub fn marks_on(app: &NativeGuiApp) -> bool {
    crate::gui::ext::enabled(app, "nav.gutter")
}

/// Marks of the lines in view as (line, mark, top, height) on `w`.
pub unsafe fn marks(app: &NativeGuiApp, w: *mut GtkWidget) -> Vec<(usize, Mark, f64, f64)> {
    let bookmarks = app.nav_ext.bookmarks.get(&key_of(app.main_win.tabs.active()));
    let mark = |line| match nav_actions::problems(app).iter().find(|p| p.line == line) {
        Some(p) if p.warning => Some(Mark::Warning),
        Some(_) => Some(Mark::Error),
        None => bookmarks.is_some_and(|b| b.contains(&line)).then_some(Mark::Bookmark),
    };
    visible_lines(app, w).into_iter().filter_map(|(l, y, h)| Some((l, mark(l)?, y, h))).collect()
}

/// Messages of the problems on `line`, as tooltip markup.
pub fn problem_text(app: &NativeGuiApp, line: usize) -> String {
    let all = nav_actions::problems(app);
    all.iter().filter(|p| p.line == line).map(|p| escape(&p.message)).collect::<Vec<_>>().join("\n")
}

fn blocks(app: &mut NativeGuiApp) -> Vec<(usize, usize)> {
    let rev = app.nav_ext.rev;
    if app.nav_ext.gutter.blocks_rev != rev {
        app.nav_ext.gutter.blocks = asm_scan::folds(&app.main_win.tabs.active().text());
        app.nav_ext.gutter.blocks_rev = rev;
    }
    app.nav_ext.gutter.blocks.clone()
}

/// Visible lines as (line, top, height) on `w`.
unsafe fn visible_lines(app: &NativeGuiApp, w: *mut GtkWidget) -> Vec<(usize, f64, f64)> {
    let tv = app.main_win.editor_tv;
    let mut r = GdkRectangle::default();
    gtk_text_view_get_visible_rect(tv, &mut r);
    let mut it = GtkTextIter::default();
    gtk_text_view_get_line_at_y(tv, &mut it, r.y, std::ptr::null_mut());
    let mut out: Vec<(usize, f64, f64)> = Vec::new();
    loop {
        let (mut y, mut h, mut wx, mut wy, mut cx, mut cy) = (0, 0, 0, 0, 0, 0);
        gtk_text_view_get_line_yrange(tv, &it, &mut y, &mut h);
        if y > r.y + r.height {
            return out;
        }
        gtk_text_view_buffer_to_window_coords(tv, GTK_TEXT_WINDOW_WIDGET, 0, y, &mut wx, &mut wy);
        gtk_widget_translate_coordinates(tv, w, 0, wy, &mut cx, &mut cy);
        if h > 0 {
            out.push((gtk_text_iter_get_line(&it).max(0) as usize, cy as f64, h as f64));
        }
        if gtk_text_iter_forward_line(&mut it) == 0 {
            return out;
        }
    }
}

unsafe extern "C" fn draw(w: *mut GtkWidget, cr: *mut cairo_t, _d: gpointer) -> gboolean {
    cairo_set_source_rgb(cr, 0.83, 0.81, 0.78);
    cairo_rectangle(cr, 0.0, 0.0, WIDTH as f64, gtk_widget_get_allocated_height(w) as f64);
    cairo_fill(cr);
    with_app_mut(|app| {
        let blocks = blocks(app);
        let key = key_of(app.main_win.tabs.active());
        let st = &app.nav_ext;
        for (line, y, h) in visible_lines(app, w) {
            // The first row of a wrapped line
            let row = h.min(22.0);
            if blocks.iter().any(|b| b.0 == line) {
                let open = !st.folds.get(&key).is_some_and(|f| f.contains(&line));
                draw_box(cr, BOX_X, (y + (row - 9.0) / 2.0).round(), open);
            }
        }
    });
    GFALSE
}

unsafe fn line_at_y(app: &NativeGuiApp, y: f64) -> Option<usize> {
    visible_lines(app, app.nav_ext.gutter.canvas).iter().find(|(_, top, h)| y >= *top && y < top + h).map(|l| l.0)
}

unsafe extern "C" fn press(_w: *mut GtkWidget, ev: *mut GdkEventButton, _d: gpointer) -> gboolean {
    if (*ev).button != 1 || (*ev).event_type != GDK_BUTTON_PRESS {
        return GFALSE;
    }
    with_app_mut(|app| {
        let Some(line) = line_at_y(app, (*ev).y) else { return };
        toggle(app, line);
    });
    GTRUE
}

// ---- Folds ----

/// Folds or opens the block that starts on `line`.
pub unsafe fn toggle(app: &mut NativeGuiApp, line: usize) {
    if !blocks(app).iter().any(|b| b.0 == line) {
        return;
    }
    let key = key_of(app.main_win.tabs.active());
    let set = app.nav_ext.folds.entry(key).or_default();
    if !set.remove(&line) {
        set.insert(line);
        leave_hidden(app);
    }
    apply(app);
}

/// The command: the innermost block around the cursor.
pub unsafe fn toggle_at_cursor(app: &mut NativeGuiApp) {
    let line = cursor_line(app);
    match blocks(app).iter().filter(|b| b.0 <= line && line <= b.1).map(|b| b.0).max() {
        Some(start) => toggle(app, start),
        None => set_label_text(app.main_win.status_lbl, "No PROC, MACRO or SEGMENT block here"),
    }
}

pub unsafe fn fold_all(app: &mut NativeGuiApp, fold: bool) {
    let key = key_of(app.main_win.tabs.active());
    let all = if fold { blocks(app).iter().map(|b| b.0).collect() } else { Default::default() };
    app.nav_ext.folds.insert(key, all);
    leave_hidden(app);
    apply(app);
}

/// Hidden ranges as (first, last) hidden line.
fn hidden(app: &mut NativeGuiApp) -> Vec<(usize, usize)> {
    let key = key_of(app.main_win.tabs.active());
    let blocks = blocks(app);
    let Some(folds) = app.nav_ext.folds.get_mut(&key) else { return Vec::new() };
    // A fold whose block is gone is forgotten.
    folds.retain(|l| blocks.iter().any(|b| b.0 == *l));
    blocks.iter().filter(|b| folds.contains(&b.0)).map(|b| (b.0 + 1, b.1 - 1)).collect()
}

/// Moves the cursor out of lines that are about to be hidden.
unsafe fn leave_hidden(app: &mut NativeGuiApp) {
    let line = cursor_line(app);
    if let Some(h) = hidden(app).iter().find(|h| h.0 <= line && line <= h.1) {
        let buf = gtk_text_view_get_buffer(app.main_win.editor_tv);
        let it = iter_at_line(buf, h.0 - 1);
        gtk_text_buffer_select_range(buf, &it, &it);
    }
}

/// Opens every fold that hides `line`.
pub unsafe fn open_at(app: &mut NativeGuiApp, line: usize) {
    open_between(app, line, line);
}

pub unsafe fn open_between(app: &mut NativeGuiApp, from: usize, to: usize) {
    let shut: Vec<usize> = hidden(app).iter().filter(|h| h.0 <= to && from <= h.1).map(|h| h.0 - 1).collect();
    if shut.is_empty() {
        return;
    }
    let key = key_of(app.main_win.tabs.active());
    if let Some(f) = app.nav_ext.folds.get_mut(&key) {
        f.retain(|l| !shut.contains(l));
    }
    apply(app);
}

/// Puts the `fold` tag of the active tab on both text views.
pub unsafe fn apply(app: &mut NativeGuiApp) {
    let ranges = hidden(app);
    hide_lines(app, &ranges);
    gtk_widget_queue_draw(app.nav_ext.gutter.canvas);
}

unsafe fn hide_lines(app: &NativeGuiApp, ranges: &[(usize, usize)]) {
    for tv in [app.main_win.editor_tv, app.main_win.line_num_tv] {
        let buf = gtk_text_view_get_buffer(tv);
        let (mut s, mut e) = (GtkTextIter::default(), GtkTextIter::default());
        gtk_text_buffer_get_start_iter(buf, &mut s);
        gtk_text_buffer_get_end_iter(buf, &mut e);
        let tag = cstr("fold");
        gtk_text_buffer_remove_tag_by_name(buf, tag.as_ptr(), &s, &e);
        for (a, b) in ranges {
            gtk_text_buffer_apply_tag_by_name(buf, tag.as_ptr(), &iter_at_line(buf, *a), &iter_at_line(buf, b + 1));
        }
    }
}

//! Things drawn next to the code without changing it: addresses and bytes left of the line
//! numbers, and number conversions and INT functions at line ends.

use crate::assist::LineBytes;
use crate::gui::asm_gtk::*;
use crate::gui::gtk_ffi::*;
use crate::gui::NativeGuiApp;
use crate::types::hex4;
use std::cell::RefCell;
use std::collections::HashMap;

/// Bytes shown per line; the rest is replaced by `..`.
const MAX_BYTES: usize = 4;

/// What the draw handlers need. Kept outside the app, which may be borrowed while GTK draws.
#[derive(Default)]
struct DrawData {
    editor: Option<*mut GtkWidget>,
    gutter: Option<*mut GtkWidget>,
    font_px: f64,
    bytes: Vec<Option<LineBytes>>,
    hints: HashMap<usize, String>,
    show_hints: bool,
}

thread_local! {
    static DRAW: RefCell<DrawData> = RefCell::new(DrawData::default());
}

pub unsafe fn init(app: &mut NativeGuiApp) {
    let editor = app.main_win.editor_tv;
    let gutter = gtk_drawing_area_new();
    // The box is shown with everything in it; the gutter starts hidden.
    gtk_widget_set_no_show_all(gutter, GTRUE);
    gtk_box_pack_start(app.main_win.gutter_box, gutter, GFALSE, GFALSE, 0);
    on_draw(gutter, draw_gutter);
    on_draw(editor, draw_hints);
    on_signal(gtk_scrollable_get_vadjustment(editor), "value-changed", on_scrolled);
    DRAW.with(|d| {
        let mut d = d.borrow_mut();
        d.editor = Some(editor);
        d.gutter = Some(gutter);
    });
}

/// Brings visibility and size in line with the settings.
pub unsafe fn sync(show_bytes: bool, show_hints: bool, font_px: f64) {
    DRAW.with(|d| {
        let mut d = d.borrow_mut();
        let (Some(gutter), Some(editor)) = (d.gutter, d.editor) else { return };
        if d.font_px != font_px || (gtk_widget_get_visible(gutter) == GTRUE) != show_bytes {
            d.font_px = font_px;
            let chars = 6 + 3 * MAX_BYTES + 2;
            gtk_widget_set_size_request(gutter, (chars as f64 * font_px * 0.6).ceil() as i32 + 4, -1);
            gtk_widget_set_visible(gutter, show_bytes as gboolean);
        }
        if d.show_hints != show_hints {
            d.show_hints = show_hints;
            gtk_widget_queue_draw(editor);
        }
    });
}

pub unsafe fn set_bytes(bytes: Vec<Option<LineBytes>>) {
    DRAW.with(|d| {
        d.borrow_mut().bytes = bytes;
        if let Some(g) = d.borrow().gutter {
            gtk_widget_queue_draw(g);
        }
    });
}

pub unsafe fn set_hints(hints: Vec<(usize, String)>) {
    DRAW.with(|d| {
        d.borrow_mut().hints = hints.into_iter().collect();
        if let Some(e) = d.borrow().editor {
            gtk_widget_queue_draw(e);
        }
    });
}

unsafe extern "C" fn on_scrolled(_adj: *mut GtkWidget, _data: gpointer) {
    DRAW.with(|d| {
        if let Ok(d) = d.try_borrow() {
            if let Some(g) = d.gutter {
                gtk_widget_queue_draw(g);
            }
        }
    });
    crate::gui::asm_views::follow_scroll();
}

fn bytes_text(b: &LineBytes) -> String {
    let mut s = hex4(b.offset);
    for x in b.bytes.iter().take(MAX_BYTES) {
        s.push_str(&format!(" {x:02X}"));
    }
    if b.bytes.len() > MAX_BYTES {
        s.push_str("..");
    }
    s
}

unsafe extern "C" fn draw_gutter(w: *mut GtkWidget, cr: *mut cairo_t, _data: gpointer) -> gboolean {
    DRAW.with(|d| {
        let Ok(d) = d.try_borrow() else { return };
        let Some(editor) = d.editor else { return };
        let (width, height) = (gtk_widget_get_allocated_width(w) as f64, gtk_widget_get_allocated_height(w) as f64);
        let contrast = crate::gui::asm_access::contrast_on();
        if contrast {
            cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
        } else {
            cairo_set_source_rgb(cr, 0.93, 0.93, 0.93);
        }
        cairo_rectangle(cr, 0.0, 0.0, width, height);
        cairo_fill(cr);
        cairo_set_source_rgb(cr, 0.5, 0.5, 0.5);
        cairo_rectangle(cr, width - 1.0, 0.0, 1.0, height);
        cairo_fill(cr);
        cairo_set_font(cr, "monospace", d.font_px, false);
        if contrast {
            cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
        } else {
            cairo_set_source_rgb(cr, 0.25, 0.25, 0.25);
        }
        for l in lines_in_view(editor) {
            if let Some(Some(b)) = d.bytes.get(l.line) {
                cairo_text(cr, 4.0, baseline(&l), &bytes_text(b));
            }
        }
    });
    GFALSE
}

unsafe extern "C" fn draw_hints(_w: *mut GtkWidget, cr: *mut cairo_t, _data: gpointer) -> gboolean {
    DRAW.with(|d| {
        let Ok(d) = d.try_borrow() else { return };
        let Some(editor) = d.editor.filter(|_| d.show_hints && !d.hints.is_empty()) else { return };
        cairo_save(cr);
        cairo_set_font(cr, "monospace", d.font_px * 0.9, false);
        if crate::gui::asm_access::contrast_on() {
            cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
        } else {
            cairo_set_source_rgb(cr, 0.42, 0.42, 0.50);
        }
        for l in lines_in_view(editor) {
            if let Some(text) = d.hints.get(&(l.line + 1)) {
                cairo_text(cr, l.text_end as f64 + 2.0 * d.font_px, baseline(&l), &format!("◂ {text}"));
            }
        }
        cairo_restore(cr);
    });
    GFALSE
}

/// Ascent and descent of the usual monospace fonts share the line height about 3 to 1.
fn baseline(l: &ScreenLine) -> f64 {
    (l.y as f64 + l.height as f64 * 0.77).round()
}

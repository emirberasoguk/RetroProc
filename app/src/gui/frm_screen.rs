//! Separate Native Win95 Window: `frmScreen` ("emulator screen (80x25 chars)")
//! Renders B800:0000 80x25 16-color CGA text with CP437 bitmap font
//! AND A000:0000 320x200 256-color VGA Mode 13h graphics via Cairo.

use crate::gui::cp437_font::{draw_cp437_char, vga_palette_rgb, CGA_PALETTE};
use crate::gui::gtk_ffi::*;
use crate::gui::win95_theme::Win95Window;
use crate::gui::{with_app, with_app_mut};
use crate::types::{phys_addr, CpuStatus};

pub struct ScreenWindow {
    pub win: Win95Window,
    pub canvas: *mut GtkWidget,
    pub status_lbl: *mut GtkWidget,
    pub font_scale: f64,
    pub cursor_blink: bool,
}

impl ScreenWindow {
    pub unsafe fn new(on_state_change: fn()) -> Self {
        let win = Win95Window::new(
            "screen",
            "emulator screen (80x25 chars)",
            680,
            465,
            false,
            Some(on_state_change),
        );

        let bar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        add_class(bar, "win95-toolbar");
        let btn_clear = new_button("Clear");
        let btn_font = new_button("Font Size");
        gtk_widget_set_can_focus(btn_clear, GFALSE);
        gtk_widget_set_can_focus(btn_font, GFALSE);
        let status_lbl = new_label("Mode: 03h (80x25 Text) | Ready");
        add_class(status_lbl, "win95-status");
        gtk_box_pack_start(bar, btn_clear, GFALSE, GFALSE, 2);
        gtk_box_pack_start(bar, btn_font, GFALSE, GFALSE, 2);
        gtk_box_pack_end(bar, status_lbl, GTRUE, GTRUE, 2);
        gtk_box_pack_start(win.content_box, bar, GFALSE, GFALSE, 0);

        let canvas = gtk_drawing_area_new();
        gtk_widget_set_size_request(canvas, 640, 400);
        gtk_widget_set_can_focus(canvas, GTRUE);
        gtk_widget_add_events(canvas, GDK_KEY_PRESS_MASK | GDK_BUTTON_PRESS_MASK);
        gtk_box_pack_start(win.content_box, canvas, GTRUE, GTRUE, 2);

        connect_signal(
            canvas,
            "draw",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
                GCallback,
            >(on_screen_draw),
            std::ptr::null_mut(),
        );
        connect_signal(
            win.window,
            "key-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventKey, gpointer) -> gboolean,
                GCallback,
            >(on_screen_key),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_clear,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_clear_screen,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_font,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_toggle_font,
            ),
            std::ptr::null_mut(),
        );

        g_timeout_add(500, on_screen_blink_tick, std::ptr::null_mut());

        Self {
            win,
            canvas,
            status_lbl,
            font_scale: 1.0,
            cursor_blink: true,
        }
    }

    pub unsafe fn refresh(&self, mode: u8, status: CpuStatus) {
        let mode_str = if mode == 0x13 {
            "Mode: 13h (320x200 256-color VGA)"
        } else {
            "Mode: 03h (80x25 CGA Text)"
        };
        let wait_str = if status == CpuStatus::WaitingKey {
            " | WAITING FOR INPUT (type in this window)"
        } else {
            " | Ready"
        };
        set_label_text(self.status_lbl, &format!("{}{}", mode_str, wait_str));
        gtk_widget_queue_draw(self.canvas);
    }
}

unsafe extern "C" fn on_clear_screen(_btn: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let base = phys_addr(0xB800, 0);
        for i in 0..(80 * 25) {
            app.cpu.ram[base + i * 2] = b' ';
            app.cpu.ram[base + i * 2 + 1] = 0x07;
        }
        if let Some(c) = app.cpu.screen.cursors.get_mut(0) {
            c.row = 0;
            c.col = 0;
        }
        app.cpu.screen.text_version += 1;
        app.refresh_all();
    });
}

unsafe extern "C" fn on_screen_blink_tick(_data: gpointer) -> gboolean {
    with_app_mut(|app| {
        if app.screen_win.win.is_visible() {
            app.screen_win.cursor_blink = !app.screen_win.cursor_blink;
            gtk_widget_queue_draw(app.screen_win.canvas);
        }
    });
    GTRUE
}

unsafe extern "C" fn on_toggle_font(_btn: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        app.screen_win.font_scale = if app.screen_win.font_scale < 1.2 {
            1.25
        } else {
            1.0
        };
        let sw = (640.0 * app.screen_win.font_scale) as libc::c_int;
        let sh = (400.0 * app.screen_win.font_scale) as libc::c_int;
        gtk_widget_set_size_request(app.screen_win.canvas, sw, sh);
        gtk_widget_queue_draw(app.screen_win.canvas);
    });
}

unsafe extern "C" fn on_screen_key(
    _w: *mut GtkWidget,
    ev: *mut GdkEventKey,
    _data: gpointer,
) -> gboolean {
    let keyval = (*ev).keyval;
    let (ascii, scancode) = match keyval {
        0xFF0D | 0xFF8D => (0x0D, 0x1C), // Return / KP_Enter
        0xFF08 => (0x08, 0x0E),          // BackSpace
        0xFF1B => (0x1B, 0x01),          // Escape
        0xFF09 => (0x09, 0x0F),          // Tab
        0xFF52 => (0x00, 0x48),          // Up
        0xFF54 => (0x00, 0x50),          // Down
        0xFF51 => (0x00, 0x4B),          // Left
        0xFF53 => (0x00, 0x4D),          // Right
        v @ 0xFFB0..=0xFFB9 => (b'0' + (v - 0xFFB0) as u8, 0x00), // Numpad 0..9
        v if (0x20..=0x7E).contains(&v) => (v as u8, 0x00),
        _ => return GFALSE,
    };
    with_app_mut(|app| {
        let was_waiting = app.cpu.status == CpuStatus::WaitingKey;
        app.cpu.push_key(ascii, scancode);
        if was_waiting {
            if app.resume_after_key {
                app.resume_after_key = false;
                app.start_running();
                app.refresh_all();
            } else {
                app.step_once_and_tick();
            }
        }
    });
    GTRUE
}

unsafe extern "C" fn on_screen_draw(
    widget: *mut GtkWidget,
    cr: *mut cairo_t,
    _data: gpointer,
) -> gboolean {
    let alloc_w = gtk_widget_get_allocated_width(widget).max(320) as f64;
    let alloc_h = gtk_widget_get_allocated_height(widget).max(200) as f64;

    cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
    cairo_rectangle(cr, 0.0, 0.0, alloc_w, alloc_h);
    cairo_fill(cr);

    with_app(|app| {
        if app.cpu.screen.mode == 0x13 {
            // VGA Mode 13h: 320x200 256-color framebuffer at A000:0000
            let base = phys_addr(0xA000, 0);
            let px_w = alloc_w / 320.0;
            let px_h = alloc_h / 200.0;
            for y in 0..200 {
                for x in 0..320 {
                    let idx = app.cpu.ram[base + y * 320 + x];
                    if idx == 0 {
                        continue;
                    }
                    let (r, g, b) = vga_palette_rgb(idx);
                    cairo_set_source_rgb(cr, r, g, b);
                    cairo_rectangle(cr, x as f64 * px_w, y as f64 * px_h, px_w + 0.3, px_h + 0.3);
                    cairo_fill(cr);
                }
            }
        } else {
            // CGA 80x25 16-color text mode at B800:0000
            let cols = app.cpu.screen.cols.max(40) as usize;
            let rows = app.cpu.screen.rows.max(25) as usize;
            let cell_w = alloc_w / cols as f64;
            let cell_h = alloc_h / rows as f64;
            let base = phys_addr(0xB800, (app.cpu.screen.active_page as u16) * 0x1000);

            for r in 0..rows {
                for c in 0..cols {
                    let off = base + (r * cols + c) * 2;
                    let ch = app.cpu.ram[off];
                    let attr = app.cpu.ram[off + 1];
                    let fg = CGA_PALETTE[(attr & 0x0F) as usize];
                    let bg = CGA_PALETTE[((attr >> 4) & 0x07) as usize];
                    draw_cp437_char(
                        cr,
                        ch,
                        c as f64 * cell_w,
                        r as f64 * cell_h,
                        cell_w,
                        cell_h,
                        fg,
                        bg,
                    );
                }
            }

            // Hardware cursor
            if app.cpu.screen.cursor_visible && app.screen_win.cursor_blink {
                if let Some(cur) = app.cpu.screen.cursors.get(app.cpu.screen.active_page as usize) {
                    let cx = cur.col as f64 * cell_w;
                    let cy = (cur.row as f64 + 0.82) * cell_h;
                    cairo_set_source_rgb(cr, 0.85, 0.85, 0.85);
                    cairo_rectangle(cr, cx, cy, cell_w, cell_h * 0.18);
                    cairo_fill(cr);
                }
            }
        }
    });
    GFALSE
}

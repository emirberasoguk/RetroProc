//! All 8 Separate Native Win95 Virtual Device Windows (`device_windows.rs`):
//! 1. `LED_Display.exe (port 199)`
//! 2. `Traffic_Lights.exe (port 4)`
//! 3. `Stepper_motor.exe (port 7)`
//! 4. `Thermometer.exe (ports 125, 127)`
//! 5. `Robot.exe (ports 9, 10, 11)`
//! 6. `Printer.exe (port 130)`
//! 7. `Simple.exe (ports 110, 112)`
//! 8. `VGA_STATE.exe`

use crate::devices::{robot_cell, VirtualDeviceId};
use crate::gui::cp437_font::vga_palette_rgb;
use crate::gui::gtk_ffi::*;
use crate::gui::win95_theme::Win95Window;
use crate::gui::{with_app, with_app_mut};
use std::f64::consts::PI;

pub struct DeviceWindows {
    pub led_win: Win95Window,
    pub led_canvas: *mut GtkWidget,

    pub traffic_win: Win95Window,
    pub traffic_canvas: *mut GtkWidget,

    pub stepper_win: Win95Window,
    pub stepper_canvas: *mut GtkWidget,
    pub stepper_info: *mut GtkWidget,

    pub thermo_win: Win95Window,
    pub thermo_canvas: *mut GtkWidget,
    pub thermo_air_entry: *mut GtkWidget,
    pub thermo_info: *mut GtkWidget,

    pub robot_win: Win95Window,
    pub robot_canvas: *mut GtkWidget,
    pub robot_info: *mut GtkWidget,

    pub printer_win: Win95Window,
    pub printer_tv: *mut GtkWidget,
    pub printer_info: *mut GtkWidget,

    pub simple_win: Win95Window,
    pub simple_b110_entry: *mut GtkWidget,
    pub simple_w112_entry: *mut GtkWidget,
    pub simple_info: *mut GtkWidget,

    pub vga_win: Win95Window,
    pub vga_canvas: *mut GtkWidget,
    pub vga_info: *mut GtkWidget,
}

impl DeviceWindows {
    pub unsafe fn new(on_state_change: fn()) -> Self {
        // 1. LED Display
        let led_win = Win95Window::new(
            "dev_led",
            "LED_Display.exe (port 199)",
            340,
            150,
            false,
            Some(on_state_change),
        );
        let led_canvas = gtk_drawing_area_new();
        gtk_widget_set_size_request(led_canvas, 320, 100);
        gtk_box_pack_start(led_win.content_box, led_canvas, GTRUE, GTRUE, 4);
        connect_signal(
            led_canvas,
            "draw",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
                GCallback,
            >(on_led_draw),
            std::ptr::null_mut(),
        );

        // 2. Traffic Lights
        let traffic_win = Win95Window::new(
            "dev_traffic",
            "Traffic_Lights.exe (port 4)",
            300,
            290,
            false,
            Some(on_state_change),
        );
        let traffic_canvas = gtk_drawing_area_new();
        gtk_widget_set_size_request(traffic_canvas, 260, 230);
        gtk_box_pack_start(traffic_win.content_box, traffic_canvas, GTRUE, GTRUE, 4);
        connect_signal(
            traffic_canvas,
            "draw",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
                GCallback,
            >(on_traffic_draw),
            std::ptr::null_mut(),
        );

        // 3. Stepper Motor
        let stepper_win = Win95Window::new(
            "dev_stepper",
            "Stepper_motor.exe (port 7)",
            300,
            300,
            false,
            Some(on_state_change),
        );
        let stepper_canvas = gtk_drawing_area_new();
        gtk_widget_set_size_request(stepper_canvas, 260, 210);
        gtk_box_pack_start(stepper_win.content_box, stepper_canvas, GTRUE, GTRUE, 4);
        let st_bar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        let btn_cw = new_button("Step CW");
        let btn_ccw = new_button("Step CCW");
        let stepper_info = new_label("Ready | Steps: 0");
        gtk_box_pack_start(st_bar, btn_cw, GFALSE, GFALSE, 2);
        gtk_box_pack_start(st_bar, btn_ccw, GFALSE, GFALSE, 2);
        gtk_box_pack_start(st_bar, stepper_info, GTRUE, GTRUE, 2);
        gtk_box_pack_start(stepper_win.content_box, st_bar, GFALSE, GFALSE, 2);
        connect_signal(
            stepper_canvas,
            "draw",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
                GCallback,
            >(on_stepper_draw),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_cw,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_stepper_cw,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_ccw,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_stepper_ccw,
            ),
            std::ptr::null_mut(),
        );

        // 4. Thermometer
        let thermo_win = Win95Window::new(
            "dev_thermo",
            "Thermometer.exe (ports 125, 127)",
            280,
            340,
            false,
            Some(on_state_change),
        );
        let thermo_canvas = gtk_drawing_area_new();
        gtk_widget_set_size_request(thermo_canvas, 240, 230);
        gtk_box_pack_start(thermo_win.content_box, thermo_canvas, GTRUE, GTRUE, 4);
        let th_bar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        let thermo_air_entry = gtk_entry_new();
        gtk_entry_set_width_chars(thermo_air_entry, 4);
        set_entry_text(thermo_air_entry, "0");
        let btn_air_set = new_button("Set Air");
        let btn_heater = new_button("Heater On/Off");
        gtk_box_pack_start(th_bar, new_label("Air °C:"), GFALSE, GFALSE, 2);
        gtk_box_pack_start(th_bar, thermo_air_entry, GFALSE, GFALSE, 2);
        gtk_box_pack_start(th_bar, btn_air_set, GFALSE, GFALSE, 2);
        gtk_box_pack_start(th_bar, btn_heater, GFALSE, GFALSE, 2);
        gtk_box_pack_start(thermo_win.content_box, th_bar, GFALSE, GFALSE, 2);
        let thermo_info = new_label("Temp: 0°C (Air: 0°C) | Heater: ON");
        add_class(thermo_info, "win95-status");
        gtk_box_pack_start(thermo_win.content_box, thermo_info, GFALSE, GFALSE, 2);
        connect_signal(
            thermo_canvas,
            "draw",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
                GCallback,
            >(on_thermo_draw),
            std::ptr::null_mut(),
        );
        connect_signal(
            thermo_air_entry,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_thermo_air,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_air_set,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_thermo_air,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_heater,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_thermo_heater,
            ),
            std::ptr::null_mut(),
        );

        // 5. Robot
        let robot_win = Win95Window::new(
            "dev_robot",
            "Robot.exe (ports 9, 10, 11)",
            340,
            290,
            false,
            Some(on_state_change),
        );
        let robot_canvas = gtk_drawing_area_new();
        gtk_widget_set_size_request(robot_canvas, 288, 192);
        gtk_widget_add_events(robot_canvas, GDK_BUTTON_PRESS_MASK);
        gtk_box_pack_start(robot_win.content_box, robot_canvas, GTRUE, GTRUE, 4);
        let rbar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        let btn_r_rand = new_button("Randomize");
        let btn_r_reset = new_button("Reset Map");
        let robot_info = new_label("Pos: (0,0) Dir: 0°");
        gtk_box_pack_start(rbar, btn_r_rand, GFALSE, GFALSE, 2);
        gtk_box_pack_start(rbar, btn_r_reset, GFALSE, GFALSE, 2);
        gtk_box_pack_start(rbar, robot_info, GTRUE, GTRUE, 2);
        gtk_box_pack_start(robot_win.content_box, rbar, GFALSE, GFALSE, 2);
        connect_signal(
            robot_canvas,
            "draw",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
                GCallback,
            >(on_robot_draw),
            std::ptr::null_mut(),
        );
        connect_signal(
            robot_canvas,
            "button-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventButton, gpointer) -> gboolean,
                GCallback,
            >(on_robot_click),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_r_rand,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_robot_rand,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_r_reset,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_robot_reset,
            ),
            std::ptr::null_mut(),
        );

        // 6. Printer
        let printer_win = Win95Window::new(
            "dev_printer",
            "Printer.exe (port 130)",
            460,
            300,
            false,
            Some(on_state_change),
        );
        let sw_p = gtk_scrolled_window_new(std::ptr::null_mut(), std::ptr::null_mut());
        gtk_scrolled_window_set_policy(sw_p, GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
        add_class(sw_p, "win95-sunken");
        let printer_tv = gtk_text_view_new();
        gtk_text_view_set_monospace(printer_tv, GTRUE);
        gtk_text_view_set_editable(printer_tv, GFALSE);
        gtk_container_add(sw_p, printer_tv);
        gtk_box_pack_start(printer_win.content_box, sw_p, GTRUE, GTRUE, 4);
        let pbar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        let btn_p_clear = new_button("Tear Off / Clear Page");
        let printer_info = new_label("Pages: 1 | Chars: 0");
        gtk_box_pack_start(pbar, btn_p_clear, GFALSE, GFALSE, 2);
        gtk_box_pack_start(pbar, printer_info, GTRUE, GTRUE, 2);
        gtk_box_pack_start(printer_win.content_box, pbar, GFALSE, GFALSE, 2);
        connect_signal(
            btn_p_clear,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_printer_clear,
            ),
            std::ptr::null_mut(),
        );

        // 7. Simple I/O
        let simple_win = Win95Window::new(
            "dev_simple",
            "Simple.exe (ports 110, 112)",
            340,
            190,
            false,
            Some(on_state_change),
        );
        let sg = gtk_grid_new();
        gtk_grid_set_row_spacing(sg, 6);
        gtk_grid_set_column_spacing(sg, 6);
        gtk_container_set_border_width(sg, 8);
        let simple_b110_entry = gtk_entry_new();
        set_entry_text(simple_b110_entry, "00");
        let btn_w110 = new_button("Write Port 110");
        let simple_w112_entry = gtk_entry_new();
        set_entry_text(simple_w112_entry, "0000");
        let btn_w112 = new_button("Write Port 112");
        let simple_info = new_label("Port 110: 00h | Port 112: 0000h");
        gtk_grid_attach(sg, new_label("Port 110 (Byte Hex):"), 0, 0, 1, 1);
        gtk_grid_attach(sg, simple_b110_entry, 1, 0, 1, 1);
        gtk_grid_attach(sg, btn_w110, 2, 0, 1, 1);
        gtk_grid_attach(sg, new_label("Port 112 (Word Hex):"), 0, 1, 1, 1);
        gtk_grid_attach(sg, simple_w112_entry, 1, 1, 1, 1);
        gtk_grid_attach(sg, btn_w112, 2, 1, 1, 1);
        gtk_grid_attach(sg, simple_info, 0, 2, 3, 1);
        gtk_box_pack_start(simple_win.content_box, sg, GTRUE, GTRUE, 4);
        connect_signal(
            simple_b110_entry,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_simple_w110,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_w110,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_simple_w110,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            simple_w112_entry,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_simple_w112,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_w112,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_simple_w112,
            ),
            std::ptr::null_mut(),
        );

        // 8. VGA_STATE
        let vga_win = Win95Window::new(
            "dev_vga",
            "VGA_STATE.exe",
            360,
            340,
            false,
            Some(on_state_change),
        );
        let vga_canvas = gtk_drawing_area_new();
        gtk_widget_set_size_request(vga_canvas, 320, 256);
        gtk_box_pack_start(vga_win.content_box, vga_canvas, GTRUE, GTRUE, 4);
        let vga_info = new_label("Mode: 03h | Port 3DAh: 00h");
        add_class(vga_info, "win95-status");
        gtk_box_pack_start(vga_win.content_box, vga_info, GFALSE, GFALSE, 2);
        connect_signal(
            vga_canvas,
            "draw",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
                GCallback,
            >(on_vga_draw),
            std::ptr::null_mut(),
        );

        Self {
            led_win,
            led_canvas,
            traffic_win,
            traffic_canvas,
            stepper_win,
            stepper_canvas,
            stepper_info,
            thermo_win,
            thermo_canvas,
            thermo_air_entry,
            thermo_info,
            robot_win,
            robot_canvas,
            robot_info,
            printer_win,
            printer_tv,
            printer_info,
            simple_win,
            simple_b110_entry,
            simple_w112_entry,
            simple_info,
            vga_win,
            vga_canvas,
            vga_info,
        }
    }

    pub unsafe fn is_device_visible(&self, id: VirtualDeviceId) -> bool {
        match id {
            VirtualDeviceId::LedDisplay => self.led_win.is_visible(),
            VirtualDeviceId::TrafficLights => self.traffic_win.is_visible(),
            VirtualDeviceId::StepperMotor => self.stepper_win.is_visible(),
            VirtualDeviceId::Thermometer => self.thermo_win.is_visible(),
            VirtualDeviceId::Robot => self.robot_win.is_visible(),
            VirtualDeviceId::Printer => self.printer_win.is_visible(),
            VirtualDeviceId::Simple => self.simple_win.is_visible(),
            VirtualDeviceId::VgaState => self.vga_win.is_visible(),
        }
    }

    pub fn window_for(&self, id: VirtualDeviceId) -> &Win95Window {
        match id {
            VirtualDeviceId::LedDisplay => &self.led_win,
            VirtualDeviceId::TrafficLights => &self.traffic_win,
            VirtualDeviceId::StepperMotor => &self.stepper_win,
            VirtualDeviceId::Thermometer => &self.thermo_win,
            VirtualDeviceId::Robot => &self.robot_win,
            VirtualDeviceId::Printer => &self.printer_win,
            VirtualDeviceId::Simple => &self.simple_win,
            VirtualDeviceId::VgaState => &self.vga_win,
        }
    }

    pub unsafe fn open_device(&self, id: VirtualDeviceId) {
        self.window_for(id).present();
    }

    pub unsafe fn present_device(&self, id: VirtualDeviceId) {
        self.window_for(id).present();
    }

    pub unsafe fn hide_all(&self) {
        for id in [
            VirtualDeviceId::LedDisplay,
            VirtualDeviceId::TrafficLights,
            VirtualDeviceId::StepperMotor,
            VirtualDeviceId::Thermometer,
            VirtualDeviceId::Robot,
            VirtualDeviceId::Printer,
            VirtualDeviceId::Simple,
            VirtualDeviceId::VgaState,
        ] {
            if self.is_device_visible(id) {
                self.window_for(id).hide();
            }
        }
    }

    pub unsafe fn refresh_all(&self, dm: &crate::devices::DeviceManager, cpu: &crate::cpu::Cpu8086) {
        gtk_widget_queue_draw(self.led_canvas);
        gtk_widget_queue_draw(self.traffic_canvas);
        gtk_widget_queue_draw(self.stepper_canvas);
        gtk_widget_queue_draw(self.thermo_canvas);
        gtk_widget_queue_draw(self.robot_canvas);
        gtk_widget_queue_draw(self.vga_canvas);

        set_label_text(
            self.stepper_info,
            &format!(
                "{} | {} | Steps: {}",
                if dm.stepper_motor.ready { "Ready" } else { "Busy" },
                dm.stepper_motor.direction_text(),
                dm.stepper_motor.step_count
            ),
        );
        set_label_text(
            self.thermo_info,
            &format!(
                "Temp: {}°C (Air: {}°C) | Heater: {}",
                dm.thermometer.temperature,
                dm.thermometer.air_temperature,
                if dm.thermometer.is_flame { "ON" } else { "OFF" }
            ),
        );
        set_label_text(
            self.robot_info,
            &format!(
                "Pos: ({},{}) Dir: {}° Cmd: {:02X}h",
                dm.robot.robot_x,
                dm.robot.robot_y,
                dm.robot.direction,
                dm.robot.command_register
            ),
        );
        set_text_view_text(self.printer_tv, &dm.printer.text());
        set_label_text(
            self.printer_info,
            &format!(
                "Pages: {} | Chars: {}",
                dm.printer.page_count, dm.printer.total_chars
            ),
        );
        set_label_text(
            self.simple_info,
            &format!(
                "Port 110: {:02X}h ({}) | Port 112: {:04X}h ({} / {})",
                dm.simple.byte110,
                dm.simple.byte110,
                dm.simple.word112,
                dm.simple.word112,
                dm.simple.signed_word112
            ),
        );
        set_label_text(
            self.vga_info,
            &format!(
                "Mode: {:02X}h | Page: {} | Port 3DAh: {:02X}h",
                cpu.screen.mode, cpu.screen.active_page, dm.vga_state.value
            ),
        );
    }
}

unsafe fn draw_7seg_digit(cr: *mut cairo_t, digit: u8, x: f64, y: f64, w: f64, h: f64) {
    // Segments: a(top), b(tr), c(br), d(bot), e(bl), f(tl), g(mid)
    let mask: u8 = match digit {
        0 => 0b0111111,
        1 => 0b0000110,
        2 => 0b1011011,
        3 => 0b1001111,
        4 => 0b1100110,
        5 => 0b1101101,
        6 => 0b1111101,
        7 => 0b0000111,
        8 => 0b1111111,
        9 => 0b1101111,
        0xFE => 0b1000000, // minus sign '-'
        _ => 0,
    };
    let t = 4.0;
    let half = h / 2.0;
    let segs = [
        (x + t, y, w - 2.0 * t, t),                     // a
        (x + w - t, y + t, t, half - 1.5 * t),          // b
        (x + w - t, y + half + 0.5 * t, t, half - 1.5 * t), // c
        (x + t, y + h - t, w - 2.0 * t, t),             // d
        (x, y + half + 0.5 * t, t, half - 1.5 * t),     // e
        (x, y + t, t, half - 1.5 * t),                  // f
        (x + t, y + half - t / 2.0, w - 2.0 * t, t),    // g
    ];
    for (i, &(sx, sy, sw, sh)) in segs.iter().enumerate() {
        if (mask & (1 << i)) != 0 {
            cairo_set_source_rgb(cr, 1.0, 0.15, 0.15);
        } else {
            cairo_set_source_rgb(cr, 0.22, 0.05, 0.05);
        }
        cairo_rectangle(cr, sx, sy, sw, sh);
        cairo_fill(cr);
    }
}

unsafe fn draw_binary_bit_strip(cr: *mut cairo_t, x: f64, y: f64, val: u16, bits: usize) {
    cairo_set_font(cr, crate::platform::mono_font_family(), 9.5, true);
    let box_w = 12.0;
    for i in 0..bits {
        let bit = bits - 1 - i;
        let on = (val & (1 << bit)) != 0;
        let bx = x + (i as f64) * (box_w + 1.0);
        if on {
            cairo_set_source_rgb(cr, 0.85, 0.12, 0.12);
        } else {
            cairo_set_source_rgb(cr, 0.14, 0.28, 0.72);
        }
        cairo_rectangle(cr, bx, y, box_w, 13.0);
        cairo_fill(cr);
        cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
        cairo_text(cr, bx + 2.5, y + 10.0, if on { "1" } else { "0" });
    }
}

unsafe extern "C" fn on_led_draw(
    widget: *mut GtkWidget,
    cr: *mut cairo_t,
    _data: gpointer,
) -> gboolean {
    let w = gtk_widget_get_allocated_width(widget).max(300) as f64;
    let h = gtk_widget_get_allocated_height(widget).max(90) as f64;
    cairo_set_source_rgb(cr, 0.06, 0.06, 0.06);
    cairo_rectangle(cr, 0.0, 0.0, w, h);
    cairo_fill(cr);

    with_app(|app| {
        let led = &app.devices.led_display;
        let dw = (w - 40.0) / 6.0;
        let dh = h - 24.0;
        if led.is_negative {
            draw_7seg_digit(cr, 0xFE, 12.0, 12.0, dw - 6.0, dh);
        } else {
            draw_7seg_digit(cr, 0xFF, 12.0, 12.0, dw - 6.0, dh);
        }
        for (i, &d) in led.digits.iter().enumerate() {
            draw_7seg_digit(cr, d, 12.0 + (i + 1) as f64 * dw, 12.0, dw - 6.0, dh - 14.0);
        }
        draw_binary_bit_strip(cr, 12.0, h - 16.0, led.value as u16, 16);
    });
    GFALSE
}

unsafe extern "C" fn on_traffic_draw(
    widget: *mut GtkWidget,
    cr: *mut cairo_t,
    _data: gpointer,
) -> gboolean {
    let w = gtk_widget_get_allocated_width(widget).max(218) as f64;
    let h = gtk_widget_get_allocated_height(widget).max(194) as f64;
    // Green grass background
    cairo_set_source_rgb(cr, 0.2, 0.55, 0.2);
    cairo_rectangle(cr, 0.0, 0.0, w, h);
    cairo_fill(cr);

    // Asphalt roads
    cairo_set_source_rgb(cr, 0.25, 0.25, 0.28);
    cairo_rectangle(cr, w * 0.35, 0.0, w * 0.30, h);
    cairo_rectangle(cr, 0.0, h * 0.35, w, h * 0.30);
    cairo_fill(cr);

    with_app(|app| {
        let tl = &app.devices.traffic_lights;
        let lamp_coords = [
            // North (bits 0..2: R, Y, G)
            (w * 0.30, h * 0.18, (1.0, 0.1, 0.1)),
            (w * 0.30, h * 0.24, (1.0, 0.9, 0.1)),
            (w * 0.30, h * 0.30, (0.1, 1.0, 0.1)),
            // East (bits 3..5)
            (w * 0.72, h * 0.30, (1.0, 0.1, 0.1)),
            (w * 0.78, h * 0.30, (1.0, 0.9, 0.1)),
            (w * 0.84, h * 0.30, (0.1, 1.0, 0.1)),
            // South (bits 6..8)
            (w * 0.70, h * 0.70, (1.0, 0.1, 0.1)),
            (w * 0.70, h * 0.76, (1.0, 0.9, 0.1)),
            (w * 0.70, h * 0.82, (0.1, 1.0, 0.1)),
            // West (bits 9..11)
            (w * 0.16, h * 0.70, (1.0, 0.1, 0.1)),
            (w * 0.22, h * 0.70, (1.0, 0.9, 0.1)),
            (w * 0.28, h * 0.70, (0.1, 1.0, 0.1)),
        ];
        for (bit, &(lx, ly, col)) in lamp_coords.iter().enumerate() {
            let on = tl.is_lamp_on(bit as u8);
            if on {
                cairo_set_source_rgb(cr, col.0, col.1, col.2);
            } else {
                cairo_set_source_rgb(cr, col.0 * 0.2, col.1 * 0.2, col.2 * 0.2);
            }
            cairo_arc(cr, lx, ly, 6.0, 0.0, 2.0 * PI);
            cairo_fill(cr);
        }

        // Draw cars scaled from 218x194 canvas
        let sx = w / 218.0;
        let sy = h / 194.0;
        cairo_set_source_rgb(cr, 0.95, 0.85, 0.15);
        for c in [&tl.cars.b_t, &tl.cars.r_l, &tl.cars.t_b, &tl.cars.l_r] {
            cairo_rectangle(
                cr,
                c.left as f64 * sx,
                c.top as f64 * sy,
                c.width as f64 * sx,
                c.height as f64 * sy,
            );
            cairo_fill(cr);
        }
        draw_binary_bit_strip(cr, 6.0, h - 16.0, tl.word_value, 12);
    });
    GFALSE
}

unsafe extern "C" fn on_stepper_draw(
    widget: *mut GtkWidget,
    cr: *mut cairo_t,
    _data: gpointer,
) -> gboolean {
    let w = gtk_widget_get_allocated_width(widget).max(220) as f64;
    let h = gtk_widget_get_allocated_height(widget).max(180) as f64;
    cairo_set_source_rgb(cr, 0.75, 0.75, 0.75);
    cairo_rectangle(cr, 0.0, 0.0, w, h);
    cairo_fill(cr);

    let cx = w / 2.0;
    let cy = h / 2.0;
    let r = (w.min(h) * 0.36).max(30.0);

    cairo_set_source_rgb(cr, 0.92, 0.92, 0.92);
    cairo_arc(cr, cx, cy, r, 0.0, 2.0 * PI);
    cairo_fill(cr);
    cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
    cairo_set_line_width(cr, 2.0);
    cairo_arc(cr, cx, cy, r, 0.0, 2.0 * PI);
    cairo_stroke(cr);

    with_app(|app| {
        let sm = &app.devices.stepper_motor;
        let angle = (sm.dot_pos as f64 / 32.0) * 2.0 * PI - PI / 2.0;
        let dx = cx + r * 0.82 * angle.cos();
        let dy = cy + r * 0.82 * angle.sin();
        cairo_set_source_rgb(cr, 0.0, 0.75, 0.0);
        cairo_set_line_width(cr, 4.0);
        cairo_move_to(cr, cx, cy);
        cairo_line_to(cr, dx, dy);
        cairo_stroke(cr);

        // 3 magnets around stator
        for m in 0..3 {
            let ma = (m as f64 / 3.0) * 2.0 * PI - PI / 2.0;
            let mx = cx + (r + 14.0) * ma.cos();
            let my = cy + (r + 14.0) * ma.sin();
            if (sm.coil_bits & (1 << m)) != 0 {
                cairo_set_source_rgb(cr, 1.0, 0.15, 0.15);
            } else {
                cairo_set_source_rgb(cr, 0.2, 0.2, 0.75);
            }
            cairo_arc(cr, mx, my, 8.0, 0.0, 2.0 * PI);
            cairo_fill(cr);
        }
        draw_binary_bit_strip(cr, 8.0, h - 16.0, sm.coil_bits as u16, 8);
    });
    GFALSE
}

unsafe extern "C" fn on_stepper_cw(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let seq = [0x01u8, 0x03, 0x02, 0x06, 0x04];
        let next = seq[(app.devices.stepper_motor.step_count as usize) % seq.len()];
        app.cpu.port_bus.write_byte(7, next);
        app.devices.stepper_motor.tick_once(&mut app.cpu.port_bus);
        app.dev_wins.refresh_all(&app.devices, &app.cpu);
    });
}

unsafe extern "C" fn on_stepper_ccw(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let seq = [0x04u8, 0x06, 0x02, 0x03, 0x01];
        let next = seq[(app.devices.stepper_motor.step_count as usize) % seq.len()];
        app.cpu.port_bus.write_byte(7, next);
        app.devices.stepper_motor.tick_once(&mut app.cpu.port_bus);
        app.dev_wins.refresh_all(&app.devices, &app.cpu);
    });
}

unsafe extern "C" fn on_thermo_draw(
    widget: *mut GtkWidget,
    cr: *mut cairo_t,
    _data: gpointer,
) -> gboolean {
    let w = gtk_widget_get_allocated_width(widget).max(200) as f64;
    let h = gtk_widget_get_allocated_height(widget).max(180) as f64;
    cairo_set_source_rgb(cr, 0.9, 0.9, 0.9);
    cairo_rectangle(cr, 0.0, 0.0, w, h);
    cairo_fill(cr);

    with_app(|app| {
        let th = &app.devices.thermometer;
        // Thermometer tube
        let tx = w * 0.35;
        let ty = 20.0;
        let tw = 24.0;
        let th_px = h - 60.0;
        cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
        cairo_rectangle(cr, tx, ty, tw, th_px);
        cairo_fill(cr);
        cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
        cairo_set_line_width(cr, 2.0);
        cairo_rectangle(cr, tx, ty, tw, th_px);
        cairo_stroke(cr);

        let frac = ((th.temperature as f64 + 65.0) / 185.0).clamp(0.0, 1.0);
        let fill_h = th_px * frac;
        cairo_set_source_rgb(cr, 0.9, 0.1, 0.1);
        cairo_rectangle(cr, tx + 3.0, ty + th_px - fill_h, tw - 6.0, fill_h);
        cairo_fill(cr);
        cairo_arc(cr, tx + tw / 2.0, ty + th_px + 10.0, 16.0, 0.0, 2.0 * PI);
        cairo_fill(cr);

        // Heater flame
        if th.is_flame {
            cairo_set_source_rgb(cr, 1.0, 0.55, 0.0);
            cairo_arc(cr, w * 0.72, h * 0.65, 22.0, 0.0, 2.0 * PI);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 1.0, 0.95, 0.2);
            cairo_arc(cr, w * 0.72, h * 0.65, 11.0, 0.0, 2.0 * PI);
            cairo_fill(cr);
        }

        cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
        cairo_set_font(cr, crate::platform::mono_font_family(), 12.0, true);
        cairo_text(cr, w * 0.55, 40.0, &format!("{} °C", th.temperature));
        cairo_text(
            cr,
            w * 0.55,
            62.0,
            if th.is_flame { "HEATER ON" } else { "HEATER OFF" },
        );
    });
    GFALSE
}

unsafe extern "C" fn on_thermo_air(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        if let Ok(t) = get_entry_text(app.dev_wins.thermo_air_entry).trim().parse::<i8>() {
            app.devices.thermometer.set_air_temperature(t);
            app.dev_wins.refresh_all(&app.devices, &app.cpu);
        }
    });
}

unsafe extern "C" fn on_thermo_heater(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        app.devices.thermometer.toggle_flame(&mut app.cpu.port_bus);
        app.dev_wins.refresh_all(&app.devices, &app.cpu);
    });
}

unsafe extern "C" fn on_robot_draw(
    widget: *mut GtkWidget,
    cr: *mut cairo_t,
    _data: gpointer,
) -> gboolean {
    let w = gtk_widget_get_allocated_width(widget).max(288) as f64;
    let h = gtk_widget_get_allocated_height(widget).max(192) as f64;
    let cw = w / 9.0;
    let ch = h / 6.0;

    with_app(|app| {
        let rb = &app.devices.robot;
        for y in 0..6 {
            for x in 0..9 {
                let cell = rb.get_cell(x, y);
                let px = x as f64 * cw;
                let py = y as f64 * ch;
                match cell {
                    robot_cell::WALL => cairo_set_source_rgb(cr, 0.35, 0.25, 0.15),
                    robot_cell::LAMP_ON => cairo_set_source_rgb(cr, 1.0, 0.92, 0.2),
                    robot_cell::LAMP_OFF => cairo_set_source_rgb(cr, 0.55, 0.55, 0.45),
                    _ => cairo_set_source_rgb(cr, 0.95, 0.95, 0.95),
                }
                cairo_rectangle(cr, px, py, cw, ch);
                cairo_fill(cr);
                cairo_set_source_rgb(cr, 0.7, 0.7, 0.7);
                cairo_set_line_width(cr, 1.0);
                cairo_rectangle(cr, px, py, cw, ch);
                cairo_stroke(cr);
            }
        }
        // Robot body
        let rx = (rb.robot_x as f64 + 0.5) * cw;
        let ry = (rb.robot_y as f64 + 0.5) * ch;
        cairo_set_source_rgb(cr, 0.1, 0.35, 0.85);
        cairo_arc(cr, rx, ry, cw.min(ch) * 0.36, 0.0, 2.0 * PI);
        cairo_fill(cr);
        draw_binary_bit_strip(cr, 8.0, h - 16.0, rb.command_register as u16, 8);
        // Direction nose
        let rad = (rb.direction as f64 - 90.0).to_radians();
        cairo_set_source_rgb(cr, 1.0, 1.0, 0.0);
        cairo_set_line_width(cr, 3.0);
        cairo_move_to(cr, rx, ry);
        cairo_line_to(
            cr,
            rx + rad.cos() * cw * 0.36,
            ry + rad.sin() * ch * 0.36,
        );
        cairo_stroke(cr);
    });
    GFALSE
}

unsafe extern "C" fn on_robot_click(
    widget: *mut GtkWidget,
    ev: *mut GdkEventButton,
    _data: gpointer,
) -> gboolean {
    let w = gtk_widget_get_allocated_width(widget).max(288) as f64;
    let h = gtk_widget_get_allocated_height(widget).max(192) as f64;
    let gx = (((*ev).x / (w / 9.0)) as i32).clamp(0, 8);
    let gy = (((*ev).y / (h / 6.0)) as i32).clamp(0, 5);
    with_app_mut(|app| {
        app.devices.robot.cycle_cell(gx, gy);
        app.dev_wins.refresh_all(&app.devices, &app.cpu);
    });
    GTRUE
}

unsafe extern "C" fn on_robot_rand(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let seed = (app.cpu.step_count as usize).wrapping_add(13);
        for y in 0..6 {
            for x in 0..9 {
                if x == app.devices.robot.robot_x && y == app.devices.robot.robot_y {
                    continue;
                }
                let v = (x as usize * 7 + y as usize * 13 + seed) % 7;
                let cell = match v {
                    0 => robot_cell::WALL,
                    1 => robot_cell::LAMP_OFF,
                    _ => robot_cell::EMPTY,
                };
                app.devices.robot.set_cell(x, y, cell);
            }
        }
        app.dev_wins.refresh_all(&app.devices, &app.cpu);
    });
}

unsafe extern "C" fn on_robot_reset(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        app.devices.robot.reset_map(&mut app.cpu.port_bus);
        app.dev_wins.refresh_all(&app.devices, &app.cpu);
    });
}

unsafe extern "C" fn on_printer_clear(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        app.devices.printer.clear();
        app.dev_wins.refresh_all(&app.devices, &app.cpu);
    });
}

fn parse_simple_num(raw: &str) -> Option<i32> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return i32::from_str_radix(hex, 16).ok();
    }
    if let Some(hex) = t.strip_suffix('h').or_else(|| t.strip_suffix('H')) {
        return i32::from_str_radix(hex, 16).ok();
    }
    t.parse::<i32>().ok().or_else(|| i32::from_str_radix(t, 16).ok())
}

unsafe extern "C" fn on_simple_w110(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let s = get_entry_text(app.dev_wins.simple_b110_entry);
        if let Some(v) = parse_simple_num(&s) {
            app.devices.simple.write_byte110((v & 0xFF) as u8, &mut app.cpu.port_bus);
            app.dev_wins.refresh_all(&app.devices, &app.cpu);
        }
    });
}

unsafe extern "C" fn on_simple_w112(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let s = get_entry_text(app.dev_wins.simple_w112_entry);
        if let Some(v) = parse_simple_num(&s) {
            app.devices.simple.write_word112((v & 0xFFFF) as u16, &mut app.cpu.port_bus);
            app.dev_wins.refresh_all(&app.devices, &app.cpu);
        }
    });
}

unsafe extern "C" fn on_vga_draw(
    widget: *mut GtkWidget,
    cr: *mut cairo_t,
    _data: gpointer,
) -> gboolean {
    let w = gtk_widget_get_allocated_width(widget).max(256) as f64;
    let h = gtk_widget_get_allocated_height(widget).max(256) as f64;
    let cw = w / 16.0;
    let ch = h / 16.0;
    for row in 0..16 {
        for col in 0..16 {
            let idx = (row * 16 + col) as u8;
            let (r, g, b) = vga_palette_rgb(idx);
            cairo_set_source_rgb(cr, r, g, b);
            cairo_rectangle(cr, col as f64 * cw, row as f64 * ch, cw, ch);
            cairo_fill(cr);
        }
    }
    GFALSE
}

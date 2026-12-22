//! Separate Native Win95 Window: `frmEmulation` ("8086 microprocessor emulator")
//! Features: Menu bar, Execution Toolbar, Aux Quick-Launch Bar, Virtual Devices Bar,
//! 3-Column Body (Editable Registers + Extended Viewer, Disassembly with Breakpoints, Live Memory),
//! and Status Bar.

use crate::cpu::disassembler::{disassemble_one, disassemble_range};
use crate::cpu::Cpu8086;
use crate::devices::VirtualDeviceId;
use crate::cpu::breakpoints::Goal;
use crate::gui::aux_windows::{cell_key, parse_hex_u16, parse_seg_off, CellKey, MemEdit, RAM_END};
use crate::gui::debug_ext;
use crate::gui::gtk_ffi::*;
use crate::gui::win95_theme::Win95Window;
use crate::gui::{with_app, with_app_mut};
use std::cell::RefCell;
use crate::types::{phys_addr, CpuStatus, RegisterState};

const ROW_H: f64 = 18.0;
/// Names of the register fields, in the order of `EmulationWindow::reg_entries`.
const REG_FIELDS: [&str; 17] = [
    "AH", "AL", "BH", "BL", "CH", "CL", "DH", "DL", "CS", "IP", "SS", "SP", "BP", "SI", "DI", "DS", "ES",
];

extern "C" {
    fn gtk_widget_has_focus(w: *mut GtkWidget) -> gboolean;
}

fn reg_texts(r: &RegisterState) -> [String; 17] {
    let half = |v: u16, high: bool| format!("{:02X}", if high { v >> 8 } else { v & 0xFF });
    let word = |v: u16| format!("{v:04X}");
    [
        half(r.ax, true), half(r.ax, false), half(r.bx, true), half(r.bx, false),
        half(r.cx, true), half(r.cx, false), half(r.dx, true), half(r.dx, false),
        word(r.cs), word(r.ip), word(r.ss), word(r.sp), word(r.bp), word(r.si), word(r.di), word(r.ds), word(r.es),
    ]
}

pub struct EmulationWindow {
    pub win: Win95Window,
    pub btn_back: *mut GtkWidget,
    pub btn_step: *mut GtkWidget,
    pub btn_run: *mut GtkWidget,
    pub btn_run_lbl: *mut GtkWidget,
    pub delay_scale: *mut GtkWidget,
    pub delay_lbl: *mut GtkWidget,

    // Registers (editable H/L for AX,BX,CX,DX and 16-bit for others)
    pub reg_ah: *mut GtkWidget,
    pub reg_al: *mut GtkWidget,
    pub reg_bh: *mut GtkWidget,
    pub reg_bl: *mut GtkWidget,
    pub reg_ch: *mut GtkWidget,
    pub reg_cl: *mut GtkWidget,
    pub reg_dh: *mut GtkWidget,
    pub reg_dl: *mut GtkWidget,
    pub reg_cs: *mut GtkWidget,
    pub reg_ip: *mut GtkWidget,
    pub reg_ss: *mut GtkWidget,
    pub reg_sp: *mut GtkWidget,
    pub reg_bp: *mut GtkWidget,
    pub reg_si: *mut GtkWidget,
    pub reg_di: *mut GtkWidget,
    pub reg_ds: *mut GtkWidget,
    pub reg_es: *mut GtkWidget,
    pub prev_regs: RegisterState,

    // Middle column: 1-Byte Memory List
    pub mem_list_canvas: *mut GtkWidget,
    pub list_edit: Option<MemEdit>,
    /// First address of the list after it was scrolled; `None` follows CS:IP.
    pub list_top: Option<usize>,
    /// First address, row count and glyph width of the last draw, for clicks and keys.
    list_shown: std::cell::Cell<(usize, usize, f64)>,
    /// Why a run stopped, for the status bar.
    pub stop_note: String,

    // Disassembly
    pub disasm_addr_entry: *mut GtkWidget,
    pub disasm_canvas: *mut GtkWidget,
    pub disasm_addrs: RefCell<Vec<(u16, u16)>>,

    // Bottom Status
    pub status_lbl: *mut GtkWidget,

    /// What `customize` can turn off, under its keys.
    pub parts: Vec<(&'static str, *mut GtkWidget)>,
    /// Between the buttons and the delay slider.
    pub tool_line: *mut GtkWidget,

    // Set Command Line Parameters dialog
    pub cli_win: Win95Window,
    pub cli_entry: *mut GtkWidget,
    pub cli_status_lbl: *mut GtkWidget,
}

impl EmulationWindow {
    pub unsafe fn new(on_state_change: fn(), initial_cli_args: &str) -> Self {
        let win = Win95Window::new(
            "emulator",
            "8086 microprocessor emulator",
            900,
            580,
            false,
            Some(on_state_change),
        );

        // 1. Menu Bar
        let menubar = gtk_menu_bar_new();
        Self::build_menus(menubar);
        gtk_box_pack_start(win.content_box, menubar, GFALSE, GFALSE, 0);

        // 2. Execution Toolbar (only 4 clear controls with crisp Win95 Cairo icons)
        let tb = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 3);
        add_class(tb, "win95-toolbar");
        let (btn_back, _) = emu_icon_button("Step Back", 0);
        let (btn_step, _) = emu_icon_button("Step Forward", 1);
        let (btn_run, btn_run_lbl) = emu_icon_button("Run", 2);
        let (btn_reset, _) = emu_icon_button("Reset", 3);
        gtk_widget_set_tooltip_text(btn_back, cstr("Step backward one instruction").as_ptr());
        gtk_widget_set_tooltip_text(btn_step, cstr("Execute one instruction (single step)").as_ptr());
        gtk_widget_set_tooltip_text(btn_run, cstr("Run program continuously (or Stop if running)").as_ptr());
        gtk_widget_set_tooltip_text(btn_reset, cstr("Reload program and reset CPU to start").as_ptr());
        let delay_lbl = new_label("Delay: 0ms");
        let delay_scale = gtk_scale_new_with_range(GTK_ORIENTATION_HORIZONTAL, 0.0, 500.0, 10.0);
        gtk_range_set_value(delay_scale, 0.0);
        gtk_scale_set_draw_value(delay_scale, GFALSE);
        gtk_widget_set_size_request(delay_scale, 110, 20);
        gtk_widget_set_tooltip_text(delay_scale, cstr("Delay between steps during Run (0ms = full speed)").as_ptr());

        for b in [btn_back, btn_step, btn_run, btn_reset] {
            gtk_box_pack_start(tb, b, GFALSE, GFALSE, 2);
        }
        let tool_line = gtk_separator_new(GTK_ORIENTATION_VERTICAL);
        gtk_box_pack_start(tb, tool_line, GFALSE, GFALSE, 4);
        let delay_box = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 3);
        gtk_box_pack_start(delay_box, delay_lbl, GFALSE, GFALSE, 2);
        gtk_box_pack_start(delay_box, delay_scale, GFALSE, GFALSE, 2);
        gtk_box_pack_start(tb, delay_box, GFALSE, GFALSE, 0);
        let tb = crate::gui::customize::with_right_click(tb);
        gtk_box_pack_start(win.content_box, tb, GFALSE, GFALSE, 0);

        connect_signal(
            btn_back,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_emu_step_back,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_step,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_emu_step,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_run,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_emu_run_toggle,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_reset,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_emu_reset,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            delay_scale,
            "value-changed",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_delay_changed,
            ),
            std::ptr::null_mut(),
        );

        // 5. 3-Column Body
        let body = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        gtk_container_set_border_width(body, 4);

        // Left: Registers Frame
        let reg_frame = gtk_frame_new(cstr("Registers").as_ptr());
        let rg = gtk_grid_new();
        gtk_grid_set_row_spacing(rg, 3);
        gtk_grid_set_column_spacing(rg, 3);
        gtk_container_set_border_width(rg, 4);

        unsafe fn mk_hex_entry(chars: i32) -> *mut GtkWidget {
            let e = gtk_entry_new();
            gtk_entry_set_width_chars(e, chars);
            e
        }

        let reg_ah = mk_hex_entry(3);
        let reg_al = mk_hex_entry(3);
        let reg_bh = mk_hex_entry(3);
        let reg_bl = mk_hex_entry(3);
        let reg_ch = mk_hex_entry(3);
        let reg_cl = mk_hex_entry(3);
        let reg_dh = mk_hex_entry(3);
        let reg_dl = mk_hex_entry(3);

        gtk_grid_attach(rg, new_label("H"), 1, 0, 1, 1);
        gtk_grid_attach(rg, new_label("L"), 2, 0, 1, 1);

        let wire_reg_entry = |entry: *mut GtkWidget, idx: usize| {
            connect_signal(
                entry,
                "activate",
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                    on_apply_regs,
                ),
                std::ptr::null_mut(),
            );
            connect_signal(
                entry,
                "focus-out-event",
                std::mem::transmute::<
                    unsafe extern "C" fn(*mut GtkWidget, *mut libc::c_void, gpointer) -> gboolean,
                    GCallback,
                >(on_reg_focus_out),
                std::ptr::null_mut(),
            );
            gtk_widget_add_events(entry, GDK_BUTTON_PRESS_MASK);
            connect_signal(
                entry,
                "button-press-event",
                std::mem::transmute::<
                    unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventButton, gpointer) -> gboolean,
                    GCallback,
                >(on_reg_dbl_click),
                idx as gpointer,
            );
        };

        for (row, (name, hi, lo, idx)) in [
            ("AX", reg_ah, reg_al, 0usize),
            ("BX", reg_bh, reg_bl, 1),
            ("CX", reg_ch, reg_cl, 2),
            ("DX", reg_dh, reg_dl, 3),
        ]
        .iter()
        .enumerate()
        {
            let r = (row + 1) as i32;
            gtk_grid_attach(rg, new_label(name), 0, r, 1, 1);
            gtk_grid_attach(rg, *hi, 1, r, 1, 1);
            gtk_grid_attach(rg, *lo, 2, r, 1, 1);
            wire_reg_entry(*hi, *idx);
            wire_reg_entry(*lo, *idx);
            gtk_widget_set_tooltip_text(
                *hi,
                cstr(&format!(
                    "{}H (High 8-bit of {}) — Double-click for Extended Viewer",
                    &name[..1],
                    name
                ))
                .as_ptr(),
            );
            gtk_widget_set_tooltip_text(
                *lo,
                cstr(&format!(
                    "{}L (Low 8-bit of {}) — Double-click for Extended Viewer",
                    &name[..1],
                    name
                ))
                .as_ptr(),
            );
        }

        let reg_cs = mk_hex_entry(5);
        let reg_ip = mk_hex_entry(5);
        let reg_ss = mk_hex_entry(5);
        let reg_sp = mk_hex_entry(5);
        let reg_bp = mk_hex_entry(5);
        let reg_si = mk_hex_entry(5);
        let reg_di = mk_hex_entry(5);
        let reg_ds = mk_hex_entry(5);
        let reg_es = mk_hex_entry(5);

        for (i, (name, e, idx)) in [
            ("CS", reg_cs, 4usize),
            ("IP", reg_ip, 5),
            ("SS", reg_ss, 6),
            ("SP", reg_sp, 7),
            ("BP", reg_bp, 8),
            ("SI", reg_si, 9),
            ("DI", reg_di, 10),
            ("DS", reg_ds, 11),
            ("ES", reg_es, 12),
        ]
        .iter()
        .enumerate()
        {
            let row = (i + 5) as i32;
            gtk_grid_attach(rg, new_label(name), 0, row, 1, 1);
            gtk_grid_attach(rg, *e, 1, row, 2, 1);
            wire_reg_entry(*e, *idx);
        }

        gtk_container_add(reg_frame, rg);
        gtk_box_pack_start(body, reg_frame, GFALSE, GFALSE, 2);

        // Middle: Live 1-Byte Memory List
        let mem_list_frame = gtk_frame_new(cstr("Memory List").as_ptr());
        let mem_list_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
        add_class(mem_list_box, "win95-sunken");
        let mem_list_canvas = gtk_drawing_area_new();
        gtk_widget_set_size_request(mem_list_canvas, 175, 360);
        gtk_box_pack_start(mem_list_box, mem_list_canvas, GTRUE, GTRUE, 0);
        gtk_container_add(mem_list_frame, mem_list_box);
        gtk_box_pack_start(body, mem_list_frame, GFALSE, GFALSE, 2);
        connect_signal(
            mem_list_canvas,
            "draw",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
                GCallback,
            >(on_mem_list_draw),
            std::ptr::null_mut(),
        );
        gtk_widget_set_can_focus(mem_list_canvas, GTRUE);
        gtk_widget_add_events(mem_list_canvas, GDK_BUTTON_PRESS_MASK | GDK_SCROLL_MASK | GDK_KEY_PRESS_MASK);
        gtk_widget_set_tooltip_text(mem_list_canvas, cstr("Click a byte or character to change it").as_ptr());
        connect_signal(
            mem_list_canvas,
            "button-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventButton, gpointer) -> gboolean,
                GCallback,
            >(on_mem_list_click),
            std::ptr::null_mut(),
        );
        connect_signal(
            mem_list_canvas,
            "key-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventKey, gpointer) -> gboolean,
                GCallback,
            >(on_mem_list_key),
            std::ptr::null_mut(),
        );
        connect_signal(
            mem_list_canvas,
            "scroll-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventScroll, gpointer) -> gboolean,
                GCallback,
            >(on_mem_list_scroll),
            std::ptr::null_mut(),
        );

        // Right: Disassembly
        let dis_frame = gtk_frame_new(cstr("Disassembly (click row to toggle breakpoint)").as_ptr());
        let dis_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 2);
        gtk_container_set_border_width(dis_box, 4);
        let d_top = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        let disasm_addr_entry = gtk_entry_new();
        gtk_entry_set_width_chars(disasm_addr_entry, 10);
        set_entry_text(disasm_addr_entry, "0700:0100");
        let btn_dis_go = new_button("Jump");
        let btn_dis_ip = new_button("CS:IP");
        gtk_widget_set_tooltip_text(btn_dis_go, cstr("Jump disassembly view to entered SEG:OFF").as_ptr());
        gtk_widget_set_tooltip_text(btn_dis_ip, cstr("Jump disassembly view to current CS:IP").as_ptr());
        gtk_box_pack_start(d_top, new_label("Addr:"), GFALSE, GFALSE, 2);
        gtk_box_pack_start(d_top, disasm_addr_entry, GFALSE, GFALSE, 2);
        gtk_box_pack_start(d_top, btn_dis_go, GFALSE, GFALSE, 2);
        gtk_box_pack_start(d_top, btn_dis_ip, GFALSE, GFALSE, 2);
        gtk_box_pack_start(dis_box, d_top, GFALSE, GFALSE, 2);

        let disasm_canvas = gtk_drawing_area_new();
        gtk_widget_set_size_request(disasm_canvas, 380, 360);
        gtk_widget_add_events(disasm_canvas, GDK_BUTTON_PRESS_MASK | GDK_SCROLL_MASK);
        gtk_box_pack_start(dis_box, disasm_canvas, GTRUE, GTRUE, 2);
        gtk_container_add(dis_frame, dis_box);
        gtk_box_pack_start(body, dis_frame, GTRUE, GTRUE, 2);

        connect_signal(
            disasm_addr_entry,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_dis_refresh,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            disasm_canvas,
            "scroll-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventScroll, gpointer) -> gboolean,
                GCallback,
            >(on_disasm_scroll),
            std::ptr::null_mut(),
        );
        gtk_widget_add_events(win.window, GDK_KEY_PRESS_MASK);
        connect_signal(
            win.window,
            "key-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventKey, gpointer) -> gboolean,
                GCallback,
            >(on_emu_key_press),
            std::ptr::null_mut(),
        );

        connect_signal(
            disasm_canvas,
            "draw",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
                GCallback,
            >(on_disasm_draw),
            std::ptr::null_mut(),
        );
        connect_signal(
            disasm_canvas,
            "button-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventButton, gpointer) -> gboolean,
                GCallback,
            >(on_disasm_click),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_dis_go,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_dis_refresh,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_dis_ip,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_dis_csip,
            ),
            std::ptr::null_mut(),
        );

        gtk_box_pack_start(win.content_box, body, GTRUE, GTRUE, 2);

        // 4. Quick View Bar at bottom of emulator window (with Win95 Cairo icons)
        let aux_bar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 3);
        add_class(aux_bar, "win95-toolbar");
        gtk_box_pack_start(aux_bar, new_label("Quick View:"), GFALSE, GFALSE, 3);
        let aux_items = [
            ("emu.screen", "Screen", 6usize, 10usize, "Open 80x25 VGA/BIOS text screen"),
            ("emu.flags", "Flags", 4, 11, "View and toggle CPU flags"),
            ("emu.stack", "Stack", 2, 12, "Inspect SS:SP stack words"),
            ("emu.vars", "Vars", 1, 13, "Inspect and edit program variables"),
            ("emu.memory", "Memory", 7, 14, "Open full 1MB RAM viewer & Poke Byte editor"),
            ("emu.source", "Source", 3, 15, "View original source with active line & breakpoints"),
        ];
        let mut parts = vec![
            ("emu.back", btn_back),
            ("emu.step", btn_step),
            ("emu.run", btn_run),
            ("emu.reset", btn_reset),
            ("emu.delay", delay_box),
            ("emu.toolbar", tb),
            ("emu.registers", reg_frame),
            ("emu.memlist", mem_list_frame),
            ("emu.disasm", dis_frame),
        ];
        for (key, lbl, id, icon_id, tip) in aux_items {
            let (b, _) = emu_icon_button(lbl, icon_id);
            gtk_widget_set_tooltip_text(b, cstr(tip).as_ptr());
            gtk_box_pack_start(aux_bar, b, GFALSE, GFALSE, 1);
            parts.push((key, b));
            connect_signal(
                b,
                "clicked",
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                    on_aux_open,
                ),
                id as gpointer,
            );
        }
        let aux_bar = crate::gui::customize::with_right_click(aux_bar);
        gtk_box_pack_start(win.content_box, aux_bar, GFALSE, GFALSE, 1);

        // 5. Status Bar
        let status_lbl = new_label("Status: Ready | Steps: 0 | CS:IP = 0700:0100");
        add_class(status_lbl, "win95-status");
        gtk_label_set_xalign(status_lbl, 0.0);
        gtk_box_pack_start(win.content_box, status_lbl, GFALSE, GFALSE, 2);
        parts.extend([("emu.quick", aux_bar), ("emu.status", status_lbl)]);

        let cli_win = Win95Window::new(
            "cli_args",
            "Set Command Line Parameters (PSP 0080h)",
            400,
            140,
            false,
            Some(on_state_change),
        );
        let cli_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 6);
        gtk_container_set_border_width(cli_box, 10);
        gtk_box_pack_start(
            cli_box,
            new_label("Command tail written to PSP:0080h (for INT 21h / COM / EXE):"),
            GFALSE,
            GFALSE,
            2,
        );
        let cli_entry = gtk_entry_new();
        set_entry_text(cli_entry, initial_cli_args);
        let btn_cli_apply = new_button("Apply & Save");
        let cli_status_lbl = new_label("Ready");
        add_class(cli_status_lbl, "win95-status");
        gtk_box_pack_start(cli_box, cli_entry, GFALSE, GFALSE, 2);
        gtk_box_pack_start(cli_box, btn_cli_apply, GFALSE, GFALSE, 2);
        gtk_box_pack_start(cli_box, cli_status_lbl, GFALSE, GFALSE, 2);
        gtk_box_pack_start(cli_win.content_box, cli_box, GTRUE, GTRUE, 2);
        connect_signal(
            cli_entry,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_cli_args_apply,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_cli_apply,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_cli_args_apply,
            ),
            std::ptr::null_mut(),
        );

        Self {
            win,
            btn_back,
            btn_step,
            btn_run,
            btn_run_lbl,
            delay_scale,
            delay_lbl,
            reg_ah,
            reg_al,
            reg_bh,
            reg_bl,
            reg_ch,
            reg_cl,
            reg_dh,
            reg_dl,
            reg_cs,
            reg_ip,
            reg_ss,
            reg_sp,
            reg_bp,
            reg_si,
            reg_di,
            reg_ds,
            reg_es,
            prev_regs: RegisterState::default(),
            mem_list_canvas,
            list_edit: None,
            list_top: None,
            list_shown: std::cell::Cell::new((0, 0, 7.0)),
            stop_note: String::new(),
            disasm_addr_entry,
            disasm_canvas,
            disasm_addrs: RefCell::new(Vec::new()),
            status_lbl,
            parts,
            tool_line,
            cli_win,
            cli_entry,
            cli_status_lbl,
        }
    }

    unsafe fn build_menus(menubar: *mut GtkWidget) {
        let top_menus = [
            (
                "File",
                vec![
                    ("Save State (.e86state)...", 60usize),
                    ("Load State (.e86state)...", 61),
                    ("Close Emulator", 3),
                ],
            ),
            (
                "Emulation",
                vec![
                    ("Run / Stop", 23usize),
                    ("Step Forward (Next)", 20),
                    ("Step Over (Call/Int)", 21),
                    ("Step Out (Shift+F8)", 26),
                    ("Step Back (Previous)", 22),
                    ("Reset Program", 2),
                ],
            ),
            (
                "Virtual Drive",
                vec![
                    ("Write .bin to Floppy (FLOPPY_0)...", 70),
                    ("Boot from Floppy (0000:7C00)", 71),
                    ("Set Command Line Parameters...", 72),
                    ("DTA & Open DOS Files", 73),
                ],
            ),
            (
                "Inspect",
                vec![
                    ("Screen (80x25)", 30),
                    ("Flags", 31),
                    ("Stack", 32),
                    ("Variables", 33),
                    ("Memory", 34),
                    ("ALU", 35),
                    ("FPU (8087)", 36),
                    ("Original Source", 37),
                    ("Symbol Table", 38),
                    ("Listing", 39),
                    ("Debug Log", 24),
                    ("Stop Condition", 25),
                    ("Watches and Breakpoints", 27),
                ],
            ),
            (
                "Devices",
                vec![
                    ("LED Display (Port 199)", 50),
                    ("Traffic Lights (Port 4)", 51),
                    ("Stepper Motor (Port 7)", 52),
                    ("Thermometer (Port 125/127)", 53),
                    ("Robot (Port 9-11)", 54),
                    ("Printer (Port 130)", 55),
                    ("Simple I/O (Port 110/112)", 56),
                    ("VGA Graphics (Mode 13h)", 57),
                ],
            ),
            (
                "Tools",
                vec![
                    ("ASCII Table (CP437)", 12),
                    ("Calculator", 10),
                    ("Base Convertor", 11),
                    ("Customize Buttons and Areas...", 28),
                ],
            ),
            (
                "Help",
                vec![
                    ("Documentation & 8086 Reference", 91),
                    ("About RetroProc", 90),
                ],
            ),
        ];
        for (title, items) in top_menus {
            let root = new_menu_item(title);
            let sub = gtk_menu_new();
            for (lbl, cmd_id) in items {
                let it = new_menu_item(lbl);
                gtk_menu_shell_append(sub, it);
                connect_signal(
                    it,
                    "activate",
                    std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                        on_emu_menu_cmd,
                    ),
                    cmd_id as gpointer,
                );
            }
            gtk_menu_item_set_submenu(root, sub);
            gtk_menu_shell_append(menubar, root);
        }
    }

    pub unsafe fn refresh(&mut self, cpu: &Cpu8086, running: bool) -> bool {
        let p = self.prev_regs;
        let (old, new) = (reg_texts(&p), reg_texts(&cpu.regs));
        let mut any_changed = false;
        let cls = cstr("win95-reg-changed");
        for (i, w) in self.reg_entries().into_iter().enumerate() {
            // A value that is being typed stays until Enter or the focus leaves the field.
            if gtk_widget_has_focus(w) == GFALSE || get_entry_text(w) == old[i] {
                set_entry_text(w, &new[i]);
            }
            let ctx = gtk_widget_get_style_context(w);
            if old[i] != new[i] {
                any_changed = true;
                gtk_style_context_add_class(ctx, cls.as_ptr());
            } else {
                gtk_style_context_remove_class(ctx, cls.as_ptr());
            }
        }
        self.prev_regs = cpu.regs;
        if (cpu.regs.cs, cpu.regs.ip) != (p.cs, p.ip) {
            self.list_top = None;
        }

        // Auto-follow CS:IP in Disassembly when IP moves outside visible rows
        let ip_visible = self
            .disasm_addrs
            .borrow()
            .iter()
            .any(|&(s, o)| s == cpu.regs.cs && o == cpu.regs.ip);
        if !ip_visible && (cpu.regs.ip != p.ip || cpu.regs.cs != p.cs) {
            set_entry_text(
                self.disasm_addr_entry,
                &format!("{:04X}:{:04X}", cpu.regs.cs, cpu.regs.ip),
            );
        }

        set_label_text(self.btn_run_lbl, if running { "Stop" } else { "Run" });

        let st_str = crate::i18n::t(match cpu.status {
            // Between two slices of a run the CPU itself is paused.
            _ if running => "Running",
            CpuStatus::Ready => "Ready",
            CpuStatus::Running => "Running",
            CpuStatus::Paused => "Paused",
            CpuStatus::WaitingKey => "Waiting for Key",
            CpuStatus::Halted => "Halted",
            CpuStatus::Error => "Error",
        });
        let err_suffix = if cpu.status == CpuStatus::Error {
            cpu.error_message
                .as_deref()
                .and_then(|m| m.lines().next())
                .map(|line| format!(" — {}", line))
                .unwrap_or_default()
        } else if cpu.status == CpuStatus::Paused && !self.stop_note.is_empty() {
            format!(" — {}", self.stop_note)
        } else {
            String::new()
        };
        set_label_text(
            self.status_lbl,
            &format!(
                "Status: {}{} | Steps: {} | CS:IP = {:04X}:{:04X} | FLAGS = {:04X}h",
                st_str, err_suffix, cpu.step_count, cpu.regs.cs, cpu.regs.ip, cpu.regs.flags
            ),
        );

        gtk_widget_queue_draw(self.mem_list_canvas);
        gtk_widget_queue_draw(self.disasm_canvas);
        any_changed
    }

    fn reg_entries(&self) -> [*mut GtkWidget; 17] {
        [
            self.reg_ah, self.reg_al, self.reg_bh, self.reg_bl, self.reg_ch, self.reg_cl, self.reg_dh, self.reg_dl,
            self.reg_cs, self.reg_ip, self.reg_ss, self.reg_sp, self.reg_bp, self.reg_si, self.reg_di, self.reg_ds,
            self.reg_es,
        ]
    }

    /// Shows the disassembly from a physical address on, in the code segment when it is there.
    pub unsafe fn show_code_at(&self, cpu: &Cpu8086, addr: usize) {
        let (seg, off) = crate::gui::aux_windows::seg_off_at(cpu.regs.cs, addr);
        set_entry_text(self.disasm_addr_entry, &format!("{seg:04X}:{off:04X}"));
        gtk_widget_queue_draw(self.disasm_canvas);
    }

    pub unsafe fn clear_change_highlights(&self) {
        let cls = cstr("win95-reg-changed");
        for w in self.reg_entries() {
            let ctx = gtk_widget_get_style_context(w);
            gtk_style_context_remove_class(ctx, cls.as_ptr());
        }
    }
}

unsafe fn emu_icon_button(label: &str, icon_id: usize) -> (*mut GtkWidget, *mut GtkWidget) {
    let b = gtk_button_new();
    let hbox = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
    gtk_widget_set_halign(hbox, 3); // GTK_ALIGN_CENTER
    gtk_widget_set_valign(hbox, 3);
    let da = gtk_drawing_area_new();
    gtk_widget_set_size_request(da, 14, 14);
    gtk_widget_set_valign(da, 3);
    connect_signal(
        da,
        "draw",
        std::mem::transmute::<
            unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
            GCallback,
        >(draw_emu_icon),
        icon_id as gpointer,
    );
    let lbl = new_label(label);
    gtk_widget_set_valign(lbl, 3);
    gtk_box_pack_start(hbox, da, GFALSE, GFALSE, 1);
    gtk_box_pack_start(hbox, lbl, GFALSE, GFALSE, 1);
    gtk_container_add(b, hbox);
    (b, lbl)
}

unsafe extern "C" fn draw_emu_icon(
    widget: *mut GtkWidget,
    cr: *mut cairo_t,
    data: gpointer,
) -> gboolean {
    let w = gtk_widget_get_allocated_width(widget).max(14) as f64;
    let h = gtk_widget_get_allocated_height(widget).max(14) as f64;
    cairo_save(cr);
    cairo_translate(cr, ((w - 14.0) / 2.0).max(0.0), ((h - 14.0) / 2.0).max(0.0));

    let id = data as usize;
    cairo_set_line_width(cr, 1.3);
    match id {
        // 0: Step Back (left bar + left arrow in Win95 navy)
        0 => {
            cairo_set_source_rgb(cr, 0.0, 0.0, 0.55);
            cairo_rectangle(cr, 2.0, 2.5, 2.0, 9.0);
            cairo_fill(cr);
            cairo_move_to(cr, 12.0, 2.5);
            cairo_line_to(cr, 5.0, 7.0);
            cairo_line_to(cr, 12.0, 11.5);
            cairo_line_to(cr, 12.0, 2.5);
            cairo_fill(cr);
        }
        // 1: Step Next (right arrow + right bar in Win95 navy)
        1 => {
            cairo_set_source_rgb(cr, 0.0, 0.0, 0.55);
            cairo_move_to(cr, 2.0, 2.5);
            cairo_line_to(cr, 9.0, 7.0);
            cairo_line_to(cr, 2.0, 11.5);
            cairo_line_to(cr, 2.0, 2.5);
            cairo_fill(cr);
            cairo_rectangle(cr, 10.0, 2.5, 2.0, 9.0);
            cairo_fill(cr);
        }
        // 2: Run (classic green play triangle)
        2 => {
            cairo_set_source_rgb(cr, 0.0, 0.52, 0.0);
            cairo_move_to(cr, 3.0, 2.0);
            cairo_line_to(cr, 12.0, 7.0);
            cairo_line_to(cr, 3.0, 12.0);
            cairo_line_to(cr, 3.0, 2.0);
            cairo_fill(cr);
        }
        // 3: Reset (circular rewind arrow in steel blue)
        3 => {
            cairo_set_source_rgb(cr, 0.05, 0.32, 0.65);
            cairo_set_line_width(cr, 1.7);
            cairo_arc(cr, 7.2, 7.2, 4.3, 0.6, 5.4);
            cairo_stroke(cr);
            cairo_move_to(cr, 2.5, 5.5);
            cairo_line_to(cr, 5.8, 2.0);
            cairo_line_to(cr, 6.8, 6.2);
            cairo_fill(cr);
        }
        // 10: Screen (mini CRT monitor)
        10 => {
            cairo_set_source_rgb(cr, 0.35, 0.35, 0.4);
            cairo_rectangle(cr, 1.5, 1.5, 11.0, 8.5);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.05, 0.08, 0.05);
            cairo_rectangle(cr, 2.7, 2.7, 8.6, 6.0);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.25, 0.85, 0.25);
            cairo_rectangle(cr, 4.0, 4.2, 4.5, 1.2);
            cairo_rectangle(cr, 4.0, 6.2, 3.0, 1.2);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.35, 0.35, 0.4);
            cairo_rectangle(cr, 5.5, 10.0, 3.0, 1.6);
            cairo_rectangle(cr, 3.5, 11.5, 7.0, 1.4);
            cairo_fill(cr);
        }
        // 11: Flags (pole + crimson flag)
        11 => {
            cairo_set_source_rgb(cr, 0.2, 0.2, 0.2);
            cairo_rectangle(cr, 2.5, 1.5, 1.5, 11.5);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.78, 0.12, 0.12);
            cairo_move_to(cr, 4.0, 2.0);
            cairo_line_to(cr, 12.2, 4.2);
            cairo_line_to(cr, 4.0, 7.5);
            cairo_fill(cr);
        }
        // 12: Stack (StackOverflow-style tray + stacked bars)
        12 => {
            cairo_set_source_rgb(cr, 0.35, 0.35, 0.38);
            cairo_rectangle(cr, 2.0, 8.0, 1.5, 4.5);
            cairo_rectangle(cr, 10.5, 8.0, 1.5, 4.5);
            cairo_rectangle(cr, 2.0, 11.0, 10.0, 1.5);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.82, 0.42, 0.05);
            cairo_rectangle(cr, 4.3, 8.8, 5.4, 1.4);
            cairo_rectangle(cr, 4.5, 6.4, 5.4, 1.4);
            cairo_rectangle(cr, 5.0, 4.0, 5.2, 1.4);
            cairo_rectangle(cr, 5.8, 1.8, 4.8, 1.3);
            cairo_fill(cr);
        }
        // 13: Vars (small data grid / label)
        13 => {
            cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
            cairo_rectangle(cr, 1.8, 2.0, 10.4, 10.0);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.0, 0.0, 0.55);
            cairo_rectangle(cr, 1.8, 2.0, 10.4, 3.0);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.25, 0.25, 0.3);
            cairo_set_line_width(cr, 1.0);
            cairo_rectangle(cr, 1.8, 2.0, 10.4, 10.0);
            cairo_stroke(cr);
            cairo_move_to(cr, 6.5, 5.0);
            cairo_line_to(cr, 6.5, 12.0);
            cairo_move_to(cr, 1.8, 8.5);
            cairo_line_to(cr, 12.2, 8.5);
            cairo_stroke(cr);
        }
        // 14: Memory (IC chip with pins)
        14 => {
            cairo_set_source_rgb(cr, 0.25, 0.28, 0.32);
            cairo_rectangle(cr, 3.5, 2.5, 7.0, 9.0);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.72, 0.72, 0.76);
            cairo_rectangle(cr, 5.0, 4.0, 4.0, 2.0);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.2, 0.2, 0.22);
            for py in [3.5, 6.5, 9.5] {
                cairo_rectangle(cr, 1.2, py, 2.3, 1.2);
                cairo_rectangle(cr, 10.5, py, 2.3, 1.2);
            }
            cairo_fill(cr);
        }
        // 15: Source (document page with code lines)
        _ => {
            cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
            cairo_rectangle(cr, 2.5, 1.5, 9.0, 11.0);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.2, 0.2, 0.25);
            cairo_set_line_width(cr, 1.0);
            cairo_rectangle(cr, 2.5, 1.5, 9.0, 11.0);
            cairo_stroke(cr);
            cairo_set_source_rgb(cr, 0.0, 0.25, 0.65);
            cairo_rectangle(cr, 4.2, 3.8, 5.2, 1.2);
            cairo_rectangle(cr, 4.2, 6.3, 3.8, 1.2);
            cairo_rectangle(cr, 4.2, 8.8, 5.6, 1.2);
            cairo_fill(cr);
        }
    }
    cairo_restore(cr);
    GFALSE
}

unsafe extern "C" fn on_emu_reload(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        app.stop_running();
        app.cpu.reload();
        app.devices.reset(&mut app.cpu.port_bus, true);
        set_entry_text(
            app.emu_win.disasm_addr_entry,
            &format!("{:04X}:{:04X}", app.cpu.regs.cs, app.cpu.regs.ip),
        );
        app.refresh_all();
    });
}

unsafe extern "C" fn on_emu_step_back(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        app.stop_running();
        app.cpu.step_back();
        app.refresh_all();
    });
}

unsafe extern "C" fn on_emu_step(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        debug_ext::step_now(app, |_| Goal::Step);
    });
}

unsafe extern "C" fn on_emu_step_over(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        debug_ext::step_now(app, Cpu8086::over_goal);
    });
}

unsafe extern "C" fn on_emu_step_out(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        debug_ext::step_now(app, Cpu8086::out_goal);
    });
}

unsafe extern "C" fn on_emu_run_toggle(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        if app.running {
            app.stop_running();
        } else {
            app.pending_goal = None;
            app.start_running();
        }
        app.refresh_all();
    });
}

unsafe extern "C" fn on_emu_reset(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        app.stop_running();
        app.cpu.reload();
        app.devices.reset(&mut app.cpu.port_bus, true);
        set_entry_text(
            app.emu_win.disasm_addr_entry,
            &format!("{:04X}:{:04X}", app.cpu.regs.cs, app.cpu.regs.ip),
        );
        app.refresh_all();
    });
}

unsafe extern "C" fn on_delay_changed(w: *mut GtkWidget, _data: gpointer) {
    let val = gtk_range_get_value(w) as u32;
    with_app_mut(|app| {
        app.step_delay_ms = val;
        set_label_text(app.emu_win.delay_lbl, &format!("Delay: {}ms", val));
    });
}

unsafe extern "C" fn on_aux_open(_w: *mut GtkWidget, data: gpointer) {
    let id = data as usize;
    with_app_mut(|app| match id {
        0 => app.aux.debug_win.present(),
        1 => app.aux.vars_win.present(),
        2 => app.aux.stack_win.present(),
        3 => app.aux.orig_win.present(),
        4 => app.aux.flags_win.present(),
        5 => app.aux.alu_win.present(),
        6 => app.screen_win.win.present(),
        7 => app.aux.mem_win.present(),
        8 => app.aux.fpu_win.present(),
        9 => app.aux.sym_win.present(),
        10 => app.aux.list_win.present(),
        11 => app.aux.cond_win.present(),
        _ => {}
    });
}

unsafe extern "C" fn on_dev_open(_w: *mut GtkWidget, data: gpointer) {
    let id = data as usize;
    let dev = match id {
        0 => VirtualDeviceId::LedDisplay,
        1 => VirtualDeviceId::TrafficLights,
        2 => VirtualDeviceId::StepperMotor,
        3 => VirtualDeviceId::Thermometer,
        4 => VirtualDeviceId::Robot,
        5 => VirtualDeviceId::Printer,
        6 => VirtualDeviceId::Simple,
        _ => VirtualDeviceId::VgaState,
    };
    with_app_mut(|app| {
        app.devices.activate(dev, &mut app.cpu.port_bus);
        app.dev_wins.open_device(dev);
        app.refresh_all();
    });
}

unsafe extern "C" fn on_reg_ext(_w: *mut GtkWidget, data: gpointer) {
    let idx = data as usize;
    with_app_mut(|app| {
        let name = match idx {
            0 => "AX",
            1 => "BX",
            2 => "CX",
            3 => "DX",
            4 => "CS",
            5 => "IP",
            6 => "SS",
            7 => "SP",
            8 => "BP",
            9 => "SI",
            10 => "DI",
            11 => "DS",
            _ => "ES",
        };
        app.aux.show_ext_register(name, &app.cpu);
    });
}

/// Writes the register fields that were changed by hand; a text that is no number is put back.
unsafe fn commit_regs(app: &mut crate::gui::NativeGuiApp) {
    let shown = reg_texts(&app.emu_win.prev_regs);
    let mut edited = false;
    for (i, w) in app.emu_win.reg_entries().into_iter().enumerate() {
        let text = get_entry_text(w);
        if text == shown[i] {
            continue;
        }
        edited = true;
        let max = if shown[i].len() == 2 { 0xFF } else { 0xFFFF };
        if let Some(v) = parse_hex_u16(&text).filter(|&v| v <= max) {
            let _ = app.cpu.assign(REG_FIELDS[i], &format!("0{v:X}h"));
        }
        set_entry_text(w, &shown[i]);
    }
    if edited {
        app.refresh_all();
    }
}

unsafe extern "C" fn on_apply_regs(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| commit_regs(app));
}

unsafe extern "C" fn on_reg_focus_out(_w: *mut GtkWidget, _ev: *mut libc::c_void, _data: gpointer) -> gboolean {
    with_app_mut(|app| commit_regs(app));
    GFALSE
}

unsafe extern "C" fn on_dis_refresh(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| app.refresh_all());
}

unsafe extern "C" fn on_dis_csip(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        set_entry_text(
            app.emu_win.disasm_addr_entry,
            &format!("{:04X}:{:04X}", app.cpu.regs.cs, app.cpu.regs.ip),
        );
        app.refresh_all();
    });
}

unsafe extern "C" fn on_reg_dbl_click(
    _w: *mut GtkWidget,
    ev: *mut GdkEventButton,
    data: gpointer,
) -> gboolean {
    if (*ev).event_type == GDK_2BUTTON_PRESS {
        on_reg_ext(std::ptr::null_mut(), data);
        return GTRUE;
    }
    GFALSE
}

const LIST_X: f64 = 4.0;
/// Columns of `AAAAA  HHh DDD  C` in characters: the byte and the character.
const LIST_HEX: usize = 7;
const LIST_CHAR: usize = 16;

/// Row and column (true = character) under a click on the memory list.
fn list_hit(x: f64, y: f64, char_w: f64) -> Option<(usize, bool)> {
    if y < ROW_H || x < LIST_X {
        return None;
    }
    let row = (y / ROW_H) as usize - 1;
    match ((x - LIST_X) / char_w) as usize {
        c if (LIST_HEX..LIST_HEX + 3).contains(&c) => Some((row, false)),
        c if (LIST_CHAR - 1..LIST_CHAR + 2).contains(&c) => Some((row, true)),
        _ => None,
    }
}

unsafe extern "C" fn on_mem_list_draw(
    widget: *mut GtkWidget,
    cr: *mut cairo_t,
    _data: gpointer,
) -> gboolean {
    let w = gtk_widget_get_allocated_width(widget).max(165) as f64;
    let h = gtk_widget_get_allocated_height(widget).max(300) as f64;
    cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
    cairo_rectangle(cr, 0.0, 0.0, w, h);
    cairo_fill(cr);
    cairo_set_source_rgb(cr, 0.83, 0.82, 0.78);
    cairo_rectangle(cr, 0.0, 0.0, w, ROW_H);
    cairo_fill(cr);

    with_app(|app| {
        let (cs, ip) = (app.cpu.regs.cs, app.cpu.regs.ip);
        let rows = ((h / ROW_H) as usize).saturating_sub(1).max(1);
        let top = app.emu_win.list_top.unwrap_or_else(|| phys_addr(cs, ip.saturating_sub(4))).min(RAM_END - rows);
        cairo_set_font(cr, crate::platform::mono_font_family(), 11.0, true);
        cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
        cairo_text(cr, LIST_X, 13.0, "ADDR   HEX DEC  CHR");
        cairo_set_font(cr, crate::platform::mono_font_family(), 11.0, false);
        let char_w = crate::gui::aux_windows::char_width(cr);
        app.emu_win.list_shown.set((top, rows, char_w));

        let here = phys_addr(cs, ip);
        let inst = here..here + disassemble_one(&app.cpu.ram, cs, ip).length.max(1);
        for i in 0..rows {
            let p = top + i;
            let b = app.cpu.read_phys8(p);
            let y = (i + 1) as f64 * ROW_H;
            let in_inst = inst.contains(&p);
            if in_inst || i % 2 == 1 {
                let c = if in_inst { (1.0, 1.0, 0.55) } else { (0.96, 0.96, 0.96) };
                cairo_set_source_rgb(cr, c.0, c.1, c.2);
                cairo_rectangle(cr, 0.0, y, w, ROW_H);
                cairo_fill(cr);
            }
            let ch = if (0x20..=0x7E).contains(&b) { b as char } else { '.' };
            cairo_set_source_rgb(cr, 0.0, 0.0, if in_inst { 0.5 } else { 0.0 });
            cairo_text(cr, LIST_X, y + 13.0, &format!("{p:05X}  {b:02X}h {b:>3}  {ch}"));
            if let Some(ed) = app.emu_win.list_edit.as_ref().filter(|e| e.phys == p) {
                let (col, n) = if ed.ascii { (LIST_CHAR, 1) } else { (LIST_HEX, 2) };
                ed.draw(cr, LIST_X + col as f64 * char_w, y, n as f64 * char_w, b);
            }
        }
    });
    GFALSE
}

unsafe extern "C" fn on_mem_list_click(w: *mut GtkWidget, ev: *mut GdkEventButton, _data: gpointer) -> gboolean {
    gtk_widget_grab_focus(w);
    with_app_mut(|app| {
        let ew = &mut app.emu_win;
        let (top, rows, char_w) = ew.list_shown.get();
        let hit = list_hit((*ev).x, (*ev).y, char_w).filter(|h| h.0 < rows);
        ew.list_edit = hit.map(|(row, ascii)| MemEdit::at(top + row, ascii));
        gtk_widget_queue_draw(w);
    });
    GTRUE
}

unsafe extern "C" fn on_mem_list_key(w: *mut GtkWidget, ev: *mut GdkEventKey, _data: gpointer) -> gboolean {
    let mut used = GFALSE;
    with_app_mut(|app| {
        let Some(ed) = app.emu_win.list_edit.as_mut() else { return };
        let Some(action) = cell_key(ed, (*ev).keyval, (*ev).state, 1) else { return };
        used = GTRUE;
        let at = ed.phys;
        match action {
            CellKey::Redraw => {}
            CellKey::Close => app.emu_win.list_edit = None,
            CellKey::Move(d) => ed.step(d),
            CellKey::Write(v, d) => {
                ed.step(d);
                app.cpu.write_phys8(at, v);
                app.refresh_all();
            }
        }
        // The list follows the cell out of the view.
        if let Some(p) = app.emu_win.list_edit.as_ref().map(|e| e.phys) {
            let (top, rows, _) = app.emu_win.list_shown.get();
            if p < top {
                app.emu_win.list_top = Some(p);
            } else if p >= top + rows {
                app.emu_win.list_top = Some(p + 1 - rows);
            }
        }
        gtk_widget_queue_draw(w);
    });
    used
}

unsafe extern "C" fn on_mem_list_scroll(w: *mut GtkWidget, ev: *mut GdkEventScroll, _data: gpointer) -> gboolean {
    let up = (*ev).direction == GDK_SCROLL_UP || (*ev).delta_y < 0.0;
    if !up && (*ev).direction != GDK_SCROLL_DOWN && (*ev).delta_y <= 0.0 {
        return GFALSE;
    }
    with_app_mut(|app| {
        let (top, rows, _) = app.emu_win.list_shown.get();
        app.emu_win.list_top = Some(if up { top.saturating_sub(3) } else { (top + 3).min(RAM_END - rows) });
        gtk_widget_queue_draw(w);
    });
    GTRUE
}

unsafe extern "C" fn on_disasm_scroll(
    _w: *mut GtkWidget,
    ev: *mut GdkEventScroll,
    _data: gpointer,
) -> gboolean {
    let dir = (*ev).direction;
    let up = if dir == GDK_SCROLL_UP || (*ev).delta_y < 0.0 {
        true
    } else if dir == GDK_SCROLL_DOWN || (*ev).delta_y > 0.0 {
        false
    } else {
        return GFALSE;
    };
    with_app_mut(|app| {
        let (seg, off) = parse_seg_off(&get_entry_text(app.emu_win.disasm_addr_entry))
            .unwrap_or((app.cpu.regs.cs, app.cpu.regs.ip));
        let next_off = if up {
            let start = off.saturating_sub(32);
            let mut cur = start;
            let mut prev = start;
            while cur < off {
                prev = cur;
                let ins = disassemble_one(&app.cpu.ram, seg, cur);
                let len = ins.bytes.len().max(1) as u16;
                cur = match cur.checked_add(len) {
                    Some(n) => n,
                    None => break,
                };
            }
            if prev < off { prev } else { off.saturating_sub(1) }
        } else {
            let ins = disassemble_one(&app.cpu.ram, seg, off);
            off.wrapping_add(ins.bytes.len().max(1) as u16)
        };
        set_entry_text(
            app.emu_win.disasm_addr_entry,
            &format!("{:04X}:{:04X}", seg, next_off),
        );
        gtk_widget_queue_draw(app.emu_win.disasm_canvas);
    });
    GTRUE
}

unsafe extern "C" fn on_emu_key_press(
    _w: *mut GtkWidget,
    ev: *mut GdkEventKey,
    _data: gpointer,
) -> gboolean {
    let kv = (*ev).keyval;
    let ctrl = ((*ev).state & (1 << 2)) != 0;
    let shift = ((*ev).state & 1) != 0;
    if (0xFFBE..=0xFFC9).contains(&kv) {
        with_app_mut(|app| commit_regs(app)); // a value that was typed but not entered yet
    }
    match kv {
        0xFFC2 if !shift && !ctrl => {
            debug_ext::continue_or_compile(); // F5, as in the editor
            GTRUE
        }
        0xFFC3 => {
            on_emu_step_back(std::ptr::null_mut(), std::ptr::null_mut()); // F6
            GTRUE
        }
        0xFFC4 | 0xFFC7 => {
            on_emu_step_over(std::ptr::null_mut(), std::ptr::null_mut()); // F7, and F10 as in the editor
            GTRUE
        }
        0xFFC5 if shift => {
            on_emu_step_out(std::ptr::null_mut(), std::ptr::null_mut()); // Shift+F8
            GTRUE
        }
        0xFFC5 => {
            on_emu_step(std::ptr::null_mut(), std::ptr::null_mut()); // F8
            GTRUE
        }
        0xFFC6 => {
            on_emu_run_toggle(std::ptr::null_mut(), std::ptr::null_mut()); // F9
            GTRUE
        }
        0xFFBF if ctrl => {
            on_emu_reset(std::ptr::null_mut(), std::ptr::null_mut()); // Ctrl+F2
            GTRUE
        }
        0xFFBF => {
            // F2: toggle breakpoint at CS:IP
            with_app_mut(|app| debug_ext::toggle_at_ip(app));
            GTRUE
        }
        _ => GFALSE,
    }
}

unsafe extern "C" fn on_disasm_draw(
    widget: *mut GtkWidget,
    cr: *mut cairo_t,
    _data: gpointer,
) -> gboolean {
    let w = gtk_widget_get_allocated_width(widget).max(360) as f64;
    let h = gtk_widget_get_allocated_height(widget).max(300) as f64;
    cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
    cairo_rectangle(cr, 0.0, 0.0, w, h);
    cairo_fill(cr);

    with_app(|app| {
        let (seg, off) = parse_seg_off(&get_entry_text(app.emu_win.disasm_addr_entry))
            .unwrap_or((app.cpu.regs.cs, app.cpu.regs.ip));
        let max_rows = ((h / 18.0).floor() as usize).max(1);
        let list = disassemble_range(&app.cpu.ram, seg, off, max_rows);
        let with_bytes = crate::gui::ext::enabled(app, debug_ext::BYTES);
        let mut addrs = app.emu_win.disasm_addrs.borrow_mut();
        addrs.clear();
        let row_h = 18.0;
        cairo_set_font(cr, crate::platform::mono_font_family(), 11.0, false);

        for (i, ins) in list.iter().enumerate() {
            addrs.push((ins.segment, ins.offset));
            let y = i as f64 * row_h;
            let is_ip = ins.segment == app.cpu.regs.cs && ins.offset == app.cpu.regs.ip;
            let paddr = phys_addr(ins.segment, ins.offset);

            if is_ip {
                cairo_set_source_rgb(cr, 1.0, 1.0, 0.55);
                cairo_rectangle(cr, 0.0, y, w, row_h);
                cairo_fill(cr);
            } else if i % 2 == 1 {
                cairo_set_source_rgb(cr, 0.96, 0.96, 0.98);
                cairo_rectangle(cr, 0.0, y, w, row_h);
                cairo_fill(cr);
            }

            if let Some(bp) = app.debug_ext.at(paddr) {
                debug_ext::draw_mark(cr, 9.0, y + 9.0, 5.0, bp, true);
            }

            cairo_set_source_rgb(cr, 0.0, 0.0, if is_ip { 0.5 } else { 0.0 });
            let at = format!("{:04X}:{:04X}", ins.segment, ins.offset);
            let line = if with_bytes {
                let hex: String = ins.bytes.iter().map(|b| format!("{b:02X}")).collect();
                format!("{at}  {hex:<12}  {}", ins.text)
            } else {
                format!("{at}  {}", ins.text)
            };
            cairo_text(cr, 20.0, y + 13.0, &line);
        }
    });
    GFALSE
}

unsafe extern "C" fn on_disasm_click(
    _widget: *mut GtkWidget,
    ev: *mut GdkEventButton,
    _data: gpointer,
) -> gboolean {
    if (*ev).event_type != GDK_BUTTON_PRESS || (*ev).button != 1 || (*ev).y < 0.0 {
        return GFALSE;
    }
    let row = ((*ev).y / 18.0) as usize;
    with_app_mut(|app| {
        let target = app.emu_win.disasm_addrs.borrow().get(row).copied();
        if let Some((seg, off)) = target {
            debug_ext::toggle_address(app, phys_addr(seg, off));
        }
    });
    GTRUE
}

unsafe extern "C" fn on_emu_menu_cmd(_w: *mut GtkWidget, data: gpointer) {
    let cmd = data as usize;
    match cmd {
        1 => on_emu_reload(std::ptr::null_mut(), std::ptr::null_mut()),
        2 => on_emu_reset(std::ptr::null_mut(), std::ptr::null_mut()),
        20 => on_emu_step(std::ptr::null_mut(), std::ptr::null_mut()),
        21 => on_emu_step_over(std::ptr::null_mut(), std::ptr::null_mut()),
        22 => on_emu_step_back(std::ptr::null_mut(), std::ptr::null_mut()),
        23 => on_emu_run_toggle(std::ptr::null_mut(), std::ptr::null_mut()),
        26 => on_emu_step_out(std::ptr::null_mut(), std::ptr::null_mut()),
        27 => {
            debug_ext::run("debug.panel");
        }
        28 => {
            crate::gui::customize::run("view.customize");
        }
        50..=57 => on_dev_open(std::ptr::null_mut(), (cmd - 50) as gpointer),
        60 => {
            let mut parent = std::ptr::null_mut();
            with_app(|app| parent = app.emu_win.win.window);
            let dlg = gtk_file_chooser_dialog_new(
                cstr_t("Save Emulator State (.e86state)").as_ptr(),
                parent,
                GTK_FILE_CHOOSER_ACTION_SAVE,
                cstr_t("Cancel").as_ptr(),
                GTK_RESPONSE_CANCEL,
                cstr_t("Save").as_ptr(),
                GTK_RESPONSE_ACCEPT,
                std::ptr::null::<libc::c_char>(),
            );
            let mut chosen: Option<String> = None;
            if gtk_dialog_run(dlg) == GTK_RESPONSE_ACCEPT {
                let p = gtk_file_chooser_get_filename(dlg);
                if !p.is_null() {
                    let mut path = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
                    g_free(p as gpointer);
                    if !path.ends_with(".e86state") {
                        path.push_str(".e86state");
                    }
                    chosen = Some(path);
                }
            }
            gtk_widget_destroy(dlg);
            if let Some(path) = chosen {
                let mut res = Ok(());
                with_app_mut(|app| res = app.cpu.save_state_file(std::path::Path::new(&path)));
                match res {
                    Ok(()) => show_info_dialog(
                        parent,
                        "State Saved",
                        &format!("Saved snapshot to {}", path),
                    ),
                    Err(e) => show_error_dialog(parent, "Save State Error", &e),
                }
            }
        }
        61 => {
            let mut parent = std::ptr::null_mut();
            with_app(|app| parent = app.emu_win.win.window);
            let dlg = gtk_file_chooser_dialog_new(
                cstr_t("Load Emulator State (.e86state)").as_ptr(),
                parent,
                GTK_FILE_CHOOSER_ACTION_OPEN,
                cstr_t("Cancel").as_ptr(),
                GTK_RESPONSE_CANCEL,
                cstr_t("Load").as_ptr(),
                GTK_RESPONSE_ACCEPT,
                std::ptr::null::<libc::c_char>(),
            );
            let mut chosen: Option<String> = None;
            if gtk_dialog_run(dlg) == GTK_RESPONSE_ACCEPT {
                let p = gtk_file_chooser_get_filename(dlg);
                if !p.is_null() {
                    chosen = Some(std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned());
                    g_free(p as gpointer);
                }
            }
            gtk_widget_destroy(dlg);
            if let Some(path) = chosen {
                let mut res = Ok(());
                with_app_mut(|app| {
                    app.stop_running();
                    let r = app.cpu.load_state_file(std::path::Path::new(&path));
                    if r.is_ok() {
                        debug_ext::state_loaded(app);
                        set_entry_text(
                            app.emu_win.disasm_addr_entry,
                            &format!("{:04X}:{:04X}", app.cpu.regs.cs, app.cpu.regs.ip),
                        );
                        app.refresh_all();
                    }
                    res = r;
                });
                if let Err(e) = res {
                    show_error_dialog(parent, "Load State Error", &e);
                }
            }
        }
        70 => {
            let mut parent = std::ptr::null_mut();
            with_app(|app| parent = app.emu_win.win.window);
            let dlg = gtk_file_chooser_dialog_new(
                cstr_t("Write .bin / Boot Sector to Virtual Floppy (C:0 H:0 S:1)").as_ptr(),
                parent,
                GTK_FILE_CHOOSER_ACTION_OPEN,
                cstr_t("Cancel").as_ptr(),
                GTK_RESPONSE_CANCEL,
                cstr_t("Write to FLOPPY_0").as_ptr(),
                GTK_RESPONSE_ACCEPT,
                std::ptr::null::<libc::c_char>(),
            );
            let mut chosen: Option<String> = None;
            if gtk_dialog_run(dlg) == GTK_RESPONSE_ACCEPT {
                let p = gtk_file_chooser_get_filename(dlg);
                if !p.is_null() {
                    chosen = Some(std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned());
                    g_free(p as gpointer);
                }
            }
            gtk_widget_destroy(dlg);
            if let Some(path) = chosen {
                let res = std::fs::read(&path)
                    .map_err(|e| format!("read {}: {}", path, e))
                    .and_then(|bytes| {
                        let mut inner = Err("not run".to_string());
                        with_app_mut(|app| {
                            inner = app.cpu.floppy.write_bin_chs(0, 0, 1, &bytes).map(|sectors| {
                                let _ = app
                                    .cpu
                                    .floppy
                                    .save_to_file(&crate::platform::floppy_image_path());
                                sectors
                            });
                        });
                        inner
                    });
                match res {
                    Ok(sectors) => show_info_dialog(
                        parent,
                        "FLOPPY_0 Updated",
                        &format!("Wrote {} sector(s) to FLOPPY_0 at C:0 H:0 S:1.", sectors),
                    ),
                    Err(e) => show_error_dialog(parent, "Floppy Write Error", &e),
                }
            }
        }
        _ => with_app_mut(|app| {
            match cmd {
                3 => {
                    app.stop_running();
                    app.emu_win.win.hide();
                    app.refresh_taskbar();
                }
                10 => {
                    app.tools.evaluator.present();
                    app.refresh_taskbar();
                }
                11 => {
                    app.tools.convertor.present();
                    app.refresh_taskbar();
                }
                12 => {
                    app.tools.ascii_win.present();
                    app.refresh_taskbar();
                }
                24 => {
                    app.aux.debug_win.present();
                    app.refresh_taskbar();
                }
                25 => {
                    app.aux.cond_win.present();
                    app.refresh_taskbar();
                }
                30 => {
                    app.screen_win.win.present();
                    app.refresh_taskbar();
                }
                31 => {
                    app.aux.flags_win.present();
                    app.refresh_taskbar();
                }
                32 => {
                    app.aux.stack_win.present();
                    app.refresh_taskbar();
                }
                33 => {
                    app.aux.vars_win.present();
                    app.refresh_taskbar();
                }
                34 => {
                    app.aux.mem_win.present();
                    app.refresh_taskbar();
                }
                35 => {
                    app.aux.alu_win.present();
                    app.refresh_taskbar();
                }
                36 => {
                    app.aux.fpu_win.present();
                    app.refresh_taskbar();
                }
                37 => {
                    app.aux.orig_win.present();
                    app.refresh_taskbar();
                }
                38 => {
                    app.aux.sym_win.present();
                    app.refresh_taskbar();
                }
                39 => {
                    app.aux.list_win.present();
                    app.refresh_taskbar();
                }
                90 => {
                    app.tools.about_win.present();
                    app.refresh_taskbar();
                }
                91 => {
                    app.help_win.win.present();
                    app.refresh_taskbar();
                }
                71 => {
                    app.stop_running();
                    app.cpu.boot_from_floppy();
                    set_entry_text(
                        app.emu_win.disasm_addr_entry,
                        &format!("{:04X}:{:04X}", app.cpu.regs.cs, app.cpu.regs.ip),
                    );
                    app.refresh_all();
                }
                72 => {
                    app.emu_win.cli_win.present();
                    app.refresh_taskbar();
                }
                73 => {
                    app.aux.dta_win.present();
                    app.refresh_taskbar();
                }
                _ => {}
            }
        }),
    }
}

unsafe extern "C" fn on_cli_args_apply(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let args = get_entry_text(app.emu_win.cli_entry);
        app.config.cli_args = args.clone();
        let _ = app.config.save();
        app.cpu.set_command_line_args(&args);
        set_label_text(
            app.emu_win.cli_status_lbl,
            &format!("Applied PSP 0080h: \"{}\"", args.trim()),
        );
        app.refresh_all();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_clicks_find_the_byte_and_the_character() {
        let x = |col: usize| LIST_X + col as f64 * 7.0 + 1.0;
        assert_eq!(list_hit(x(LIST_HEX), ROW_H + 1.0, 7.0), Some((0, false)));
        assert_eq!(list_hit(x(LIST_HEX + 1), 3.0 * ROW_H + 1.0, 7.0), Some((2, false)));
        assert_eq!(list_hit(x(LIST_CHAR), ROW_H * 2.0, 7.0), Some((1, true)));
        assert_eq!(list_hit(x(2), ROW_H * 2.0, 7.0), None);
        assert_eq!(list_hit(x(LIST_HEX), 5.0, 7.0), None);
    }
}

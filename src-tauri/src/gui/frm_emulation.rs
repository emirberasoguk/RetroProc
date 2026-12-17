//! Separate Native Win95 Window: `frmEmulation` ("8086 microprocessor emulator")
//! Features: Menu bar, Execution Toolbar, Aux Quick-Launch Bar, Virtual Devices Bar,
//! 3-Column Body (Editable Registers + Extended Viewer, Disassembly with Breakpoints, Live Memory),
//! and Status Bar.

use crate::cpu::disassembler::{disassemble_one, disassemble_range};
use crate::cpu::Cpu8086;
use crate::devices::VirtualDeviceId;
use crate::gui::aux_windows::{parse_hex_u16, parse_seg_off};
use crate::gui::gtk_ffi::*;
use crate::gui::win95_theme::Win95Window;
use crate::gui::{with_app, with_app_mut};
use std::cell::RefCell;
use crate::types::{phys_addr, CpuStatus, RegisterState};

pub struct EmulationWindow {
    pub win: Win95Window,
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

    // Disassembly
    pub disasm_addr_entry: *mut GtkWidget,
    pub disasm_canvas: *mut GtkWidget,
    pub disasm_addrs: RefCell<Vec<(u16, u16)>>,

    // Bottom Status
    pub status_lbl: *mut GtkWidget,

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
        let (btn_step, _) = emu_icon_button("Step", 1);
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
        gtk_box_pack_start(tb, gtk_separator_new(GTK_ORIENTATION_VERTICAL), GFALSE, GFALSE, 4);
        gtk_box_pack_start(tb, delay_lbl, GFALSE, GFALSE, 2);
        gtk_box_pack_start(tb, delay_scale, GFALSE, GFALSE, 2);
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
            ("Screen", 6usize, 10usize, "Open 80x25 VGA/BIOS text screen"),
            ("Flags", 4, 11, "View and toggle CPU flags"),
            ("Stack", 2, 12, "Inspect SS:SP stack words"),
            ("Vars", 1, 13, "Inspect and edit program variables"),
            ("Memory", 7, 14, "Open full 1MB RAM viewer & Poke Byte editor"),
            ("Source", 3, 15, "View original source with active line & breakpoints"),
        ];
        for (lbl, id, icon_id, tip) in aux_items {
            let (b, _) = emu_icon_button(lbl, icon_id);
            gtk_widget_set_tooltip_text(b, cstr(tip).as_ptr());
            gtk_box_pack_start(aux_bar, b, GFALSE, GFALSE, 1);
            connect_signal(
                b,
                "clicked",
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                    on_aux_open,
                ),
                id as gpointer,
            );
        }
        gtk_box_pack_start(win.content_box, aux_bar, GFALSE, GFALSE, 1);

        // 5. Status Bar
        let status_lbl = new_label("Status: Ready | Steps: 0 | CS:IP = 0700:0100");
        add_class(status_lbl, "win95-status");
        gtk_label_set_xalign(status_lbl, 0.0);
        gtk_box_pack_start(win.content_box, status_lbl, GFALSE, GFALSE, 2);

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
            disasm_addr_entry,
            disasm_canvas,
            disasm_addrs: RefCell::new(Vec::new()),
            status_lbl,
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
                    ("Step (Next)", 20),
                    ("Step Over (Call/Int)", 21),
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
                ],
            ),
            (
                "Help",
                vec![
                    ("Documentation & 8086 Reference", 91),
                    ("About emu8086", 90),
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
        set_entry_text(self.reg_ah, &format!("{:02X}", (cpu.regs.ax >> 8) as u8));
        set_entry_text(self.reg_al, &format!("{:02X}", (cpu.regs.ax & 0xFF) as u8));
        set_entry_text(self.reg_bh, &format!("{:02X}", (cpu.regs.bx >> 8) as u8));
        set_entry_text(self.reg_bl, &format!("{:02X}", (cpu.regs.bx & 0xFF) as u8));
        set_entry_text(self.reg_ch, &format!("{:02X}", (cpu.regs.cx >> 8) as u8));
        set_entry_text(self.reg_cl, &format!("{:02X}", (cpu.regs.cx & 0xFF) as u8));
        set_entry_text(self.reg_dh, &format!("{:02X}", (cpu.regs.dx >> 8) as u8));
        set_entry_text(self.reg_dl, &format!("{:02X}", (cpu.regs.dx & 0xFF) as u8));
        set_entry_text(self.reg_cs, &format!("{:04X}", cpu.regs.cs));
        set_entry_text(self.reg_ip, &format!("{:04X}", cpu.regs.ip));
        set_entry_text(self.reg_ss, &format!("{:04X}", cpu.regs.ss));
        set_entry_text(self.reg_sp, &format!("{:04X}", cpu.regs.sp));
        set_entry_text(self.reg_bp, &format!("{:04X}", cpu.regs.bp));
        set_entry_text(self.reg_si, &format!("{:04X}", cpu.regs.si));
        set_entry_text(self.reg_di, &format!("{:04X}", cpu.regs.di));
        set_entry_text(self.reg_ds, &format!("{:04X}", cpu.regs.ds));
        set_entry_text(self.reg_es, &format!("{:04X}", cpu.regs.es));

        let mut any_changed = false;
        let cls = cstr("win95-reg-changed");
        let mut mark_reg = |w: *mut GtkWidget, changed: bool| {
            let ctx = gtk_widget_get_style_context(w);
            if changed {
                any_changed = true;
                gtk_style_context_add_class(ctx, cls.as_ptr());
            } else {
                gtk_style_context_remove_class(ctx, cls.as_ptr());
            }
        };
        let p = self.prev_regs;
        mark_reg(self.reg_ah, (cpu.regs.ax >> 8) != (p.ax >> 8));
        mark_reg(self.reg_al, (cpu.regs.ax & 0xFF) != (p.ax & 0xFF));
        mark_reg(self.reg_bh, (cpu.regs.bx >> 8) != (p.bx >> 8));
        mark_reg(self.reg_bl, (cpu.regs.bx & 0xFF) != (p.bx & 0xFF));
        mark_reg(self.reg_ch, (cpu.regs.cx >> 8) != (p.cx >> 8));
        mark_reg(self.reg_cl, (cpu.regs.cx & 0xFF) != (p.cx & 0xFF));
        mark_reg(self.reg_dh, (cpu.regs.dx >> 8) != (p.dx >> 8));
        mark_reg(self.reg_dl, (cpu.regs.dx & 0xFF) != (p.dx & 0xFF));
        mark_reg(self.reg_cs, cpu.regs.cs != p.cs);
        mark_reg(self.reg_ip, cpu.regs.ip != p.ip);
        mark_reg(self.reg_ss, cpu.regs.ss != p.ss);
        mark_reg(self.reg_sp, cpu.regs.sp != p.sp);
        mark_reg(self.reg_bp, cpu.regs.bp != p.bp);
        mark_reg(self.reg_si, cpu.regs.si != p.si);
        mark_reg(self.reg_di, cpu.regs.di != p.di);
        mark_reg(self.reg_ds, cpu.regs.ds != p.ds);
        mark_reg(self.reg_es, cpu.regs.es != p.es);
        self.prev_regs = cpu.regs;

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

    pub unsafe fn clear_change_highlights(&self) {
        let cls = cstr("win95-reg-changed");
        for w in [
            self.reg_ah,
            self.reg_al,
            self.reg_bh,
            self.reg_bl,
            self.reg_ch,
            self.reg_cl,
            self.reg_dh,
            self.reg_dl,
            self.reg_cs,
            self.reg_ip,
            self.reg_ss,
            self.reg_sp,
            self.reg_bp,
            self.reg_si,
            self.reg_di,
            self.reg_ds,
            self.reg_es,
        ] {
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
        app.stop_running();
        app.step_once_and_tick();
    });
}

unsafe extern "C" fn on_emu_step_over(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        app.stop_running();
        let _ = app.cpu.step_over();
        app.devices.tick_all_once(&mut app.cpu.port_bus);
        app.auto_open_port_devices();
        app.refresh_all();
    });
}

unsafe extern "C" fn on_emu_run_toggle(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        if app.running {
            app.stop_running();
        } else {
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

unsafe extern "C" fn on_apply_regs(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let ew = &app.emu_win;
        if let (Some(h), Some(l)) = (
            parse_hex_u16(&get_entry_text(ew.reg_ah)),
            parse_hex_u16(&get_entry_text(ew.reg_al)),
        ) {
            app.cpu.regs.ax = ((h & 0xFF) << 8) | (l & 0xFF);
        }
        if let (Some(h), Some(l)) = (
            parse_hex_u16(&get_entry_text(ew.reg_bh)),
            parse_hex_u16(&get_entry_text(ew.reg_bl)),
        ) {
            app.cpu.regs.bx = ((h & 0xFF) << 8) | (l & 0xFF);
        }
        if let (Some(h), Some(l)) = (
            parse_hex_u16(&get_entry_text(ew.reg_ch)),
            parse_hex_u16(&get_entry_text(ew.reg_cl)),
        ) {
            app.cpu.regs.cx = ((h & 0xFF) << 8) | (l & 0xFF);
        }
        if let (Some(h), Some(l)) = (
            parse_hex_u16(&get_entry_text(ew.reg_dh)),
            parse_hex_u16(&get_entry_text(ew.reg_dl)),
        ) {
            app.cpu.regs.dx = ((h & 0xFF) << 8) | (l & 0xFF);
        }
        if let Some(v) = parse_hex_u16(&get_entry_text(ew.reg_cs)) {
            app.cpu.regs.cs = v;
        }
        if let Some(v) = parse_hex_u16(&get_entry_text(ew.reg_ip)) {
            app.cpu.regs.ip = v;
        }
        if let Some(v) = parse_hex_u16(&get_entry_text(ew.reg_ss)) {
            app.cpu.regs.ss = v;
        }
        if let Some(v) = parse_hex_u16(&get_entry_text(ew.reg_sp)) {
            app.cpu.regs.sp = v;
        }
        if let Some(v) = parse_hex_u16(&get_entry_text(ew.reg_bp)) {
            app.cpu.regs.bp = v;
        }
        if let Some(v) = parse_hex_u16(&get_entry_text(ew.reg_si)) {
            app.cpu.regs.si = v;
        }
        if let Some(v) = parse_hex_u16(&get_entry_text(ew.reg_di)) {
            app.cpu.regs.di = v;
        }
        if let Some(v) = parse_hex_u16(&get_entry_text(ew.reg_ds)) {
            app.cpu.regs.ds = v;
        }
        if let Some(v) = parse_hex_u16(&get_entry_text(ew.reg_es)) {
            app.cpu.regs.es = v;
        }
        app.refresh_all();
    });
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

    with_app(|app| {
        let cs = app.cpu.regs.cs;
        let ip = app.cpu.regs.ip;
        let cur_len = crate::cpu::disassembler::disassemble_one(&app.cpu.ram, cs, ip)
            .length
            .max(1) as u16;
        let base_off = ip.saturating_sub(4);
        let row_h = 18.0;
        let rows = ((h / row_h) as usize).clamp(16, 32);
        cairo_set_font(cr, crate::platform::mono_font_family(), 11.0, false);

        for i in 0..rows {
            let off = base_off.wrapping_add(i as u16);
            let p = phys_addr(cs, off);
            let b = app.cpu.ram[p % app.cpu.ram.len()];
            let y = (i as f64) * row_h;
            let in_inst = off >= ip && off < ip.wrapping_add(cur_len);

            if in_inst {
                cairo_set_source_rgb(cr, 1.0, 1.0, 0.55);
                cairo_rectangle(cr, 0.0, y, w, row_h);
                cairo_fill(cr);
            } else if i % 2 == 1 {
                cairo_set_source_rgb(cr, 0.96, 0.96, 0.96);
                cairo_rectangle(cr, 0.0, y, w, row_h);
                cairo_fill(cr);
            }
            let ch = if (0x20..=0x7E).contains(&b) { b as char } else { '.' };
            cairo_set_source_rgb(cr, 0.0, 0.0, if in_inst { 0.5 } else { 0.0 });
            cairo_text(
                cr,
                4.0,
                y + 13.0,
                &format!("{:05X}: {:02X} {:>3} {}", p, b, b, ch),
            );
        }
    });
    GFALSE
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
    match kv {
        0xFFC3 => {
            on_emu_step_back(std::ptr::null_mut(), std::ptr::null_mut()); // F6
            GTRUE
        }
        0xFFC4 => {
            on_emu_step_over(std::ptr::null_mut(), std::ptr::null_mut()); // F7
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
            with_app_mut(|app| {
                let p = phys_addr(app.cpu.regs.cs, app.cpu.regs.ip);
                if app.cpu.breakpoints.contains(&p) {
                    app.cpu.breakpoints.remove(&p);
                } else {
                    app.cpu.breakpoints.insert(p);
                }
                gtk_widget_queue_draw(app.emu_win.disasm_canvas);
                gtk_widget_queue_draw(app.aux.orig_canvas);
            });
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
        let mut addrs = app.emu_win.disasm_addrs.borrow_mut();
        addrs.clear();
        let row_h = 18.0;
        cairo_set_font(cr, crate::platform::mono_font_family(), 11.0, false);

        for (i, ins) in list.iter().enumerate() {
            addrs.push((ins.segment, ins.offset));
            let y = i as f64 * row_h;
            let is_ip = ins.segment == app.cpu.regs.cs && ins.offset == app.cpu.regs.ip;
            let paddr = phys_addr(ins.segment, ins.offset);
            let is_bp = app.cpu.breakpoints.contains(&paddr);

            if is_ip {
                cairo_set_source_rgb(cr, 1.0, 1.0, 0.55);
                cairo_rectangle(cr, 0.0, y, w, row_h);
                cairo_fill(cr);
            } else if i % 2 == 1 {
                cairo_set_source_rgb(cr, 0.96, 0.96, 0.98);
                cairo_rectangle(cr, 0.0, y, w, row_h);
                cairo_fill(cr);
            }

            if is_bp {
                cairo_set_source_rgb(cr, 0.85, 0.0, 0.0);
                cairo_arc(cr, 9.0, y + 9.0, 5.0, 0.0, 2.0 * std::f64::consts::PI);
                cairo_fill(cr);
            }

            cairo_set_source_rgb(cr, 0.0, 0.0, if is_ip { 0.5 } else { 0.0 });
            let bytes_hex: String = ins.bytes.iter().map(|b| format!("{:02X}", b)).collect();
            let line = format!(
                "{:04X}:{:04X}  {:<12}  {}",
                ins.segment, ins.offset, bytes_hex, ins.text
            );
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
            let p = phys_addr(seg, off);
            if app.cpu.breakpoints.contains(&p) {
                app.cpu.breakpoints.remove(&p);
            } else {
                app.cpu.breakpoints.insert(p);
            }
            gtk_widget_queue_draw(app.emu_win.disasm_canvas);
            gtk_widget_queue_draw(app.aux.orig_canvas);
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

//! Separate Native Win95 Auxiliary Debugger Windows:
//! - `frmFLAGS` ("flags")
//! - `frmFlagAnalyzer` ("lexical flag analyser")
//! - `ALU` ("ALU - arithmetic & logic unit")
//! - `frmFPU` ("FPU - 8087 math coprocessor")
//! - `frmStack` ("stack")
//! - `frmVars` ("variables")
//! - `frmMemory` ("Random Access Memory")
//! - `frmExtendedViewer` ("extended value viewer")
//! - `frmOrigCode` ("original source code")
//! - `frmSymbolTableViewer` ("symbol table")
//! - `frmListing` ("assembler listing")
//! - `frmDebugLog` ("debug log - debug.exe emulation")
//! - `frmStopOnCondition` ("stop on condition")

use crate::cpu::debug_cli::execute_debug_command_with_symbols;
use crate::cpu::Cpu8086;
use crate::gui::gtk_ffi::*;
use crate::gui::vars_model::{
    format_ext_fields_mode, format_multi_base_summary, infer_mem_is_word, is_byte_reg,
    parse_ext_field, parse_var_edit_input, read_var_bytes, write_target_byte, write_target_u16,
    ExtField, ExtViewerTarget, VarShowAs, VarSize, VarsTableState,
};
use crate::gui::win95_theme::Win95Window;
use crate::gui::{with_app, with_app_mut};
use crate::types::{flag_masks, phys_addr, AssemblerResult};

const EXT_REG_NAMES: [&str; 14] = [
    "AX", "BX", "CX", "DX", "SP", "BP", "SI", "DI", "CS", "DS", "ES", "SS", "IP", "FLAGS",
];

const FLAG_DEFS: [(&str, u16); 9] = [
    ("CF (Carry)", flag_masks::CF),
    ("ZF (Zero)", flag_masks::ZF),
    ("SF (Sign)", flag_masks::SF),
    ("OF (Overflow)", flag_masks::OF),
    ("PF (Parity)", flag_masks::PF),
    ("AF (Aux Carry)", flag_masks::AF),
    ("IF (Interrupt)", flag_masks::IF),
    ("DF (Direction)", flag_masks::DF),
    ("TF (Trap)", flag_masks::TF),
];

extern "C" {
    fn gtk_adjustment_get_value(adj: *mut libc::c_void) -> libc::c_double;
    fn gtk_adjustment_get_page_size(adj: *mut libc::c_void) -> libc::c_double;
    fn gtk_adjustment_new(
        value: f64, lower: f64, upper: f64, step: f64, page_step: f64, page_size: f64,
    ) -> *mut libc::c_void;
    fn gtk_adjustment_configure(
        adj: *mut libc::c_void, value: f64, lower: f64, upper: f64, step: f64, page_step: f64, page_size: f64,
    );
    fn gtk_scrollbar_new(orientation: libc::c_int, adj: *mut libc::c_void) -> *mut GtkWidget;
    fn gtk_combo_box_text_remove_all(combo: *mut GtkWidget);
    fn gtk_menu_popup_at_pointer(menu: *mut GtkWidget, trigger_event: *const libc::c_void);
}

pub struct AuxWindows {
    pub flags_win: Win95Window,
    pub flag_checks: [*mut GtkWidget; 9],
    pub flag_updating: bool,
    pub flags_status_lbl: *mut GtkWidget,
    pub prev_flags: u16,

    pub flag_analyzer_win: Win95Window,
    pub flag_analyzer_tv: *mut GtkWidget,

    pub alu_win: Win95Window,
    pub alu_canvas: *mut GtkWidget,

    pub fpu_win: Win95Window,
    pub fpu_tv: *mut GtkWidget,

    pub stack_win: Win95Window,
    pub stack_canvas: *mut GtkWidget,
    pub stack_status_lbl: *mut GtkWidget,
    pub stack_scroll_words: i32,

    pub vars_win: Win95Window,
    pub vars_sw: *mut GtkWidget,
    pub vars_canvas: *mut GtkWidget,
    pub vars_size_combo: *mut GtkWidget,
    pub vars_elems_entry: *mut GtkWidget,
    pub vars_show_combo: *mut GtkWidget,
    pub vars_filter_entry: *mut GtkWidget,
    pub vars_status_lbl: *mut GtkWidget,
    pub vars_state: VarsTableState,
    pub vars_ui_updating: bool,

    pub var_edit_win: Win95Window,
    pub var_edit_name_lbl: *mut GtkWidget,
    pub var_edit_addr_entry: *mut GtkWidget,
    pub var_edit_val_entry: *mut GtkWidget,
    pub var_edit_size_combo: *mut GtkWidget,
    pub var_edit_elems_entry: *mut GtkWidget,
    pub var_edit_show_combo: *mut GtkWidget,
    pub var_edit_err_lbl: *mut GtkWidget,
    pub var_edit_row_idx: Option<usize>,

    pub watch_add_win: Win95Window,
    pub watch_name_entry: *mut GtkWidget,
    pub watch_addr_entry: *mut GtkWidget,
    pub watch_size_combo: *mut GtkWidget,
    pub watch_elems_entry: *mut GtkWidget,
    pub watch_err_lbl: *mut GtkWidget,

    pub mem_win: Win95Window,
    pub mem_seg_entry: *mut GtkWidget,
    pub mem_off_entry: *mut GtkWidget,
    pub mem_mode_combo: *mut GtkWidget,
    pub mem_canvas: *mut GtkWidget,
    pub mem_prev_bytes: Vec<u8>,
    /// Physical addresses written since the previous refresh (yellow until the highlight timer).
    pub mem_changed: std::collections::HashSet<u32>,
    /// The cell of the cursor; typing changes it.
    pub mem_edit: Option<MemEdit>,
    /// Segment of the address column and first address of the view.
    pub mem_view: std::cell::Cell<(u16, usize)>,
    pub mem_adj: *mut libc::c_void,
    pub mem_var_combo: *mut GtkWidget,
    mem_var_names: Vec<String>,
    /// Variable whose bytes are marked: name, first address, length.
    mem_var: Option<(String, usize, usize)>,
    pub mem_status_lbl: *mut GtkWidget,
    /// Glyph advance and visible row count measured by the last draw, for hit-testing clicks.
    pub mem_char_w: std::cell::Cell<f64>,
    pub mem_visible_rows: std::cell::Cell<usize>,
    pub mem_poke_addr: *mut GtkWidget,
    pub mem_poke_val: *mut GtkWidget,

    pub ext_win: Win95Window,
    pub ext_target_combo: *mut GtkWidget,
    pub ext_addr_entry: *mut GtkWidget,
    pub ext_word_cb: *mut GtkWidget,
    pub ext_title: *mut GtkWidget,
    pub ext_hex: *mut GtkWidget,
    pub ext_dec: *mut GtkWidget,
    pub ext_sdec: *mut GtkWidget,
    pub ext_oct: *mut GtkWidget,
    pub ext_bin: *mut GtkWidget,
    pub ext_ascii: *mut GtkWidget,
    pub ext_hi_badge: *mut GtkWidget,
    pub ext_lo_badge: *mut GtkWidget,
    pub ext_hi_hdr: *mut GtkWidget,
    pub ext_lo_hdr: *mut GtkWidget,
    pub ext_hi_entries: [*mut GtkWidget; 6],
    pub ext_lo_entries: [*mut GtkWidget; 6],
    pub ext_err_lbl: *mut GtkWidget,
    pub ext_target: ExtViewerTarget,
    pub ext_is_word: bool,
    pub ext_updating: bool,

    pub orig_win: Win95Window,
    pub orig_sw: *mut GtkWidget,
    pub orig_canvas: *mut GtkWidget,
    pub last_orig_cs_ip: Option<(u16, u16)>,

    pub sym_win: Win95Window,
    pub sym_tv: *mut GtkWidget,

    pub list_win: Win95Window,
    pub list_tv: *mut GtkWidget,

    pub debug_win: Win95Window,
    pub debug_log_tv: *mut GtkWidget,
    pub debug_cmd_entry: *mut GtkWidget,
    pub debug_history: String,

    pub cond_win: Win95Window,
    pub cond_entry: *mut GtkWidget,
    pub cond_enabled_cb: *mut GtkWidget,
    pub cond_status_lbl: *mut GtkWidget,

    pub dta_win: Win95Window,
    pub dta_tv: *mut GtkWidget,
}

unsafe fn make_scrolled_tv(editable: bool) -> (*mut GtkWidget, *mut GtkWidget) {
    let sw = gtk_scrolled_window_new(std::ptr::null_mut(), std::ptr::null_mut());
    gtk_scrolled_window_set_policy(sw, GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
    add_class(sw, "win95-sunken");
    let tv = gtk_text_view_new();
    gtk_text_view_set_monospace(tv, GTRUE);
    gtk_text_view_set_editable(tv, if editable { GTRUE } else { GFALSE });
    gtk_text_view_set_wrap_mode(tv, GTK_WRAP_NONE);
    gtk_container_add(sw, tv);
    (sw, tv)
}

unsafe fn status_label(win: &Win95Window) -> *mut GtkWidget {
    let l = new_label("");
    add_class(l, "win95-status");
    gtk_label_set_xalign(l, 0.0);
    gtk_box_pack_start(win.content_box, l, GFALSE, GFALSE, 2);
    l
}

impl AuxWindows {
    pub unsafe fn new(on_state_change: fn()) -> Self {
        // 1. frmFLAGS
        let flags_win = Win95Window::new("flags", "flags", 250, 310, false, Some(on_state_change));
        let fb = gtk_box_new(GTK_ORIENTATION_VERTICAL, 3);
        gtk_container_set_border_width(fb, 8);
        let mut flag_checks = [std::ptr::null_mut(); 9];
        for (i, (label, _)) in FLAG_DEFS.iter().enumerate() {
            let cb = gtk_check_button_new_with_label(cstr(label).as_ptr());
            flag_checks[i] = cb;
            gtk_box_pack_start(fb, cb, GFALSE, GFALSE, 1);
            connect_signal(
                cb,
                "toggled",
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                    on_flag_toggled,
                ),
                i as gpointer,
            );
        }
        let btn_lex = new_button("Lexical Flag Analyser...");
        gtk_box_pack_end(fb, btn_lex, GFALSE, GFALSE, 4);
        gtk_box_pack_start(flags_win.content_box, fb, GTRUE, GTRUE, 2);
        let flags_status_lbl = status_label(&flags_win);
        connect_signal(
            btn_lex,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_open_flag_analyzer,
            ),
            std::ptr::null_mut(),
        );

        // 2. frmFlagAnalyzer
        let flag_analyzer_win = Win95Window::new(
            "flag_analyzer",
            "lexical flag analyser",
            420,
            340,
            false,
            Some(on_state_change),
        );
        let (fa_sw, flag_analyzer_tv) = make_scrolled_tv(false);
        gtk_box_pack_start(flag_analyzer_win.content_box, fa_sw, GTRUE, GTRUE, 4);

        // 3. ALU
        let alu_win = Win95Window::new(
            "alu",
            "ALU - arithmetic & logic unit",
            420,
            260,
            false,
            Some(on_state_change),
        );
        let alu_canvas = gtk_drawing_area_new();
        gtk_widget_set_size_request(alu_canvas, 400, 220);
        gtk_box_pack_start(alu_win.content_box, alu_canvas, GTRUE, GTRUE, 4);
        connect_signal(
            alu_canvas,
            "draw",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
                GCallback,
            >(on_alu_draw),
            std::ptr::null_mut(),
        );

        // 4. frmFPU
        let fpu_win = Win95Window::new(
            "fpu",
            "FPU - 8087 math coprocessor",
            440,
            270,
            false,
            Some(on_state_change),
        );
        let (fpu_sw, fpu_tv) = make_scrolled_tv(false);
        gtk_box_pack_start(fpu_win.content_box, fpu_sw, GTRUE, GTRUE, 4);

        // 5. frmStack (Win95 scrollable LIFO table with stack_annotations & live edit)
        let stack_win = Win95Window::new("stack", "stack", 430, 380, false, Some(on_state_change));
        let st_top = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        add_class(st_top, "win95-toolbar");
        let btn_center_sp = new_button("Center SP");
        gtk_box_pack_start(st_top, btn_center_sp, GFALSE, GFALSE, 2);
        gtk_box_pack_start(st_top, new_label("(Scroll / Dbl-click word to edit)"), GFALSE, GFALSE, 2);
        gtk_box_pack_start(stack_win.content_box, st_top, GFALSE, GFALSE, 0);
        let st_frame = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
        add_class(st_frame, "win95-sunken");
        let stack_canvas = gtk_drawing_area_new();
        gtk_widget_set_size_request(stack_canvas, 400, 290);
        gtk_widget_add_events(stack_canvas, GDK_BUTTON_PRESS_MASK | GDK_SCROLL_MASK);
        gtk_box_pack_start(st_frame, stack_canvas, GTRUE, GTRUE, 0);
        gtk_box_pack_start(stack_win.content_box, st_frame, GTRUE, GTRUE, 4);
        let stack_status_lbl = new_label("SS:SP = 0700:FFFE  |  BP = 0000");
        add_class(stack_status_lbl, "win95-status");
        gtk_label_set_xalign(stack_status_lbl, 0.0);
        gtk_box_pack_start(stack_win.content_box, stack_status_lbl, GFALSE, GFALSE, 2);
        connect_signal(
            stack_canvas,
            "draw",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
                GCallback,
            >(on_stack_draw),
            std::ptr::null_mut(),
        );
        connect_signal(
            stack_canvas,
            "scroll-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventScroll, gpointer) -> gboolean,
                GCallback,
            >(on_stack_scroll),
            std::ptr::null_mut(),
        );
        connect_signal(
            stack_canvas,
            "button-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventButton, gpointer) -> gboolean,
                GCallback,
            >(on_stack_click),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_center_sp,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_stack_center_sp,
            ),
            std::ptr::null_mut(),
        );

        // 6. frmVars (Smart Per-Variable Inspector + Cairo Table + Modal Editor)
        let vars_win =
            Win95Window::new("vars", "variables", 580, 410, false, Some(on_state_change));
        let make_size_combo = || -> *mut GtkWidget {
            let c = gtk_combo_box_text_new();
            for sz in VarSize::ALL {
                let s = cstr(sz.label());
                gtk_combo_box_text_append_text(c, s.as_ptr());
            }
            gtk_combo_box_set_active(c, 1);
            c
        };
        let make_show_combo = || -> *mut GtkWidget {
            let c = gtk_combo_box_text_new();
            for sa in VarShowAs::ALL {
                let s = cstr(sa.label());
                gtk_combo_box_text_append_text(c, s.as_ptr());
            }
            gtk_combo_box_set_active(c, 0);
            c
        };

        let vbar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 3);
        add_class(vbar, "win95-toolbar");
        let vars_show_combo = make_show_combo();
        let vars_size_combo = make_size_combo();
        let vars_elems_entry = gtk_entry_new();
        gtk_entry_set_width_chars(vars_elems_entry, 4);
        set_entry_text(vars_elems_entry, "1");
        let btn_var_watch = new_button("+ Watch");
        let vars_filter_entry = gtk_entry_new();
        gtk_entry_set_width_chars(vars_filter_entry, 10);
        for w in [
            new_label("Show as:"),
            vars_show_combo,
            new_label("Size:"),
            vars_size_combo,
            new_label("Elems:"),
            vars_elems_entry,
            btn_var_watch,
            new_label("Filter:"),
            vars_filter_entry,
        ] {
            gtk_box_pack_start(vbar, w, GFALSE, GFALSE, 1);
        }
        gtk_box_pack_start(vars_win.content_box, vbar, GFALSE, GFALSE, 0);

        let v_frame = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
        add_class(v_frame, "win95-sunken");
        let v_sw = gtk_scrolled_window_new(std::ptr::null_mut(), std::ptr::null_mut());
        gtk_scrolled_window_set_policy(v_sw, GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
        let vars_canvas = gtk_drawing_area_new();
        gtk_widget_set_size_request(vars_canvas, 540, 220);
        gtk_widget_set_can_focus(vars_canvas, GTRUE);
        gtk_widget_add_events(vars_canvas, GDK_BUTTON_PRESS_MASK | GDK_KEY_PRESS_MASK);
        gtk_container_add(v_sw, vars_canvas);
        gtk_box_pack_start(v_frame, v_sw, GTRUE, GTRUE, 0);
        gtk_box_pack_start(vars_win.content_box, v_frame, GTRUE, GTRUE, 2);

        let vars_status_lbl = new_label("Select a variable (Space=format, Enter=edit, M=Mem, E=Ext, W=Watchpt)");
        add_class(vars_status_lbl, "win95-status");
        gtk_label_set_xalign(vars_status_lbl, 0.0);
        gtk_box_pack_start(vars_win.content_box, vars_status_lbl, GFALSE, GFALSE, 2);

        connect_signal(
            vars_canvas,
            "draw",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
                GCallback,
            >(on_vars_draw),
            std::ptr::null_mut(),
        );
        connect_signal(
            vars_canvas,
            "button-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventButton, gpointer) -> gboolean,
                GCallback,
            >(on_vars_click),
            std::ptr::null_mut(),
        );
        connect_signal(
            vars_canvas,
            "key-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventKey, gpointer) -> gboolean,
                GCallback,
            >(on_vars_key),
            std::ptr::null_mut(),
        );
        connect_signal(
            vars_size_combo,
            "changed",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_vars_size_changed,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            vars_show_combo,
            "changed",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_vars_show_changed,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            vars_elems_entry,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_vars_elems_activate,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_var_watch,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_vars_watch_open,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            vars_filter_entry,
            "changed",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_vars_filter_changed,
            ),
            std::ptr::null_mut(),
        );

        // 6b. Edit Variable / Buffer Modal
        let var_edit_win = Win95Window::new(
            "var_edit",
            "edit variable or buffer",
            390,
            240,
            false,
            None,
        );
        let veg = gtk_grid_new();
        gtk_grid_set_row_spacing(veg, 4);
        gtk_grid_set_column_spacing(veg, 6);
        gtk_container_set_border_width(veg, 8);
        let var_edit_name_lbl = new_label("Variable: -");
        let var_edit_addr_entry = gtk_entry_new();
        let var_edit_size_combo = make_size_combo();
        let var_edit_elems_entry = gtk_entry_new();
        let var_edit_show_combo = make_show_combo();
        let var_edit_val_entry = gtk_entry_new();
        gtk_entry_set_width_chars(var_edit_val_entry, 28);
        let var_edit_err_lbl = new_label("");
        gtk_label_set_xalign(var_edit_err_lbl, 0.0);
        gtk_grid_attach(veg, var_edit_name_lbl, 0, 0, 2, 1);
        gtk_grid_attach(veg, new_label("SEG:OFF:"), 0, 1, 1, 1);
        gtk_grid_attach(veg, var_edit_addr_entry, 1, 1, 1, 1);
        gtk_grid_attach(veg, new_label("Size:"), 0, 2, 1, 1);
        gtk_grid_attach(veg, var_edit_size_combo, 1, 2, 1, 1);
        gtk_grid_attach(veg, new_label("Elements:"), 0, 3, 1, 1);
        gtk_grid_attach(veg, var_edit_elems_entry, 1, 3, 1, 1);
        gtk_grid_attach(veg, new_label("Show as:"), 0, 4, 1, 1);
        gtk_grid_attach(veg, var_edit_show_combo, 1, 4, 1, 1);
        gtk_grid_attach(veg, new_label("Value:"), 0, 5, 1, 1);
        gtk_grid_attach(veg, var_edit_val_entry, 1, 5, 1, 1);
        gtk_grid_attach(veg, var_edit_err_lbl, 0, 6, 2, 1);
        let vebtn_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
        let btn_ve_ok = new_button("OK");
        let btn_ve_cancel = new_button("Cancel");
        gtk_box_pack_end(vebtn_row, btn_ve_cancel, GFALSE, GFALSE, 2);
        gtk_box_pack_end(vebtn_row, btn_ve_ok, GFALSE, GFALSE, 2);
        gtk_grid_attach(veg, vebtn_row, 0, 7, 2, 1);
        gtk_box_pack_start(var_edit_win.content_box, veg, GTRUE, GTRUE, 4);
        connect_signal(
            btn_ve_ok,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_var_edit_ok,
            ),
            std::ptr::null_mut(),
        );
        for entry in [var_edit_addr_entry, var_edit_elems_entry, var_edit_val_entry] {
            connect_signal(
                entry,
                "activate",
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                    on_var_edit_ok,
                ),
                std::ptr::null_mut(),
            );
        }
        connect_signal(
            btn_ve_cancel,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_var_edit_cancel,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            var_edit_win.window,
            "key-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventKey, gpointer) -> gboolean,
                GCallback,
            >(on_modal_esc_hide),
            var_edit_win.window as gpointer,
        );

        // 6c. Add Custom Watch Modal
        let watch_add_win =
            Win95Window::new("watch_add", "add watch address", 340, 200, false, None);
        let wg = gtk_grid_new();
        gtk_grid_set_row_spacing(wg, 4);
        gtk_grid_set_column_spacing(wg, 6);
        gtk_container_set_border_width(wg, 8);
        let watch_name_entry = gtk_entry_new();
        set_entry_text(watch_name_entry, "WATCH1");
        let watch_addr_entry = gtk_entry_new();
        set_entry_text(watch_addr_entry, "0700:0200");
        let watch_size_combo = make_size_combo();
        let watch_elems_entry = gtk_entry_new();
        set_entry_text(watch_elems_entry, "1");
        let watch_err_lbl = new_label("");
        gtk_grid_attach(wg, new_label("Name:"), 0, 0, 1, 1);
        gtk_grid_attach(wg, watch_name_entry, 1, 0, 1, 1);
        gtk_grid_attach(wg, new_label("SEG:OFF:"), 0, 1, 1, 1);
        gtk_grid_attach(wg, watch_addr_entry, 1, 1, 1, 1);
        gtk_grid_attach(wg, new_label("Size:"), 0, 2, 1, 1);
        gtk_grid_attach(wg, watch_size_combo, 1, 2, 1, 1);
        gtk_grid_attach(wg, new_label("Elements:"), 0, 3, 1, 1);
        gtk_grid_attach(wg, watch_elems_entry, 1, 3, 1, 1);
        gtk_grid_attach(wg, watch_err_lbl, 0, 4, 2, 1);
        let wbtn_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
        let btn_wa_ok = new_button("Add");
        let btn_wa_cancel = new_button("Cancel");
        gtk_box_pack_end(wbtn_row, btn_wa_cancel, GFALSE, GFALSE, 2);
        gtk_box_pack_end(wbtn_row, btn_wa_ok, GFALSE, GFALSE, 2);
        gtk_grid_attach(wg, wbtn_row, 0, 5, 2, 1);
        gtk_box_pack_start(watch_add_win.content_box, wg, GTRUE, GTRUE, 4);
        for entry in [watch_name_entry, watch_addr_entry, watch_elems_entry] {
            connect_signal(
                entry,
                "activate",
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                    on_watch_add_ok,
                ),
                std::ptr::null_mut(),
            );
        }
        connect_signal(
            btn_wa_ok,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_watch_add_ok,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_wa_cancel,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_watch_add_cancel,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            watch_add_win.window,
            "key-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventKey, gpointer) -> gboolean,
                GCallback,
            >(on_modal_esc_hide),
            watch_add_win.window as gpointer,
        );

        // 7. frmMemory (List / 16x16 Table Mode + 1 MB Scroll + Click-to-Select)
        let mem_win = Win95Window::new(
            "memory",
            "Random Access Memory",
            660,
            420,
            false,
            Some(on_state_change),
        );
        let mbar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 3);
        add_class(mbar, "win95-toolbar");
        let mem_seg_entry = gtk_entry_new();
        gtk_entry_set_width_chars(mem_seg_entry, 5);
        set_entry_text(mem_seg_entry, "0700");
        let mem_off_entry = gtk_entry_new();
        gtk_entry_set_width_chars(mem_off_entry, 5);
        set_entry_text(mem_off_entry, "0100");
        let btn_mem_go = new_button("Go");
        let mem_mode_combo = gtk_combo_box_text_new();
        gtk_combo_box_text_append_text(mem_mode_combo, cstr("Table 16x16").as_ptr());
        gtk_combo_box_text_append_text(mem_mode_combo, cstr("List 1-byte").as_ptr());
        gtk_combo_box_set_active(mem_mode_combo, 0);
        let btn_ivt = new_button("IVT");
        let btn_bda = new_button("BDA");
        let btn_com = new_button("COM");
        let btn_vga = new_button("VGA");
        let btn_cga = new_button("CGA");
        let btn_bios = new_button("BIOS");
        for w in [
            new_label("Seg:"),
            mem_seg_entry,
            new_label("Off:"),
            mem_off_entry,
            btn_mem_go,
            mem_mode_combo,
            btn_ivt,
            btn_bda,
            btn_com,
            btn_vga,
            btn_cga,
            btn_bios,
        ] {
            gtk_box_pack_start(mbar, w, GFALSE, GFALSE, 1);
        }
        gtk_box_pack_start(mem_win.content_box, mbar, GFALSE, GFALSE, 2);
        let m_frame = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 0);
        add_class(m_frame, "win95-sunken");
        let mem_canvas = gtk_drawing_area_new();
        gtk_widget_set_size_request(mem_canvas, 620, 300);
        gtk_widget_add_events(
            mem_canvas,
            GDK_BUTTON_PRESS_MASK | GDK_SCROLL_MASK | GDK_KEY_PRESS_MASK,
        );
        gtk_widget_set_can_focus(mem_canvas, GTRUE);
        gtk_box_pack_start(m_frame, mem_canvas, GTRUE, GTRUE, 0);
        let mem_adj = gtk_adjustment_new(0.0, 0.0, 1.0, 1.0, 1.0, 1.0);
        gtk_box_pack_start(m_frame, gtk_scrollbar_new(GTK_ORIENTATION_VERTICAL, mem_adj), GFALSE, GFALSE, 0);
        gtk_box_pack_start(mem_win.content_box, m_frame, GTRUE, GTRUE, 2);

        let mpoke = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        let mem_poke_addr = gtk_entry_new();
        gtk_entry_set_width_chars(mem_poke_addr, 10);
        set_entry_text(mem_poke_addr, "0700:0100");
        let mem_poke_val = gtk_entry_new();
        gtk_entry_set_width_chars(mem_poke_val, 6);
        set_entry_text(mem_poke_val, "00");
        let btn_mpoke = new_button("Poke Byte");
        gtk_box_pack_start(mpoke, new_label("Poke SEG:OFF"), GFALSE, GFALSE, 2);
        gtk_box_pack_start(mpoke, mem_poke_addr, GFALSE, GFALSE, 2);
        gtk_box_pack_start(mpoke, new_label("Hex:"), GFALSE, GFALSE, 2);
        gtk_box_pack_start(mpoke, mem_poke_val, GFALSE, GFALSE, 2);
        gtk_box_pack_start(mpoke, btn_mpoke, GFALSE, GFALSE, 2);
        let mem_var_combo = gtk_combo_box_text_new();
        gtk_widget_set_tooltip_text(mem_var_combo, cstr("Show a variable and mark its bytes").as_ptr());
        gtk_box_pack_start(mpoke, new_label("Jump to Var:"), GFALSE, GFALSE, 2);
        gtk_box_pack_start(mpoke, mem_var_combo, GTRUE, GTRUE, 2);
        gtk_box_pack_start(mem_win.content_box, mpoke, GFALSE, GFALSE, 2);
        let mem_status_lbl = status_label(&mem_win);
        for (widget, signal, f) in [
            (mem_adj as *mut GtkWidget, "value-changed", on_mem_scrollbar as unsafe extern "C" fn(*mut GtkWidget, gpointer)),
            (mem_var_combo, "changed", on_mem_var_pick),
            (mem_canvas, "map", on_mem_shown),
        ] {
            connect_signal(
                widget,
                signal,
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(f),
                std::ptr::null_mut(),
            );
        }
        connect_signal(
            mem_win.window,
            "key-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventKey, gpointer) -> gboolean,
                GCallback,
            >(on_mem_window_key),
            std::ptr::null_mut(),
        );

        connect_signal(
            mem_canvas,
            "draw",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
                GCallback,
            >(on_mem_draw),
            std::ptr::null_mut(),
        );
        connect_signal(
            mem_canvas,
            "key-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventKey, gpointer) -> gboolean,
                GCallback,
            >(on_mem_key),
            std::ptr::null_mut(),
        );
        connect_signal(
            mem_canvas,
            "scroll-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventScroll, gpointer) -> gboolean,
                GCallback,
            >(on_mem_scroll),
            std::ptr::null_mut(),
        );
        connect_signal(
            mem_canvas,
            "button-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventButton, gpointer) -> gboolean,
                GCallback,
            >(on_mem_click),
            std::ptr::null_mut(),
        );
        connect_signal(
            mem_mode_combo,
            "changed",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_mem_mode,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            mem_seg_entry,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_mem_refresh,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            mem_off_entry,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_mem_refresh,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            mem_poke_addr,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_mem_poke,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            mem_poke_val,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_mem_poke,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_mem_go,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_mem_refresh,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_mpoke,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_mem_poke,
            ),
            std::ptr::null_mut(),
        );
        for (btn, seg_idx) in [
            (btn_ivt, 0usize),
            (btn_bda, 1),
            (btn_com, 2),
            (btn_vga, 3),
            (btn_cga, 4),
            (btn_bios, 5),
        ] {
            connect_signal(
                btn,
                "clicked",
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                    on_mem_preset,
                ),
                seg_idx as gpointer,
            );
        }

        // 8. frmExtendedViewer (Live Bidirectional Register & Memory Viewer)
        let ext_win = Win95Window::new(
            "ext_viewer",
            "extended value viewer",
            460,
            520,
            false,
            Some(on_state_change),
        );
        let ext_top = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        add_class(ext_top, "win95-toolbar");
        let ext_target_combo = gtk_combo_box_text_new();
        for rn in EXT_REG_NAMES {
            let s = cstr(rn);
            gtk_combo_box_text_append_text(ext_target_combo, s.as_ptr());
        }
        gtk_combo_box_text_append_text(ext_target_combo, cstr("MEM").as_ptr());
        gtk_combo_box_set_active(ext_target_combo, 0);
        let ext_addr_entry = gtk_entry_new();
        gtk_entry_set_width_chars(ext_addr_entry, 10);
        set_entry_text(ext_addr_entry, "0700:0100");
        let ext_word_cb = gtk_check_button_new_with_label(cstr("Word").as_ptr());
        gtk_toggle_button_set_active(ext_word_cb, GTRUE);
        gtk_widget_set_tooltip_text(
            ext_word_cb,
            cstr("Checked = Word (16-bit), Unchecked = Byte (8-bit). Auto-selected per target; toggle anytime to override.")
                .as_ptr(),
        );
        for w in [
            new_label("Target:"),
            ext_target_combo,
            new_label("MEM:"),
            ext_addr_entry,
            ext_word_cb,
        ] {
            gtk_box_pack_start(ext_top, w, GFALSE, GFALSE, 1);
        }
        gtk_box_pack_start(ext_win.content_box, ext_top, GFALSE, GFALSE, 0);

        let ext_body = gtk_box_new(GTK_ORIENTATION_VERTICAL, 6);
        gtk_container_set_border_width(ext_body, 8);
        let ext_title = new_label("Register: AX");
        gtk_label_set_xalign(ext_title, 0.5);
        gtk_box_pack_start(ext_body, ext_title, GFALSE, GFALSE, 0);

        let ext_sub_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 12);
        let ext_hi_badge = new_label("AH: 00h (0)");
        let ext_lo_badge = new_label("AL: 00h (0)");
        gtk_box_pack_start(ext_sub_row, ext_hi_badge, GTRUE, GTRUE, 4);
        gtk_box_pack_start(ext_sub_row, ext_lo_badge, GTRUE, GTRUE, 4);
        gtk_box_pack_start(ext_body, ext_sub_row, GFALSE, GFALSE, 0);

        let base_labels = ["Hex:", "Unsigned:", "Signed:", "Octal:", "Binary:", "ASCII:"];

        // 8-bit side-by-side section (AH | AL)
        let f8 = gtk_frame_new(cstr("8-bit").as_ptr());
        let g8 = gtk_grid_new();
        gtk_grid_set_row_spacing(g8, 3);
        gtk_grid_set_column_spacing(g8, 6);
        gtk_container_set_border_width(g8, 6);
        let ext_hi_hdr = new_label("AH");
        let ext_lo_hdr = new_label("AL");
        gtk_grid_attach(g8, ext_hi_hdr, 1, 0, 1, 1);
        gtk_grid_attach(g8, ext_lo_hdr, 2, 0, 1, 1);
        let mut ext_hi_entries = [std::ptr::null_mut(); 6];
        let mut ext_lo_entries = [std::ptr::null_mut(); 6];
        for (i, lbl) in base_labels.iter().enumerate() {
            let row = (i + 1) as i32;
            gtk_grid_attach(g8, new_label(lbl), 0, row, 1, 1);
            let eh = gtk_entry_new();
            gtk_entry_set_width_chars(eh, 12);
            let el = gtk_entry_new();
            gtk_entry_set_width_chars(el, 12);
            gtk_grid_attach(g8, eh, 1, row, 1, 1);
            gtk_grid_attach(g8, el, 2, row, 1, 1);
            connect_signal(
                eh,
                "activate",
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                    on_ext_sub_activate,
                ),
                (0x100 | i) as gpointer,
            );
            connect_signal(
                el,
                "activate",
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                    on_ext_sub_activate,
                ),
                i as gpointer,
            );
            ext_hi_entries[i] = eh;
            ext_lo_entries[i] = el;
        }
        gtk_container_add(f8, g8);
        gtk_box_pack_start(ext_body, f8, GFALSE, GFALSE, 0);

        // 16-bit section (AX / full target)
        let f16 = gtk_frame_new(cstr("16-bit").as_ptr());
        let g16 = gtk_grid_new();
        gtk_grid_set_row_spacing(g16, 3);
        gtk_grid_set_column_spacing(g16, 6);
        gtk_container_set_border_width(g16, 6);
        let ext_hex = gtk_entry_new();
        let ext_dec = gtk_entry_new();
        let ext_sdec = gtk_entry_new();
        let ext_oct = gtk_entry_new();
        let ext_bin = gtk_entry_new();
        let ext_ascii = gtk_entry_new();
        for (i, (lbl, entry)) in base_labels
            .iter()
            .zip([ext_hex, ext_dec, ext_sdec, ext_oct, ext_bin, ext_ascii])
            .enumerate()
        {
            gtk_entry_set_width_chars(entry, 26);
            gtk_grid_attach(g16, new_label(lbl), 0, i as i32, 1, 1);
            gtk_grid_attach(g16, entry, 1, i as i32, 1, 1);
        }
        gtk_container_add(f16, g16);
        gtk_box_pack_start(ext_body, f16, GFALSE, GFALSE, 0);

        let ext_err_lbl = new_label("Press Enter in any field to write live");
        gtk_label_set_xalign(ext_err_lbl, 0.0);
        add_class(ext_err_lbl, "win95-status");
        gtk_box_pack_start(ext_win.content_box, ext_body, GTRUE, GTRUE, 0);
        gtk_box_pack_start(ext_win.content_box, ext_err_lbl, GFALSE, GFALSE, 2);

        connect_signal(
            ext_target_combo,
            "changed",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_ext_target_changed,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            ext_addr_entry,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_ext_mem_changed,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            ext_word_cb,
            "toggled",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_ext_word_toggled,
            ),
            std::ptr::null_mut(),
        );
        for (entry, field_idx) in [
            (ext_hex, 0usize),
            (ext_dec, 1),
            (ext_sdec, 2),
            (ext_oct, 3),
            (ext_bin, 4),
            (ext_ascii, 5),
        ] {
            connect_signal(
                entry,
                "activate",
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                    on_ext_field_activate,
                ),
                field_idx as gpointer,
            );
        }

        // 9. frmOrigCode (interactive Win95 source view with active line highlight & synced red breakpoints)
        let orig_win = Win95Window::new(
            "orig_code",
            "original source code",
            520,
            400,
            false,
            Some(on_state_change),
        );
        let orig_hint = new_label("Click a source line to toggle red breakpoint (synced with Disassembly)");
        add_class(orig_hint, "win95-status");
        gtk_label_set_xalign(orig_hint, 0.0);
        gtk_box_pack_start(orig_win.content_box, orig_hint, GFALSE, GFALSE, 2);
        let orig_head = gtk_drawing_area_new();
        gtk_widget_set_size_request(orig_head, -1, 18);
        gtk_box_pack_start(orig_win.content_box, orig_head, GFALSE, GFALSE, 0);
        connect_signal(
            orig_head,
            "draw",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
                GCallback,
            >(on_orig_head_draw),
            std::ptr::null_mut(),
        );
        let orig_sw = gtk_scrolled_window_new(std::ptr::null_mut(), std::ptr::null_mut());
        gtk_scrolled_window_set_policy(orig_sw, GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
        add_class(orig_sw, "win95-sunken");
        let orig_canvas = gtk_drawing_area_new();
        gtk_widget_set_size_request(orig_canvas, 480, 340);
        gtk_widget_add_events(orig_canvas, GDK_BUTTON_PRESS_MASK);
        gtk_container_add(orig_sw, orig_canvas);
        gtk_box_pack_start(orig_win.content_box, orig_sw, GTRUE, GTRUE, 2);
        connect_signal(
            orig_canvas,
            "draw",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
                GCallback,
            >(on_orig_draw),
            std::ptr::null_mut(),
        );
        connect_signal(
            orig_canvas,
            "button-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventButton, gpointer) -> gboolean,
                GCallback,
            >(on_orig_click),
            std::ptr::null_mut(),
        );

        // 10. frmSymbolTableViewer
        let sym_win = Win95Window::new(
            "symbols",
            "symbol table",
            480,
            320,
            false,
            Some(on_state_change),
        );
        let (sy_sw, sym_tv) = make_scrolled_tv(false);
        gtk_box_pack_start(sym_win.content_box, sy_sw, GTRUE, GTRUE, 4);

        // 11. frmListing
        let list_win = Win95Window::new(
            "listing",
            "assembler listing",
            560,
            360,
            false,
            Some(on_state_change),
        );
        let (l_sw, list_tv) = make_scrolled_tv(false);
        gtk_box_pack_start(list_win.content_box, l_sw, GTRUE, GTRUE, 4);

        // 12. frmDebugLog
        let debug_win = Win95Window::new(
            "debug_log",
            "debug log - debug.exe emulation",
            540,
            360,
            false,
            Some(on_state_change),
        );
        let (d_sw, debug_log_tv) = make_scrolled_tv(false);
        gtk_box_pack_start(debug_win.content_box, d_sw, GTRUE, GTRUE, 2);
        let dbar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        let debug_cmd_entry = gtk_entry_new();
        gtk_widget_set_hexpand(debug_cmd_entry, GTRUE);
        set_entry_text(debug_cmd_entry, "r");
        let btn_dbg_run = new_button("Execute");
        gtk_box_pack_start(dbar, new_label("-"), GFALSE, GFALSE, 4);
        gtk_box_pack_start(dbar, debug_cmd_entry, GTRUE, GTRUE, 2);
        gtk_box_pack_start(dbar, btn_dbg_run, GFALSE, GFALSE, 2);
        gtk_box_pack_start(debug_win.content_box, dbar, GFALSE, GFALSE, 4);
        connect_signal(
            btn_dbg_run,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_debug_cmd,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            debug_cmd_entry,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_debug_cmd,
            ),
            std::ptr::null_mut(),
        );

        // 13. frmStopOnCondition
        let cond_win = Win95Window::new(
            "condition",
            "stop on condition",
            380,
            170,
            false,
            Some(on_state_change),
        );
        // 14. frmDOS_FILE (DTA & Open DOS Handles Inspector)
        let dta_win = Win95Window::new(
            "dos_dta",
            "DOS File System & DTA",
            500,
            320,
            false,
            Some(on_state_change),
        );
        let (sw_dta, dta_tv) = make_scrolled_tv(false);
        gtk_box_pack_start(dta_win.content_box, sw_dta, GTRUE, GTRUE, 4);
        let cb_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 6);
        gtk_container_set_border_width(cb_box, 8);
        let cond_enabled_cb =
            gtk_check_button_new_with_label(cstr("Enable Stop Condition").as_ptr());
        let cond_entry = gtk_entry_new();
        set_entry_text(cond_entry, "AX=1234h");
        let btn_cond_apply = new_button("Apply Condition");
        let cond_status_lbl = new_label("Condition: Disabled");
        gtk_box_pack_start(cb_box, cond_enabled_cb, GFALSE, GFALSE, 2);
        gtk_box_pack_start(
            cb_box,
            new_label("Expression (e.g., AX=1234h, ZF=1, [0700:0100]=FFh):"),
            GFALSE,
            GFALSE,
            2,
        );
        gtk_box_pack_start(cb_box, cond_entry, GFALSE, GFALSE, 2);
        gtk_box_pack_start(cb_box, btn_cond_apply, GFALSE, GFALSE, 2);
        gtk_box_pack_start(cb_box, cond_status_lbl, GFALSE, GFALSE, 2);
        gtk_box_pack_start(cond_win.content_box, cb_box, GTRUE, GTRUE, 2);
        connect_signal(
            cond_entry,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_cond_apply,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_cond_apply,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_cond_apply,
            ),
            std::ptr::null_mut(),
        );

        Self {
            flags_win,
            flag_checks,
            flag_updating: false,
            flags_status_lbl,
            prev_flags: 0x0202,
            flag_analyzer_win,
            flag_analyzer_tv,
            alu_win,
            alu_canvas,
            fpu_win,
            fpu_tv,
            stack_win,
            stack_canvas,
            stack_status_lbl,
            stack_scroll_words: 0,
            vars_win,
            vars_sw: v_sw,
            vars_canvas,
            vars_size_combo,
            vars_elems_entry,
            vars_show_combo,
            vars_filter_entry,
            vars_status_lbl,
            vars_state: VarsTableState::default(),
            vars_ui_updating: false,
            var_edit_win,
            var_edit_name_lbl,
            var_edit_addr_entry,
            var_edit_val_entry,
            var_edit_size_combo,
            var_edit_elems_entry,
            var_edit_show_combo,
            var_edit_err_lbl,
            var_edit_row_idx: None,
            watch_add_win,
            watch_name_entry,
            watch_addr_entry,
            watch_size_combo,
            watch_elems_entry,
            watch_err_lbl,
            mem_win,
            mem_seg_entry,
            mem_off_entry,
            mem_mode_combo,
            mem_canvas,
            mem_prev_bytes: Vec::new(),
            mem_changed: std::collections::HashSet::new(),
            mem_edit: None,
            mem_view: std::cell::Cell::new((0x0700, 0x7100)),
            mem_adj,
            mem_var_combo,
            mem_var_names: Vec::new(),
            mem_var: None,
            mem_status_lbl,
            mem_char_w: std::cell::Cell::new(7.0),
            mem_visible_rows: std::cell::Cell::new(0),
            mem_poke_addr,
            mem_poke_val,
            ext_win,
            ext_target_combo,
            ext_addr_entry,
            ext_word_cb,
            ext_title,
            ext_hex,
            ext_dec,
            ext_sdec,
            ext_oct,
            ext_bin,
            ext_ascii,
            ext_hi_badge,
            ext_lo_badge,
            ext_hi_hdr,
            ext_lo_hdr,
            ext_hi_entries,
            ext_lo_entries,
            ext_err_lbl,
            ext_target: ExtViewerTarget::Reg("AX".into()),
            ext_is_word: true,
            ext_updating: false,
            orig_win,
            orig_sw,
            orig_canvas,
            last_orig_cs_ip: None,
            sym_win,
            sym_tv,
            list_win,
            list_tv,
            debug_win,
            debug_log_tv,
            debug_cmd_entry,
            debug_history: "MS-DOS debug.exe emulation ready. Commands: r, d, e, u, t, g, h\n"
                .into(),
            cond_win,
            cond_entry,
            cond_enabled_cb,
            cond_status_lbl,
            dta_win,
            dta_tv,
        }
    }

    pub unsafe fn resize_vars_canvas(&self) {
        let vis_count = self.vars_state.visible_indices().len();
        let v_req_h = ((vis_count * 18) + 28).max(200) as libc::c_int;
        gtk_widget_set_size_request(self.vars_canvas, 540, v_req_h);
    }

    pub unsafe fn scroll_vars_selection_into_view(&self) {
        let Some(sel) = self.vars_state.selected else {
            return;
        };
        let Some(pos) = self
            .vars_state
            .visible_indices()
            .iter()
            .position(|&i| i == sel)
        else {
            return;
        };
        let adj = gtk_scrolled_window_get_vadjustment(self.vars_sw);
        if adj.is_null() {
            return;
        }
        let row_top = 20.0 + (pos as f64) * 18.0;
        let row_bot = row_top + 18.0;
        let val = gtk_adjustment_get_value(adj);
        let page = gtk_adjustment_get_page_size(adj);
        if row_top < val {
            gtk_adjustment_set_value(adj, (row_top - 20.0).max(0.0));
        } else if page > 0.0 && row_bot > val + page {
            gtk_adjustment_set_value(adj, (row_bot - page).max(0.0));
        }
    }

    pub unsafe fn sync_vars(&mut self, asm: Option<&AssemblerResult>, cpu: &Cpu8086) {
        self.vars_state.sync_from_asm(asm, cpu);
        self.sync_vars_toolbar();
    }

    pub unsafe fn sync_vars_toolbar(&mut self) {
        self.vars_ui_updating = true;
        if let Some(row) = self.vars_state.selected_row().cloned() {
            gtk_combo_box_set_active(self.vars_size_combo, row.size.index() as libc::c_int);
            set_entry_text(self.vars_elems_entry, &row.elements.to_string());
            gtk_combo_box_set_active(self.vars_show_combo, row.show_as.index() as libc::c_int);
            let summary = if row.kind == "equ" {
                format!("EQU constant = {}", row.formatted_value())
            } else {
                format_multi_base_summary(&row.last_bytes, row.size)
            };
            set_label_text(self.vars_status_lbl, &summary);
        } else {
            set_label_text(
                self.vars_status_lbl,
                "No variable selected (click row, Space=format, Enter=edit)",
            );
        }
        self.vars_ui_updating = false;
    }

    pub unsafe fn open_var_edit_modal(&mut self) {
        let Some(idx) = self.vars_state.selected else {
            return;
        };
        let Some(row) = self.vars_state.rows.get(idx).cloned() else {
            return;
        };
        if row.kind == "equ" {
            set_label_text(self.vars_status_lbl, "EQU constants are read-only compile-time values");
            return;
        }
        self.var_edit_row_idx = Some(idx);
        set_label_text(self.var_edit_name_lbl, &format!("Variable: {}", row.name));
        set_entry_text(
            self.var_edit_addr_entry,
            &format!("{:04X}:{:04X}", row.segment, row.offset),
        );
        gtk_combo_box_set_active(self.var_edit_size_combo, row.size.index() as libc::c_int);
        set_entry_text(self.var_edit_elems_entry, &row.elements.to_string());
        gtk_combo_box_set_active(self.var_edit_show_combo, row.show_as.index() as libc::c_int);
        set_entry_text(self.var_edit_val_entry, &row.formatted_value());
        set_label_text(self.var_edit_err_lbl, "");
        self.var_edit_win.present();
        gtk_widget_grab_focus(self.var_edit_val_entry);
    }

    pub unsafe fn show_ext_register(&mut self, name: &str, cpu: &Cpu8086) {
        self.ext_target = ExtViewerTarget::Reg(name.to_ascii_uppercase());
        self.ext_is_word = !is_byte_reg(name);
        self.refresh_ext_viewer(cpu);
        set_label_text(self.ext_err_lbl, "Press Enter in any field to write live");
        self.ext_win.present();
    }

    pub unsafe fn open_ext_mem(&mut self, seg: u16, off: u16, is_word: bool, cpu: &Cpu8086) {
        self.ext_target = ExtViewerTarget::Mem { seg, off, is_word };
        self.ext_is_word = is_word;
        self.refresh_ext_viewer(cpu);
        self.ext_win.present();
    }

    pub unsafe fn refresh_ext_viewer(&mut self, cpu: &Cpu8086) {
        self.ext_updating = true;
        match &self.ext_target {
            ExtViewerTarget::Reg(name) => {
                if let Some(pos) = EXT_REG_NAMES.iter().position(|r| r == name) {
                    gtk_combo_box_set_active(self.ext_target_combo, pos as libc::c_int);
                }
            }
            ExtViewerTarget::Mem { seg, off, .. } => {
                gtk_combo_box_set_active(
                    self.ext_target_combo,
                    EXT_REG_NAMES.len() as libc::c_int,
                );
                set_entry_text(self.ext_addr_entry, &format!("{:04X}:{:04X}", seg, off));
            }
        }
        gtk_toggle_button_set_active(
            self.ext_word_cb,
            if self.ext_is_word { GTRUE } else { GFALSE },
        );
        let fmt = format_ext_fields_mode(cpu, &self.ext_target, self.ext_is_word);
        set_label_text(self.ext_title, &fmt.title);
        set_label_text(
            self.ext_hi_badge,
            &format!("{}: {}h ({})", fmt.hi.name, fmt.hi.hex, fmt.hi.unsigned),
        );
        set_label_text(
            self.ext_lo_badge,
            &format!("{}: {}h ({})", fmt.lo.name, fmt.lo.hex, fmt.lo.unsigned),
        );
        set_label_text(self.ext_hi_hdr, &fmt.hi.name);
        set_label_text(self.ext_lo_hdr, &fmt.lo.name);
        for (i, val) in [
            &fmt.hi.hex,
            &fmt.hi.unsigned,
            &fmt.hi.signed,
            &fmt.hi.octal,
            &fmt.hi.binary,
            &fmt.hi.ascii,
        ]
        .into_iter()
        .enumerate()
        {
            set_entry_text(self.ext_hi_entries[i], val);
        }
        for (i, val) in [
            &fmt.lo.hex,
            &fmt.lo.unsigned,
            &fmt.lo.signed,
            &fmt.lo.octal,
            &fmt.lo.binary,
            &fmt.lo.ascii,
        ]
        .into_iter()
        .enumerate()
        {
            set_entry_text(self.ext_lo_entries[i], val);
        }
        set_entry_text(self.ext_hex, &fmt.hex);
        set_entry_text(self.ext_dec, &fmt.unsigned);
        set_entry_text(self.ext_sdec, &fmt.signed);
        set_entry_text(self.ext_oct, &fmt.octal);
        set_entry_text(self.ext_bin, &fmt.binary);
        set_entry_text(self.ext_ascii, &fmt.ascii);
        self.ext_updating = false;
    }

    pub unsafe fn refresh(
        &mut self,
        cpu: &Cpu8086,
        asm: Option<&AssemblerResult>,
        source: &str,
    ) -> bool {
        // Flags
        self.flag_updating = true;
        let diff_flags = cpu.regs.flags ^ self.prev_flags;
        for (i, (_, mask)) in FLAG_DEFS.iter().enumerate() {
            gtk_toggle_button_set_active(
                self.flag_checks[i],
                if (cpu.regs.flags & mask) != 0 {
                    GTRUE
                } else {
                    GFALSE
                },
            );
            let ctx = gtk_widget_get_style_context(self.flag_checks[i]);
            let cls = cstr("win95-reg-changed");
            if (diff_flags & mask) != 0 {
                gtk_style_context_add_class(ctx, cls.as_ptr());
            } else {
                gtk_style_context_remove_class(ctx, cls.as_ptr());
            }
        }
        self.prev_flags = cpu.regs.flags;
        self.flag_updating = false;
        let on = FLAG_DEFS.iter().filter(|(_, mask)| cpu.regs.flags & mask != 0).map(|(name, _)| &name[..2]);
        set_label_text(
            self.flags_status_lbl,
            &format!("FLAGS = {:04X}h  |  {}", cpu.regs.flags, on.collect::<Vec<_>>().join(" ")),
        );

        // Lexical Flag Analyzer
        let f = cpu.regs.flags;
        let cf = (f & flag_masks::CF) != 0;
        let zf = (f & flag_masks::ZF) != 0;
        let sf = (f & flag_masks::SF) != 0;
        let of = (f & flag_masks::OF) != 0;
        let pf = (f & flag_masks::PF) != 0;
        let conds = [
            ("JE / JZ", "ZF == 1", zf),
            ("JNE / JNZ", "ZF == 0", !zf),
            ("JC / JB / JNAE", "CF == 1", cf),
            ("JNC / JAE / JNB", "CF == 0", !cf),
            ("JA / JNBE", "CF == 0 && ZF == 0", !cf && !zf),
            ("JBE / JNA", "CF == 1 || ZF == 1", cf || zf),
            ("JG / JNLE", "ZF == 0 && SF == OF", !zf && (sf == of)),
            ("JGE / JNL", "SF == OF", sf == of),
            ("JL / JNGE", "SF != OF", sf != of),
            ("JLE / JNG", "ZF == 1 || SF != OF", zf || (sf != of)),
            ("JS", "SF == 1", sf),
            ("JNS", "SF == 0", !sf),
            ("JO", "OF == 1", of),
            ("JNO", "OF == 0", !of),
            ("JP / JPE", "PF == 1", pf),
            ("JNP / JPO", "PF == 0", !pf),
        ];
        let mut fa_txt = format!(
            "FLAGS = {:04X}h  [CF={} ZF={} SF={} OF={} PF={}]\n\n",
            f, cf as u8, zf as u8, sf as u8, of as u8, pf as u8
        );
        for (ins, rule, will_jump) in conds {
            fa_txt.push_str(&format!(
                "{:<16} {:<24} => {}\n",
                ins,
                rule,
                if will_jump { "WILL JUMP" } else { "no jump" }
            ));
        }
        set_text_view_text(self.flag_analyzer_tv, &fa_txt);

        // ALU redraw
        gtk_widget_queue_draw(self.alu_canvas);

        // FPU (live 8087 FPU state from Cpu8086)
        let fpu = &cpu.fpu;
        let st = |i: u8| fpu.st[((fpu.top.wrapping_add(i)) & 7) as usize];
        let fpu_txt = format!(
            "8087 FPU Coprocessor State  (Last Op: {})\n\
            Control Word: {:04X}h   Status Word: {:04X}h\n\
            Tag Word:     {:04X}h   TOP: {}\n\n\
            ST(0): {:14.6}    ST(4): {:14.6}\n\
            ST(1): {:14.6}    ST(5): {:14.6}\n\
            ST(2): {:14.6}    ST(6): {:14.6}\n\
            ST(3): {:14.6}    ST(7): {:14.6}\n",
            if fpu.last_op.is_empty() { "FINIT" } else { &fpu.last_op },
            fpu.control_word,
            fpu.status_word,
            fpu.tag_word,
            fpu.top,
            st(0),
            st(4),
            st(1),
            st(5),
            st(2),
            st(6),
            st(3),
            st(7),
        );
        set_text_view_text(self.fpu_tv, &fpu_txt);

        // Stack redraw
        set_label_text(
            self.stack_status_lbl,
            &format!(
                "SS:SP = {:04X}:{:04X}  |  BP = {:04X}",
                cpu.regs.ss, cpu.regs.sp, cpu.regs.bp
            ),
        );
        gtk_widget_queue_draw(self.stack_canvas);

        // Vars (Smart Cairo Table)
        self.vars_state.update_values(cpu);
        let vis_count = self.vars_state.visible_indices().len();
        let v_req_h = ((vis_count * 18) + 28).max(200) as libc::c_int;
        gtk_widget_set_size_request(self.vars_canvas, 540, v_req_h);
        self.sync_vars_toolbar();
        gtk_widget_queue_draw(self.vars_canvas);

        // Live Extended Value Viewer
        if gtk_widget_get_visible(self.ext_win.window) != 0 {
            self.refresh_ext_viewer(cpu);
        }

        // Memory (Cairo Table/List): diff RAM only while the window is shown
        if gtk_widget_get_visible(self.mem_win.window) != 0 {
            let changed = changed_addrs(&self.mem_prev_bytes, &cpu.ram);
            self.mem_changed.clear();
            if changed.len() <= MEM_HIGHLIGHT_MAX {
                self.mem_changed.extend(changed);
            }
            self.mem_prev_bytes.clone_from(&cpu.ram);
            self.mem_update_vars();
            self.mem_update_status(cpu);
        } else {
            self.mem_prev_bytes.clear();
            self.mem_changed.clear();
        }
        gtk_widget_queue_draw(self.mem_canvas);

        // Original source code redraw + auto-follow active line only when (CS, IP) changed
        let line_count = source.lines().count().max(1);
        let req_h = ((line_count * 18) + 24).max(320) as libc::c_int;
        gtk_widget_set_size_request(self.orig_canvas, 480, req_h);
        let cs_ip = (cpu.regs.cs, cpu.regs.ip);
        if self.last_orig_cs_ip != Some(cs_ip) {
            self.last_orig_cs_ip = Some(cs_ip);
            if let Some(res) = asm {
                let cur_phys = phys_addr(cpu.regs.cs, cpu.regs.ip) as u32;
                if let Some(&ln) = res.addr_to_line.get(&cur_phys) {
                    let adj = gtk_scrolled_window_get_vadjustment(self.orig_sw);
                    if !adj.is_null() {
                        let line_top = (ln.saturating_sub(1) as f64) * 18.0;
                        if let Some(v) = scroll_to_show_row(
                            line_top,
                            18.0,
                            gtk_adjustment_get_value(adj),
                            gtk_adjustment_get_page_size(adj),
                        ) {
                            gtk_adjustment_set_value(adj, v);
                        }
                    }
                }
            }
        }
        gtk_widget_queue_draw(self.orig_canvas);

        // Symbols & Listing
        if let Some(res) = asm {
            set_text_view_text(self.sym_tv, &res.symbol_text);
            set_text_view_text(self.list_tv, &res.listing_text);
        }

        // DTA & Open DOS Handles
        let drv_ch = (b'A' + (cpu.vdrive.current_drive as u8).min(5)) as char;
        let cwd = &cpu.vdrive.cwds[cpu.vdrive.current_drive.min(5)];
        let mut dta_txt = format!(
            "Current DOS Drive: {}:\\{}\nDTA Address:       {:04X}:{:04X}\n\nOpen DOS Handles:\n",
            drv_ch, cwd, cpu.dta_segment, cpu.dta_offset
        );
        let handles = cpu.vdrive.open_handles_summary();
        if handles.is_empty() {
            dta_txt.push_str("  (none)\n");
        } else {
            for (h, path, pos, mode) in handles {
                dta_txt.push_str(&format!(
                    "  Handle {:04X}h  mode={}  pos={}  {}\n",
                    h, mode, pos, path
                ));
            }
        }
        dta_txt.push_str("\nDTA Buffer (64 bytes):\n");
        for row in 0..4u16 {
            let roff = cpu.dta_offset.wrapping_add(row * 16);
            dta_txt.push_str(&format!("{:04X}:{:04X}  ", cpu.dta_segment, roff));
            let mut asc = String::new();
            for col in 0..16u16 {
                let b = cpu.read_mem8(cpu.dta_segment, roff.wrapping_add(col));
                dta_txt.push_str(&format!("{:02X} ", b));
                asc.push(if (0x20..=0x7E).contains(&b) { b as char } else { '.' });
            }
            dta_txt.push_str(&format!(" |{}|\n", asc));
        }
        set_text_view_text(self.dta_tv, &dta_txt);
        diff_flags != 0
            || self.vars_state.rows.iter().any(|r| r.changed)
            || !self.mem_changed.is_empty()
    }

    pub unsafe fn clear_change_highlights(&mut self) {
        let cls = cstr("win95-reg-changed");
        for &w in &self.flag_checks {
            let ctx = gtk_widget_get_style_context(w);
            gtk_style_context_remove_class(ctx, cls.as_ptr());
        }
        let mut any_var = false;
        for row in &mut self.vars_state.rows {
            if row.changed {
                row.changed = false;
                any_var = true;
            }
        }
        if any_var {
            gtk_widget_queue_draw(self.vars_canvas);
        }
        if !self.mem_changed.is_empty() {
            self.mem_changed.clear();
            gtk_widget_queue_draw(self.mem_canvas);
        }
    }
}

/// Addresses end here; the highest one is FFFFFh.
pub const RAM_END: usize = 0x10_0000;

/// `addr` written with this segment when it can reach it, otherwise with the 64 KB block it is in.
pub fn seg_off_at(seg: u16, addr: usize) -> (u16, u16) {
    match addr.checked_sub((seg as usize) << 4) {
        Some(off) if off <= 0xFFFF => (seg, off as u16),
        _ => (((addr >> 4) & 0xF000) as u16, (addr & 0xFFFF) as u16),
    }
}

/// First address of a view of `page` bytes that should start at `addr`.
fn clamp_top(addr: isize, page: usize) -> usize {
    (addr.max(0) as usize).min(RAM_END.saturating_sub(page))
}

pub unsafe fn char_width(cr: *mut cairo_t) -> f64 {
    let mut ext = cairo_text_extents_t::default();
    cairo_text_extents(cr, cstr("0000000000").as_ptr(), &mut ext);
    if ext.x_advance > 0.0 { ext.x_advance / 10.0 } else { 7.0 }
}

/// The Memory window: what it shows and where its cursor is.
impl AuxWindows {
    unsafe fn mem_per_row(&self) -> usize {
        if gtk_combo_box_get_active(self.mem_mode_combo) == 1 { 1 } else { 16 }
    }

    unsafe fn mem_page(&self) -> usize {
        self.mem_visible_rows.get().max(1) * self.mem_per_row()
    }

    unsafe fn mem_sync_scrollbar(&self) {
        let row = self.mem_per_row() as f64;
        let rows = self.mem_visible_rows.get().max(1) as f64;
        let top = (self.mem_view.get().1 as f64 / row).floor();
        gtk_adjustment_configure(self.mem_adj, top, 0.0, RAM_END as f64 / row, 1.0, rows, rows);
    }

    /// Moves the view; stops at both ends of the memory.
    unsafe fn mem_scroll_to(&self, addr: isize) {
        let top = clamp_top(addr, self.mem_page());
        let (seg, off) = seg_off_at(self.mem_view.get().0, top);
        self.mem_view.set((seg, top));
        set_entry_text(self.mem_seg_entry, &format!("{seg:04X}"));
        set_entry_text(self.mem_off_entry, &format!("{off:04X}"));
        self.mem_sync_scrollbar();
        gtk_widget_queue_draw(self.mem_canvas);
    }

    unsafe fn mem_set_cursor(&mut self, addr: usize, ascii: bool, cpu: &Cpu8086) {
        self.mem_edit = Some(MemEdit::at(addr, ascii));
        let (seg, off) = seg_off_at(self.mem_view.get().0, addr);
        set_entry_text(self.mem_poke_addr, &format!("{seg:04X}:{off:04X}"));
        set_entry_text(self.mem_poke_val, &format!("{:02X}", cpu.read_phys8(addr)));
        // Follow the cursor out of the view, row by row.
        let (top, page, row) = (self.mem_view.get().1, self.mem_page(), self.mem_per_row());
        if addr < top {
            self.mem_scroll_to(top as isize - ((top - addr).div_ceil(row) * row) as isize);
        } else if addr >= top + page {
            self.mem_scroll_to((top + ((addr - top - page) / row + 1) * row) as isize);
        }
        self.mem_update_status(cpu);
        gtk_widget_queue_draw(self.mem_canvas);
    }

    unsafe fn mem_goto(&mut self, seg: u16, off: u16, cpu: &Cpu8086) {
        let addr = phys_addr(seg, off);
        self.mem_view.set((seg, addr));
        self.mem_scroll_to(addr as isize);
        self.mem_set_cursor(addr, false, cpu);
    }

    /// Shows a variable from the start of its row and marks its bytes.
    unsafe fn mem_show_var(&mut self, row: &crate::gui::vars_model::VarRowState, cpu: &Cpu8086) {
        let addrs = row.phys_addresses();
        let Some(&first) = addrs.first() else { return };
        self.mem_var = Some((row.name.clone(), first, addrs.len()));
        let off = row.offset - row.offset % self.mem_per_row() as u16;
        self.mem_goto(row.segment, off, cpu);
        self.mem_set_cursor(first, false, cpu);
    }

    /// Keeps the list of variables and the marked one in step with the Variables window.
    unsafe fn mem_update_vars(&mut self) {
        let rows: Vec<_> = self.vars_state.rows.iter().filter(|r| r.kind != "equ").collect();
        if !rows.iter().map(|r| &r.name).eq(self.mem_var_names.iter()) {
            self.mem_var_names = rows.iter().map(|r| r.name.clone()).collect();
            gtk_combo_box_text_remove_all(self.mem_var_combo);
            for name in &self.mem_var_names {
                gtk_combo_box_text_append_text_raw(self.mem_var_combo, cstr(name).as_ptr());
            }
        }
        if let Some((name, ..)) = self.mem_var.take() {
            let row = rows.iter().find(|r| r.name == name);
            self.mem_var = row.map(|r| r.phys_addresses()).and_then(|a| Some((name, *a.first()?, a.len())));
        }
    }

    unsafe fn mem_update_status(&self, cpu: &Cpu8086) {
        let (seg, top) = self.mem_view.get();
        let text = match &self.mem_edit {
            Some(ed) => {
                let (seg, off) = seg_off_at(seg, ed.phys);
                let b = cpu.read_phys8(ed.phys);
                let ch = if (0x20..=0x7E).contains(&b) { b as char } else { '.' };
                let var = match &self.mem_var {
                    Some((name, first, len)) if (*first..first + len).contains(&ed.phys) => {
                        format!("  |  {name}+{}", ed.phys - first)
                    }
                    _ => String::new(),
                };
                format!("{seg:04X}:{off:04X} ({:05X}h) = {b:02X}h  {b}  '{ch}'{var}", ed.phys)
            }
            None => format!("{top:05X}h - {:05X}h", top + self.mem_page() - 1),
        };
        set_label_text(self.mem_status_lbl, &text);
    }
}

pub fn parse_hex_u16(s: &str) -> Option<u16> {
    let t = s
        .trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X")
        .trim_end_matches('h')
        .trim_end_matches('H');
    u16::from_str_radix(t, 16).ok()
}

pub fn parse_seg_off(s: &str) -> Option<(u16, u16)> {
    let mut parts = s.trim().split(':');
    let seg = parse_hex_u16(parts.next()?)?;
    let off = parse_hex_u16(parts.next()?)?;
    Some((seg, off))
}

unsafe extern "C" fn on_flag_toggled(_btn: *mut GtkWidget, data: gpointer) {
    let idx = data as usize;
    with_app_mut(|app| {
        if app.aux.flag_updating || idx >= FLAG_DEFS.len() {
            return;
        }
        let mask = FLAG_DEFS[idx].1;
        let active = gtk_toggle_button_get_active(app.aux.flag_checks[idx]) != 0;
        if active {
            app.cpu.regs.flags |= mask;
        } else {
            app.cpu.regs.flags &= !mask;
        }
        app.refresh_all();
    });
}

unsafe extern "C" fn on_open_flag_analyzer(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| app.aux.flag_analyzer_win.present());
}

unsafe extern "C" fn on_alu_draw(
    widget: *mut GtkWidget,
    cr: *mut cairo_t,
    _data: gpointer,
) -> gboolean {
    let w = gtk_widget_get_allocated_width(widget).max(360) as f64;
    let h = gtk_widget_get_allocated_height(widget).max(200) as f64;
    cairo_set_source_rgb(cr, 0.75, 0.75, 0.75);
    cairo_rectangle(cr, 0.0, 0.0, w, h);
    cairo_fill(cr);

    with_app(|app| {
        let ax = app.cpu.regs.ax;
        let bx = app.cpu.regs.bx;
        let cx = app.cpu.regs.cx;
        let dx = app.cpu.regs.dx;
        let f = app.cpu.regs.flags;

        let alu = &app.cpu.last_alu_op;
        let op_a_lbl = if alu.op_a_name.is_empty() { "AX" } else { &alu.op_a_name };
        let op_b_lbl = if alu.op_b_name.is_empty() { "BX" } else { &alu.op_b_name };
        let op_a_v = if alu.mnemonic.is_empty() { ax } else { alu.op_a_val };
        let op_b_v = if alu.mnemonic.is_empty() { bx } else { alu.op_b_val };
        let res_v = if alu.mnemonic.is_empty() { ax } else { alu.result_val };
        let mnem = if alu.mnemonic.is_empty() { "READY" } else { &alu.mnemonic };

        // Draw classic ALU trapezoid / boxes
        cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
        cairo_rectangle(cr, 14.0, 16.0, 178.0, 56.0);
        cairo_rectangle(cr, w - 192.0, 16.0, 178.0, 56.0);
        cairo_rectangle(cr, 24.0, 96.0, w - 48.0, 74.0);
        cairo_fill(cr);

        cairo_set_source_rgb(cr, 0.0, 0.0, 0.5);
        cairo_set_line_width(cr, 2.0);
        cairo_rectangle(cr, 14.0, 16.0, 178.0, 56.0);
        cairo_rectangle(cr, w - 192.0, 16.0, 178.0, 56.0);
        cairo_rectangle(cr, 24.0, 96.0, w - 48.0, 74.0);
        cairo_stroke(cr);

        cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
        cairo_set_font(cr, crate::platform::mono_font_family(), 11.0, true);
        cairo_text(cr, 20.0, 36.0, &format!("OP A ({}): {:04X}h", op_a_lbl, op_a_v));
        cairo_text(cr, 20.0, 56.0, &format!("Bin: {:016b}", op_a_v));
        cairo_text(cr, w - 186.0, 36.0, &format!("OP B ({}): {:04X}h", op_b_lbl, op_b_v));
        cairo_text(cr, w - 186.0, 56.0, &format!("CX:{:04X} DX:{:04X}", cx, dx));

        cairo_text(
            cr,
            36.0,
            118.0,
            &format!(
                "ALU [{}] => {:04X}h ({}) | IP:{:04X}h",
                mnem, res_v, res_v as i16, app.cpu.regs.ip
            ),
        );
        cairo_text(
            cr,
            36.0,
            140.0,
            &format!("Result Bin: {:016b}", res_v),
        );
        cairo_text(
            cr,
            36.0,
            160.0,
            &format!(
                "FLAGS: {:04X}h  CF={} ZF={} SF={} OF={} PF={} AF={}",
                f,
                ((f & flag_masks::CF) != 0) as u8,
                ((f & flag_masks::ZF) != 0) as u8,
                ((f & flag_masks::SF) != 0) as u8,
                ((f & flag_masks::OF) != 0) as u8,
                ((f & flag_masks::PF) != 0) as u8,
                ((f & flag_masks::AF) != 0) as u8
            ),
        );
    });
    GFALSE
}

unsafe extern "C" fn on_vars_draw(
    widget: *mut GtkWidget,
    cr: *mut cairo_t,
    _data: gpointer,
) -> gboolean {
    let w = gtk_widget_get_allocated_width(widget).max(520) as f64;
    let h = gtk_widget_get_allocated_height(widget).max(200) as f64;
    let header_h = 20.0;
    let row_h = 18.0;

    cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
    cairo_rectangle(cr, 0.0, 0.0, w, h);
    cairo_fill(cr);

    // Win95 Bevel Header Bar
    cairo_set_source_rgb(cr, 0.83, 0.82, 0.78);
    cairo_rectangle(cr, 0.0, 0.0, w, header_h);
    cairo_fill(cr);
    cairo_set_source_rgb(cr, 0.5, 0.5, 0.5);
    cairo_set_line_width(cr, 1.0);
    cairo_move_to(cr, 0.0, header_h - 0.5);
    cairo_line_to(cr, w, header_h - 0.5);
    cairo_stroke(cr);

    let cols = [(0.0, "Name"), (145.0, "Seg:Off"), (235.0, "Type"), (305.0, "Value")];
    cairo_set_font(cr, crate::platform::mono_font_family(), 11.0, true);
    cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
    for (cx, label) in cols {
        if cx > 0.0 {
            cairo_set_source_rgb(cr, 0.55, 0.55, 0.55);
            cairo_move_to(cr, cx - 4.0, 2.0);
            cairo_line_to(cr, cx - 4.0, header_h - 2.0);
            cairo_stroke(cr);
        }
        cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
        cairo_text(cr, cx + 4.0, 14.0, label);
    }

    with_app(|app| {
        let state = &app.aux.vars_state;
        let visible = state.visible_indices();
        cairo_set_font(cr, crate::platform::mono_font_family(), 11.5, false);

        for (vis_pos, &row_idx) in visible.iter().enumerate() {
            let row = &state.rows[row_idx];
            let y = header_h + (vis_pos as f64) * row_h;
            let is_sel = state.selected == Some(row_idx);
            let has_wp = row
                .phys_addresses()
                .iter()
                .any(|pa| app.cpu.watchpoints.contains(pa));

            if is_sel {
                cairo_set_source_rgb(cr, 0.0, 0.0, 0.50);
                cairo_rectangle(cr, 0.0, y, w, row_h);
                cairo_fill(cr);
            } else if row.changed {
                cairo_set_source_rgb(cr, 1.0, 0.95, 0.68);
                cairo_rectangle(cr, 0.0, y, w, row_h);
                cairo_fill(cr);
            } else if vis_pos % 2 == 1 {
                cairo_set_source_rgb(cr, 0.96, 0.96, 0.96);
                cairo_rectangle(cr, 0.0, y, w, row_h);
                cairo_fill(cr);
            }

            if row.changed && !is_sel {
                cairo_set_source_rgb(cr, 0.78, 0.12, 0.12);
                cairo_rectangle(cr, 0.5, y + 0.5, w - 1.0, row_h - 1.0);
                cairo_stroke(cr);
            }

            let name_txt = if has_wp {
                format!("[W] {}", row.name)
            } else {
                row.name.clone()
            };
            let addr_txt = if row.kind == "equ" {
                "CONST".to_string()
            } else {
                format!("{:04X}:{:04X}", row.segment, row.offset)
            };
            let type_txt = if row.kind == "equ" {
                "EQU".to_string()
            } else {
                row.size.type_badge(row.elements)
            };
            let val_txt = row.formatted_value();

            if is_sel {
                cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
            } else if has_wp {
                cairo_set_source_rgb(cr, 0.72, 0.0, 0.0);
            } else {
                cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
            }
            cairo_text(cr, 4.0, y + 13.0, &name_txt);
            cairo_text(cr, 149.0, y + 13.0, &addr_txt);
            cairo_text(cr, 239.0, y + 13.0, &type_txt);
            cairo_text(cr, 309.0, y + 13.0, &val_txt);
        }
    });
    GFALSE
}

unsafe extern "C" fn on_vars_click(
    widget: *mut GtkWidget,
    ev: *mut GdkEventButton,
    _data: gpointer,
) -> gboolean {
    gtk_widget_grab_focus(widget);
    let y = (*ev).y;
    let is_right = (*ev).event_type == GDK_BUTTON_PRESS && (*ev).button == 3;
    let is_double = (*ev).event_type == GDK_2BUTTON_PRESS && (*ev).button == 1;
    if y >= 20.0 {
        let vis_pos = ((y - 20.0) / 18.0) as usize;
        with_app_mut(|app| {
            let visible = app.aux.vars_state.visible_indices();
            if let Some(&row_idx) = visible.get(vis_pos) {
                app.aux.vars_state.selected = Some(row_idx);
                app.aux.sync_vars_toolbar();
                gtk_widget_queue_draw(app.aux.vars_canvas);
                if is_double {
                    app.aux.open_var_edit_modal();
                }
            }
        });
    }
    if is_right {
        show_vars_context_menu(ev);
    }
    GTRUE
}

unsafe fn show_vars_context_menu(ev: *mut GdkEventButton) {
    let menu = gtk_menu_new();
    let add_item = |label: &str,
                    cb: unsafe extern "C" fn(*mut GtkWidget, gpointer),
                    data: gpointer| {
        let item = gtk_menu_item_new_with_label(cstr(label).as_ptr());
        connect_signal(
            item,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(cb),
            data,
        );
        gtk_menu_shell_append(menu, item);
    };
    add_item("Edit Value / Address...", on_vars_edit_open, std::ptr::null_mut());
    add_item("Auto-Detect Format", on_vars_reset_auto, std::ptr::null_mut());
    add_item("Show in Memory (M)", on_vars_to_mem, std::ptr::null_mut());
    add_item("Extended Viewer (E)", on_vars_to_ext, std::ptr::null_mut());
    add_item("Toggle Watchpoint (W)", on_vars_toggle_watchpoint, std::ptr::null_mut());
    add_item("Move Up (Alt+Up)", on_vars_move, 0usize as gpointer);
    add_item("Move Down (Alt+Down)", on_vars_move, 1usize as gpointer);
    add_item("Toggle Show EQU", on_vars_toggle_equ, std::ptr::null_mut());
    gtk_widget_show_all(menu);
    gtk_menu_popup_at_pointer(menu, ev as *const libc::c_void);
}

unsafe extern "C" fn on_vars_key(
    _w: *mut GtkWidget,
    ev: *mut GdkEventKey,
    _data: gpointer,
) -> gboolean {
    let kv = (*ev).keyval;
    let alt = ((*ev).state & 0x08) != 0;
    let mut handled = true;
    with_app_mut(|app| {
        match kv {
            0xFF52 => {
                // Up
                if alt {
                    app.aux.vars_state.move_selected_up();
                } else {
                    let vis = app.aux.vars_state.visible_indices();
                    if let Some(cur) = app.aux.vars_state.selected {
                        if let Some(pos) = vis.iter().position(|&i| i == cur) {
                            if pos > 0 {
                                app.aux.vars_state.selected = Some(vis[pos - 1]);
                            }
                        }
                    }
                }
                app.aux.sync_vars_toolbar();
                app.aux.scroll_vars_selection_into_view();
                gtk_widget_queue_draw(app.aux.vars_canvas);
            }
            0xFF54 => {
                // Down
                if alt {
                    app.aux.vars_state.move_selected_down();
                } else {
                    let vis = app.aux.vars_state.visible_indices();
                    if let Some(cur) = app.aux.vars_state.selected {
                        if let Some(pos) = vis.iter().position(|&i| i == cur) {
                            if pos + 1 < vis.len() {
                                app.aux.vars_state.selected = Some(vis[pos + 1]);
                            }
                        }
                    }
                }
                app.aux.sync_vars_toolbar();
                app.aux.scroll_vars_selection_into_view();
                gtk_widget_queue_draw(app.aux.vars_canvas);
            }
            0xFF0D | 0xFF8D => app.aux.open_var_edit_modal(),
            0x20 => {
                if let Some(row) = app.aux.vars_state.selected_row_mut() {
                    row.show_as = row.show_as.next();
                    row.user_overridden = true;
                }
                app.aux.sync_vars_toolbar();
                gtk_widget_queue_draw(app.aux.vars_canvas);
            }
            0x6D | 0x4D => {
                // M -> focus Memory window on variable
                if let Some(row) = app.aux.vars_state.selected_row().cloned() {
                    if row.kind != "equ" {
                        set_entry_text(app.aux.mem_seg_entry, &format!("{:04X}", row.segment));
                        set_entry_text(app.aux.mem_off_entry, &format!("{:04X}", row.offset));
                        app.aux.mem_win.present();
                        app.refresh_all();
                    }
                }
            }
            0x65 | 0x45 => {
                // E -> open Extended Viewer for variable
                if let Some(row) = app.aux.vars_state.selected_row().cloned() {
                    if row.kind != "equ" {
                        let is_w = row.size != VarSize::Byte;
                        app.aux.open_ext_mem(row.segment, row.offset, is_w, &app.cpu);
                    }
                }
            }
            0x77 | 0x57 => {
                // W -> toggle write watchpoint
                if let Some(row) = app.aux.vars_state.selected_row().cloned() {
                    let addrs = row.phys_addresses();
                    let any_set = addrs.iter().any(|pa| app.cpu.watchpoints.contains(pa));
                    for pa in addrs {
                        if any_set {
                            app.cpu.watchpoints.remove(&pa);
                        } else {
                            app.cpu.watchpoints.insert(pa);
                        }
                    }
                    gtk_widget_queue_draw(app.aux.vars_canvas);
                }
            }
            _ => handled = false,
        }
    });
    if handled { GTRUE } else { GFALSE }
}

unsafe extern "C" fn on_vars_size_changed(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        if app.aux.vars_ui_updating {
            return;
        }
        let idx = gtk_combo_box_get_active(app.aux.vars_size_combo);
        if idx < 0 {
            return;
        }
        let new_sz = VarSize::from_index(idx as usize);
        if let Some(row) = app.aux.vars_state.selected_row_mut() {
            row.size = new_sz;
            row.user_overridden = true;
            let total = row.size.byte_len().saturating_mul(row.elements.max(1));
            row.last_bytes = read_var_bytes(&app.cpu, row.segment, row.offset, total);
            row.changed = false;
        }
        app.aux.vars_state.update_values(&app.cpu);
        app.aux.sync_vars_toolbar();
        gtk_widget_queue_draw(app.aux.vars_canvas);
    });
}

unsafe extern "C" fn on_vars_show_changed(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        if app.aux.vars_ui_updating {
            return;
        }
        let idx = gtk_combo_box_get_active(app.aux.vars_show_combo);
        if idx < 0 {
            return;
        }
        let new_sa = VarShowAs::from_index(idx as usize);
        if let Some(row) = app.aux.vars_state.selected_row_mut() {
            row.show_as = new_sa;
            row.user_overridden = true;
        }
        app.aux.sync_vars_toolbar();
        gtk_widget_queue_draw(app.aux.vars_canvas);
    });
}

unsafe extern "C" fn on_vars_elems_activate(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let n = get_entry_text(app.aux.vars_elems_entry)
            .trim()
            .parse::<usize>()
            .unwrap_or(1)
            .clamp(1, 4096);
        if let Some(row) = app.aux.vars_state.selected_row_mut() {
            row.elements = n;
            row.user_overridden = true;
            let total = row.size.byte_len().saturating_mul(row.elements.max(1));
            row.last_bytes = read_var_bytes(&app.cpu, row.segment, row.offset, total);
            row.changed = false;
        }
        app.aux.vars_state.update_values(&app.cpu);
        app.aux.sync_vars_toolbar();
        gtk_widget_queue_draw(app.aux.vars_canvas);
    });
}

unsafe extern "C" fn on_vars_edit_open(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| app.aux.open_var_edit_modal());
}

unsafe extern "C" fn on_vars_reset_auto(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        app.aux.vars_state.reset_selected_auto();
        app.aux.sync_vars_toolbar();
        gtk_widget_queue_draw(app.aux.vars_canvas);
    });
}

unsafe extern "C" fn on_vars_move(_w: *mut GtkWidget, data: gpointer) {
    let down = data as usize == 1;
    with_app_mut(|app| {
        if down {
            app.aux.vars_state.move_selected_down();
        } else {
            app.aux.vars_state.move_selected_up();
        }
        app.aux.sync_vars_toolbar();
        gtk_widget_queue_draw(app.aux.vars_canvas);
    });
}

unsafe extern "C" fn on_vars_watch_open(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        set_label_text(app.aux.watch_err_lbl, "");
        app.aux.watch_add_win.present();
        gtk_widget_grab_focus(app.aux.watch_name_entry);
    });
}

unsafe extern "C" fn on_vars_to_mem(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        if let Some(row) = app.aux.vars_state.selected_row().cloned() {
            if row.kind != "equ" {
                app.aux.mem_win.present();
                app.aux.mem_show_var(&row, &app.cpu);
                app.refresh_all();
            }
        }
    });
}

unsafe extern "C" fn on_vars_to_ext(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        if let Some(row) = app.aux.vars_state.selected_row().cloned() {
            if row.kind != "equ" {
                let is_w = row.size != VarSize::Byte;
                app.aux.open_ext_mem(row.segment, row.offset, is_w, &app.cpu);
            }
        }
    });
}

unsafe extern "C" fn on_vars_toggle_watchpoint(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        if let Some(row) = app.aux.vars_state.selected_row().cloned() {
            let addrs = row.phys_addresses();
            let any_set = addrs.iter().any(|pa| app.cpu.watchpoints.contains(pa));
            for pa in addrs {
                if any_set {
                    app.cpu.watchpoints.remove(&pa);
                } else {
                    app.cpu.watchpoints.insert(pa);
                }
            }
            gtk_widget_queue_draw(app.aux.vars_canvas);
        }
    });
}

unsafe extern "C" fn on_vars_toggle_equ(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        app.aux.vars_state.show_equ = !app.aux.vars_state.show_equ;
        app.aux.vars_state.ensure_selected_visible();
        app.aux.resize_vars_canvas();
        app.aux.sync_vars_toolbar();
        gtk_widget_queue_draw(app.aux.vars_canvas);
    });
}

unsafe extern "C" fn on_vars_filter_changed(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        app.aux.vars_state.filter = get_entry_text(app.aux.vars_filter_entry);
        app.aux.vars_state.ensure_selected_visible();
        app.aux.resize_vars_canvas();
        app.aux.sync_vars_toolbar();
        gtk_widget_queue_draw(app.aux.vars_canvas);
    });
}

unsafe extern "C" fn on_var_edit_ok(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let Some(idx) = app.aux.var_edit_row_idx else {
            return;
        };
        let addr_s = get_entry_text(app.aux.var_edit_addr_entry);
        let Some((seg, off)) = parse_seg_off(&addr_s) else {
            set_label_text(app.aux.var_edit_err_lbl, "Invalid SEG:OFF (e.g. 0700:0105)");
            return;
        };
        let sz = VarSize::from_index(gtk_combo_box_get_active(app.aux.var_edit_size_combo).max(0) as usize);
        let elems = get_entry_text(app.aux.var_edit_elems_entry)
            .trim()
            .parse::<usize>()
            .unwrap_or(1)
            .clamp(1, 4096);
        let sa = VarShowAs::from_index(gtk_combo_box_get_active(app.aux.var_edit_show_combo).max(0) as usize);
        let val_s = get_entry_text(app.aux.var_edit_val_entry);
        let bytes = match parse_var_edit_input(&val_s, sz, sa) {
            Ok(b) => b,
            Err(e) => {
                set_label_text(app.aux.var_edit_err_lbl, &e);
                return;
            }
        };
        for (i, b) in bytes.iter().enumerate() {
            app.cpu.write_mem8(seg, off.wrapping_add(i as u16), *b);
        }
        if let Some(row) = app.aux.vars_state.rows.get_mut(idx) {
            let layout_changed =
                row.segment != seg || row.offset != off || row.size != sz || row.elements != elems;
            let old_addrs = if layout_changed {
                row.phys_addresses()
            } else {
                Vec::new()
            };
            let had_wp = old_addrs.iter().any(|pa| app.cpu.watchpoints.contains(pa));
            for pa in old_addrs {
                app.cpu.watchpoints.remove(&pa);
            }
            row.segment = seg;
            row.offset = off;
            row.size = sz;
            row.elements = elems;
            row.show_as = sa;
            row.user_overridden = true;
            if layout_changed {
                let total = row.size.byte_len().saturating_mul(row.elements.max(1));
                row.last_bytes = read_var_bytes(&app.cpu, row.segment, row.offset, total);
                row.changed = false;
                if had_wp {
                    for pa in row.phys_addresses() {
                        app.cpu.watchpoints.insert(pa);
                    }
                }
            }
        }
        gtk_widget_hide(app.aux.var_edit_win.window);
        app.refresh_all();
    });
}

unsafe extern "C" fn on_var_edit_cancel(_w: *mut GtkWidget, _data: gpointer) {
    with_app(|app| gtk_widget_hide(app.aux.var_edit_win.window));
}

unsafe extern "C" fn on_watch_add_ok(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let name = get_entry_text(app.aux.watch_name_entry).trim().to_string();
        if name.is_empty() {
            set_label_text(app.aux.watch_err_lbl, "Enter a watch name");
            return;
        }
        let Some((seg, off)) = parse_seg_off(&get_entry_text(app.aux.watch_addr_entry)) else {
            set_label_text(app.aux.watch_err_lbl, "Invalid SEG:OFF");
            return;
        };
        let sz = VarSize::from_index(gtk_combo_box_get_active(app.aux.watch_size_combo).max(0) as usize);
        let elems = get_entry_text(app.aux.watch_elems_entry)
            .trim()
            .parse::<usize>()
            .unwrap_or(1)
            .clamp(1, 4096);
        app.aux
            .vars_state
            .add_custom_watch(name, seg, off, sz, elems, &app.cpu);
        gtk_widget_hide(app.aux.watch_add_win.window);
        app.refresh_all();
    });
}

unsafe extern "C" fn on_watch_add_cancel(_w: *mut GtkWidget, _data: gpointer) {
    with_app(|app| gtk_widget_hide(app.aux.watch_add_win.window));
}

unsafe extern "C" fn on_modal_esc_hide(
    _w: *mut GtkWidget,
    ev: *mut GdkEventKey,
    data: gpointer,
) -> gboolean {
    if (*ev).keyval == 0xFF1B {
        gtk_widget_hide(data as *mut GtkWidget);
        return GTRUE;
    }
    GFALSE
}

unsafe extern "C" fn on_ext_target_changed(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        if app.aux.ext_updating {
            return;
        }
        let idx = gtk_combo_box_get_active(app.aux.ext_target_combo);
        if idx < 0 {
            return;
        }
        let uidx = idx as usize;
        if uidx < EXT_REG_NAMES.len() {
            let name = EXT_REG_NAMES[uidx];
            app.aux.ext_is_word = !is_byte_reg(name);
            app.aux.ext_target = ExtViewerTarget::Reg(name.to_string());
        } else {
            let (seg, off) = parse_seg_off(&get_entry_text(app.aux.ext_addr_entry))
                .unwrap_or((app.cpu.regs.ds, 0x0100));
            let is_word = infer_mem_is_word(&app.aux.vars_state, seg, off);
            app.aux.ext_is_word = is_word;
            app.aux.ext_target = ExtViewerTarget::Mem { seg, off, is_word };
        }
        app.aux.refresh_ext_viewer(&app.cpu);
    });
}

unsafe extern "C" fn on_ext_mem_changed(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        if app.aux.ext_updating {
            return;
        }
        if let Some((seg, off)) = parse_seg_off(&get_entry_text(app.aux.ext_addr_entry)) {
            set_label_text(app.aux.ext_err_lbl, "");
            let is_word = infer_mem_is_word(&app.aux.vars_state, seg, off);
            app.aux.ext_is_word = is_word;
            app.aux.ext_target = ExtViewerTarget::Mem { seg, off, is_word };
            app.aux.refresh_ext_viewer(&app.cpu);
        } else {
            set_label_text(app.aux.ext_err_lbl, "Invalid SEG:OFF");
        }
    });
}

unsafe extern "C" fn on_ext_word_toggled(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        if app.aux.ext_updating {
            return;
        }
        let is_word = gtk_toggle_button_get_active(app.aux.ext_word_cb) != 0;
        app.aux.ext_is_word = is_word;
        if let ExtViewerTarget::Mem { seg, off, .. } = app.aux.ext_target {
            app.aux.ext_target = ExtViewerTarget::Mem { seg, off, is_word };
        }
        app.aux.refresh_ext_viewer(&app.cpu);
    });
}

fn ext_field_from_idx(idx: usize) -> ExtField {
    match idx {
        0 => ExtField::Hex,
        1 => ExtField::Unsigned,
        2 => ExtField::Signed,
        3 => ExtField::Octal,
        4 => ExtField::Binary,
        _ => ExtField::Ascii,
    }
}

unsafe extern "C" fn on_ext_sub_activate(widget: *mut GtkWidget, data: gpointer) {
    let raw = data as usize;
    let is_high = (raw & 0x100) != 0;
    let field = ext_field_from_idx(raw & 0xFF);
    with_app_mut(|app| {
        let txt = get_entry_text(widget);
        match parse_ext_field(field, &txt, false) {
            Ok(val) => {
                write_target_byte(&mut app.cpu, &app.aux.ext_target, is_high, (val & 0xFF) as u8);
                set_label_text(app.aux.ext_err_lbl, "Written live to CPU/RAM");
                app.refresh_all();
            }
            Err(e) => {
                set_label_text(app.aux.ext_err_lbl, &e);
            }
        }
    });
}

unsafe extern "C" fn on_ext_field_activate(widget: *mut GtkWidget, data: gpointer) {
    let field = ext_field_from_idx(data as usize);
    with_app_mut(|app| {
        let is_word = app.aux.ext_is_word;
        let txt = get_entry_text(widget);
        match parse_ext_field(field, &txt, is_word) {
            Ok(val) => {
                if is_word {
                    write_target_u16(&mut app.cpu, &app.aux.ext_target, val);
                } else {
                    write_target_byte(
                        &mut app.cpu,
                        &app.aux.ext_target,
                        false,
                        (val & 0xFF) as u8,
                    );
                }
                set_label_text(app.aux.ext_err_lbl, "Written live to CPU/RAM");
                app.refresh_all();
            }
            Err(e) => {
                set_label_text(app.aux.ext_err_lbl, &e);
            }
        }
    });
}

unsafe extern "C" fn on_mem_refresh(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let at = [app.aux.mem_seg_entry, app.aux.mem_off_entry].map(|e| parse_hex_u16(&get_entry_text(e)));
        match at {
            [Some(seg), Some(off)] => app.aux.mem_goto(seg, off, &app.cpu),
            _ => app.aux.mem_scroll_to(app.aux.mem_view.get().1 as isize),
        }
        app.refresh_all();
    });
}

unsafe extern "C" fn on_mem_mode(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        app.aux.mem_scroll_to(app.aux.mem_view.get().1 as isize);
        app.aux.mem_update_status(&app.cpu);
    });
}

unsafe extern "C" fn on_mem_shown(w: *mut GtkWidget, _data: gpointer) {
    gtk_widget_grab_focus(w);
    g_idle_add(on_mem_shown_idle, std::ptr::null_mut());
}

unsafe extern "C" fn on_mem_shown_idle(_data: gpointer) -> gboolean {
    with_app_mut(|app| {
        app.aux.mem_update_vars();
        app.aux.mem_update_status(&app.cpu);
    });
    GFALSE
}

/// Skipped while the code itself moves the scrollbar, because the app is borrowed then.
unsafe extern "C" fn on_mem_scrollbar(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let row = gtk_adjustment_get_value(app.aux.mem_adj).round() as isize;
        app.aux.mem_scroll_to(row * app.aux.mem_per_row() as isize);
        app.aux.mem_update_status(&app.cpu);
    });
}

unsafe extern "C" fn on_mem_var_pick(combo: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let i = gtk_combo_box_get_active(combo);
        let name = usize::try_from(i).ok().and_then(|i| app.aux.mem_var_names.get(i)).cloned();
        let row = app.aux.vars_state.rows.iter().find(|r| r.kind != "equ" && Some(&r.name) == name.as_ref()).cloned();
        if let Some(row) = row {
            app.aux.mem_show_var(&row, &app.cpu);
            gtk_widget_grab_focus(app.aux.mem_canvas);
        }
    });
}

/// Paging works wherever the focus is in the window.
unsafe extern "C" fn on_mem_window_key(_w: *mut GtkWidget, ev: *mut GdkEventKey, _data: gpointer) -> gboolean {
    let ctrl = (*ev).state & (1 << 2) != 0;
    let mut used = GTRUE;
    with_app_mut(|app| {
        let (aux, cpu) = (&mut app.aux, &app.cpu);
        let (page, row) = (aux.mem_page(), aux.mem_per_row());
        let top = aux.mem_view.get().1 as isize;
        let cursor = aux.mem_edit.as_ref().map(|e| (e.phys, e.ascii));
        let ascii = cursor.is_some_and(|c| c.1);
        match (*ev).keyval {
            0xFF55 | 0xFF9A | 0xFF56 | 0xFF9B => {
                let down = matches!((*ev).keyval, 0xFF56 | 0xFF9B);
                aux.mem_scroll_to(if down { top + page as isize } else { top - page as isize });
                if let Some((at, _)) = cursor {
                    let to = match down {
                        true if at + page >= RAM_END => RAM_END - row + at % row,
                        true => at + page,
                        false if at < page => at % row,
                        false => at - page,
                    };
                    aux.mem_set_cursor(to, ascii, cpu);
                }
            }
            0xFF50 | 0xFF95 if ctrl => {
                aux.mem_scroll_to(0);
                aux.mem_set_cursor(0, ascii, cpu);
            }
            0xFF57 | 0xFF9C if ctrl => {
                aux.mem_scroll_to(RAM_END as isize);
                aux.mem_set_cursor(RAM_END - 1, ascii, cpu);
            }
            _ => used = GFALSE,
        }
        if used != GFALSE {
            aux.mem_update_status(cpu);
        }
    });
    used
}

unsafe extern "C" fn on_mem_poke(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        if let (Some((seg, off)), Some(val)) = (
            parse_seg_off(&get_entry_text(app.aux.mem_poke_addr)),
            parse_hex_u16(&get_entry_text(app.aux.mem_poke_val)),
        ) {
            app.cpu.write_mem8(seg, off, val as u8);
            app.refresh_all();
        }
    });
}

unsafe extern "C" fn on_mem_preset(_w: *mut GtkWidget, data: gpointer) {
    let idx = data as usize;
    let (seg, off) = match idx {
        0 => ("0000", "0000"), // IVT
        1 => ("0040", "0000"), // BDA
        2 => ("0700", "0100"), // COM
        3 => ("A000", "0000"), // VGA
        4 => ("B800", "0000"), // CGA
        _ => ("F000", "0000"), // BIOS
    };
    with_app_mut(|app| {
        set_entry_text(app.aux.mem_seg_entry, seg);
        set_entry_text(app.aux.mem_off_entry, off);
    });
    on_mem_refresh(std::ptr::null_mut(), std::ptr::null_mut());
}

unsafe extern "C" fn on_debug_cmd(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let cmd = get_entry_text(app.aux.debug_cmd_entry);
        let syms = app
            .last_asm
            .as_ref()
            .map(|r| r.symbols.as_slice())
            .unwrap_or(&[]);
        let out = execute_debug_command_with_symbols(&mut app.cpu, &cmd, Some(syms));
        app.aux.debug_history.push_str(&format!("-{}\n{}\n", cmd, out));
        set_text_view_text(app.aux.debug_log_tv, &app.aux.debug_history);
        set_entry_text(app.aux.debug_cmd_entry, "");
        app.refresh_all();
    });
}

unsafe extern "C" fn on_cond_apply(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let enabled = gtk_toggle_button_get_active(app.aux.cond_enabled_cb) != 0;
        let expr = get_entry_text(app.aux.cond_entry);
        if let Some(e) = app.cpu.check_expr(&expr).err().filter(|_| enabled) {
            set_label_text(app.aux.cond_status_lbl, &e);
            return;
        }
        app.cpu.stop_condition.enabled = enabled;
        app.cpu.stop_condition.expression = expr.clone();
        set_label_text(
            app.aux.cond_status_lbl,
            &if enabled {
                format!("Condition Active: {}", expr)
            } else {
                "Condition: Disabled".into()
            },
        );
    });
}

/// Above this many changed bytes in one refresh (program load, reset) nothing is highlighted.
const MEM_HIGHLIGHT_MAX: usize = 4096;
const MEM_TEXT_X: f64 = 6.0;
const MEM_HDR_H: f64 = 20.0;
const MEM_ROW_H: f64 = 18.0;

/// A byte that is being changed in a memory view.
pub struct MemEdit {
    pub phys: usize,
    /// Characters are typed instead of hex digits.
    pub ascii: bool,
    pub digits: String,
}

impl MemEdit {
    pub fn at(phys: usize, ascii: bool) -> Self {
        MemEdit { phys, ascii, digits: String::new() }
    }

    /// Goes to another byte; stays inside the memory.
    pub fn step(&mut self, by: i32) {
        self.digits.clear();
        if let Some(p) = self.phys.checked_add_signed(by as isize).filter(|&p| p < RAM_END) {
            self.phys = p;
        }
    }

    /// Win95 navy selection with the digits typed so far.
    pub unsafe fn draw(&self, cr: *mut cairo_t, x: f64, y: f64, w: f64, byte: u8) {
        cairo_set_source_rgb(cr, 0.0, 0.0, 0.5);
        cairo_rectangle(cr, x - 1.0, y + 1.0, w + 2.0, MEM_ROW_H - 2.0);
        cairo_fill(cr);
        let text = if self.ascii {
            (if (0x20..=0x7E).contains(&byte) { byte as char } else { '.' }).to_string()
        } else if self.digits.is_empty() {
            format!("{byte:02X}")
        } else {
            format!("{}_", self.digits)
        };
        cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
        cairo_text(cr, x, y + 13.0, &text);
    }
}

/// What a key does to the byte under the cursor of a memory view.
#[derive(Debug, PartialEq, Eq)]
pub enum CellKey {
    Redraw,
    Close,
    Move(i32),
    /// Write the value, then move.
    Write(u8, i32),
}

pub fn cell_key(ed: &mut MemEdit, kv: u32, state: u32, per_row: i32) -> Option<CellKey> {
    const CTRL_ALT: u32 = (1 << 2) | (1 << 3);
    if state & CTRL_ALT != 0 {
        return None;
    }
    let value = |digits: &str| u8::from_str_radix(digits, 16).unwrap_or(0);
    Some(match kv {
        0xFF1B => CellKey::Close,
        0xFF51 => CellKey::Move(-1),
        0xFF53 => CellKey::Move(1),
        0xFF52 => CellKey::Move(-per_row),
        0xFF54 => CellKey::Move(per_row),
        0xFF08 => {
            ed.digits.pop();
            CellKey::Redraw
        }
        0xFF0D | 0xFF8D if ed.digits.is_empty() => CellKey::Redraw,
        0xFF0D | 0xFF8D => CellKey::Write(value(&ed.digits), 0),
        0x20..=0x7E if ed.ascii => CellKey::Write(kv as u8, 1),
        _ => {
            // The numeric keypad has its own codes.
            let kv = if (0xFFB0..=0xFFB9).contains(&kv) { kv - 0xFFB0 + 0x30 } else { kv };
            let c = char::from_u32(kv).filter(|c| c.is_ascii_hexdigit() && !ed.ascii)?;
            ed.digits.push(c.to_ascii_uppercase());
            if ed.digits.len() < 2 {
                return Some(CellKey::Redraw);
            }
            CellKey::Write(value(&ed.digits), 1)
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemField {
    Hex,
    Ascii,
}

/// Physical addresses whose byte differs between two RAM snapshots of equal size.
pub fn changed_addrs(prev: &[u8], cur: &[u8]) -> Vec<u32> {
    let mut out = Vec::new();
    if prev.len() != cur.len() {
        return out;
    }
    for (ci, (p, c)) in prev.chunks(256).zip(cur.chunks(256)).enumerate() {
        if p == c {
            continue;
        }
        for (i, (a, b)) in p.iter().zip(c).enumerate() {
            if a != b {
                out.push((ci * 256 + i) as u32);
            }
        }
    }
    out
}

/// First character column and width (in chars) of a byte cell in a drawn Memory row.
/// Matches the format strings in `on_mem_draw`:
/// table `SSSS:OOOO  XX XX .. XX   |ascii|`, list `SSSS:OOOO  XXh  DDD  'c'`.
pub fn mem_cell_cols(is_list: bool, field: MemField, col: usize) -> (usize, usize) {
    match (is_list, field) {
        (false, MemField::Hex) => (11 + col * 3, 2),
        (false, MemField::Ascii) => (62 + col, 1),
        (true, MemField::Hex) => (11, 2),
        (true, MemField::Ascii) => (22, 1),
    }
}

/// Maps a click on the Memory canvas to (byte index within the view, field).
pub fn mem_hit_test(
    x: f64,
    y: f64,
    char_w: f64,
    is_list: bool,
    visible_rows: usize,
) -> Option<(usize, MemField)> {
    if y < MEM_HDR_H || x < MEM_TEXT_X || char_w <= 0.0 {
        return None;
    }
    let row = ((y - MEM_HDR_H) / MEM_ROW_H) as usize;
    if row >= visible_rows {
        return None;
    }
    let c = ((x - MEM_TEXT_X) / char_w) as usize;
    if is_list {
        match c {
            11..=13 => Some((row, MemField::Hex)),
            21..=23 => Some((row, MemField::Ascii)),
            _ => None,
        }
    } else if (11..59).contains(&c) {
        Some((row * 16 + (c - 11) / 3, MemField::Hex))
    } else if (62..78).contains(&c) {
        Some((row * 16 + c - 62, MemField::Ascii))
    } else {
        None
    }
}

/// New scroll value that brings a row into view (centred), or None if it is already visible.
pub fn scroll_to_show_row(row_top: f64, row_h: f64, cur: f64, page: f64) -> Option<f64> {
    if page <= 0.0 || (row_top >= cur && row_top + row_h <= cur + page) {
        return None;
    }
    Some((row_top - (page - row_h) / 2.0).max(0.0))
}

unsafe extern "C" fn on_mem_draw(
    widget: *mut GtkWidget,
    cr: *mut cairo_t,
    _data: gpointer,
) -> gboolean {
    let w = gtk_widget_get_allocated_width(widget).max(600) as f64;
    let h = gtk_widget_get_allocated_height(widget).max(280) as f64;
    cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
    cairo_rectangle(cr, 0.0, 0.0, w, h);
    cairo_fill(cr);

    let hdr_h = MEM_HDR_H;
    cairo_set_source_rgb(cr, 0.83, 0.82, 0.78);
    cairo_rectangle(cr, 0.0, 0.0, w, hdr_h);
    cairo_fill(cr);
    cairo_set_source_rgb(cr, 0.5, 0.5, 0.5);
    cairo_move_to(cr, 0.0, hdr_h - 0.5);
    cairo_line_to(cr, w, hdr_h - 0.5);
    cairo_stroke(cr);

    with_app(|app| {
        let is_list = app.aux.mem_per_row() == 1;
        let row_h = MEM_ROW_H;
        let rows = (((h - hdr_h) / row_h) as usize).max(1);
        if app.aux.mem_visible_rows.replace(rows) != rows {
            // The page grew: the last address must not end above the bottom.
            let (seg, top) = app.aux.mem_view.get();
            app.aux.mem_view.set((seg, clamp_top(top as isize, app.aux.mem_page())));
            app.aux.mem_sync_scrollbar();
        }
        let (seg, top) = app.aux.mem_view.get();

        cairo_set_font(cr, crate::platform::mono_font_family(), 11.0, false);
        let cw = char_width(cr);
        app.aux.mem_char_w.set(cw);

        cairo_set_font(cr, crate::platform::mono_font_family(), 11.0, true);
        cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
        if is_list {
            cairo_text(cr, MEM_TEXT_X, 14.0, "SEG:OFF    HEX  DEC  ASCII");
        } else {
            cairo_text(
                cr,
                MEM_TEXT_X,
                14.0,
                "SEG:OFF    00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F   ASCII",
            );
        }
        cairo_set_font(cr, crate::platform::mono_font_family(), 11.0, false);

        let cell_rect = |y: f64, field: MemField, col: usize| {
            let (c0, n) = mem_cell_cols(is_list, field, col);
            (MEM_TEXT_X + c0 as f64 * cw - 1.0, y + 1.0, n as f64 * cw + 2.0, row_h - 2.0)
        };
        let per_row = if is_list { 1 } else { 16 };
        for r in 0..rows {
            let row_at = top + r * per_row;
            let (lseg, loff) = seg_off_at(seg, row_at);
            let y = hdr_h + (r as f64) * row_h;
            if r % 2 == 1 {
                cairo_set_source_rgb(cr, 0.96, 0.96, 0.96);
                cairo_rectangle(cr, 0.0, y, w, row_h);
                cairo_fill(cr);
            }
            if let Some((_, first, len)) = &app.aux.mem_var {
                for col in (0..per_row).filter(|c| (*first..first + len).contains(&(row_at + c))) {
                    for field in [MemField::Hex, MemField::Ascii] {
                        let (x0, y0, cwid, ch) = cell_rect(y, field, col);
                        cairo_set_source_rgb(cr, 0.72, 0.86, 1.0);
                        cairo_rectangle(cr, x0, y0, cwid, ch);
                        cairo_fill(cr);
                    }
                }
            }
            // Changed-byte highlight, same colours as the changed registers/variables
            for col in 0..per_row {
                if !app.aux.mem_changed.contains(&((row_at + col) as u32)) {
                    continue;
                }
                for field in [MemField::Hex, MemField::Ascii] {
                    let (x0, y0, cwid, ch) = cell_rect(y, field, col);
                    cairo_set_source_rgb(cr, 1.0, 0.95, 0.69);
                    cairo_rectangle(cr, x0, y0, cwid, ch);
                    cairo_fill(cr);
                    cairo_set_source_rgb(cr, 0.75, 0.13, 0.13);
                    cairo_set_line_width(cr, 1.0);
                    cairo_rectangle(cr, x0 + 0.5, y0 + 0.5, cwid - 1.0, ch - 1.0);
                    cairo_stroke(cr);
                }
            }
            let line = if is_list {
                let b = app.cpu.read_phys8(row_at);
                let ch = if (0x20..=0x7E).contains(&b) { b as char } else { '.' };
                format!("{:04X}:{:04X}  {:02X}h  {:>3}  '{}'", lseg, loff, b, b, ch)
            } else {
                let mut hex_s = String::new();
                let mut asc = String::new();
                for col in 0..16 {
                    let b = app.cpu.read_phys8(row_at + col);
                    hex_s.push_str(&format!("{:02X} ", b));
                    asc.push(if (0x20..=0x7E).contains(&b) { b as char } else { '.' });
                }
                format!("{:04X}:{:04X}  {}  |{}|", lseg, loff, hex_s, asc)
            };
            cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
            cairo_text(cr, MEM_TEXT_X, y + 13.0, &line);

            if let Some(ed) = app.aux.mem_edit.as_ref().filter(|e| (row_at..row_at + per_row).contains(&e.phys)) {
                let field = if ed.ascii { MemField::Ascii } else { MemField::Hex };
                let (c0, n) = mem_cell_cols(is_list, field, ed.phys - row_at);
                ed.draw(cr, MEM_TEXT_X + c0 as f64 * cw, y, n as f64 * cw, app.cpu.read_phys8(ed.phys));
            }
        }
    });
    GFALSE
}

unsafe extern "C" fn on_mem_scroll(
    _w: *mut GtkWidget,
    ev: *mut GdkEventScroll,
    _data: gpointer,
) -> gboolean {
    let dir = (*ev).direction;
    let sign: i32 = if dir == GDK_SCROLL_UP || (*ev).delta_y < 0.0 {
        -1
    } else if dir == GDK_SCROLL_DOWN || (*ev).delta_y > 0.0 {
        1
    } else {
        return GFALSE;
    };
    with_app_mut(|app| {
        let by = sign as isize * 3 * app.aux.mem_per_row() as isize;
        app.aux.mem_scroll_to(app.aux.mem_view.get().1 as isize + by);
        app.aux.mem_update_status(&app.cpu);
    });
    GTRUE
}

unsafe extern "C" fn on_mem_click(
    widget: *mut GtkWidget,
    ev: *mut GdkEventButton,
    _data: gpointer,
) -> gboolean {
    gtk_widget_grab_focus(widget);
    with_app_mut(|app| {
        let is_list = app.aux.mem_per_row() == 1;
        let Some((idx, field)) = mem_hit_test(
            (*ev).x,
            (*ev).y,
            app.aux.mem_char_w.get(),
            is_list,
            app.aux.mem_visible_rows.get(),
        ) else {
            if app.aux.mem_edit.take().is_some() {
                gtk_widget_queue_draw(app.aux.mem_canvas);
            }
            return;
        };
        let at = app.aux.mem_view.get().1 + idx;
        app.aux.mem_set_cursor(at, field == MemField::Ascii, &app.cpu);
    });
    GTRUE
}

unsafe extern "C" fn on_mem_key(
    _w: *mut GtkWidget,
    ev: *mut GdkEventKey,
    _data: gpointer,
) -> gboolean {
    let kv = (*ev).keyval;
    let mut used = GFALSE;
    with_app_mut(|app| {
        let row = app.aux.mem_per_row();
        let plain = (*ev).state & ((1 << 2) | (1 << 3)) == 0;
        if app.aux.mem_edit.is_none() {
            // The first cursor key puts the cursor into the view.
            if plain && matches!(kv, 0xFF50..=0xFF54 | 0xFF57) {
                app.aux.mem_set_cursor(app.aux.mem_view.get().1, false, &app.cpu);
                used = GTRUE;
            }
            return;
        }
        let Some(ed) = app.aux.mem_edit.as_mut() else { return };
        let (at, ascii) = (ed.phys, ed.ascii);
        if plain && matches!(kv, 0xFF50 | 0xFF57) {
            // Home, End: ends of the row.
            let first = at - (at - app.aux.mem_view.get().1) % row;
            let to = if kv == 0xFF50 { first } else { first + row - 1 };
            app.aux.mem_set_cursor(to, ascii, &app.cpu);
            used = GTRUE;
            return;
        }
        let Some(action) = cell_key(ed, kv, (*ev).state, row as i32) else { return };
        used = GTRUE;
        match action {
            CellKey::Redraw => {}
            CellKey::Close => app.aux.mem_edit = None,
            CellKey::Move(by) | CellKey::Write(_, by) => {
                ed.step(by);
                let to = ed.phys;
                if let CellKey::Write(v, _) = action {
                    app.cpu.write_phys8(at, v);
                }
                app.aux.mem_set_cursor(to, ascii, &app.cpu);
                if matches!(action, CellKey::Write(..)) {
                    app.refresh_all();
                }
            }
        }
        app.aux.mem_update_status(&app.cpu);
        gtk_widget_queue_draw(app.aux.mem_canvas);
    });
    used
}

unsafe extern "C" fn on_stack_scroll(
    _w: *mut GtkWidget,
    ev: *mut GdkEventScroll,
    _data: gpointer,
) -> gboolean {
    let dir = (*ev).direction;
    let step: i32 = if dir == GDK_SCROLL_UP || (*ev).delta_y < 0.0 {
        -2
    } else if dir == GDK_SCROLL_DOWN || (*ev).delta_y > 0.0 {
        2
    } else {
        return GFALSE;
    };
    with_app_mut(|app| {
        app.aux.stack_scroll_words = (app.aux.stack_scroll_words + step).clamp(-64, 64);
        gtk_widget_queue_draw(app.aux.stack_canvas);
    });
    GTRUE
}

unsafe extern "C" fn on_stack_center_sp(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        app.aux.stack_scroll_words = 0;
        gtk_widget_queue_draw(app.aux.stack_canvas);
    });
}

unsafe extern "C" fn on_stack_click(
    widget: *mut GtkWidget,
    ev: *mut GdkEventButton,
    _data: gpointer,
) -> gboolean {
    if (*ev).event_type != GDK_2BUTTON_PRESS || (*ev).y < 22.0 {
        return GFALSE;
    }
    let h = gtk_widget_get_allocated_height(widget).max(300) as f64;
    let visible_rows = (((h - 22.0) / 18.0).floor().max(0.0) as i32).min(16);
    let row = (((*ev).y - 22.0) / 18.0) as i32;
    if row < 0 || row >= visible_rows {
        return GFALSE;
    }
    with_app_mut(|app| {
        let ss = app.cpu.regs.ss;
        let sp = app.cpu.regs.sp;
        let off = sp.wrapping_add(((app.aux.stack_scroll_words + row) * 2) as i16 as u16);
        app.aux.open_ext_mem(ss, off, true, &app.cpu);
    });
    GTRUE
}

unsafe extern "C" fn on_stack_draw(
    widget: *mut GtkWidget,
    cr: *mut cairo_t,
    _data: gpointer,
) -> gboolean {
    let w = gtk_widget_get_allocated_width(widget).max(320) as f64;
    let h = gtk_widget_get_allocated_height(widget).max(300) as f64;

    // White sunken interior
    cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
    cairo_rectangle(cr, 0.0, 0.0, w, h);
    cairo_fill(cr);

    // Win95 column header bar
    let hdr_h = 22.0;
    cairo_set_source_rgb(cr, 0.83, 0.82, 0.78);
    cairo_rectangle(cr, 0.0, 0.0, w, hdr_h);
    cairo_fill(cr);
    cairo_set_source_rgb(cr, 0.5, 0.5, 0.5);
    cairo_set_line_width(cr, 1.0);
    cairo_move_to(cr, 0.0, hdr_h - 0.5);
    cairo_line_to(cr, w, hdr_h - 0.5);
    cairo_stroke(cr);

    cairo_select_font_face(cr, cstr(crate::platform::mono_font_family()).as_ptr(), 0, 1);
    cairo_set_font_size(cr, 11.0);
    cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
    cairo_move_to(cr, 8.0, 15.0);
    cairo_show_text(cr, cstr("SS:OFF     HEX      DEC   ASCII   SOURCE").as_ptr());

    cairo_select_font_face(cr, cstr(crate::platform::mono_font_family()).as_ptr(), 0, 0);
    cairo_set_font_size(cr, 11.5);

    with_app(|app| {
        let ss = app.cpu.regs.ss;
        let sp = app.cpu.regs.sp;
        let bp = app.cpu.regs.bp;
        let row_h = 18.0;
        let base_word = app.aux.stack_scroll_words;

        for i in 0..16i32 {
            let y = hdr_h + (i as f64) * row_h;
            let rel_word = base_word + i;
            let off = sp.wrapping_add((rel_word * 2) as i16 as u16);
            let val = app.cpu.read_mem16(ss, off);
            let is_sp = off == sp;
            let is_bp = !is_sp && off == bp;
            let annot = app
                .cpu
                .stack_annotations
                .get(&off)
                .map(|s| s.label.as_str())
                .unwrap_or("");

            if is_sp {
                // Classic Win95 active highlight (navy + white text)
                cairo_set_source_rgb(cr, 0.0, 0.0, 0.5);
                cairo_rectangle(cr, 0.0, y, w, row_h);
                cairo_fill(cr);
            } else if is_bp {
                cairo_set_source_rgb(cr, 0.86, 0.91, 1.0);
                cairo_rectangle(cr, 0.0, y, w, row_h);
                cairo_fill(cr);
            } else if i % 2 == 1 {
                cairo_set_source_rgb(cr, 0.965, 0.965, 0.95);
                cairo_rectangle(cr, 0.0, y, w, row_h);
                cairo_fill(cr);
            }

            // Subtle row divider
            cairo_set_source_rgb(cr, 0.88, 0.88, 0.86);
            cairo_move_to(cr, 0.0, y + row_h - 0.5);
            cairo_line_to(cr, w, y + row_h - 0.5);
            cairo_stroke(cr);

            let hi = (val >> 8) as u8;
            let lo = (val & 0xFF) as u8;
            let c1 = if (0x20..=0x7E).contains(&hi) { hi as char } else { '.' };
            let c2 = if (0x20..=0x7E).contains(&lo) { lo as char } else { '.' };
            let tag = if is_sp {
                " <SP"
            } else if is_bp {
                " <BP"
            } else {
                ""
            };
            let line = format!(
                "{:04X}:{:04X}  {:04X}h  {:5}   '{}{}'{:4}{}",
                ss, off, val, val, c1, c2, tag, annot
            );

            if is_sp {
                cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
            } else {
                cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
            }
            cairo_move_to(cr, 8.0, y + 13.5);
            cairo_show_text(cr, cstr(&line).as_ptr());
        }
    });
    GFALSE
}

const ORIG_GUTTER_W: f64 = 50.0;

unsafe extern "C" fn on_orig_head_draw(w: *mut GtkWidget, cr: *mut cairo_t, _data: gpointer) -> gboolean {
    cairo_set_source_rgb(cr, 0.83, 0.82, 0.78);
    cairo_rectangle(cr, 0.0, 0.0, gtk_widget_get_allocated_width(w) as f64, 18.0);
    cairo_fill(cr);
    cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
    cairo_set_font(cr, crate::platform::mono_font_family(), 11.0, true);
    // 2 px for the sunken border of the source below.
    cairo_text(cr, 10.0, 13.0, &crate::i18n::t("Line"));
    cairo_text(cr, ORIG_GUTTER_W + 10.0, 13.0, &crate::i18n::t("Source"));
    GFALSE
}

unsafe extern "C" fn on_orig_draw(
    widget: *mut GtkWidget,
    cr: *mut cairo_t,
    _data: gpointer,
) -> gboolean {
    let w = gtk_widget_get_allocated_width(widget).max(460) as f64;
    let h = gtk_widget_get_allocated_height(widget).max(320) as f64;
    let gutter_w = ORIG_GUTTER_W;
    let row_h = 18.0;

    // White editor surface + Win95 left gutter
    cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
    cairo_rectangle(cr, 0.0, 0.0, w, h);
    cairo_fill(cr);

    cairo_set_source_rgb(cr, 0.83, 0.82, 0.78);
    cairo_rectangle(cr, 0.0, 0.0, gutter_w, h);
    cairo_fill(cr);

    cairo_set_source_rgb(cr, 0.5, 0.5, 0.5);
    cairo_set_line_width(cr, 1.0);
    cairo_move_to(cr, gutter_w - 0.5, 0.0);
    cairo_line_to(cr, gutter_w - 0.5, h);
    cairo_stroke(cr);

    cairo_select_font_face(cr, cstr(crate::platform::mono_font_family()).as_ptr(), 0, 0);
    cairo_set_font_size(cr, 12.0);

    with_app(|app| {
        let cur_phys = phys_addr(app.cpu.regs.cs, app.cpu.regs.ip) as u32;
        let active_line = app
            .last_asm
            .as_ref()
            .and_then(|r| r.addr_to_line.get(&cur_phys).copied());

        for (idx, line) in app.last_source.lines().enumerate() {
            let ln = idx + 1;
            let y = (idx as f64) * row_h;
            let line_addr = app.debug_ext.program.as_ref().and_then(|p| p.lines.get(&ln));
            let bp = line_addr.and_then(|&a| app.debug_ext.at(a));
            let is_bp = bp.is_some_and(|b| b.enabled);
            let is_active = active_line == Some(ln);

            if is_active {
                // Classic emu8086 active instruction highlight (yellow + navy outline)
                cairo_set_source_rgb(cr, 1.0, 1.0, 0.58);
                cairo_rectangle(cr, gutter_w, y, w - gutter_w, row_h);
                cairo_fill(cr);
                cairo_set_source_rgb(cr, 0.0, 0.0, 0.55);
                cairo_set_line_width(cr, 1.0);
                cairo_rectangle(cr, gutter_w + 0.5, y + 0.5, w - gutter_w - 1.0, row_h - 1.0);
                cairo_stroke(cr);
            } else if is_bp {
                // Soft red highlight for breakpointed source line
                cairo_set_source_rgb(cr, 1.0, 0.89, 0.89);
                cairo_rectangle(cr, gutter_w, y, w - gutter_w, row_h);
                cairo_fill(cr);
            }

            if let Some(bp) = bp {
                crate::gui::debug_ext::draw_mark(cr, 10.0, y + row_h * 0.5, 4.5, bp, true);
            }

            // Active execution arrow in gutter
            if is_active {
                cairo_set_source_rgb(cr, 0.0, 0.0, 0.6);
                cairo_move_to(cr, 16.0, y + 4.5);
                cairo_line_to(cr, 22.0, y + 9.0);
                cairo_line_to(cr, 16.0, y + 13.5);
                cairo_fill(cr);
            }

            // Right-aligned line number in gutter
            let ln_txt = format!("{:3}", ln);
            if is_bp {
                cairo_set_source_rgb(cr, 0.75, 0.0, 0.0);
            } else if is_active {
                cairo_set_source_rgb(cr, 0.0, 0.0, 0.55);
            } else {
                cairo_set_source_rgb(cr, 0.28, 0.28, 0.28);
            }
            cairo_move_to(cr, 23.0, y + 13.5);
            cairo_show_text(cr, cstr(&ln_txt).as_ptr());

            // Source text
            cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
            cairo_move_to(cr, gutter_w + 8.0, y + 13.5);
            cairo_show_text(cr, cstr(line).as_ptr());
        }
    });
    GFALSE
}

unsafe extern "C" fn on_orig_click(
    _widget: *mut GtkWidget,
    ev: *mut GdkEventButton,
    _data: gpointer,
) -> gboolean {
    if (*ev).event_type != GDK_BUTTON_PRESS || (*ev).button != 1 || (*ev).y < 0.0 {
        return GFALSE;
    }
    let ln = (((*ev).y / 18.0) as usize) + 1;
    with_app_mut(|app| {
        let addr = app.debug_ext.program.as_ref().and_then(|p| p.lines.get(&ln)).copied();
        if let Some(addr) = addr {
            crate::gui::debug_ext::toggle_address(app, addr);
        }
    });
    GTRUE
}

#[cfg(test)]
mod tests {
    use super::{cell_key, changed_addrs, clamp_top, mem_cell_cols, mem_hit_test, scroll_to_show_row, seg_off_at, CellKey, MemEdit, MemField, RAM_END};

    #[test]
    fn changed_addrs_lists_only_differing_bytes() {
        let prev = vec![0u8; 1024];
        let mut cur = prev.clone();
        cur[5] = 1;
        cur[700] = 0xFF;
        assert_eq!(changed_addrs(&prev, &cur), vec![5, 700]);
        assert!(changed_addrs(&[], &cur).is_empty());
        assert!(changed_addrs(&prev, &prev).is_empty());
    }

    #[test]
    fn hit_test_matches_drawn_table_columns() {
        let cw = 7.0;
        let x_of = |chars: usize| 6.0 + chars as f64 * cw + 1.0;
        for col in 0..16 {
            let (c0, _) = mem_cell_cols(false, MemField::Hex, col);
            assert_eq!(mem_hit_test(x_of(c0), 25.0, cw, false, 10), Some((col, MemField::Hex)));
            assert_eq!(mem_hit_test(x_of(c0 + 1), 45.0, cw, false, 10), Some((16 + col, MemField::Hex)));
            let (a0, _) = mem_cell_cols(false, MemField::Ascii, col);
            assert_eq!(mem_hit_test(x_of(a0), 25.0, cw, false, 10), Some((col, MemField::Ascii)));
        }
        // SEG:OFF column, header and rows past the end are not cells
        assert_eq!(mem_hit_test(x_of(3), 25.0, cw, false, 10), None);
        assert_eq!(mem_hit_test(x_of(12), 10.0, cw, false, 10), None);
        assert_eq!(mem_hit_test(x_of(12), 20.0 + 18.0 * 10.0, cw, false, 10), None);
    }

    #[test]
    fn hit_test_matches_drawn_list_columns() {
        let cw = 6.5;
        let x_of = |chars: usize| 6.0 + chars as f64 * cw + 1.0;
        assert_eq!(mem_hit_test(x_of(11), 20.0 + 18.0 * 3.0 + 2.0, cw, true, 8), Some((3, MemField::Hex)));
        assert_eq!(mem_hit_test(x_of(22), 25.0, cw, true, 8), Some((0, MemField::Ascii)));
        assert_eq!(mem_hit_test(x_of(17), 25.0, cw, true, 8), None);
    }

    #[test]
    fn scroll_only_when_row_is_off_screen() {
        assert_eq!(scroll_to_show_row(36.0, 18.0, 0.0, 300.0), None);
        assert_eq!(scroll_to_show_row(900.0, 18.0, 0.0, 300.0), Some(900.0 - 141.0));
        assert_eq!(scroll_to_show_row(18.0, 18.0, 500.0, 300.0), Some(0.0));
        assert_eq!(scroll_to_show_row(18.0, 18.0, 0.0, 0.0), None);
    }

    #[test]
    fn addresses_keep_the_segment_where_it_reaches() {
        assert_eq!(seg_off_at(0x0700, 0x7105), (0x0700, 0x0105));
        assert_eq!(seg_off_at(0x0700, 0x16FFF), (0x0700, 0xFFFF));
        assert_eq!(seg_off_at(0x0700, 0x17000), (0x1000, 0x7000));
        assert_eq!(seg_off_at(0x0700, 0x00010), (0x0000, 0x0010));
        assert_eq!(seg_off_at(0xFFFF, 0xFFFFF), (0xFFFF, 0x000F));
        assert_eq!(seg_off_at(0x0000, RAM_END - 1), (0xF000, 0xFFFF));
    }

    #[test]
    fn view_and_cursor_stop_at_both_ends() {
        assert_eq!(clamp_top(-48, 256), 0);
        assert_eq!(clamp_top(RAM_END as isize, 256), 0xFFF00);
        let mut ed = MemEdit::at(0, false);
        ed.step(-1);
        assert_eq!(ed.phys, 0);
        ed.step(RAM_END as i32 - 1);
        assert_eq!(ed.phys, 0xFFFFF);
        ed.step(16);
        assert_eq!(ed.phys, 0xFFFFF);
    }

    #[test]
    fn keys_change_a_byte() {
        let mut ed = MemEdit::at(5, false);
        assert_eq!(cell_key(&mut ed, 'a' as u32, 0, 16), Some(CellKey::Redraw));
        assert_eq!(cell_key(&mut ed, 'F' as u32, 0, 16), Some(CellKey::Write(0xAF, 1)));
        ed.step(1);
        assert_eq!(cell_key(&mut ed, 0xFFB7, 0, 16), Some(CellKey::Redraw));
        assert_eq!(cell_key(&mut ed, 0xFF0D, 0, 16), Some(CellKey::Write(7, 0)));
        assert_eq!(cell_key(&mut ed, 'g' as u32, 0, 16), None);
        assert_eq!(cell_key(&mut ed, 'a' as u32, 1 << 2, 16), None);
        assert_eq!(cell_key(&mut ed, 0xFF54, 0, 16), Some(CellKey::Move(16)));
        let mut ed = MemEdit::at(5, true);
        assert_eq!(cell_key(&mut ed, 'g' as u32, 0, 1), Some(CellKey::Write(b'g', 1)));
    }
}

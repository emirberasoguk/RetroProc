//! Separate Native Win95 Math & Utility Windows:
//! - `frmEvaluator` ("multi base calculator - expression evaluator")
//! - `frmBaseConvertor` ("base convertor")
//! - `frmASCII_CHARS` ("ascii codes - 256 CP437 chars")
//! - `frmOptions` ("options")
//! - `frmAbout` ("about emu8086 v4.08 - Pure Rust Native Win95 Edition")

use crate::gui::cp437_font::{cp437_unicode, draw_cp437_char};
use crate::gui::gtk_ffi::*;
use crate::gui::win95_theme::Win95Window;
use crate::gui::{with_app, with_app_mut};
use crate::i18n::t;

pub struct ToolWindows {
    pub evaluator: Win95Window,
    pub eval_input: *mut GtkWidget,
    pub eval_hex: *mut GtkWidget,
    pub eval_dec: *mut GtkWidget,
    pub eval_sdec: *mut GtkWidget,
    pub eval_oct: *mut GtkWidget,
    pub eval_bin: *mut GtkWidget,
    pub eval_ascii: *mut GtkWidget,
    pub eval_status: *mut GtkWidget,

    pub convertor: Win95Window,
    pub conv_hex: *mut GtkWidget,
    pub conv_dec: *mut GtkWidget,
    pub conv_sdec: *mut GtkWidget,
    pub conv_oct: *mut GtkWidget,
    pub conv_ascii: *mut GtkWidget,
    pub conv_bits: [*mut GtkWidget; 16],
    pub conv_updating: bool,

    pub ascii_win: Win95Window,
    pub ascii_canvas: *mut GtkWidget,
    pub ascii_sel: u8,

    pub options_win: Win95Window,
    pub opt_syntax_cb: *mut GtkWidget,
    pub opt_auto_dev_cb: *mut GtkWidget,
    pub opt_output_entry: *mut GtkWidget,
    pub opt_fasm_entry: *mut GtkWidget,
    pub opt_projects_entry: *mut GtkWidget,
    pub opt_lang_combo: *mut GtkWidget,
    pub edit_opts: super::edit_options::OptionsUi,
    pub opt_status_lbl: *mut GtkWidget,
    pub about_win: Win95Window,
}

impl ToolWindows {
    pub unsafe fn new(on_state_change: fn()) -> Self {
        // 1. Multi Base Calculator / Expression Evaluator
        let evaluator = Win95Window::new(
            "evaluator",
            "Calculator - Multi-Base Expression Evaluator",
            500,
            320,
            false,
            Some(on_state_change),
        );
        let eg = gtk_grid_new();
        gtk_grid_set_row_spacing(eg, 5);
        gtk_grid_set_column_spacing(eg, 6);
        gtk_container_set_border_width(eg, 8);

        let eval_hint = new_label(
            "Formats: 123, 0xFF, 0FFh, 0b1010, 1010b, 'A'  |  Ops: ( ) + - * / % & | ^ << >> ~",
        );
        gtk_label_set_xalign(eval_hint, 0.0);

        let eval_input = gtk_entry_new();
        set_entry_text(eval_input, "(0x1234 + 100) * 2");
        gtk_widget_set_hexpand(eval_input, GTRUE);
        let btn_eval = new_button("=");
        let btn_clear = new_button("Clear");

        let eval_hex = gtk_entry_new();
        let eval_dec = gtk_entry_new();
        let eval_sdec = gtk_entry_new();
        let eval_oct = gtk_entry_new();
        let eval_bin = gtk_entry_new();
        let eval_ascii = gtk_entry_new();
        for e in [eval_hex, eval_dec, eval_sdec, eval_oct, eval_bin, eval_ascii] {
            gtk_widget_set_hexpand(e, GTRUE);
        }
        let eval_status = new_label("Ready — type any expression to calculate live");
        add_class(eval_status, "win95-status");
        gtk_label_set_xalign(eval_status, 0.0);

        gtk_grid_attach(eg, eval_hint, 0, 0, 4, 1);
        gtk_grid_attach(eg, new_label("Expression:"), 0, 1, 1, 1);
        gtk_grid_attach(eg, eval_input, 1, 1, 1, 1);
        gtk_grid_attach(eg, btn_eval, 2, 1, 1, 1);
        gtk_grid_attach(eg, btn_clear, 3, 1, 1, 1);
        gtk_grid_attach(eg, new_label("Hex:"), 0, 2, 1, 1);
        gtk_grid_attach(eg, eval_hex, 1, 2, 3, 1);
        gtk_grid_attach(eg, new_label("Unsigned Dec:"), 0, 3, 1, 1);
        gtk_grid_attach(eg, eval_dec, 1, 3, 3, 1);
        gtk_grid_attach(eg, new_label("Signed (16-bit):"), 0, 4, 1, 1);
        gtk_grid_attach(eg, eval_sdec, 1, 4, 3, 1);
        gtk_grid_attach(eg, new_label("Octal:"), 0, 5, 1, 1);
        gtk_grid_attach(eg, eval_oct, 1, 5, 3, 1);
        gtk_grid_attach(eg, new_label("Binary (16-bit):"), 0, 6, 1, 1);
        gtk_grid_attach(eg, eval_bin, 1, 6, 3, 1);
        gtk_grid_attach(eg, new_label("ASCII (Low Byte):"), 0, 7, 1, 1);
        gtk_grid_attach(eg, eval_ascii, 1, 7, 3, 1);
        gtk_box_pack_start(evaluator.content_box, eg, GTRUE, GTRUE, 4);
        gtk_box_pack_start(evaluator.content_box, eval_status, GFALSE, GFALSE, 2);

        connect_signal(
            btn_eval,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_eval_clicked,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_clear,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_eval_clear,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            eval_input,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_eval_clicked,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            eval_input,
            "changed",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_eval_clicked,
            ),
            std::ptr::null_mut(),
        );

        // 2. Base Convertor
        let convertor = Win95Window::new(
            "convertor",
            "base convertor",
            480,
            260,
            false,
            Some(on_state_change),
        );
        let cg = gtk_grid_new();
        gtk_grid_set_row_spacing(cg, 4);
        gtk_grid_set_column_spacing(cg, 6);
        gtk_container_set_border_width(cg, 8);
        let conv_hex = gtk_entry_new();
        let conv_dec = gtk_entry_new();
        let conv_sdec = gtk_entry_new();
        let conv_oct = gtk_entry_new();
        let conv_ascii = gtk_entry_new();
        set_entry_text(conv_hex, "0041");
        set_entry_text(conv_dec, "65");
        set_entry_text(conv_sdec, "65");
        set_entry_text(conv_oct, "101");
        set_entry_text(conv_ascii, "A");
        gtk_grid_attach(cg, new_label("Hex (16-bit):"), 0, 0, 1, 1);
        gtk_grid_attach(cg, conv_hex, 1, 0, 2, 1);
        gtk_grid_attach(cg, new_label("Unsigned Dec:"), 0, 1, 1, 1);
        gtk_grid_attach(cg, conv_dec, 1, 1, 2, 1);
        gtk_grid_attach(cg, new_label("Signed Dec:"), 0, 2, 1, 1);
        gtk_grid_attach(cg, conv_sdec, 1, 2, 2, 1);
        gtk_grid_attach(cg, new_label("Octal:"), 0, 3, 1, 1);
        gtk_grid_attach(cg, conv_oct, 1, 3, 2, 1);
        gtk_grid_attach(cg, new_label("ASCII:"), 0, 4, 1, 1);
        gtk_grid_attach(cg, conv_ascii, 1, 4, 2, 1);
        gtk_box_pack_start(convertor.content_box, cg, GFALSE, GFALSE, 2);

        let bits_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 1);
        let mut conv_bits = [std::ptr::null_mut(); 16];
        for b in (0..16).rev() {
            let cb = gtk_check_button_new_with_label(cstr(&format!("{}", b)).as_ptr());
            conv_bits[b] = cb;
            gtk_toggle_button_set_active(cb, if (0x41u16 & (1 << b)) != 0 { GTRUE } else { GFALSE });
            gtk_box_pack_start(bits_row, cb, GFALSE, GFALSE, 0);
            connect_signal(
                cb,
                "toggled",
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                    on_conv_bit_toggled,
                ),
                std::ptr::null_mut(),
            );
        }
        gtk_box_pack_start(convertor.content_box, bits_row, GFALSE, GFALSE, 4);

        for (i, e) in [conv_hex, conv_dec, conv_sdec, conv_oct, conv_ascii]
            .into_iter()
            .enumerate()
        {
            connect_signal(
                e,
                "changed",
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                    on_conv_entry_changed,
                ),
                i as gpointer,
            );
        }

        // 3. ASCII Codes (256 CP437 chars)
        let ascii_win = Win95Window::new(
            "ascii",
            "ascii codes - 256 CP437 chars",
            ASCII_W as i32 + 12,
            ASCII_H as i32 + 30,
            false,
            Some(on_state_change),
        );
        let ascii_info = new_label("Click a cell, use the arrow keys, or type a character to find it");
        add_class(ascii_info, "win95-status");
        let ascii_canvas = gtk_drawing_area_new();
        gtk_widget_set_size_request(ascii_canvas, ASCII_W as i32, ASCII_H as i32);
        gtk_widget_add_events(ascii_canvas, GDK_BUTTON_PRESS_MASK | GDK_KEY_PRESS_MASK);
        gtk_widget_set_can_focus(ascii_canvas, GTRUE);
        gtk_box_pack_start(ascii_win.content_box, ascii_canvas, GTRUE, GTRUE, 4);
        gtk_box_pack_start(ascii_win.content_box, ascii_info, GFALSE, GFALSE, 2);

        connect_signal(
            ascii_canvas,
            "draw",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
                GCallback,
            >(on_ascii_draw),
            std::ptr::null_mut(),
        );
        connect_signal(
            ascii_canvas,
            "button-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventButton, gpointer) -> gboolean,
                GCallback,
            >(on_ascii_click),
            std::ptr::null_mut(),
        );
        connect_signal(
            ascii_canvas,
            "key-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventKey, gpointer) -> gboolean,
                GCallback,
            >(on_ascii_key),
            std::ptr::null_mut(),
        );
        gtk_widget_grab_focus(ascii_canvas);

        // 4. Options Window
        let options_win = Win95Window::new(
            "options",
            "options",
            580,
            520,
            false,
            Some(on_state_change),
        );
        let opt_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 6);
        gtk_container_set_border_width(opt_box, 10);
        gtk_box_pack_start(
            opt_box,
            new_label(&format!(
                "emu8086-native v{} Options",
                env!("CARGO_PKG_VERSION")
            )),
            GFALSE,
            GFALSE,
            2,
        );
        let init_cfg = crate::platform::AppConfig::load();
        let opt_syntax_cb =
            gtk_check_button_new_with_label(cstr("Syntax Highlighting & Monospace Editor").as_ptr());
        gtk_toggle_button_set_active(
            opt_syntax_cb,
            if init_cfg.syntax_highlighting { GTRUE } else { GFALSE },
        );
        let opt_auto_dev_cb =
            gtk_check_button_new_with_label(cstr("Auto-open #start=...# Virtual Devices").as_ptr());
        gtk_toggle_button_set_active(
            opt_auto_dev_cb,
            if init_cfg.auto_open_devices { GTRUE } else { GFALSE },
        );
        let gen_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 6);
        gtk_container_set_border_width(gen_box, 8);
        gtk_box_pack_start(gen_box, opt_syntax_cb, GFALSE, GFALSE, 2);
        gtk_box_pack_start(gen_box, opt_auto_dev_cb, GFALSE, GFALSE, 2);

        let og = gtk_grid_new();
        gtk_grid_set_row_spacing(og, 4);
        gtk_grid_set_column_spacing(og, 6);
        let opt_output_entry = gtk_entry_new();
        gtk_widget_set_hexpand(opt_output_entry, GTRUE);
        set_entry_text(opt_output_entry, &init_cfg.output_dir);
        let opt_fasm_entry = gtk_entry_new();
        gtk_widget_set_hexpand(opt_fasm_entry, GTRUE);
        set_entry_text(opt_fasm_entry, &init_cfg.fasm_path);
        gtk_grid_attach(og, new_label("Output Dir:"), 0, 0, 1, 1);
        gtk_grid_attach(og, opt_output_entry, 1, 0, 1, 1);
        gtk_grid_attach(og, new_label("FASM Binary:"), 0, 1, 1, 1);
        gtk_grid_attach(og, opt_fasm_entry, 1, 1, 1, 1);
        let opt_projects_entry = gtk_entry_new();
        gtk_widget_set_hexpand(opt_projects_entry, GTRUE);
        set_entry_text(opt_projects_entry, &init_cfg.projects_dir);
        let btn_projects_browse = new_button("Browse...");
        connect_signal(
            btn_projects_browse,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                super::projects::on_browse_clicked,
            ),
            opt_projects_entry as gpointer,
        );
        gtk_grid_attach(og, new_label("Projects folder:"), 0, 2, 1, 1);
        gtk_grid_attach(og, opt_projects_entry, 1, 2, 1, 1);
        gtk_grid_attach(og, btn_projects_browse, 2, 2, 1, 1);
        let opt_lang_combo = gtk_combo_box_text_new();
        gtk_combo_box_text_append_text(opt_lang_combo, cstr("English").as_ptr());
        gtk_combo_box_text_append_text(opt_lang_combo, cstr("Türkçe").as_ptr());
        gtk_combo_box_set_active(
            opt_lang_combo,
            if crate::i18n::resolve_from_env(&init_cfg.language) == crate::i18n::Lang::Tr { 1 } else { 0 },
        );
        gtk_box_pack_start(gen_box, og, GFALSE, GFALSE, 4);
        let lang_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 6);
        gtk_container_set_border_width(lang_box, 8);
        gtk_box_pack_start(lang_box, new_label("Language / Dil:"), GFALSE, GFALSE, 2);
        gtk_box_pack_start(lang_box, opt_lang_combo, GFALSE, GFALSE, 2);
        let notebook = super::edit_gtk::gtk_notebook_new();
        gtk_box_pack_start(opt_box, notebook, GTRUE, GTRUE, 2);
        super::edit_options::append_page(notebook, gen_box, "General");
        let edit_opts = super::edit_options::build(notebook);
        super::edit_options::append_page(notebook, lang_box, "Language");

        let btn_save_opt = new_button("Save Options");
        let opt_status_lbl = new_label("Config: ready");
        add_class(opt_status_lbl, "win95-status");
        gtk_label_set_xalign(opt_status_lbl, 0.0);
        gtk_box_pack_start(opt_box, btn_save_opt, GFALSE, GFALSE, 2);
        gtk_box_pack_start(opt_box, opt_status_lbl, GFALSE, GFALSE, 2);
        connect_signal(
            btn_save_opt,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_save_options_clicked,
            ),
            std::ptr::null_mut(),
        );
        gtk_box_pack_start(options_win.content_box, opt_box, GTRUE, GTRUE, 4);

        // 5. About Window
        let about_title = format!("about emu8086-native v{}", env!("CARGO_PKG_VERSION"));
        let about_win = Win95Window::new(
            "about",
            &about_title,
            420,
            210,
            false,
            Some(on_state_change),
        );
        let ab = gtk_box_new(GTK_ORIENTATION_VERTICAL, 6);
        gtk_container_set_border_width(ab, 12);
        gtk_box_pack_start(
            ab,
            new_label(&format!(
                "emu8086-native v{} - Pure Rust Cross-Platform Edition",
                env!("CARGO_PKG_VERSION")
            )),
            GFALSE,
            GFALSE,
            2,
        );
        gtk_box_pack_start(
            ab,
            new_label("100% Native GTK3 + Cairo Win95 Multi-Window GUI (ZERO WebKit/HTML/JS)"),
            GFALSE,
            GFALSE,
            2,
        );
        gtk_box_pack_start(
            ab,
            new_label("Full 8086 Assembler, CPU, BIOS/DOS INTs, Disassembler & 8 Virtual Devices"),
            GFALSE,
            GFALSE,
            2,
        );
        gtk_box_pack_start(about_win.content_box, ab, GTRUE, GTRUE, 4);

        let tools = Self {
            evaluator,
            eval_input,
            eval_hex,
            eval_dec,
            eval_sdec,
            eval_oct,
            eval_bin,
            eval_ascii,
            eval_status,
            convertor,
            conv_hex,
            conv_dec,
            conv_sdec,
            conv_oct,
            conv_ascii,
            conv_bits,
            conv_updating: false,
            ascii_win,
            ascii_canvas,
            ascii_sel: b'A',
            options_win,
            opt_syntax_cb,
            opt_auto_dev_cb,
            opt_output_entry,
            opt_fasm_entry,
            opt_projects_entry,
            opt_lang_combo,
            edit_opts,
            opt_status_lbl,
            about_win,
        };
        tools.update_evaluator();
        tools
    }

    pub unsafe fn update_evaluator(&self) {
        let expr = get_entry_text(self.eval_input);
        match eval_expr(&expr) {
            Ok(v) => {
                let u16v = v as u16;
                let s16v = u16v as i16;
                let lo = (u16v & 0xFF) as u8;
                let bin_raw = format!("{:016b}", u16v);
                let bin_grouped = format!(
                    "{}_{}_{}_{}",
                    &bin_raw[0..4],
                    &bin_raw[4..8],
                    &bin_raw[8..12],
                    &bin_raw[12..16]
                );
                let hex_str = if v < 0 {
                    format!("{:04X}h  (0x{:X} / -0x{:X})", u16v, u16v, v.unsigned_abs())
                } else {
                    format!("{:04X}h  (0x{:X})", u16v, v)
                };
                let ascii_str = match lo {
                    0x00 => "NUL (0x00)".to_string(),
                    0x20 => "' ' SPACE (0x20)".to_string(),
                    _ => format!("'{}' (0x{:02X} / {})", cp437_unicode(lo), lo, lo),
                };
                set_entry_text(self.eval_hex, &hex_str);
                set_entry_text(self.eval_dec, &format!("{}  (16-bit: {})", v, u16v));
                set_entry_text(self.eval_sdec, &format!("{}", s16v));
                set_entry_text(self.eval_oct, &format!("{:o}o", u16v));
                set_entry_text(self.eval_bin, &bin_grouped);
                set_entry_text(self.eval_ascii, &ascii_str);
                set_label_text(self.eval_status, "OK");
            }
            Err(e) => {
                for w in [
                    self.eval_hex,
                    self.eval_dec,
                    self.eval_sdec,
                    self.eval_oct,
                    self.eval_bin,
                    self.eval_ascii,
                ] {
                    set_entry_text(w, "");
                }
                set_label_text(self.eval_status, &format!("Error: {}", e));
            }
        }
    }

    pub unsafe fn set_convertor_value(&mut self, val: u16) {
        self.set_convertor_value_from(val, usize::MAX);
    }

    /// Updates every field except `skip` (index 0..5 = hex, dec, sdec, oct,
    /// ascii) so the field being typed in is left untouched.
    pub unsafe fn set_convertor_value_from(&mut self, val: u16, skip: usize) {
        self.conv_updating = true;
        let fields = [
            (self.conv_hex, format!("{:04X}", val)),
            (self.conv_dec, format!("{}", val)),
            (self.conv_sdec, format!("{}", val as i16)),
            (self.conv_oct, format!("{:o}", val)),
            (self.conv_ascii, format_ascii(val)),
        ];
        for (i, (w, t)) in fields.iter().enumerate() {
            if i != skip {
                set_entry_text(*w, t);
            }
        }
        for b in 0..16 {
            gtk_toggle_button_set_active(
                self.conv_bits[b],
                if (val & (1 << b)) != 0 { GTRUE } else { GFALSE },
            );
        }
        self.conv_updating = false;
    }
}

unsafe extern "C" fn on_save_options_clicked(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        app.config.syntax_highlighting =
            gtk_toggle_button_get_active(app.tools.opt_syntax_cb) != 0;
        super::frm_main::run_live_editor_check_app(app);
        app.config.auto_open_devices =
            gtk_toggle_button_get_active(app.tools.opt_auto_dev_cb) != 0;
        app.config.output_dir = get_entry_text(app.tools.opt_output_entry);
        app.config.fasm_path = get_entry_text(app.tools.opt_fasm_entry);
        super::edit_options::apply(app);
        let pd = get_entry_text(app.tools.opt_projects_entry).trim().to_string();
        if !pd.is_empty() {
            let _ = std::fs::create_dir_all(&pd);
            app.config.projects_dir = pd;
        }
        let chosen_lang = if gtk_combo_box_get_active(app.tools.opt_lang_combo) == 1 { "tr" } else { "en" };
        let lang_changed = crate::i18n::code(crate::i18n::lang()) != chosen_lang;
        if lang_changed {
            app.config.language = chosen_lang.to_string();
        }
        match app.config.save() {
            Ok(()) if lang_changed => {
                set_label_text(app.tools.opt_status_lbl, "Saved options to config.json");
                notify_restart(app.tools.options_win.window);
            }
            Ok(()) => set_label_text(app.tools.opt_status_lbl, "Saved options to config.json"),
            Err(e) => set_label_text(app.tools.opt_status_lbl, &format!("Error: {}", e)),
        }
    });
}

/// Tells the user (in both languages) that a language change needs a restart.
pub(crate) unsafe fn notify_restart(parent: *mut GtkWindow) {
    ask_dialog(
        parent,
        "Language / Dil",
        "Restart the app to apply / Değişiklik için uygulamayı yeniden başlatın",
        &[("OK", 0)],
    );
}

/// Saves the chosen language ("en"/"tr") to the config; used by View > Language.
pub(crate) unsafe fn set_language_choice(app: &mut crate::gui::NativeGuiApp, code: &str) {
    if crate::i18n::code(crate::i18n::lang()) == code && app.config.language == code {
        return;
    }
    app.config.language = code.to_string();
    let _ = app.config.save();
    gtk_combo_box_set_active(app.tools.opt_lang_combo, if code == "tr" { 1 } else { 0 });
    notify_restart(app.main_win.win.window);
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CalcTok {
    Num(i64),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Amp,
    Pipe,
    Caret,
    Tilde,
    Shl,
    Shr,
    LParen,
    RParen,
}

fn tokenize_calc(s: &str) -> Result<Vec<CalcTok>, String> {
    let bytes = s.as_bytes();
    let n = bytes.len();
    let mut i = 0;
    let mut out = Vec::new();
    while i < n {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        match b {
            b'+' => { out.push(CalcTok::Plus); i += 1; }
            b'-' => { out.push(CalcTok::Minus); i += 1; }
            b'*' => { out.push(CalcTok::Star); i += 1; }
            b'/' => { out.push(CalcTok::Slash); i += 1; }
            b'%' => { out.push(CalcTok::Percent); i += 1; }
            b'&' => { out.push(CalcTok::Amp); i += 1; }
            b'|' => { out.push(CalcTok::Pipe); i += 1; }
            b'^' => { out.push(CalcTok::Caret); i += 1; }
            b'~' => { out.push(CalcTok::Tilde); i += 1; }
            b'(' => { out.push(CalcTok::LParen); i += 1; }
            b')' => { out.push(CalcTok::RParen); i += 1; }
            b'<' if i + 1 < n && bytes[i + 1] == b'<' => { out.push(CalcTok::Shl); i += 2; }
            b'>' if i + 1 < n && bytes[i + 1] == b'>' => { out.push(CalcTok::Shr); i += 2; }
            b'\'' => {
                if i + 2 < n && bytes[i + 2] == b'\'' {
                    out.push(CalcTok::Num(bytes[i + 1] as i64));
                    i += 3;
                } else {
                    return Err("unclosed character literal (use 'A')".to_string());
                }
            }
            c if c.is_ascii_alphanumeric() || c == b'_' => {
                let start = i;
                while i < n && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let raw = &s[start..i].replace('_', "");
                let val = if let Some(h) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
                    i64::from_str_radix(h, 16)
                } else if let Some(b_str) = raw.strip_prefix("0b").or_else(|| raw.strip_prefix("0B")) {
                    i64::from_str_radix(b_str, 2)
                } else if let Some(h) = raw.strip_suffix('h').or_else(|| raw.strip_suffix('H')) {
                    i64::from_str_radix(h, 16)
                } else if let Some(b_str) = raw.strip_suffix('b').or_else(|| raw.strip_suffix('B')) {
                    i64::from_str_radix(b_str, 2)
                } else if let Some(o) = raw.strip_suffix('o').or_else(|| raw.strip_suffix('O')) {
                    i64::from_str_radix(o, 8)
                } else {
                    raw.parse::<i64>()
                }
                .map_err(|_| format!("invalid number '{}'", raw))?;
                out.push(CalcTok::Num(val));
            }
            _ => return Err(format!("unexpected character '{}'", b as char)),
        }
    }
    Ok(out)
}

struct CalcParser {
    toks: Vec<CalcTok>,
    pos: usize,
}

impl CalcParser {
    fn peek(&self) -> Option<&CalcTok> {
        self.toks.get(self.pos)
    }

    fn parse_bitor(&mut self) -> Result<i64, String> {
        let mut lhs = self.parse_bitxor()?;
        while matches!(self.peek(), Some(CalcTok::Pipe)) {
            self.pos += 1;
            lhs |= self.parse_bitxor()?;
        }
        Ok(lhs)
    }

    fn parse_bitxor(&mut self) -> Result<i64, String> {
        let mut lhs = self.parse_bitand()?;
        while matches!(self.peek(), Some(CalcTok::Caret)) {
            self.pos += 1;
            lhs ^= self.parse_bitand()?;
        }
        Ok(lhs)
    }

    fn parse_bitand(&mut self) -> Result<i64, String> {
        let mut lhs = self.parse_shift()?;
        while matches!(self.peek(), Some(CalcTok::Amp)) {
            self.pos += 1;
            lhs &= self.parse_shift()?;
        }
        Ok(lhs)
    }

    fn parse_shift(&mut self) -> Result<i64, String> {
        let mut lhs = self.parse_add()?;
        loop {
            match self.peek() {
                Some(CalcTok::Shl) => {
                    self.pos += 1;
                    let rhs = self.parse_add()?;
                    lhs = lhs.wrapping_shl((rhs & 63) as u32);
                }
                Some(CalcTok::Shr) => {
                    self.pos += 1;
                    let rhs = self.parse_add()?;
                    lhs = ((lhs as u64).wrapping_shr((rhs & 63) as u32)) as i64;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> Result<i64, String> {
        let mut lhs = self.parse_mul()?;
        loop {
            match self.peek() {
                Some(CalcTok::Plus) => {
                    self.pos += 1;
                    lhs = lhs.wrapping_add(self.parse_mul()?);
                }
                Some(CalcTok::Minus) => {
                    self.pos += 1;
                    lhs = lhs.wrapping_sub(self.parse_mul()?);
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<i64, String> {
        let mut lhs = self.parse_unary()?;
        loop {
            match self.peek() {
                Some(CalcTok::Star) => {
                    self.pos += 1;
                    lhs = lhs.wrapping_mul(self.parse_unary()?);
                }
                Some(CalcTok::Slash) => {
                    self.pos += 1;
                    let rhs = self.parse_unary()?;
                    if rhs == 0 {
                        return Err("division by zero".to_string());
                    }
                    lhs = lhs.wrapping_div(rhs);
                }
                Some(CalcTok::Percent) => {
                    self.pos += 1;
                    let rhs = self.parse_unary()?;
                    if rhs == 0 {
                        return Err("modulo by zero".to_string());
                    }
                    lhs = lhs.wrapping_rem(rhs);
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<i64, String> {
        match self.peek() {
            Some(CalcTok::Plus) => {
                self.pos += 1;
                self.parse_unary()
            }
            Some(CalcTok::Minus) => {
                self.pos += 1;
                Ok(self.parse_unary()?.wrapping_neg())
            }
            Some(CalcTok::Tilde) => {
                self.pos += 1;
                Ok(!self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<i64, String> {
        match self.peek().cloned() {
            Some(CalcTok::Num(v)) => {
                self.pos += 1;
                Ok(v)
            }
            Some(CalcTok::LParen) => {
                self.pos += 1;
                let v = self.parse_bitor()?;
                if matches!(self.peek(), Some(CalcTok::RParen)) {
                    self.pos += 1;
                    Ok(v)
                } else {
                    Err("missing closing ')'".to_string())
                }
            }
            _ => Err("expected number or '('".to_string()),
        }
    }
}

pub fn eval_expr(s: &str) -> Result<i64, String> {
    if s.trim().is_empty() {
        return Ok(0);
    }
    let toks = tokenize_calc(s)?;
    if toks.is_empty() {
        return Ok(0);
    }
    let mut parser = CalcParser { toks, pos: 0 };
    let val = parser.parse_bitor()?;
    if parser.pos < parser.toks.len() {
        return Err("unexpected trailing tokens".to_string());
    }
    Ok(val)
}

unsafe extern "C" fn on_eval_clicked(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        app.tools.update_evaluator();
    });
}

unsafe extern "C" fn on_eval_clear(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        set_entry_text(app.tools.eval_input, "");
        app.tools.update_evaluator();
    });
}

unsafe extern "C" fn on_conv_entry_changed(_w: *mut GtkWidget, data: gpointer) {
    let idx = data as usize;
    with_app_mut(|app| {
        if app.tools.conv_updating {
            return;
        }
        let w = [
            app.tools.conv_hex,
            app.tools.conv_dec,
            app.tools.conv_sdec,
            app.tools.conv_oct,
            app.tools.conv_ascii,
        ][idx];
        let text = get_entry_text(w);
        if let Some(v) = parse_convertor_field(idx, &text) {
            app.tools.set_convertor_value_from(v, idx);
        }
    });
}

unsafe extern "C" fn on_conv_bit_toggled(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        if app.tools.conv_updating {
            return;
        }
        let mut val: u16 = 0;
        for b in 0..16 {
            if gtk_toggle_button_get_active(app.tools.conv_bits[b]) != 0 {
                val |= 1 << b;
            }
        }
        app.tools.set_convertor_value(val);
    });
}

// ASCII table layout: hex row/column headers, 16x16 cells, details of the selected code below.
const ASCII_ROW_HDR: f64 = 30.0;
const ASCII_COL_HDR: f64 = 20.0;
const ASCII_CELL_W: f64 = 42.0;
const ASCII_CELL_H: f64 = 32.0;
const ASCII_GRID_H: f64 = ASCII_COL_HDR + 16.0 * ASCII_CELL_H;
const ASCII_W: f64 = ASCII_ROW_HDR + 16.0 * ASCII_CELL_W + 1.0;
const ASCII_H: f64 = ASCII_GRID_H + 100.0;

/// Abbreviation and name of codes 00h..1Fh.
const CONTROL_CODES: [(&str, &str); 32] = [
    ("NUL", "Null"),
    ("SOH", "Start of heading"),
    ("STX", "Start of text"),
    ("ETX", "End of text"),
    ("EOT", "End of transmission"),
    ("ENQ", "Enquiry"),
    ("ACK", "Acknowledge"),
    ("BEL", "Bell (beep)"),
    ("BS", "Backspace"),
    ("TAB", "Horizontal tab"),
    ("LF", "Line feed (new line)"),
    ("VT", "Vertical tab"),
    ("FF", "Form feed"),
    ("CR", "Carriage return (start of line)"),
    ("SO", "Shift out"),
    ("SI", "Shift in"),
    ("DLE", "Data link escape"),
    ("DC1", "Device control 1"),
    ("DC2", "Device control 2"),
    ("DC3", "Device control 3"),
    ("DC4", "Device control 4"),
    ("NAK", "Negative acknowledge"),
    ("SYN", "Synchronous idle"),
    ("ETB", "End of transmission block"),
    ("CAN", "Cancel"),
    ("EM", "End of medium"),
    ("SUB", "Substitute"),
    ("ESC", "Escape"),
    ("FS", "File separator"),
    ("GS", "Group separator"),
    ("RS", "Record separator"),
    ("US", "Unit separator"),
];

/// Background colour and legend text of each character group.
const ASCII_GROUPS: [((f64, f64, f64), &str); 5] = [
    ((1.00, 0.93, 0.72), "Control"),
    ((0.80, 0.94, 0.80), "Digit"),
    ((0.82, 0.90, 1.00), "Letter"),
    ((1.00, 1.00, 1.00), "Symbol"),
    ((0.91, 0.91, 0.91), "Extended (80h-FFh)"),
];

fn ascii_group(code: u8) -> usize {
    match code {
        0x00..=0x1F | 0x7F => 0,
        b'0'..=b'9' => 1,
        b'A'..=b'Z' | b'a'..=b'z' => 2,
        0x80.. => 4,
        _ => 3,
    }
}

fn ascii_abbr(code: u8) -> Option<&'static str> {
    match code {
        0x00..=0x1F => Some(CONTROL_CODES[code as usize].0),
        0x20 => Some("SP"),
        0x7F => Some("DEL"),
        _ => None,
    }
}

fn ascii_description(code: u8) -> &'static str {
    match code {
        0x00..=0x1F => CONTROL_CODES[code as usize].1,
        0x20 => "Space",
        0x7F => "Delete",
        0xFF => "Non-breaking space",
        b'0'..=b'9' => "Digit (value = code - 30h)",
        b'A'..=b'Z' => "Uppercase letter (+20h = lowercase)",
        b'a'..=b'z' => "Lowercase letter (-20h = uppercase)",
        0x80.. => "Extended CP437 character",
        _ => "Symbol",
    }
}

/// Assembly line that loads `code`, with the quoted form when it can be typed.
fn ascii_usage(code: u8) -> String {
    let zero = if code >= 0xA0 { "0" } else { "" };
    let hex = format!("mov al, {zero}{code:02X}h");
    match code {
        b'\'' => format!("{hex}    mov al, \"'\""),
        0x20..=0x7E => format!("{hex}    mov al, '{}'", code as char),
        _ => hex,
    }
}

/// Code selected after pressing `kv` while `sel` is selected.
fn ascii_key_target(sel: u8, kv: u32) -> Option<u8> {
    match kv {
        0xFF51 => Some(sel.saturating_sub(1)),
        0xFF53 => Some(sel.saturating_add(1)),
        0xFF52 => Some(sel.checked_sub(16).unwrap_or(sel)),
        0xFF54 => Some(sel.checked_add(16).unwrap_or(sel)),
        0x20..=0x7E => Some(kv as u8),
        // Latin-1 key values equal their Unicode code points (ç, ö, ü, ...)
        0xA1..=0xFF => (0x80..=0xFFu8).find(|&c| cp437_unicode(c) as u32 == kv),
        _ => None,
    }
}

unsafe fn ascii_text_centered(cr: *mut cairo_t, cx: f64, y: f64, text: &str) {
    let mut ext = cairo_text_extents_t::default();
    cairo_text_extents(cr, cstr(text).as_ptr(), &mut ext);
    cairo_text(cr, (cx - ext.x_advance / 2.0).round(), y, text);
}

unsafe extern "C" fn on_ascii_draw(
    _widget: *mut GtkWidget,
    cr: *mut cairo_t,
    _data: gpointer,
) -> gboolean {
    const BLACK: (f64, f64, f64) = (0.0, 0.0, 0.0);
    const WHITE: (f64, f64, f64) = (1.0, 1.0, 1.0);
    const NAVY: (f64, f64, f64) = (0.0, 0.0, 0.5);
    let mono = crate::platform::mono_font_family();
    let mut sel = b'A';
    with_app(|app| sel = app.tools.ascii_sel);
    let (sel_row, sel_col) = ((sel / 16) as usize, (sel % 16) as usize);

    // Headers: high hex digit on the left, low hex digit on top
    cairo_set_font(cr, mono, 12.0, true);
    for i in 0..16 {
        let x = ASCII_ROW_HDR + i as f64 * ASCII_CELL_W;
        let y = ASCII_COL_HDR + i as f64 * ASCII_CELL_H;
        for (active, cx, ty, label) in [
            (i == sel_col, x + ASCII_CELL_W / 2.0, 14.0, format!("_{i:X}")),
            (i == sel_row, ASCII_ROW_HDR / 2.0, y + 20.0, format!("{i:X}_")),
        ] {
            let c = if active { (0.75, 0.0, 0.0) } else { NAVY };
            cairo_set_source_rgb(cr, c.0, c.1, c.2);
            ascii_text_centered(cr, cx, ty, &label);
        }
    }

    cairo_set_line_width(cr, 1.0);
    for code in 0..=255u8 {
        let x = ASCII_ROW_HDR + (code % 16) as f64 * ASCII_CELL_W;
        let y = ASCII_COL_HDR + (code / 16) as f64 * ASCII_CELL_H;
        let (fg, bg) = if code == sel { (WHITE, NAVY) } else { (BLACK, ASCII_GROUPS[ascii_group(code)].0) };
        cairo_set_source_rgb(cr, bg.0, bg.1, bg.2);
        cairo_rectangle(cr, x, y, ASCII_CELL_W, ASCII_CELL_H);
        cairo_fill(cr);
        cairo_set_source_rgb(cr, 0.6, 0.6, 0.6);
        cairo_rectangle(cr, x + 0.5, y + 0.5, ASCII_CELL_W, ASCII_CELL_H);
        cairo_stroke(cr);
        // 8x8 glyph at exactly 2x so its pixels stay sharp
        draw_cp437_char(cr, code, x + (ASCII_CELL_W - 16.0) / 2.0, y + 3.0, 16.0, 16.0, fg, bg);
        let caption = match ascii_abbr(code) {
            Some(a) => format!("{code} {a}"),
            None => code.to_string(),
        };
        cairo_set_font(cr, mono, 9.0, false);
        cairo_set_source_rgb(cr, fg.0, fg.1, fg.2);
        ascii_text_centered(cr, x + ASCII_CELL_W / 2.0, y + 28.0, &caption);
    }

    // Details of the selected code
    let top = ASCII_GRID_H + 8.0;
    draw_cp437_char(cr, sel, 4.0, top, 64.0, 64.0, BLACK, WHITE);
    cairo_set_source_rgb(cr, 0.5, 0.5, 0.5);
    cairo_rectangle(cr, 3.5, top - 0.5, 65.0, 65.0);
    cairo_stroke(cr);

    let tx = 82.0;
    cairo_set_source_rgb(cr, NAVY.0, NAVY.1, NAVY.2);
    cairo_set_font(cr, mono, 13.0, true);
    let symbol = ascii_abbr(sel).map_or_else(|| cp437_unicode(sel).to_string(), str::to_string);
    cairo_text(cr, tx, top + 13.0, &format!("{symbol}  {}", t(ascii_description(sel))));
    cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
    cairo_text(cr, tx, top + 36.0, &format!("Dec {sel}    Hex {sel:02X}h    Bin {sel:08b}b    Oct {sel:03o}o"));
    cairo_set_font(cr, mono, 13.0, false);
    cairo_text(cr, tx, top + 59.0, &ascii_usage(sel));

    // Legend
    cairo_set_font(cr, mono, 11.0, false);
    let mut x = 4.0;
    for (color, name) in ASCII_GROUPS {
        cairo_set_source_rgb(cr, color.0, color.1, color.2);
        cairo_rectangle(cr, x + 0.5, top + 74.5, 11.0, 11.0);
        cairo_fill(cr);
        cairo_set_source_rgb(cr, 0.4, 0.4, 0.4);
        cairo_rectangle(cr, x + 0.5, top + 74.5, 11.0, 11.0);
        cairo_stroke(cr);
        cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
        let name = t(name);
        cairo_text(cr, x + 17.0, top + 84.0, &name);
        let mut ext = cairo_text_extents_t::default();
        cairo_text_extents(cr, cstr(&name).as_ptr(), &mut ext);
        x += 17.0 + ext.x_advance + 18.0;
    }
    GFALSE
}

unsafe extern "C" fn on_ascii_click(
    widget: *mut GtkWidget,
    ev: *mut GdkEventButton,
    _data: gpointer,
) -> gboolean {
    gtk_widget_grab_focus(widget);
    let col = ((*ev).x - ASCII_ROW_HDR) / ASCII_CELL_W;
    let row = ((*ev).y - ASCII_COL_HDR) / ASCII_CELL_H;
    if (0.0..16.0).contains(&col) && (0.0..16.0).contains(&row) {
        with_app_mut(|app| app.tools.ascii_sel = row as u8 * 16 + col as u8);
        gtk_widget_queue_draw(widget);
    }
    GTRUE
}

unsafe extern "C" fn on_ascii_key(
    widget: *mut GtkWidget,
    ev: *mut GdkEventKey,
    _data: gpointer,
) -> gboolean {
    // Leave Ctrl/Alt shortcuts alone
    if (*ev).state & 0b1100 != 0 {
        return GFALSE;
    }
    let mut handled = GFALSE;
    with_app_mut(|app| {
        if let Some(code) = ascii_key_target(app.tools.ascii_sel, (*ev).keyval) {
            app.tools.ascii_sel = code;
            handled = GTRUE;
        }
    });
    if handled == GTRUE {
        gtk_widget_queue_draw(widget);
    }
    handled
}

#[cfg(test)]
mod tests {
    use super::{ascii_key_target, ascii_usage, eval_expr};

    #[test]
    fn ascii_table_keys_and_usage() {
        assert_eq!(ascii_key_target(0x41, 0xFF53), Some(0x42));
        assert_eq!(ascii_key_target(0x41, 0xFF54), Some(0x51));
        assert_eq!(ascii_key_target(0x05, 0xFF52), Some(0x05));
        assert_eq!(ascii_key_target(0xFF, 0xFF53), Some(0xFF));
        assert_eq!(ascii_key_target(0x41, 'z' as u32), Some(b'z'));
        assert_eq!(ascii_key_target(0x41, 'ç' as u32), Some(0x87));
        assert_eq!(ascii_key_target(0x41, 0xFF1B), None);
        assert_eq!(ascii_usage(0x41), "mov al, 41h    mov al, 'A'");
        assert_eq!(ascii_usage(0xB0), "mov al, 0B0h");
        assert_eq!(ascii_usage(0x0D), "mov al, 0Dh");
    }

    #[test]
    fn test_calculator_precedence_parens_formats_and_errors() {
        assert_eq!(eval_expr("2 + 3 * 4"), Ok(14));
        assert_eq!(eval_expr("(2 + 3) * 4"), Ok(20));
        assert_eq!(eval_expr("10 - 2 - 3"), Ok(5));
        assert_eq!(eval_expr("-5 + 12"), Ok(7));
        assert_eq!(eval_expr("0x10 + 10h + 0b1010 + 1010b"), Ok(52));
        assert_eq!(eval_expr("'A' + 1"), Ok(66));
        assert_eq!(eval_expr("(1 << 4) | 0x0F"), Ok(0x1F));
        assert!(eval_expr("10 / 0").is_err());
        assert!(eval_expr("(1 + 2").is_err());
    }
}

/// ASCII field text for a value: the low byte, or both bytes when both are printable.
fn format_ascii(val: u16) -> String {
    let printable = |b: u8| (0x20..=0x7E).contains(&b);
    let (hi, lo) = ((val >> 8) as u8, (val & 0xFF) as u8);
    if hi != 0 && printable(hi) && printable(lo) {
        format!("{}{}", hi as char, lo as char)
    } else if printable(lo) {
        format!("{}", lo as char)
    } else {
        format!("0x{:02X}", lo)
    }
}

/// Parses one convertor field (0 hex, 1 unsigned dec, 2 signed dec, 3 octal,
/// 4 ascii) into a 16-bit value. `None` for empty/partial/invalid input.
fn parse_convertor_field(idx: usize, text: &str) -> Option<u16> {
    let t = text.trim();
    match idx {
        0 => {
            let t = t.trim_start_matches("0x").trim_start_matches("0X");
            let t = t.trim_end_matches(['h', 'H']);
            u16::from_str_radix(t, 16).ok()
        }
        1 => t.parse::<u16>().ok(),
        2 => t.parse::<i16>().ok().map(|v| v as u16),
        3 => u16::from_str_radix(t, 8).ok(),
        4 => {
            // Not trimmed: a space is a valid character.
            let mut it = text.chars();
            let a = it.next()?;
            let b = it.next();
            if it.next().is_some() || (a as u32) > 0xFF {
                return None;
            }
            match b {
                None => Some(a as u16),
                Some(b) if (b as u32) <= 0xFF => Some(((a as u16) << 8) | b as u16),
                _ => None,
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod convertor_tests {
    use super::*;

    #[test]
    fn parses_each_field() {
        assert_eq!(parse_convertor_field(0, "41"), Some(0x41));
        assert_eq!(parse_convertor_field(0, "0xFFFFh"), Some(0xFFFF));
        assert_eq!(parse_convertor_field(0, "1Fh"), Some(0x1F));
        assert_eq!(parse_convertor_field(0, ""), None);
        assert_eq!(parse_convertor_field(1, "65535"), Some(65535));
        assert_eq!(parse_convertor_field(1, "65536"), None);
        assert_eq!(parse_convertor_field(2, "-1"), Some(0xFFFF));
        assert_eq!(parse_convertor_field(2, "-32768"), Some(0x8000));
        assert_eq!(parse_convertor_field(2, "32768"), None);
        assert_eq!(parse_convertor_field(2, "-"), None);
        assert_eq!(parse_convertor_field(3, "177777"), Some(0xFFFF));
        assert_eq!(parse_convertor_field(3, "8"), None);
        assert_eq!(parse_convertor_field(4, "A"), Some(0x41));
        assert_eq!(parse_convertor_field(4, "AB"), Some(0x4142));
        assert_eq!(parse_convertor_field(4, "ABC"), None);
        assert_eq!(parse_convertor_field(4, ""), None);
    }

    #[test]
    fn formats_ascii() {
        assert_eq!(format_ascii(0x41), "A");
        assert_eq!(format_ascii(0x4142), "AB");
        assert_eq!(format_ascii(0x0001), "0x01");
    }
}

//! Main Native Win95 IDE Window: `frmMain`
//! Title: "RetroProc - assembler and microprocessor emulator 4.08"
//! Includes: Win95 MenuBar, Cairo-icon Toolbar, Monospace Code Editor,
//! Compiler Output pane, Status Bar, and Win95 Open/Minimized Windows Taskbar Strip.

use crate::gui::gtk_ffi::*;
use crate::gui::win95_theme::Win95Window;
use crate::gui::{with_app, with_app_mut};
use retroproc_editor::commands::KeyResolveResult;
use retroproc_editor::ops as ed_ops;
use retroproc_editor::{
    CommandRegistry, EditSource, EditorSettings, KeyStroke, KeyTrie, LspClient, TabManager, WhenContext,
};

pub const DEFAULT_SOURCE: &str = r#"name "hello"
org 100h

mov ah, 09h
mov dx, offset msg
int 21h

mov ax, 1234h
mov bx, 0056h
add ax, bx

mov ah, 4Ch
mov al, 0
int 21h

msg db 'Hello from RetroProc!$'
"#;

pub const EXAMPLES: [(&str, &str); 8] = [
    ("Hello World (INT 21h)", DEFAULT_SOURCE),
    (
        "LED Display Counter",
        "#start=led_display.exe#\nname \"led\"\norg 100h\nmov ax, 408\nout 199, ax\nmov ax, -123\nout 199, ax\nhlt\n",
    ),
    (
        "Traffic Lights",
        "#start=traffic_lights.exe#\nname \"traffic\"\norg 100h\nmov ax, 0249h\nout 4, ax\nhlt\n",
    ),
    (
        "Stepper Motor",
        "#start=stepper_motor.exe#\nname \"stepper\"\norg 100h\nmov al, 01h\nout 7, al\nmov al, 03h\nout 7, al\nmov al, 02h\nout 7, al\nhlt\n",
    ),
    (
        "Thermometer Heater",
        "#start=thermometer.exe#\nname \"thermo\"\norg 100h\nmov al, 1\nout 127, al\nin al, 125\nhlt\n",
    ),
    (
        "Robot Maze",
        "#start=robot.exe#\nname \"robot\"\norg 100h\nmov al, 1\nout 9, al\nhlt\n",
    ),
    (
        "Printer Output",
        "#start=printer.exe#\nname \"printer\"\norg 100h\nmov al, 'O'\nout 130, al\nmov al, 'K'\nout 130, al\nhlt\n",
    ),
    (
        "VGA Mode 13h Pixel",
        "#start=vga_state.exe#\nname \"vga\"\norg 100h\nmov ax, 0013h\nint 10h\nmov ax, 0A000h\nmov es, ax\nmov di, 32100\nmov byte ptr es:[di], 14\nhlt\n",
    ),
];

enum Action {
    /// A command of `handle_main_cmd`.
    Main(usize),
    /// A command of a feature module.
    Module(&'static str),
    Examples,
}

type ToolButton = (&'static str, &'static str, usize, Action, &'static str);

/// Key in `customize`, label, icon of `draw_toolbar_icon`, action and tooltip; a line is drawn between the groups.
/// The best known icons have no label, so the window can still be made narrow.
const TOOLBAR: &[&[ToolButton]] = &[
    &[
        ("main.new", "", 0, Action::Main(0), "New - Choose Template"),
        ("main.open", "", 1, Action::Main(1), "Open an existing .asm source file"),
        ("main.save", "", 2, Action::Main(2), "Save current source code to disk"),
    ],
    &[
        ("main.undo", "", 60, Action::Main(60), "Undo (Ctrl+Z)"),
        ("main.redo", "", 61, Action::Main(61), "Redo (Ctrl+Y)"),
    ],
    &[
        ("main.compile", "Compile", 3, Action::Main(3), "Assemble source code without opening emulator"),
        ("main.emulate", "Emulate", 5, Action::Main(5), "Assemble and launch the 8086 emulator"),
    ],
    &[
        ("main.breakpoint", "Breakpoint", 84, Action::Module("debug.toggleBreakpoint"), "Stop the program at the line of the cursor (F9)"),
    ],
    &[
        ("main.problems", "Problems", 85, Action::Module("nav.problems"), "List the errors and warnings (Ctrl+Shift+M)"),
        ("main.history", "History", 78, Action::Main(78), "Code History: replay how this code was written, with pastes marked (F4)"),
    ],
    &[
        ("main.examples", "Examples", 86, Action::Examples, "Open an example program"),
        ("main.help", "Help", 11, Action::Main(11), "Lessons and 8086 reference (F1)"),
    ],
];

unsafe fn connect_main_cmd(button: *mut GtkWidget, id: usize) {
    connect_signal(
        button,
        "clicked",
        std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(on_main_toolbar),
        id as gpointer,
    );
}

pub struct MainWindow {
    pub win: Win95Window,
    pub new_tmpl_win: Win95Window,
    pub find_win: Win95Window,
    pub find_entry: *mut GtkWidget,
    pub replace_entry: *mut GtkWidget,
    pub find_case_cb: *mut GtkWidget,
    pub find_regex_cb: *mut GtkWidget,
    pub find_word_cb: *mut GtkWidget,
    pub find_sel_cb: *mut GtkWidget,
    pub goto_entry: *mut GtkWidget,
    pub find_status_lbl: *mut GtkWidget,
    pub recent_menu: *mut GtkWidget,
    /// Icon number and widget of the toolbar buttons.
    tool_btns: Vec<(usize, *mut GtkWidget)>,
    /// What `customize` can turn off, under its keys.
    pub parts: Vec<(&'static str, *mut GtkWidget)>,
    /// The line before each toolbar group (none before the first) and the keys of its buttons.
    pub tool_groups: Vec<(*mut GtkWidget, Vec<&'static str>)>,
    pub tab_bar_box: *mut GtkWidget,
    pub editor_tv: *mut GtkWidget,
    pub line_num_tv: *mut GtkWidget,
    /// Left of the line numbers; modules pack their own margin widgets here in `init`.
    pub gutter_box: *mut GtkWidget,
    /// Between the editor and the output; modules pack their messages here in `init`.
    pub notice_box: *mut GtkWidget,
    pub output_tv: *mut GtkWidget,
    pub status_lbl: *mut GtkWidget,
    pub taskbar_box: *mut GtkWidget,
    pub palette_win: Win95Window,
    pub palette_entry: *mut GtkWidget,
    pub palette_list_box: *mut GtkWidget,
    pub palette_items: Vec<(String, String)>,
    pub editing_tab_idx: Option<usize>,
    pub editing_tab_entry: *mut GtkWidget,
    pub last_tab_click: Option<(usize, u32)>,
    pub zoom_btn: *mut GtkWidget,
    pub zoom_css_provider: *mut GtkCssProvider,
    pub tabs: TabManager,
    pub settings: EditorSettings,
    /// Code history of files, keyed by path, kept across restarts.
    pub saved_histories: std::collections::BTreeMap<String, serde_json::Value>,
    pub commands: CommandRegistry,
    pub keymap: KeyTrie,
    pub editor_syncing: bool,
    pub lsp_client: Option<LspClient>,
    pub lsp_doc_version: i32,
}

impl MainWindow {
    pub unsafe fn new(on_state_change: fn()) -> Self {
        let win = Win95Window::new(
            "main",
            "RetroProc - assembler and microprocessor emulator",
            960,
            660,
            true,
            Some(on_state_change),
        );

        // 1. Menu Bar
        let menubar = gtk_menu_bar_new();
        let recent_menu = Self::build_menus(menubar);
        gtk_box_pack_start(win.content_box, menubar, GFALSE, GFALSE, 0);

        // 2. Win95 Toolbar: what a program goes through, from file to debugging
        let tb = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 2);
        add_class(tb, "win95-toolbar");
        let mut tool_btns = Vec::new();
        let mut parts = Vec::new();
        let mut tool_groups = Vec::new();
        for group in TOOLBAR {
            let mut line = std::ptr::null_mut();
            if !std::ptr::eq(group, &TOOLBAR[0]) {
                line = gtk_separator_new(GTK_ORIENTATION_VERTICAL);
                gtk_box_pack_start(tb, line, GFALSE, GFALSE, 2);
            }
            tool_groups.push((line, group.iter().map(|b| b.0).collect()));
            for (key, lbl, icon, action, tip) in *group {
                let b = if matches!(action, Action::Examples) { gtk_menu_button_new() } else { gtk_button_new() };
                Self::set_icon_label(b, lbl, *icon);
                gtk_widget_set_tooltip_text(b, cstr(tip).as_ptr());
                gtk_box_pack_start(tb, b, GFALSE, GFALSE, 0);
                tool_btns.push((*icon, b));
                parts.push((*key, b));
                match action {
                    Action::Main(id) => connect_main_cmd(b, *id),
                    Action::Module(id) => crate::gui::ext::connect_command(b, id),
                    Action::Examples => {
                        let menu = Self::build_examples_menu();
                        gtk_widget_show_all(menu);
                        gtk_menu_button_set_popup(b, menu);
                    }
                }
            }
        }
        let tb = crate::gui::customize::with_right_click(tb);
        gtk_box_pack_start(win.content_box, tb, GFALSE, GFALSE, 0);

        // 2b. Editor Tab Bar
        let tab_bar_box = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 2);
        add_class(tab_bar_box, "win95-toolbar");
        gtk_box_pack_start(win.content_box, tab_bar_box, GFALSE, GFALSE, 0);

        // 3. Monospace Source Code Editor + Right-side Line Number Gutter
        let editor_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 0);
        add_class(editor_row, "win95-sunken");

        let sw_ed = gtk_scrolled_window_new(std::ptr::null_mut(), std::ptr::null_mut());
        gtk_scrolled_window_set_policy(sw_ed, GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
        let editor_tv = gtk_text_view_new();
        gtk_widget_set_name(editor_tv, cstr("retroproc-editor").as_ptr());
        gtk_text_view_set_monospace(editor_tv, GTRUE);
        gtk_text_view_set_editable(editor_tv, GTRUE);
        gtk_text_view_set_wrap_mode(editor_tv, GTK_WRAP_NONE);
        gtk_text_view_set_left_margin(editor_tv, 4);
        gtk_text_view_set_right_margin(editor_tv, 4);
        let editor_buf = gtk_text_view_get_buffer(editor_tv);
        init_syntax_tags(editor_buf);
        init_bracket_tags(editor_buf);
        set_text_view_text(editor_tv, DEFAULT_SOURCE);
        apply_syntax_highlighting(editor_buf);
        let vadj = gtk_scrolled_window_get_vadjustment(sw_ed);
        let sw_ln = gtk_scrolled_window_new(std::ptr::null_mut(), vadj);
        gtk_scrolled_window_set_policy(sw_ln, GTK_POLICY_NEVER, GTK_POLICY_EXTERNAL);
        let line_num_tv = gtk_text_view_new();
        gtk_widget_set_name(line_num_tv, cstr("retroproc-editor").as_ptr());
        add_class(line_num_tv, "win95-gutter");
        gtk_text_view_set_monospace(line_num_tv, GTRUE);
        gtk_text_view_set_editable(line_num_tv, GFALSE);
        gtk_text_view_set_cursor_visible(line_num_tv, GFALSE);
        gtk_widget_set_can_focus(line_num_tv, GFALSE);
        gtk_text_view_set_wrap_mode(line_num_tv, GTK_WRAP_NONE);
        gtk_text_view_set_justification(line_num_tv, GTK_JUSTIFY_RIGHT);
        gtk_text_view_set_left_margin(line_num_tv, LINE_NUM_PAD);
        gtk_text_view_set_right_margin(line_num_tv, LINE_NUM_PAD);
        init_gutter_tags(gtk_text_view_get_buffer(line_num_tv));
        update_line_numbers(line_num_tv, DEFAULT_SOURCE, &[]);
        gtk_container_add(sw_ln, line_num_tv);

        // Left: gutter (bytes, marks, line numbers, fold boxes), Right: source code editor
        let gutter_box = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 0);
        gtk_box_pack_start(editor_row, gutter_box, GFALSE, GFALSE, 0);
        add_class(gutter_box, "win95-gutter-wrap");
        gtk_box_pack_end(gutter_box, sw_ln, GFALSE, GFALSE, 0);
        gtk_container_add(sw_ed, editor_tv);
        gtk_box_pack_start(editor_row, sw_ed, GTRUE, GTRUE, 0);

        connect_signal(
            editor_buf,
            "changed",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkTextBuffer, gpointer), GCallback>(
                on_editor_buffer_changed,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            editor_buf,
            "begin-user-action",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkTextBuffer, gpointer), GCallback>(
                on_editor_begin_user_action,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            editor_buf,
            "paste-done",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkTextBuffer, *mut libc::c_void, gpointer),
                GCallback,
            >(on_editor_paste_done),
            std::ptr::null_mut(),
        );
        connect_signal(
            editor_buf,
            "mark-set",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkTextBuffer, *const GtkTextIter, *mut libc::c_void, gpointer),
                GCallback,
            >(on_editor_mark_set),
            std::ptr::null_mut(),
        );
        connect_signal(
            editor_tv,
            "key-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventKey, gpointer) -> gboolean,
                GCallback,
            >(on_editor_key_press),
            std::ptr::null_mut(),
        );
        gtk_widget_add_events(editor_tv, GDK_SCROLL_MASK);
        connect_signal(
            editor_tv,
            "scroll-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventScroll, gpointer) -> gboolean,
                GCallback,
            >(on_editor_scroll),
            std::ptr::null_mut(),
        );
        gtk_box_pack_start(win.content_box, editor_row, GTRUE, GTRUE, 2);

        let notice_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
        gtk_box_pack_start(win.content_box, notice_box, GFALSE, GFALSE, 0);

        // 4. Compiler Output Pane
        let sw_out = gtk_scrolled_window_new(std::ptr::null_mut(), std::ptr::null_mut());
        gtk_scrolled_window_set_policy(sw_out, GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
        add_class(sw_out, "win95-sunken");
        gtk_widget_set_size_request(sw_out, 400, 100);
        let output_tv = gtk_text_view_new();
        gtk_text_view_set_monospace(output_tv, GTRUE);
        gtk_text_view_set_editable(output_tv, GFALSE);
        let ready_msg = crate::i18n::tf(
            "RetroProc v{} Win95 IDE ready.\n",
            &[env!("CARGO_PKG_VERSION")],
        );
        set_text_view_text(output_tv, &ready_msg);
        gtk_container_add(sw_out, output_tv);
        gtk_box_pack_start(win.content_box, sw_out, GFALSE, GFALSE, 2);

        // 5. Status Bar
        let status_lbl = new_label("Ready | Pure Rust Native Win95 GUI (Zero WebKit)");
        add_class(status_lbl, "win95-status");
        gtk_label_set_xalign(status_lbl, 0.0);
        gtk_label_set_ellipsize(status_lbl, 3); // PANGO_ELLIPSIZE_END
        let status_row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 1);
        gtk_box_pack_start(status_row, status_lbl, GTRUE, GTRUE, 0);
        let btn_zout = new_button("A-");
        gtk_widget_set_tooltip_text(btn_zout, cstr("Zoom Out (Ctrl+-)").as_ptr());
        let zoom_btn = new_button("100%");
        gtk_widget_set_size_request(zoom_btn, 52, -1); // the same width for 90% and 100%
        gtk_widget_set_tooltip_text(zoom_btn, cstr("Reset Zoom (Ctrl+0)").as_ptr());
        let btn_zin = new_button("A+");
        gtk_widget_set_tooltip_text(btn_zin, cstr("Zoom In (Ctrl++)").as_ptr());
        for (b, id) in [(btn_zout, 73usize), (zoom_btn, 74), (btn_zin, 72)] {
            add_class(b, "win95-status-button");
            gtk_box_pack_start(status_row, b, GFALSE, GFALSE, 0);
            connect_main_cmd(b, id);
        }
        gtk_box_pack_start(win.content_box, status_row, GFALSE, GFALSE, 1);

        // 6. Win95 Open/Minimized Windows Taskbar Strip
        let taskbar_box = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 3);
        add_class(taskbar_box, "win95-taskbar");
        gtk_box_pack_start(win.content_box, taskbar_box, GFALSE, GFALSE, 1);
        parts.extend([
            ("main.toolbar", tb),
            ("main.tabs", tab_bar_box),
            ("main.output", sw_out),
            ("main.status", status_row),
            ("main.windows", taskbar_box),
        ]);

        // 7. Win95 "New - Choose Template" chooser window
        let new_tmpl_win = Win95Window::new(
            "new_template",
            "New - Choose Template",
            360,
            250,
            false,
            None,
        );
        let tmpl_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 5);
        gtk_container_set_border_width(tmpl_box, 10);
        let tmpl_hdr = new_label("Select a template for the new 8086 source file:");
        gtk_label_set_xalign(tmpl_hdr, 0.0);
        gtk_box_pack_start(tmpl_box, tmpl_hdr, GFALSE, GFALSE, 2);

        let templates = [
            ("COM template  (org 100h - simple .com)", 100usize),
            ("EXE template  (data/code segments - .exe)", 101),
            ("BIN template  (#make_bin# - raw binary)", 102),
            ("BOOT template (#make_boot# - org 7C00h)", 103),
            ("Empty workspace  (blank file)", 104),
        ];
        for (lbl, cmd_id) in templates {
            let b = new_button(lbl);
            gtk_box_pack_start(tmpl_box, b, GFALSE, GFALSE, 1);
            connect_signal(
                b,
                "clicked",
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                    on_new_template_pick,
                ),
                cmd_id as gpointer,
            );
        }
        let btn_cancel = new_button("Cancel");
        gtk_box_pack_start(tmpl_box, btn_cancel, GFALSE, GFALSE, 6);
        connect_signal(
            btn_cancel,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_new_template_pick,
            ),
            0 as gpointer,
        );
        gtk_box_pack_start(new_tmpl_win.content_box, tmpl_box, GTRUE, GTRUE, 0);

        // 8. Find / Replace / Go to Line dialog
        let find_win = Win95Window::new(
            "find_replace",
            "Find / Replace / Go to Line",
            400,
            210,
            false,
            Some(on_state_change),
        );
        let fg = gtk_grid_new();
        gtk_grid_set_row_spacing(fg, 5);
        gtk_grid_set_column_spacing(fg, 6);
        gtk_container_set_border_width(fg, 8);
        let find_entry = gtk_entry_new();
        gtk_widget_set_hexpand(find_entry, GTRUE);
        let replace_entry = gtk_entry_new();
        gtk_widget_set_hexpand(replace_entry, GTRUE);
        let find_case_cb = gtk_check_button_new_with_label(cstr("Match case").as_ptr());
        let find_regex_cb = gtk_check_button_new_with_label(cstr("Regex").as_ptr());
        let find_word_cb = gtk_check_button_new_with_label(cstr("Whole word").as_ptr());
        let find_sel_cb = gtk_check_button_new_with_label(cstr("In selection").as_ptr());
        let goto_entry = gtk_entry_new();
        gtk_entry_set_width_chars(goto_entry, 8);
        let btn_find_next = new_button("Find Next (F3)");
        let btn_find_prev = new_button("Find Previous");
        let btn_replace_all = new_button("Replace All...");
        let btn_goto = new_button("Go to Line");
        let find_status_lbl = new_label("Ready");
        add_class(find_status_lbl, "win95-status");
        gtk_label_set_xalign(find_status_lbl, 0.0);

        gtk_grid_attach(fg, new_label("Find:"), 0, 0, 1, 1);
        gtk_grid_attach(fg, find_entry, 1, 0, 2, 1);
        gtk_grid_attach(fg, btn_find_next, 3, 0, 1, 1);
        gtk_grid_attach(fg, new_label("Replace:"), 0, 1, 1, 1);
        gtk_grid_attach(fg, replace_entry, 1, 1, 2, 1);
        gtk_grid_attach(fg, btn_replace_all, 3, 1, 1, 1);
        let fopts = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
        gtk_box_pack_start(fopts, find_case_cb, GFALSE, GFALSE, 0);
        gtk_box_pack_start(fopts, find_regex_cb, GFALSE, GFALSE, 0);
        gtk_box_pack_start(fopts, find_word_cb, GFALSE, GFALSE, 0);
        gtk_box_pack_start(fopts, find_sel_cb, GFALSE, GFALSE, 0);
        gtk_grid_attach(fg, fopts, 0, 2, 3, 1);
        gtk_grid_attach(fg, btn_find_prev, 3, 2, 1, 1);
        gtk_grid_attach(fg, new_label("Line #:"), 0, 3, 1, 1);
        gtk_grid_attach(fg, goto_entry, 1, 3, 2, 1);
        gtk_grid_attach(fg, btn_goto, 3, 3, 1, 1);
        gtk_box_pack_start(find_win.content_box, fg, GTRUE, GTRUE, 2);
        gtk_box_pack_start(find_win.content_box, find_status_lbl, GFALSE, GFALSE, 2);

        crate::gui::nav_gtk::on_click(find_sel_cb, "toggled", on_find_in_selection, std::ptr::null_mut());
        crate::gui::nav_gtk::on_click(btn_find_prev, "clicked", on_find_previous_clicked, std::ptr::null_mut());
        crate::gui::nav_gtk::on_key(find_win.window, on_find_key, find_entry as gpointer);
        connect_signal(
            btn_find_next,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_find_next_clicked,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            find_entry,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_find_next_clicked,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_replace_all,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_replace_all_clicked,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            btn_goto,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_goto_line_clicked,
            ),
            std::ptr::null_mut(),
        );

        // 9. Command Palette / Symbol Outline Popup
        let palette_win = Win95Window::new(
            "command_palette",
            "Command Palette (Ctrl+Shift+P)",
            460,
            320,
            false,
            None,
        );
        let palette_entry = gtk_entry_new();
        gtk_entry_set_placeholder_text(palette_entry, cstr("Type command or symbol...").as_ptr());
        gtk_box_pack_start(palette_win.content_box, palette_entry, GFALSE, GFALSE, 4);
        let p_sw = gtk_scrolled_window_new(std::ptr::null_mut(), std::ptr::null_mut());
        gtk_scrolled_window_set_policy(p_sw, GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
        add_class(p_sw, "win95-sunken");
        let palette_list_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 2);
        gtk_container_add(p_sw, palette_list_box);
        gtk_box_pack_start(palette_win.content_box, p_sw, GTRUE, GTRUE, 2);
        connect_signal(
            palette_entry,
            "changed",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_palette_filter_changed,
            ),
            std::ptr::null_mut(),
        );
        connect_signal(
            palette_entry,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_palette_activate_first,
            ),
            std::ptr::null_mut(),
        );

        let zoom_css_provider = gtk_css_provider_new();
        let screen = gdk_screen_get_default();
        if !screen.is_null() {
            gtk_style_context_add_provider_for_screen(
                screen,
                zoom_css_provider as *mut libc::c_void,
                GTK_STYLE_PROVIDER_PRIORITY_USER,
            );
        }

        let lsp_client = LspClient::spawn_auto_with_locale(Some(crate::i18n::code(crate::i18n::lang()))).ok();
        let mut mw = Self {
            win,
            new_tmpl_win,
            find_win,
            find_entry,
            replace_entry,
            find_case_cb,
            find_regex_cb,
            find_word_cb,
            find_sel_cb,
            goto_entry,
            find_status_lbl,
            recent_menu,
            tool_btns,
            parts,
            tool_groups,
            tab_bar_box,
            editor_tv,
            line_num_tv,
            gutter_box,
            notice_box,
            output_tv,
            status_lbl,
            taskbar_box,
            palette_win,
            palette_entry,
            palette_list_box,
            palette_items: Vec::new(),
            editing_tab_idx: None,
            editing_tab_entry: std::ptr::null_mut(),
            last_tab_click: None,
            zoom_btn,
            zoom_css_provider,
            tabs: TabManager::with_initial("hello.asm", DEFAULT_SOURCE),
            settings: EditorSettings::default(),
            saved_histories: Default::default(),
            commands: CommandRegistry::default_ide_registry(),
            keymap: KeyTrie::default_ide_keymap(),
            editor_syncing: false,
            lsp_client,
            lsp_doc_version: 1,
        };
        if let Some(ref mut client) = mw.lsp_client {
            let _ = client.did_open("file:///hello.asm", DEFAULT_SOURCE);
        }
        crate::gui::ext::register(&mut mw.commands, &mut mw.keymap);
        mw.apply_zoom_css();
        mw.rebuild_tab_bar();
        mw.rebuild_recent_menu(&crate::platform::AppConfig::load().recent_files);
        mw
    }

    pub unsafe fn set_editor_source(&self, src: &str, syntax_highlighting: bool) {
        EDITOR_SYNCING_GUARD.with(|g| g.set(true));
        set_text_view_text(self.editor_tv, src);
        let buf = gtk_text_view_get_buffer(self.editor_tv);
        LAST_CURSOR_LINE.with(|c| c.set(current_cursor_line(buf)));
        if syntax_highlighting {
            apply_syntax_highlighting(buf);
        }
        update_line_numbers(self.line_num_tv, src, &[]);
        EDITOR_SYNCING_GUARD.with(|g| g.set(false));
    }

    /// The toolbar button with this icon number; the tutorial points at it.
    pub fn tool_button(&self, icon: usize) -> *mut GtkWidget {
        self.tool_btns.iter().find(|(i, _)| *i == icon).map_or(self.editor_tv, |(_, b)| *b)
    }

    unsafe fn set_icon_label(b: *mut GtkWidget, label: &str, icon_id: usize) {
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
            >(draw_toolbar_icon),
            icon_id as gpointer,
        );
        gtk_box_pack_start(hbox, da, GFALSE, GFALSE, 1);
        if !label.is_empty() {
            let lbl = new_label(label);
            gtk_widget_set_valign(lbl, 3);
            gtk_box_pack_start(hbox, lbl, GFALSE, GFALSE, 1);
        }
        gtk_container_add(b, hbox);
    }

    pub(crate) unsafe fn build_examples_menu() -> *mut GtkWidget {
        let ex_sub = gtk_menu_new();
        let disk_examples = crate::platform::discover_example_files();
        if disk_examples.is_empty() {
            for (idx, (name, _)) in EXAMPLES.iter().enumerate() {
                let it = new_menu_item(name);
                gtk_menu_shell_append(ex_sub, it);
                connect_signal(
                    it,
                    "activate",
                    std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                        on_load_example,
                    ),
                    idx as gpointer,
                );
            }
        } else {
            for (idx, (name, _)) in disk_examples.iter().enumerate() {
                let it = new_menu_item(name);
                gtk_menu_shell_append(ex_sub, it);
                connect_signal(
                    it,
                    "activate",
                    std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                        on_load_disk_example,
                    ),
                    idx as gpointer,
                );
            }
        }
        ex_sub
    }

    unsafe fn build_menus(menubar: *mut GtkWidget) -> *mut GtkWidget {
        // File menu
        let m_file = new_menu_item("File");
        let sub_file = gtk_menu_new();
        let f_items = [
            ("New COM (.com)", 100usize),
            ("New EXE (.exe)", 101),
            ("New BIN (.bin)", 102),
            ("New Boot Sector", 103),
            ("Open .asm... (Ctrl+O)", 1),
            ("Save (Ctrl+S)", 2),
            ("Save As...", 33),
            ("Export to HTML...", 30),
            ("Print...", 31),
            ("Set Output Directory...", 32),
        ];
        for (lbl, cmd) in f_items {
            let it = new_menu_item(lbl);
            gtk_menu_shell_append(sub_file, it);
            connect_signal(
                it,
                "activate",
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                    on_main_menu_cmd,
                ),
                cmd as gpointer,
            );
        }
        // Recent Files submenu
        let recent_root = new_menu_item("Recent Files");
        let recent_sub = gtk_menu_new();
        gtk_menu_item_set_submenu(recent_root, recent_sub);
        gtk_menu_shell_append(sub_file, recent_root);

        // Examples submenu (external discovered files + built-in fallback)
        let ex_root = new_menu_item("Examples");
        gtk_menu_item_set_submenu(ex_root, Self::build_examples_menu());
        gtk_menu_shell_append(sub_file, ex_root);

        crate::gui::ext::append_menu_items("File", sub_file, &mut Vec::new());
        let it_exit = new_menu_item("Exit");
        gtk_menu_shell_append(sub_file, it_exit);
        connect_signal(
            it_exit,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_main_menu_cmd,
            ),
            99 as gpointer,
        );

        gtk_menu_item_set_submenu(m_file, sub_file);
        gtk_menu_shell_append(menubar, m_file);

        // Edit / Run / Tools / Help menus
        // A path such as "Edit/Lines" puts the item into a submenu.
        let other = [
            (
                "Edit",
                vec![
                    ("Edit", "Undo (Ctrl+Z)", 60usize),
                    ("Edit", "Redo (Ctrl+Y)", 61),
                    ("Edit", "Find... (Ctrl+F)", 40),
                    ("Edit", "Find Next (F3)", 41),
                    ("Edit", "Replace... (Ctrl+H)", 40),
                    ("Edit/Lines", "Comment / Toggle (Ctrl+K)", 43),
                    ("Edit/Lines", "Uncomment Block (Ctrl+W)", 44),
                    ("Edit/Lines", "Duplicate Line (Ctrl+Shift+D)", 62),
                    ("Edit/Lines", "Delete Line (Ctrl+Shift+K)", 63),
                    ("Edit/Lines", "Join Lines (Ctrl+J)", 64),
                    ("Edit/Go", "Go to Line... (Ctrl+G)", 42),
                    ("Edit", "Rename Symbol (F2)", 65),
                    ("Edit", "Autocomplete (Ctrl+Space)", 66),
                ],
            ),
            (
                "View",
                vec![
                    ("View/Tabs", "New Tab (Ctrl+T)", 70usize),
                    ("View/Tabs", "Next Tab (Ctrl+Tab)", 71),
                    ("View/Zoom", "Zoom In (Ctrl++)", 72),
                    ("View/Zoom", "Zoom Out (Ctrl+-)", 73),
                    ("View/Zoom", "Reset Zoom (Ctrl+0)", 74),
                    ("View", "Toggle Word Wrap (Alt+Z)", 75),
                    ("View", "Command Palette (Ctrl+Shift+P)", 76),
                    ("View", "Symbol Outline (Ctrl+Shift+O)", 77),
                    ("View", "Code History (F4)", 78),
                ],
            ),
            (
                "Run",
                vec![
                    ("Run", "Compile Only", 3usize),
                    ("Run", "Compile & Emulate (F5)", 5),
                    ("Run", "Compile with FASM", 50),
                    ("Run", "Assemble All in Directory...", 51),
                    ("Run", "Open Emulator Window", 4),
                    ("Run", "Open Screen (80x25)", 20),
                ],
            ),
            (
                "Tools",
                vec![
                    ("Tools", "ASCII Table (CP437)", 8),
                    ("Tools", "Calculator", 6),
                    ("Tools", "Base Convertor", 7),
                    ("Tools", "Options", 9),
                ],
            ),
            (
                "Help",
                vec![
                    ("Help", "Documentation & 8086 Reference (F1)", 11),
                    ("Help", "About RetroProc", 10),
                ],
            ),
        ];
        for (title, items) in other {
            let root = new_menu_item(title);
            let sub = gtk_menu_new();
            if title == "View" {
                let lang_root = new_menu_item("Language / Dil");
                let lang_sub = gtk_menu_new();
                for (lbl, cmd) in [("English", 80usize), ("Türkçe", 81)] {
                    let it = new_menu_item(lbl);
                    gtk_menu_shell_append(lang_sub, it);
                    connect_signal(
                        it,
                        "activate",
                        std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                            on_main_menu_cmd,
                        ),
                        cmd as gpointer,
                    );
                }
                gtk_menu_item_set_submenu(lang_root, lang_sub);
                gtk_menu_shell_append(sub, lang_root);
            }
            let mut groups = Vec::new();
            for (path, lbl, cmd) in items {
                let it = new_menu_item(lbl);
                gtk_menu_shell_append(crate::gui::ext::submenu(&mut groups, sub, path), it);
                connect_signal(
                    it,
                    "activate",
                    std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                        on_main_menu_cmd,
                    ),
                    cmd as gpointer,
                );
            }
            crate::gui::ext::append_menu_items(title, sub, &mut groups);
            crate::gui::ext::append_submenus(&groups, sub);
            gtk_menu_item_set_submenu(root, sub);
            gtk_menu_shell_append(menubar, root);
        }
        recent_sub
    }

    pub unsafe fn rebuild_recent_menu(&self, recent: &[String]) {
        let children = gtk_container_get_children(self.recent_menu);
        let mut cur = children;
        while !cur.is_null() {
            let w = (*cur).data as *mut GtkWidget;
            gtk_container_remove(self.recent_menu, w);
            cur = (*cur).next;
        }
        if !children.is_null() {
            g_list_free(children);
        }
        if recent.is_empty() {
            let it = new_menu_item("(empty)");
            gtk_widget_set_sensitive(it, GFALSE);
            gtk_menu_shell_append(self.recent_menu, it);
        } else {
            for (idx, path) in recent.iter().enumerate() {
                let it = new_menu_item(path);
                gtk_menu_shell_append(self.recent_menu, it);
                connect_signal(
                    it,
                    "activate",
                    std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                        on_open_recent,
                    ),
                    idx as gpointer,
                );
            }
        }
        gtk_widget_show_all(self.recent_menu);
    }

    pub unsafe fn rebuild_taskbar(&self, windows: &[&Win95Window]) {
        let children = gtk_container_get_children(self.taskbar_box);
        let mut cur = children;
        while !cur.is_null() {
            let w = (*cur).data as *mut GtkWidget;
            gtk_container_remove(self.taskbar_box, w);
            cur = (*cur).next;
        }
        if !children.is_null() {
            g_list_free(children);
        }

        let lbl = new_label("Windows:");
        gtk_box_pack_start(self.taskbar_box, lbl, GFALSE, GFALSE, 2);

        for (idx, w) in windows.iter().enumerate() {
            if w.is_visible() || w.is_minimized() {
                let tag = if w.is_minimized() {
                    format!("[min] {}", w.id)
                } else {
                    w.id.clone()
                };
                let b = new_button(&tag);
                gtk_box_pack_start(self.taskbar_box, b, GFALSE, GFALSE, 1);
                connect_signal(
                    b,
                    "clicked",
                    std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                        on_taskbar_restore,
                    ),
                    idx as gpointer,
                );
            }
        }
        gtk_widget_show_all(self.taskbar_box);
    }

    /// Font, spacing and caret of the editor and its gutter, from the settings.
    pub unsafe fn apply_zoom_css(&self) {
        let st = &self.settings;
        let hide_caret = if st.cursor_style == retroproc_editor::CursorStyle::Bar { "" } else { " caret-color: transparent;" };
        let css = format!(
            "#retroproc-editor, #retroproc-editor text {{ font-size: {}px; font-family: {}; letter-spacing: {}px; }} \
             #retroproc-editor, #retroproc-editor text {{{} }}",
            st.effective_font_px(),
            retroproc_editor::settings::css_font_stack(&st.font_family),
            st.letter_spacing,
            hide_caret,
        );
        gtk_css_provider_load_from_data(
            self.zoom_css_provider,
            cstr(&css).as_ptr(),
            -1,
            std::ptr::null_mut(),
        );
        for tv in [self.editor_tv, self.line_num_tv] {
            crate::gui::edit_gtk::set_line_spacing(tv, st.line_spacing as i32);
        }
        // Room for three digits, so the text does not move at line 10 or 100.
        let digits = 3.0 * (st.effective_font_px() as f64 * 0.6 + st.letter_spacing as f64);
        gtk_widget_set_size_request(crate::gui::edit_gtk::gtk_widget_get_parent(self.line_num_tv), digits.ceil() as i32 + 2 * LINE_NUM_PAD, -1);
        gtk_button_set_label(
            self.zoom_btn,
            cstr(&format!("{}%", self.settings.zoom_percent)).as_ptr(),
        );
        crate::gui::edit_ext::apply_view(self);
    }

    pub unsafe fn active_doc_uri(&self) -> String {
        let tab = self.tabs.active();
        if let Some(ref p) = tab.path {
            format!("file://{}", p)
        } else {
            format!("file:///{}", tab.title)
        }
    }

    pub unsafe fn rebuild_tab_bar(&mut self) {
        self.editing_tab_entry = std::ptr::null_mut();
        let children = gtk_container_get_children(self.tab_bar_box);
        let mut cur = children;
        while !cur.is_null() {
            let w = (*cur).data as *mut GtkWidget;
            gtk_container_remove(self.tab_bar_box, w);
            cur = (*cur).next;
        }
        if !children.is_null() {
            g_list_free(children);
        }
        for (idx, tab) in self.tabs.tabs.iter().enumerate() {
            if self.editing_tab_idx == Some(idx) {
                let e = gtk_entry_new();
                gtk_entry_set_width_chars(e, (tab.title.len() as i32 + 2).clamp(10, 24));
                set_entry_text(e, &tab.title);
                gtk_box_pack_start(self.tab_bar_box, e, GFALSE, GFALSE, 1);
                self.editing_tab_entry = e;
                connect_signal(
                    e,
                    "activate",
                    std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                        on_tab_inline_rename_commit,
                    ),
                    std::ptr::null_mut(),
                );
                connect_signal(
                    e,
                    "key-press-event",
                    std::mem::transmute::<
                        unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventKey, gpointer) -> gboolean,
                        GCallback,
                    >(on_tab_inline_rename_key),
                    std::ptr::null_mut(),
                );
                connect_signal(
                    e,
                    "focus-out-event",
                    std::mem::transmute::<
                        unsafe extern "C" fn(*mut GtkWidget, *mut libc::c_void, gpointer) -> gboolean,
                        GCallback,
                    >(on_tab_inline_rename_focus_out),
                    std::ptr::null_mut(),
                );
                continue;
            }
            let mark = if tab.is_dirty() { "*" } else { "" };
            let prefix = if idx == self.tabs.active_idx { "▸ " } else { "" };
            let pin = if tab.pinned { "◆ " } else { "" };
            let b = new_button(&format!("{}{}{}{}", prefix, pin, tab.title, mark));
            gtk_box_pack_start(self.tab_bar_box, b, GFALSE, GFALSE, 1);
            connect_signal(
                b,
                "clicked",
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                    on_tab_switch_clicked,
                ),
                idx as gpointer,
            );
            connect_signal(
                b,
                "button-press-event",
                std::mem::transmute::<
                    unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventButton, gpointer) -> gboolean,
                    GCallback,
                >(on_tab_button_press),
                idx as gpointer,
            );
        }
        let add_btn = new_button("+");
        gtk_box_pack_start(self.tab_bar_box, add_btn, GFALSE, GFALSE, 2);
        connect_signal(
            add_btn,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_main_menu_cmd,
            ),
            0usize as gpointer,
        );
        if self.tabs.tabs.len() > 1 {
            let close_btn = new_button("×");
            gtk_box_pack_start(self.tab_bar_box, close_btn, GFALSE, GFALSE, 1);
            connect_signal(
                close_btn,
                "clicked",
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                    on_tab_close_clicked,
                ),
                std::ptr::null_mut(),
            );
        }
        gtk_widget_show_all(self.tab_bar_box);
        if !self.editing_tab_entry.is_null() {
            gtk_widget_grab_focus(self.editing_tab_entry);
            gtk_editable_select_region(self.editing_tab_entry as *mut libc::c_void, 0, -1);
        }
    }

    pub unsafe fn sync_tab_to_view(&mut self) {
        self.editor_syncing = true;
        let text = self.tabs.active().text();
        apply_text_view_diff(self.editor_tv, &text);
        let buf = gtk_text_view_get_buffer(self.editor_tv);
        let cur = self.tabs.active().selection.primary().head;
        let mut it = GtkTextIter::default();
        gtk_text_buffer_get_iter_at_offset(buf, &mut it, cur as libc::c_int);
        gtk_text_buffer_select_range(buf, &it, &it);
        LAST_CURSOR_LINE.with(|c| c.set(current_cursor_line(buf)));
        self.editor_syncing = false;
        self.rebuild_tab_bar();
    }

    pub unsafe fn update_editor_status(&self) {
        let buf = gtk_text_view_get_buffer(self.editor_tv);
        let src = get_text_view_text(self.editor_tv);
        let mark = gtk_text_buffer_get_insert(buf);
        let mut off = 0usize;
        if !mark.is_null() {
            let mut it = GtkTextIter::default();
            gtk_text_buffer_get_iter_at_mark(buf, &mut it, mark);
            off = gtk_text_iter_get_offset(&it).max(0) as usize;
        }
        let (ln, col) = ed_ops::line_col_from_char_offset(&src, off);
        let wrap_s = crate::i18n::t(if self.settings.word_wrap { "Wrap" } else { "NoWrap" });
        let lsp_s = crate::i18n::t(if self.lsp_client.is_some() { "LSP:Ready" } else { "LSP:Local" });
        set_label_text(
            self.status_lbl,
            &format!(
                "Ln {}, Col {}  |  {}  |  {}{}",
                ln,
                col,
                wrap_s,
                lsp_s,
                crate::gui::ext::status_parts(self)
            ),
        );
    }
}

unsafe extern "C" fn draw_toolbar_icon(
    widget: *mut GtkWidget,
    cr: *mut cairo_t,
    data: gpointer,
) -> gboolean {
    let w = gtk_widget_get_allocated_width(widget).max(14) as f64;
    let h = gtk_widget_get_allocated_height(widget).max(14) as f64;
    cairo_save(cr);
    cairo_translate(cr, ((w - 14.0) / 2.0).max(0.0), ((h - 14.0) / 2.0).max(0.0));

    let id = data as usize;
    cairo_set_line_width(cr, 1.0);
    match id {
        // 0: New (Win95 blank page with folded corner)
        0 => {
            cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
            cairo_move_to(cr, 2.5, 1.5);
            cairo_line_to(cr, 8.5, 1.5);
            cairo_line_to(cr, 11.5, 4.5);
            cairo_line_to(cr, 11.5, 12.5);
            cairo_line_to(cr, 2.5, 12.5);
            cairo_line_to(cr, 2.5, 1.5);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.78, 0.78, 0.82);
            cairo_move_to(cr, 8.5, 1.5);
            cairo_line_to(cr, 8.5, 4.5);
            cairo_line_to(cr, 11.5, 4.5);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.2, 0.2, 0.25);
            cairo_move_to(cr, 2.5, 1.5);
            cairo_line_to(cr, 8.5, 1.5);
            cairo_line_to(cr, 11.5, 4.5);
            cairo_line_to(cr, 11.5, 12.5);
            cairo_line_to(cr, 2.5, 12.5);
            cairo_line_to(cr, 2.5, 1.5);
            cairo_stroke(cr);
        }
        // 1: Open (Win95 golden folder)
        1 => {
            cairo_set_source_rgb(cr, 0.86, 0.68, 0.18);
            cairo_rectangle(cr, 1.5, 2.5, 4.8, 2.2);
            cairo_rectangle(cr, 1.5, 4.2, 11.0, 7.8);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.98, 0.84, 0.35);
            cairo_rectangle(cr, 2.5, 5.5, 9.0, 5.5);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.45, 0.34, 0.08);
            cairo_rectangle(cr, 1.5, 4.2, 11.0, 7.8);
            cairo_stroke(cr);
        }
        // 2: Save (Win95 3.5" navy floppy disk)
        2 => {
            cairo_set_source_rgb(cr, 0.08, 0.22, 0.62);
            cairo_rectangle(cr, 1.5, 1.5, 11.0, 11.0);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.78, 0.8, 0.84);
            cairo_rectangle(cr, 3.8, 1.8, 6.2, 4.0);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.08, 0.22, 0.62);
            cairo_rectangle(cr, 7.6, 2.4, 1.4, 2.6);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
            cairo_rectangle(cr, 3.2, 7.2, 7.6, 4.6);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.1, 0.1, 0.15);
            cairo_rectangle(cr, 1.5, 1.5, 11.0, 11.0);
            cairo_stroke(cr);
        }
        // 3: Compile (green build gear)
        3 => {
            cairo_set_source_rgb(cr, 0.12, 0.56, 0.18);
            cairo_arc(cr, 7.0, 7.0, 4.2, 0.0, 6.2832);
            cairo_fill(cr);
            for (tx, ty) in [
                (6.0, 1.2), (6.0, 10.8), (1.2, 6.0), (10.8, 6.0),
                (2.4, 2.4), (9.6, 2.4), (2.4, 9.6), (9.6, 9.6),
            ] {
                cairo_rectangle(cr, tx, ty, 2.0, 2.0);
            }
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.88, 0.88, 0.88);
            cairo_arc(cr, 7.0, 7.0, 2.0, 0.0, 6.2832);
            cairo_fill(cr);
        }
        // 4 | 5: Emulate (8086 CPU chip + green run arrow)
        4 | 5 => {
            cairo_set_source_rgb(cr, 0.18, 0.22, 0.35);
            cairo_rectangle(cr, 2.5, 2.5, 9.0, 9.0);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.45, 0.45, 0.5);
            for p in [3.8, 6.4, 9.0] {
                cairo_rectangle(cr, 0.8, p, 1.7, 1.1);
                cairo_rectangle(cr, 11.5, p, 1.7, 1.1);
            }
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.25, 0.85, 0.35);
            cairo_move_to(cr, 5.2, 4.3);
            cairo_line_to(cr, 9.8, 7.0);
            cairo_line_to(cr, 5.2, 9.7);
            cairo_fill(cr);
        }
        // 60 | 61: Undo / Redo (curved navy arrow, mirrored for Redo)
        60 | 61 => {
            if id == 61 {
                cairo_translate(cr, 14.0, 0.0);
                cairo_scale(cr, -1.0, 1.0);
            }
            cairo_set_source_rgb(cr, 0.0, 0.0, 0.5);
            cairo_set_line_width(cr, 2.0);
            cairo_arc(cr, 7.5, 8.5, 4.0, -2.6, 1.2);
            cairo_stroke(cr);
            cairo_move_to(cr, 0.8, 7.6);
            cairo_line_to(cr, 1.6, 2.2);
            cairo_line_to(cr, 6.6, 5.6);
            cairo_fill(cr);
        }
        // 84: Breakpoint (the red mark of the gutter)
        84 => {
            cairo_set_source_rgb(cr, 0.8, 0.08, 0.08);
            cairo_arc(cr, 7.0, 7.0, 4.6, 0.0, 6.2832);
            cairo_fill(cr);
        }
        // 85: Problems (yellow warning triangle)
        85 => {
            cairo_set_source_rgb(cr, 1.0, 0.85, 0.1);
            cairo_move_to(cr, 7.0, 1.5);
            cairo_line_to(cr, 13.0, 12.5);
            cairo_line_to(cr, 1.0, 12.5);
            cairo_line_to(cr, 7.0, 1.5);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.1, 0.1, 0.1);
            cairo_rectangle(cr, 6.2, 5.0, 1.6, 4.0);
            cairo_rectangle(cr, 6.2, 10.0, 1.6, 1.5);
            cairo_fill(cr);
        }
        // 78: History (clock)
        78 => {
            cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
            cairo_arc(cr, 7.0, 7.0, 5.2, 0.0, 6.2832);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.0, 0.0, 0.5);
            cairo_set_line_width(cr, 1.4);
            cairo_arc(cr, 7.0, 7.0, 5.2, 0.0, 6.2832);
            cairo_stroke(cr);
            cairo_move_to(cr, 7.0, 3.8);
            cairo_line_to(cr, 7.0, 7.2);
            cairo_line_to(cr, 9.6, 8.6);
            cairo_stroke(cr);
        }
        // 86: Examples (page with lines of code)
        86 => {
            cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
            cairo_rectangle(cr, 2.5, 1.5, 9.0, 11.0);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 0.2, 0.2, 0.25);
            cairo_rectangle(cr, 2.5, 1.5, 9.0, 11.0);
            cairo_stroke(cr);
            cairo_set_source_rgb(cr, 0.0, 0.0, 0.7);
            for (y, w) in [(3.5, 4.0), (5.7, 6.0), (7.9, 5.0), (10.1, 3.0)] {
                cairo_rectangle(cr, 4.0, y, w, 1.0);
            }
            cairo_fill(cr);
        }
        // 11: Help (blue book)
        11 => {
            cairo_set_source_rgb(cr, 0.1, 0.25, 0.7);
            cairo_rectangle(cr, 2.0, 1.5, 10.0, 11.0);
            cairo_fill(cr);
            cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
            cairo_rectangle(cr, 3.2, 10.4, 8.8, 1.2);
            cairo_rectangle(cr, 5.0, 3.5, 5.0, 1.2);
            cairo_rectangle(cr, 5.0, 5.7, 5.0, 1.2);
            cairo_fill(cr);
        }
        _ => {
            cairo_set_source_rgb(cr, 0.35, 0.35, 0.45);
            cairo_rectangle(cr, 2.5, 2.5, 9.0, 9.0);
            cairo_fill(cr);
        }
    }
    cairo_restore(cr);
    GFALSE
}

unsafe extern "C" fn on_main_toolbar(_w: *mut GtkWidget, data: gpointer) {
    handle_main_cmd(data as usize);
}

unsafe extern "C" fn on_main_menu_cmd(_w: *mut GtkWidget, data: gpointer) {
    handle_main_cmd(data as usize);
}

/// Reads a source file: UTF-8 (with or without BOM), else Windows-1254; line ends become `\n`.
pub(crate) fn read_asm_file_meta(path: &str) -> Result<(String, retroproc_editor::FileMeta), String> {
    retroproc_editor::FileMeta::read(std::path::Path::new(path))
}

pub(crate) fn read_asm_file(path: &str) -> Result<String, String> {
    read_asm_file_meta(path).map(|(text, _)| text)
}

pub(crate) unsafe fn lsp_notify_open(app: &mut crate::gui::NativeGuiApp) {
    crate::gui::nav_lsp::sync(app);
}

pub(crate) unsafe fn lsp_notify_change(app: &mut crate::gui::NativeGuiApp) {
    crate::gui::nav_lsp::sync(app);
}

pub(crate) unsafe fn load_active_tab_into_view(app: &mut crate::gui::NativeGuiApp) {
    app.main_win.sync_tab_to_view();
    app.history_win.refresh(&app.main_win.tabs);
    run_live_editor_check_app(app);
    crate::gui::ext::tab_shown(app);
    app.main_win.update_editor_status();
}

unsafe fn open_file_in_tab(
    app: &mut crate::gui::NativeGuiApp,
    path: &str,
    content: &str,
    meta: retroproc_editor::FileMeta,
) {
    let title = std::path::Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path);
    let id = app.main_win.tabs.open_or_focus(path, title, content);
    // A tab with unsaved changes keeps its old `file`, so saving it asks before overwriting.
    if let Some(tab) = app.main_win.tabs.tabs.iter_mut().find(|t| t.id == id && !t.is_dirty()) {
        if tab.text() != content {
            // The file changed on disk since this tab read it.
            tab.apply_text_replace(content, 0, false);
            tab.mark_saved(None, None);
        }
        tab.file = meta;
    }
    if let Some(tab) = app.main_win.tabs.tabs.iter_mut().find(|t| t.id == id && t.recording.events.is_empty()) {
        if let Some(rec) = app
            .main_win
            .saved_histories
            .get(path)
            .and_then(|v| retroproc_editor::session::matching_recording(v, content))
        {
            tab.recording = rec;
        }
    }
    load_active_tab_into_view(app);
    lsp_notify_open(app);
}

/// Opens a file for the navigation features, or goes to its tab.
pub(crate) unsafe fn nav_open_file(app: &mut crate::gui::NativeGuiApp, path: &str) -> Result<(), String> {
    let (content, meta) = read_asm_file_meta(path)?;
    open_file_in_tab(app, path, &content, meta);
    Ok(())
}

unsafe extern "C" fn on_load_example(_w: *mut GtkWidget, data: gpointer) {
    let idx = data as usize;
    if let Some((_, src)) = EXAMPLES.get(idx) {
        with_app_mut(|app| {
            app.current_file = None;
            app.main_win
                .tabs
                .new_tab(&format!("example{}.asm", idx + 1), None, src);
            load_active_tab_into_view(app);
            lsp_notify_open(app);
            set_label_text(app.main_win.status_lbl, &format!("Loaded example #{}", idx + 1));
        });
    }
}

unsafe extern "C" fn on_load_disk_example(_w: *mut GtkWidget, data: gpointer) {
    let idx = data as usize;
    let files = crate::platform::discover_example_files();
    if let Some((name, path)) = files.get(idx) {
        let path_str = path.to_string_lossy().into_owned();
        match read_asm_file_meta(&path_str) {
            Ok((content, meta)) => {
                with_app_mut(|app| {
                    app.current_file = Some(path_str.clone());
                    open_file_in_tab(app, &path_str, &content, meta);
                    set_label_text(app.main_win.status_lbl, &format!("Loaded example: {}", name));
                });
            }
            Err(e) => {
                let mut parent = std::ptr::null_mut();
                with_app(|app| parent = app.main_win.win.window);
                show_error_dialog(parent, "Load Example Error", &e);
            }
        }
    }
}

pub(crate) unsafe extern "C" fn on_open_recent(_w: *mut GtkWidget, data: gpointer) {
    let idx = data as usize;
    let mut target: Option<(String, *mut GtkWindow)> = None;
    with_app(|app| {
        if let Some(path) = app.config.recent_files.get(idx).cloned() {
            target = Some((path, app.main_win.win.window));
        }
    });
    if let Some((path, parent)) = target {
        match read_asm_file_meta(&path) {
            Ok((content, meta)) => {
                with_app_mut(|app| {
                    app.current_file = Some(path.clone());
                    app.config.push_recent(&path);
                    let _ = app.config.save();
                    app.main_win.rebuild_recent_menu(&app.config.recent_files);
                    open_file_in_tab(app, &path, &content, meta);
                    set_label_text(app.main_win.status_lbl, &format!("Opened: {}", path));
                });
            }
            Err(e) => show_error_dialog(parent, "Open Recent Error", &e),
        }
    }
}

unsafe extern "C" fn on_taskbar_restore(_w: *mut GtkWidget, data: gpointer) {
    let idx = data as usize;
    with_app_mut(|app| {
        app.present_window_by_index(idx);
    });
}

unsafe extern "C" fn on_new_template_pick(_w: *mut GtkWidget, data: gpointer) {
    let cmd = data as usize;
    with_app_mut(|app| {
        app.main_win.new_tmpl_win.hide();
    });
    if cmd != 0 {
        handle_main_cmd(cmd);
    }
}

/// Saves tab `idx`: straight to its file, or through Save As when it has none or `save_as` is set.
/// Returns false when the user cancelled or the write failed.
pub(crate) unsafe fn save_tab(idx: usize, save_as: bool) -> bool {
    let mut info: Option<(*mut GtkWindow, Option<String>, String, String, retroproc_editor::FileMeta)> = None;
    with_app(|app| {
        if let Some(tab) = app.main_win.tabs.tabs.get(idx) {
            info = Some((app.main_win.win.window, tab.path.clone(), tab.title.clone(), tab.text(), tab.file.clone()));
        }
    });
    let Some((parent, path, title, src, mut meta)) = info else {
        return false;
    };
    let reuse_path = path.clone().filter(|_| !save_as);
    let path = match reuse_path.clone() {
        Some(p) => p,
        None => {
            let dlg = gtk_file_chooser_dialog_new(
                cstr_t("Save Assembly File").as_ptr(),
                parent,
                GTK_FILE_CHOOSER_ACTION_SAVE,
                cstr_t("Cancel").as_ptr(),
                GTK_RESPONSE_CANCEL,
                cstr_t("Save").as_ptr(),
                GTK_RESPONSE_ACCEPT,
                std::ptr::null::<libc::c_char>(),
            );
            crate::gui::projects::chooser_start_in_projects(dlg);
            gtk_file_chooser_set_current_name(dlg, cstr(&title).as_ptr());
            gtk_file_chooser_set_do_overwrite_confirmation(dlg, GTRUE);
            let mut chosen: Option<String> = None;
            if gtk_dialog_run(dlg) == GTK_RESPONSE_ACCEPT {
                let p = gtk_file_chooser_get_filename(dlg);
                if !p.is_null() {
                    chosen = Some(std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned());
                    g_free(p as gpointer);
                }
            }
            gtk_widget_destroy(dlg);
            match chosen {
                Some(p) => p,
                None => return false,
            }
        }
    };
    use retroproc_editor::encoding::{Encoding, ExternalChange};
    // Never overwrite what another program wrote since this tab read or saved the file.
    if reuse_path.as_deref() == Some(path.as_str())
        && meta.external_change(std::path::Path::new(&path)) == ExternalChange::Modified
    {
        crate::gui::disk_watch::mark_asked(&path);
        match ask_dialog(
            parent,
            "RetroProc",
            &format!("{title} was changed by another program since it was opened or saved."),
            &[("Overwrite", 1), ("Save As...", 2), ("Cancel", GTK_RESPONSE_CANCEL)],
        ) {
            1 => {}
            2 => return save_tab(idx, true),
            _ => return false,
        }
    }
    let lost = meta.unrepresentable(&src);
    if !lost.is_empty() {
        let list: Vec<String> = lost.iter().take(12).map(|c| c.to_string()).collect();
        match ask_dialog(
            parent,
            "RetroProc",
            &format!("{} cannot store these characters: {}", meta.encoding.label(), list.join(" ")),
            &[("Save as UTF-8", 1), ("Replace with ?", 2), ("Cancel", GTK_RESPONSE_CANCEL)],
        ) {
            1 => meta.convert(Encoding::Utf8, meta.eol),
            2 => {}
            _ => return false,
        }
    }
    let bytes = meta.to_bytes(&src);
    let mut backup = false;
    with_app(|app| backup = crate::gui::ext::enabled(app, "backup_on_save"));
    if backup {
        let dir = crate::platform::config_dir().join("backups");
        let _ = retroproc_editor::encoding::backup_file(std::path::Path::new(&path), &dir, 5);
    }
    if let Err(e) = retroproc_editor::session::write_atomic(path.as_ref(), &bytes) {
        show_error_dialog(parent, "Save File Error", &e.to_string());
        return false;
    }
    meta.note_saved(std::path::Path::new(&path), bytes, &src);
    with_app_mut(|app| {
        if idx == app.main_win.tabs.active_idx {
            app.current_file = Some(path.clone());
        }
        app.config.push_recent(&path);
        let _ = app.config.save();
        app.main_win.rebuild_recent_menu(&app.config.recent_files);
        let title = std::path::Path::new(&path)
            .file_name()
            .and_then(|s| s.to_str())
            .map(String::from);
        if let Some(tab) = app.main_win.tabs.tabs.get_mut(idx) {
            tab.mark_saved(Some(path.clone()), title);
            tab.file = meta;
        }
        app.main_win.rebuild_tab_bar();
        if idx == app.main_win.tabs.active_idx {
            lsp_notify_open(app);
        }
        set_label_text(app.main_win.status_lbl, &format!("Saved: {}", path));
    });
    true
}

unsafe fn handle_main_cmd(cmd: usize) {
    if cmd == 1 {
        let mut parent = std::ptr::null_mut();
        with_app(|app| parent = app.main_win.win.window);
        let dlg = gtk_file_chooser_dialog_new(
            cstr_t("Open Assembly File").as_ptr(),
            parent,
            GTK_FILE_CHOOSER_ACTION_OPEN,
            cstr_t("Cancel").as_ptr(),
            GTK_RESPONSE_CANCEL,
            cstr_t("Open").as_ptr(),
            GTK_RESPONSE_ACCEPT,
            std::ptr::null::<libc::c_char>(),
        );
        crate::gui::projects::chooser_start_in_projects(dlg);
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
            match read_asm_file_meta(&path) {
                Ok((content, meta)) => with_app_mut(|app| {
                    app.current_file = Some(path.clone());
                    app.config.push_recent(&path);
                    let _ = app.config.save();
                    app.main_win.rebuild_recent_menu(&app.config.recent_files);
                    open_file_in_tab(app, &path, &content, meta);
                    set_label_text(app.main_win.status_lbl, &format!("Opened: {}", path));
                }),
                Err(e) => show_error_dialog(parent, "Open File Error", &e),
            }
        }
        return;
    }
    if cmd == 2 || cmd == 33 {
        let mut idx = 0;
        with_app(|app| idx = app.main_win.tabs.active_idx);
        save_tab(idx, cmd == 33);
        return;
    }
    if cmd == 99 {
        crate::gui::session::request_quit();
        return;
    }
    with_app_mut(|app| match cmd {
        0 => app.main_win.new_tmpl_win.present(),
        100..=104 => {
            let (tmpl, msg) = match cmd {
                100 => ("org 100h\n\nmov ax, 1\nret\n", "New: COM template (org 100h)"),
                101 => (
                    "data segment\n    msg db 'Hello EXE!$'\nends\n\ncode segment\nstart:\n    mov ax, data\n    mov ds, ax\n\n    mov ah, 4Ch\n    int 21h\nends\nend start\n",
                    "New: EXE template",
                ),
                102 => ("#make_bin#\norg 0\n\nmov ax, 1234h\nhlt\n", "New: BIN template"),
                103 => (
                    "#make_boot#\norg 7C00h\n\nmov ax, 0E41h\nint 10h\nhlt\n",
                    "New: BOOT template (org 7C00h)",
                ),
                _ => ("", "New: Empty workspace"),
            };
            let n = app.main_win.tabs.tabs.len() + 1;
            let title = format!("untitled{}.asm", n);
            app.current_file = None;
            app.main_win.tabs.new_tab(&title, None, tmpl);
            load_active_tab_into_view(app);
            lsp_notify_open(app);
            set_label_text(app.main_win.status_lbl, msg);
        }
        30 => {
            let dlg = gtk_file_chooser_dialog_new(
                cstr_t("Export Syntax-Highlighted HTML").as_ptr(),
                app.main_win.win.window,
                GTK_FILE_CHOOSER_ACTION_SAVE,
                cstr_t("Cancel").as_ptr(),
                GTK_RESPONSE_CANCEL,
                cstr_t("Export").as_ptr(),
                GTK_RESPONSE_ACCEPT,
                std::ptr::null::<libc::c_char>(),
            );
            if gtk_dialog_run(dlg) == GTK_RESPONSE_ACCEPT {
                let p = gtk_file_chooser_get_filename(dlg);
                if !p.is_null() {
                    let mut path = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
                    g_free(p as gpointer);
                    if !path.ends_with(".html") && !path.ends_with(".htm") {
                        path.push_str(".html");
                    }
                    let src = get_text_view_text(app.main_win.editor_tv);
                    let title = app.current_file.as_deref().unwrap_or("emu8086_source.asm");
                    let html = crate::gui::editor_ops::export_source_to_html(&src, title);
                    match std::fs::write(&path, html) {
                        Ok(()) => set_label_text(
                            app.main_win.status_lbl,
                            &format!("Exported HTML: {}", path),
                        ),
                        Err(e) => show_error_dialog(
                            app.main_win.win.window,
                            "HTML Export Error",
                            &e.to_string(),
                        ),
                    }
                }
            }
            gtk_widget_destroy(dlg);
        }
        31 => run_print_source(app.main_win.win.window, app.main_win.editor_tv),
        32 => {
            let dlg = gtk_file_chooser_dialog_new(
                cstr_t("Select Output Directory").as_ptr(),
                app.main_win.win.window,
                GTK_FILE_CHOOSER_ACTION_SELECT_FOLDER,
                cstr_t("Cancel").as_ptr(),
                GTK_RESPONSE_CANCEL,
                cstr_t("Select").as_ptr(),
                GTK_RESPONSE_ACCEPT,
                std::ptr::null::<libc::c_char>(),
            );
            if gtk_dialog_run(dlg) == GTK_RESPONSE_ACCEPT {
                let p = gtk_file_chooser_get_filename(dlg);
                if !p.is_null() {
                    let path = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
                    g_free(p as gpointer);
                    app.config.output_dir = path.clone();
                    let _ = app.config.save();
                    set_entry_text(app.tools.opt_output_entry, &path);
                    set_label_text(
                        app.main_win.status_lbl,
                        &format!("Output Dir set: {}", path),
                    );
                }
            }
            gtk_widget_destroy(dlg);
        }
        40 => {
            app.main_win.find_win.present();
            gtk_widget_grab_focus(app.main_win.find_entry);
        }
        41 => perform_find_next(app),
        42 => {
            app.main_win.find_win.present();
            gtk_widget_grab_focus(app.main_win.goto_entry);
        }
        43 => apply_comment_block(app, true),
        44 => apply_comment_block(app, false),
        60 => { let _ = execute_editor_command(app, "edit.undo"); }
        61 => { let _ = execute_editor_command(app, "edit.redo"); }
        62 => { let _ = execute_editor_command(app, "edit.duplicateLine"); }
        63 => { let _ = execute_editor_command(app, "edit.deleteLine"); }
        64 => { let _ = execute_editor_command(app, "edit.joinLines"); }
        65 => { let _ = execute_editor_command(app, "lsp.rename"); }
        66 => { let _ = execute_editor_command(app, "lsp.completion"); }
        70 => { let _ = execute_editor_command(app, "tab.new"); }
        71 => { let _ = execute_editor_command(app, "tab.next"); }
        72 => { let _ = execute_editor_command(app, "view.zoomIn"); }
        73 => { let _ = execute_editor_command(app, "view.zoomOut"); }
        74 => { let _ = execute_editor_command(app, "view.zoomReset"); }
        75 => { let _ = execute_editor_command(app, "view.toggleWrap"); }
        76 => { let _ = execute_editor_command(app, "view.commandPalette"); }
        77 => { let _ = execute_editor_command(app, "view.outline"); }
        78 => { let _ = execute_editor_command(app, "view.codeHistory"); }
        80 | 81 => crate::gui::tool_windows::set_language_choice(app, if cmd == 81 { "tr" } else { "en" }),
        50 => app.compile_with_fasm(true),
        51 => {
            let dlg = gtk_file_chooser_dialog_new(
                cstr_t("Assemble All .asm Files in Directory").as_ptr(),
                app.main_win.win.window,
                GTK_FILE_CHOOSER_ACTION_SELECT_FOLDER,
                cstr_t("Cancel").as_ptr(),
                GTK_RESPONSE_CANCEL,
                cstr_t("Assemble All").as_ptr(),
                GTK_RESPONSE_ACCEPT,
                std::ptr::null::<libc::c_char>(),
            );
            if gtk_dialog_run(dlg) == GTK_RESPONSE_ACCEPT {
                let p = gtk_file_chooser_get_filename(dlg);
                if !p.is_null() {
                    let dir = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
                    g_free(p as gpointer);
                    match crate::gui::editor_ops::batch_assemble_dir(std::path::Path::new(&dir)) {
                        Ok(report) => {
                            let ok_cnt = report.iter().filter(|r| r.1).count();
                            let mut txt = format!(
                                "Batch Assemble [{}]: {}/{} OK\n",
                                dir,
                                ok_cnt,
                                report.len()
                            );
                            for (name, ok, bytes, detail) in &report {
                                txt.push_str(&format!(
                                    "  [{}] {:<28} {:>6} B  {}\n",
                                    if *ok { "OK" } else { "ERR" },
                                    name,
                                    bytes,
                                    detail
                                ));
                            }
                            set_output_text(app.main_win.output_tv, &txt);
                            set_label_text(
                                app.main_win.status_lbl,
                                &format!("Batch: {}/{} compiled", ok_cnt, report.len()),
                            );
                        }
                        Err(e) => show_error_dialog(app.main_win.win.window, "Batch Error", &e),
                    }
                }
            }
            gtk_widget_destroy(dlg);
        }
        3 => {
            app.compile_current(false);
        }
        4 => {
            app.emu_win.win.present();
            app.refresh_all();
        }
        5 => {
            app.compile_current(true);
        }
        6 => app.tools.evaluator.present(),
        7 => app.tools.convertor.present(),
        8 => app.tools.ascii_win.present(),
        9 => {
            crate::gui::edit_options::load(app);
            app.tools.options_win.present();
        }
        10 => app.tools.about_win.present(),
        11 => app.help_win.win.present(),
        20 => app.screen_win.win.present(),
        _ => {}
    });
}

const REGISTERS_8086: &[&str] = &[
    "AX", "BX", "CX", "DX", "AL", "AH", "BL", "BH", "CL", "CH", "DL", "DH",
    "SI", "DI", "BP", "SP", "IP", "CS", "DS", "ES", "SS", "FLAGS",
];

const INSTRUCTIONS_8086: &[&str] = &[
    "MOV", "XCHG", "PUSH", "POP", "PUSHF", "POPF", "PUSHA", "POPA", "LEA", "LDS", "LES",
    "IN", "OUT", "XLAT", "LAHF", "SAHF",
    "ADD", "ADC", "SUB", "SBB", "INC", "DEC", "NEG", "CMP", "MUL", "IMUL", "DIV", "IDIV",
    "CBW", "CWD", "DAA", "DAS", "AAA", "AAS", "AAM", "AAD",
    "AND", "OR", "XOR", "NOT", "TEST", "SHL", "SAL", "SHR", "SAR", "ROL", "ROR", "RCL", "RCR",
    "JMP", "CALL", "RET", "RETF", "IRET", "INT", "INTO", "HLT", "NOP", "WAIT", "LOCK",
    "JE", "JZ", "JNE", "JNZ", "JL", "JNGE", "JLE", "JNG", "JG", "JNLE", "JGE", "JNL",
    "JB", "JNAE", "JC", "JBE", "JNA", "JA", "JNBE", "JAE", "JNB", "JNC",
    "JS", "JNS", "JO", "JNO", "JP", "JPE", "JNP", "JPO", "JCXZ",
    "LOOP", "LOOPE", "LOOPZ", "LOOPNE", "LOOPNZ",
    "REP", "REPE", "REPZ", "REPNE", "REPNZ",
    "MOVSB", "MOVSW", "CMPSB", "CMPSW", "SCASB", "SCASW", "LODSB", "LODSW", "STOSB", "STOSW",
    "CLC", "STC", "CMC", "CLD", "STD", "CLI", "STI",
    "ORG", "DB", "DW", "DD", "DUP", "EQU", "PROC", "ENDP", "MACRO", "ENDM",
    "SEGMENT", "ENDS", "END", "OFFSET", "BYTE", "WORD", "PTR", "NAME", "INCLUDE",
];

/// Every word the editor highlights: instructions, directives and registers.
pub(crate) fn highlighted_words() -> impl Iterator<Item = &'static str> {
    INSTRUCTIONS_8086.iter().chain(REGISTERS_8086).copied()
}

pub fn tokenize_8086_for_highlight(src: &str) -> Vec<(usize, usize, &'static str)> {
    let chars: Vec<char> = src.chars().collect();
    let n = chars.len();
    let mut out = Vec::new();
    let mut i = 0;

    while i < n {
        let ch = chars[i];

        // Comment: ';' to end of line
        if ch == ';' {
            let start = i;
            while i < n && chars[i] != '\n' {
                i += 1;
            }
            out.push((start, i, "comment"));
            continue;
        }

        // String literal: '...' or "..."
        if ch == '\'' || ch == '"' {
            let quote = ch;
            let start = i;
            i += 1;
            while i < n && chars[i] != quote && chars[i] != '\n' {
                i += 1;
            }
            if i < n && chars[i] == quote {
                i += 1;
            }
            out.push((start, i, "str"));
            continue;
        }

        // Number / hex literal
        if ch.is_ascii_digit() {
            let start = i;
            while i < n && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push((start, i, "num"));
            continue;
        }

        // Identifier: instruction, directive, or register
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = i;
            while i < n && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().map(|c| c.to_ascii_uppercase()).collect();
            if REGISTERS_8086.contains(&word.as_str()) {
                out.push((start, i, "reg"));
            } else if INSTRUCTIONS_8086.contains(&word.as_str()) {
                out.push((start, i, "inst"));
            }
            continue;
        }

        i += 1;
    }

    out
}

unsafe fn init_syntax_tags(buf: *mut GtkTextBuffer) {
    let fg = cstr("foreground");
    for (name, color) in [
        ("inst", "#0000CC"),
        ("reg", "#880000"),
        ("num", "#007755"),
        ("str", "#AA5500"),
        ("comment", "#666666"),
    ] {
        let cname = cstr(name);
        let ccol = cstr(color);
        gtk_text_buffer_create_tag(
            buf,
            cname.as_ptr(),
            fg.as_ptr(),
            ccol.as_ptr(),
            std::ptr::null::<libc::c_char>(),
        );
    }
    for (name, color) in crate::gui::nav_actions::COLOUR_TAGS {
        gtk_text_buffer_create_tag(
            buf,
            cstr(name).as_ptr(),
            fg.as_ptr(),
            cstr(color).as_ptr(),
            std::ptr::null::<libc::c_char>(),
        );
    }
    gtk_text_buffer_create_tag(
        buf,
        cstr(crate::gui::nav_rename::TAG).as_ptr(),
        cstr("background").as_ptr(),
        cstr(crate::gui::nav_rename::COLOUR).as_ptr(),
        std::ptr::null::<libc::c_char>(),
    );
    // Currently executing line while the emulator runs (same yellow as the Source window)
    let cname = cstr("exec_line");
    let c_pbg = cstr("paragraph-background");
    let c_pbg_val = cstr("#FFFF94");
    gtk_text_buffer_create_tag(
        buf,
        cname.as_ptr(),
        c_pbg.as_ptr(),
        c_pbg_val.as_ptr(),
        std::ptr::null::<libc::c_char>(),
    );
    let cname = cstr("err");
    let c_ul = cstr("underline");
    let c_bg = cstr("background");
    let c_bg_val = cstr("#FFE4E4");
    gtk_text_buffer_create_tag(
        buf,
        cname.as_ptr(),
        c_ul.as_ptr(),
        PANGO_UNDERLINE_ERROR,
        c_bg.as_ptr(),
        c_bg_val.as_ptr(),
        std::ptr::null::<libc::c_char>(),
    );
}

unsafe fn init_bracket_tags(buf: *mut GtkTextBuffer) {
    let bg = cstr("background");
    let wt = cstr("weight");
    for (name, color) in [("brk", "#C0D8FF"), ("brk_bad", "#FFB0B0")] {
        let cname = cstr(name);
        let ccol = cstr(color);
        gtk_text_buffer_create_tag(
            buf,
            cname.as_ptr(),
            bg.as_ptr(),
            ccol.as_ptr(),
            wt.as_ptr(),
            700 as libc::c_int,
            std::ptr::null::<libc::c_char>(),
        );
    }
}

/// Highlights the bracket next to the cursor and its match (light red when unmatched).
/// Uses its own tags, so call it after syntax highlighting has been re-applied.
unsafe fn update_bracket_highlight(buf: *mut GtkTextBuffer) {
    let (mut s, mut e) = (GtkTextIter::default(), GtkTextIter::default());
    gtk_text_buffer_get_start_iter(buf, &mut s);
    gtk_text_buffer_get_end_iter(buf, &mut e);
    for name in ["brk", "brk_bad"] {
        let c = cstr(name);
        gtk_text_buffer_remove_tag_by_name(buf, c.as_ptr(), &s, &e);
    }
    let mark = gtk_text_buffer_get_insert(buf);
    if mark.is_null() {
        return;
    }
    let mut it = GtkTextIter::default();
    gtk_text_buffer_get_iter_at_mark(buf, &mut it, mark);
    let off = gtk_text_iter_get_offset(&it).max(0) as usize;
    let p = gtk_text_buffer_get_text(buf, &s, &e, GTRUE);
    if p.is_null() {
        return;
    }
    let src = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
    g_free(p as gpointer);
    let chars: Vec<char> = src.chars().collect();
    let is_br = |i: usize| chars.get(i).map_or(false, |c| "()[]{}".contains(*c));
    let pos = if is_br(off) {
        off
    } else if off > 0 && is_br(off - 1) {
        off - 1
    } else {
        return;
    };
    let apply = |tag: &str, p: usize| {
        let (mut a, mut b) = (GtkTextIter::default(), GtkTextIter::default());
        gtk_text_buffer_get_iter_at_offset(buf, &mut a, p as libc::c_int);
        gtk_text_buffer_get_iter_at_offset(buf, &mut b, p as libc::c_int + 1);
        let c = cstr(tag);
        gtk_text_buffer_apply_tag_by_name(buf, c.as_ptr(), &a, &b);
    };
    match ed_ops::find_matching_bracket(&src, pos) {
        Some(m) => {
            apply("brk", pos);
            apply("brk", m);
        }
        None => apply("brk_bad", pos),
    }
}

/// Space left and right of the line numbers.
const LINE_NUM_PAD: libc::c_int = 3;

unsafe fn init_gutter_tags(buf: *mut GtkTextBuffer) {
    let cname = cstr("err_line");
    let c_fg = cstr("foreground");
    let c_fg_val = cstr("#CC0000");
    let c_bg = cstr("background");
    let c_bg_val = cstr("#FFE4E4");
    gtk_text_buffer_create_tag(
        buf,
        cname.as_ptr(),
        c_fg.as_ptr(),
        c_fg_val.as_ptr(),
        c_bg.as_ptr(),
        c_bg_val.as_ptr(),
        std::ptr::null::<libc::c_char>(),
    );
}

pub fn line_char_range(src: &str, line_1based: usize) -> Option<(usize, usize)> {
    if line_1based == 0 {
        return None;
    }
    let mut cur_line = 1usize;
    let mut line_start = 0usize;
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0usize;
    while i < chars.len() && cur_line < line_1based {
        if chars[i] == '\n' {
            cur_line += 1;
            line_start = i + 1;
        }
        i += 1;
    }
    if cur_line != line_1based {
        return None;
    }
    let mut line_end = line_start;
    while line_end < chars.len() && chars[line_end] != '\n' {
        line_end += 1;
    }
    let mut trim_start = line_start;
    while trim_start < line_end && chars[trim_start].is_ascii_whitespace() {
        trim_start += 1;
    }
    if trim_start < line_end {
        Some((trim_start, line_end))
    } else if line_start < line_end {
        Some((line_start, line_end))
    } else {
        None
    }
}

unsafe fn apply_error_highlights(
    buf: *mut GtkTextBuffer,
    src: &str,
    error_lines: &[usize],
) {
    let mut s_iter = GtkTextIter::default();
    let mut e_iter = GtkTextIter::default();
    let ctag = cstr("err");
    for &ln in error_lines {
        if let Some((s, e)) = line_char_range(src, ln) {
            gtk_text_buffer_get_iter_at_offset(buf, &mut s_iter, s as libc::c_int);
            gtk_text_buffer_get_iter_at_offset(buf, &mut e_iter, e as libc::c_int);
            gtk_text_buffer_apply_tag_by_name(buf, ctag.as_ptr(), &s_iter, &e_iter);
        }
    }
}

thread_local! {
    /// Cursor line while relative line numbers are on; the other lines show their distance.
    pub(crate) static RELATIVE_LINE: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    static LAST_ERROR_LINES: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Redraws the gutter, e.g. after the cursor moved with relative numbers on.
pub(crate) unsafe fn refresh_line_numbers(tv: *mut GtkWidget, src: &str) {
    let errs = LAST_ERROR_LINES.with(|e| e.borrow().clone());
    update_line_numbers(tv, src, &errs);
}

unsafe fn update_line_numbers(tv: *mut GtkWidget, src: &str, error_lines: &[usize]) {
    LAST_ERROR_LINES.with(|e| *e.borrow_mut() = error_lines.to_vec());
    let line_count = src.bytes().filter(|&b| b == b'\n').count() + 1;
    let relative = RELATIVE_LINE.with(|r| r.get());
    let mut text = String::with_capacity(line_count * 5);
    for n in 1..=line_count {
        if n > 1 {
            text.push('\n');
        }
        let shown = match relative {
            Some(cur) if n != cur => n.abs_diff(cur),
            _ => n,
        };
        text.push_str(&shown.to_string());
    }
    if get_text_view_text(tv) != text {
        apply_text_view_diff(tv, &text);
    }
    let buf = gtk_text_view_get_buffer(tv);
    let mut s_all = GtkTextIter::default();
    let mut e_all = GtkTextIter::default();
    gtk_text_buffer_get_start_iter(buf, &mut s_all);
    gtk_text_buffer_get_end_iter(buf, &mut e_all);
    gtk_text_buffer_remove_all_tags(buf, &s_all, &e_all);
    if !error_lines.is_empty() {
        let ctag = cstr("err_line");
        let mut s_iter = GtkTextIter::default();
        let mut e_iter = GtkTextIter::default();
        for &ln in error_lines {
            if let Some((s, e)) = line_char_range(&text, ln) {
                gtk_text_buffer_get_iter_at_offset(buf, &mut s_iter, s as libc::c_int);
                gtk_text_buffer_get_iter_at_offset(buf, &mut e_iter, e as libc::c_int);
                gtk_text_buffer_apply_tag_by_name(buf, ctag.as_ptr(), &s_iter, &e_iter);
            }
        }
    }
}

unsafe fn apply_syntax_highlighting(buf: *mut GtkTextBuffer) {
    clear_tags(buf, &["fold"]);
    HIGHLIGHTED.with(|h| *h.borrow_mut() = None);
    highlight_changes(buf, &crate::gui::nav_gtk::full_text(buf));
}

/// Colours the lines that changed since the last call; the others kept their tags.
unsafe fn highlight_changes(buf: *mut GtkTextBuffer, src: &str) {
    use crate::gui::nav_gtk::iter_at;
    use retroproc_editor::nav::LineEdit;
    let old = HIGHLIGHTED.with(|h| h.borrow_mut().replace(src.to_string()));
    let (first, count) = match &old {
        None => (0, usize::MAX),
        Some(old) => match LineEdit::between(old, src) {
            Some(e) => (e.at, e.added),
            None => return,
        },
    };
    let lines = || src.split('\n');
    let start: usize = lines().take(first).map(|l| l.chars().count() + 1).sum();
    let part = lines().skip(first).take(count).collect::<Vec<_>>().join("\n");
    let (s, e) = (iter_at(buf, start), iter_at(buf, start + part.chars().count()));
    for tag in SYNTAX_TAGS {
        gtk_text_buffer_remove_tag_by_name(buf, cstr(tag).as_ptr(), &s, &e);
    }
    for (s, e, tag) in tokenize_8086_for_highlight(&part) {
        let (s, e) = (iter_at(buf, start + s), iter_at(buf, start + e));
        gtk_text_buffer_apply_tag_by_name(buf, cstr(tag).as_ptr(), &s, &e);
    }
}

const SYNTAX_TAGS: [&str; 5] = ["inst", "reg", "num", "str", "comment"];

/// Removes all tags but the ones in `keep`.
unsafe fn clear_tags(buf: *mut GtkTextBuffer, keep: &[&str]) {
    use crate::gui::nav_gtk::{gtk_text_buffer_get_tag_table, gtk_text_tag_table_foreach, gtk_text_tag_table_lookup};
    unsafe extern "C" fn collect(tag: *mut GtkTextTag, out: gpointer) {
        (*(out as *mut Vec<*mut GtkTextTag>)).push(tag);
    }
    let table = gtk_text_buffer_get_tag_table(buf);
    let mut all: Vec<*mut GtkTextTag> = Vec::new();
    gtk_text_tag_table_foreach(table, collect, &mut all as *mut _ as gpointer);
    let kept: Vec<_> = keep.iter().map(|n| gtk_text_tag_table_lookup(table, cstr(n).as_ptr())).collect();
    let (mut s, mut e) = (GtkTextIter::default(), GtkTextIter::default());
    gtk_text_buffer_get_start_iter(buf, &mut s);
    gtk_text_buffer_get_end_iter(buf, &mut e);
    for tag in all.into_iter().filter(|t| !kept.contains(t)) {
        crate::gui::nav_gtk::gtk_text_buffer_remove_tag(buf, tag, &s, &e);
    }
}

thread_local! {
    /// The text whose syntax colours are on the buffer
    static HIGHLIGHTED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    /// 1-based line the user is typing on; 0 once the cursor left it
    static TYPING_LINE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static LAST_CURSOR_LINE: std::cell::Cell<usize> = const { std::cell::Cell::new(1) };
    static EDITOR_SYNCING_GUARD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static SCROLL_CURSOR_PENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

unsafe extern "C" fn on_scroll_editor_cursor_idle(_data: gpointer) -> gboolean {
    SCROLL_CURSOR_PENDING.with(|c| c.set(false));
    with_app(|app| {
        let tv = app.main_win.editor_tv;
        if tv.is_null() {
            return;
        }
        let buf = gtk_text_view_get_buffer(tv);
        let mark = gtk_text_buffer_get_insert(buf);
        if !mark.is_null() {
            gtk_text_view_scroll_to_mark(tv, mark, 0.08, GFALSE, 0.0, 0.0);
        }
    });
    GFALSE
}

unsafe fn schedule_scroll_editor_cursor_into_view() {
    if !SCROLL_CURSOR_PENDING.with(|c| c.get()) {
        SCROLL_CURSOR_PENDING.with(|c| c.set(true));
        g_idle_add(on_scroll_editor_cursor_idle, std::ptr::null_mut());
    }
}

unsafe fn current_cursor_line(buf: *mut GtkTextBuffer) -> usize {
    let mark = gtk_text_buffer_get_insert(buf);
    if mark.is_null() {
        return 0;
    }
    let mut iter = GtkTextIter::default();
    gtk_text_buffer_get_iter_at_mark(buf, &mut iter, mark);
    (gtk_text_iter_get_line(&iter).max(0) as usize) + 1
}

/// Filter out errors on the line currently being edited so diagnostics only
/// appear once the user finishes the line and moves to another line.
pub fn filter_inactive_line_errors<T>(items: &[T], cursor_line: usize, line_of: impl Fn(&T) -> usize) -> Vec<&T> {
    items.iter().filter(|e| line_of(e) != cursor_line).collect()
}

/// Line whose errors wait until the user is done with it, or 0.
pub(crate) fn typing_line() -> usize {
    TYPING_LINE.with(|t| t.get())
}

pub(crate) unsafe fn run_live_editor_check_app(app: &mut crate::gui::NativeGuiApp) {
    let buf = gtk_text_view_get_buffer(app.main_win.editor_tv);
    let cursor_line = current_cursor_line(buf);
    LAST_CURSOR_LINE.with(|c| c.set(cursor_line));

    crate::gui::nav_lsp::cancel_check();
    if typing_line() != cursor_line {
        TYPING_LINE.with(|t| t.set(0));
    }

    let src = get_text_view_text(app.main_win.editor_tv);
    let mut keep = vec!["fold"];
    if app.config.syntax_highlighting {
        // Colours stay on unchanged text, so typing does not make the whole file flicker.
        keep.extend(SYNTAX_TAGS);
        keep.extend(crate::gui::nav_actions::COLOUR_TAGS.map(|c| c.0));
    } else {
        HIGHLIGHTED.with(|h| *h.borrow_mut() = None);
    }
    clear_tags(buf, &keep);
    if app.config.syntax_highlighting {
        highlight_changes(buf, &src);
    }
    let res = crate::gui::nav_actions::assembled(&src);
    let visible_errors = filter_inactive_line_errors(&res.errors, typing_line(), |e| e.line);
    let err_lines: Vec<usize> = visible_errors.iter().map(|e| e.line).collect();
    update_line_numbers(app.main_win.line_num_tv, &src, &err_lines);

    if visible_errors.is_empty() {
        if res.ok {
            set_label_text(
                app.main_win.status_lbl,
                &format!("Live Check: OK ({} bytes) | Ready", res.binary.len()),
            );
            set_output_text(
                app.main_win.output_tv,
                &format!(
                    "Live Check: OK ({} bytes). Ready to compile/emulate.\n",
                    res.binary.len()
                ),
            );
        } else {
            set_label_text(
                app.main_win.status_lbl,
                &format!("Editing line {}... | Press Enter or move line to validate", cursor_line),
            );
        }
    } else if let Some(first) = visible_errors.first() {
        apply_error_highlights(buf, &src, &err_lines);
        set_label_text(
            app.main_win.status_lbl,
            &format!(
                "Live Diagnostic [{} err]: Line {}: {}",
                visible_errors.len(),
                first.line,
                first.message
            ),
        );
        let mut diag = String::new();
        for err in &visible_errors {
            diag.push_str(&format!(
                "Line {}: [{}] {}\n",
                err.line, err.severity, err.message
            ));
        }
        set_output_text(app.main_win.output_tv, &diag);
    }
    app.sync_editor_exec_line();
    update_bracket_highlight(buf);
    crate::gui::ext::after_check(app, &src, &res);
}

/// The live check goes over the whole text, so above this many lines it waits for a pause in typing.
const LIVE_CHECK_DELAY_LINES: libc::c_int = 2000;
const LIVE_CHECK_DELAY_MS: libc::c_uint = 300;

thread_local! {
    static LIVE_CHECK_TIMER: std::cell::Cell<libc::c_uint> = const { std::cell::Cell::new(0) };
}

unsafe extern "C" fn on_live_check_timer(_data: gpointer) -> gboolean {
    let mut ran = false;
    with_app_mut(|app| {
        ran = true;
        LIVE_CHECK_TIMER.with(|t| t.set(0));
        run_live_editor_check_app(app);
    });
    // The app is busy, for example behind a dialog: try again.
    if ran { GFALSE } else { GTRUE }
}

unsafe fn run_live_editor_check(buf: *mut GtkTextBuffer) {
    let timer = LIVE_CHECK_TIMER.with(|t| t.replace(0));
    if timer != 0 {
        g_source_remove(timer);
    }
    if gtk_text_buffer_get_line_count(buf) > LIVE_CHECK_DELAY_LINES {
        let timer = g_timeout_add(LIVE_CHECK_DELAY_MS, on_live_check_timer, std::ptr::null_mut());
        LIVE_CHECK_TIMER.with(|t| t.set(timer));
    } else {
        with_app_mut(|app| run_live_editor_check_app(app));
    }
}

/// Edits made through the buffer in several steps stay one change for the tab: set the guard,
/// make the steps, clear it, then call `editor_buffer_changed` once.
pub(crate) fn set_editor_guard(on: bool) {
    EDITOR_SYNCING_GUARD.with(|g| g.set(on));
}

pub(crate) unsafe fn editor_buffer_changed(buf: *mut GtkTextBuffer) {
    on_editor_buffer_changed(buf, std::ptr::null_mut());
}

/// Replaces the active tab's text from an editor command (one undo step, not typing).
pub(crate) unsafe fn replace_text_command(app: &mut crate::gui::NativeGuiApp, new_text: &str, cursor: usize) {
    app.main_win.tabs.active_mut().apply_text_replace(new_text, cursor, false);
    load_active_tab_into_view(app);
    lsp_notify_change(app);
}

/// Selects whole lines (1-based), so a command can run on the same lines again.
pub(crate) unsafe fn select_lines(buf: *mut GtkTextBuffer, first: usize, last: usize) {
    let (mut a, mut b) = (GtkTextIter::default(), GtkTextIter::default());
    gtk_text_buffer_get_iter_at_line(buf, &mut a, first as libc::c_int - 1);
    gtk_text_buffer_get_iter_at_line(buf, &mut b, last as libc::c_int - 1);
    if gtk_text_iter_ends_line(&b) == GFALSE {
        gtk_text_iter_forward_to_line_end(&mut b);
    }
    gtk_text_buffer_select_range(buf, &b, &a);
}

unsafe extern "C" fn on_editor_buffer_changed(buf: *mut GtkTextBuffer, _data: gpointer) {
    with_app_mut(|app| {
        let syncing = app.main_win.editor_syncing || EDITOR_SYNCING_GUARD.with(|g| g.get());
        if !syncing {
            let src = get_text_view_text(app.main_win.editor_tv);
            let mut off = 0usize;
            let mark = gtk_text_buffer_get_insert(buf);
            if !mark.is_null() {
                let mut it = GtkTextIter::default();
                gtk_text_buffer_get_iter_at_mark(buf, &mut it, mark);
                off = gtk_text_iter_get_offset(&it).max(0) as usize;
            }
            app.main_win.tabs.active_mut().apply_text_replace(&src, off, true);
            app.main_win.rebuild_tab_bar();
            lsp_notify_change(app);
            app.history_win.refresh(&app.main_win.tabs);
            schedule_scroll_editor_cursor_into_view();
            crate::gui::ext::text_changed(app);
        }
        app.main_win.update_editor_status();
        if syncing {
            return;
        }
        // Errors show once a line is finished: at once after Enter, otherwise when typing pauses.
        let line = current_cursor_line(buf);
        let new_line = LAST_CURSOR_LINE.with(|c| c.get()) != line;
        TYPING_LINE.with(|t| t.set(line));
        if new_line && crate::gui::nav_actions::check_is_quick() {
            run_live_editor_check_app(app);
        } else {
            if app.config.syntax_highlighting {
                highlight_changes(buf, &get_text_view_text(app.main_win.editor_tv));
            }
            crate::gui::nav_lsp::check_later();
        }
    });
}

/// Programmatic edits also start a user action, but they run while the app is borrowed, so
/// `with_app_mut` skips them and only real keyboard/mouse input arrives here.
unsafe extern "C" fn on_editor_begin_user_action(_buf: *mut GtkTextBuffer, _data: gpointer) {
    with_app_mut(|app| app.main_win.tabs.active_mut().recording.begin_action());
}

/// Emitted for Ctrl+V, the context menu and middle-click, after the text was inserted.
unsafe extern "C" fn on_editor_paste_done(
    _buf: *mut GtkTextBuffer,
    _clipboard: *mut libc::c_void,
    _data: gpointer,
) {
    with_app_mut(|app| {
        app.main_win.tabs.active_mut().recording.relabel_action(EditSource::Paste);
        app.history_win.refresh(&app.main_win.tabs);
    });
}

/// What the find window asks for: the query and the characters it is limited to.
unsafe fn find_request(app: &crate::gui::NativeGuiApp) -> (retroproc_editor::search::Query, Option<(usize, usize)>) {
    let on = |cb| gtk_toggle_button_get_active(cb) != 0;
    let mw = &app.main_win;
    let query = retroproc_editor::search::Query {
        pattern: get_entry_text(mw.find_entry),
        case: on(mw.find_case_cb),
        regex: on(mw.find_regex_cb),
        word: on(mw.find_word_cb),
    };
    (query, app.nav_ext.find_range.filter(|_| on(mw.find_sel_cb)))
}

/// Opens the find window with the selected word; several selected lines limit the search.
unsafe fn open_find(app: &mut crate::gui::NativeGuiApp) {
    let picked = crate::gui::nav_gtk::selection(app);
    if let Some((a, b)) = picked {
        let text: String = app.main_win.tabs.active().text().chars().skip(a).take(b - a).collect();
        let many = text.contains('\n');
        if !many {
            set_entry_text(app.main_win.find_entry, &text);
        } else {
            app.nav_ext.find_range = picked;
        }
        gtk_toggle_button_set_active(app.main_win.find_sel_cb, if many { GTRUE } else { GFALSE });
    }
    app.main_win.find_win.present();
    gtk_widget_grab_focus(app.main_win.find_entry);
}

unsafe extern "C" fn on_find_in_selection(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        if gtk_toggle_button_get_active(app.main_win.find_sel_cb) == 0 {
            return;
        }
        app.nav_ext.find_range = crate::gui::nav_gtk::selection(app);
        let text = if app.nav_ext.find_range.is_some() { "Only the selected text is searched" } else { "Select text in the editor first" };
        set_label_text(app.main_win.find_status_lbl, text);
        if app.nav_ext.find_range.is_none() {
            gtk_toggle_button_set_active(app.main_win.find_sel_cb, GFALSE);
        }
    });
}

/// Escape closes the window, Shift+Enter goes backwards.
unsafe extern "C" fn on_find_key(w: *mut GtkWidget, ev: *mut GdkEventKey, entry: gpointer) -> gboolean {
    use crate::gui::nav_gtk::{gtk_widget_has_focus, SHIFT};
    match (*ev).keyval {
        0xFF1B => {
            gtk_widget_hide(w);
            crate::gui::nav_ext::windows_changed();
        }
        0xFF0D | 0xFF8D if (*ev).state & SHIFT != 0 && gtk_widget_has_focus(entry as *mut GtkWidget) != 0 => {
            with_app_mut(|app| perform_find(app, true));
        }
        _ => return GFALSE,
    }
    GTRUE
}

unsafe fn perform_find_next(app: &mut crate::gui::NativeGuiApp) {
    perform_find(app, false);
}

unsafe fn perform_find(app: &mut crate::gui::NativeGuiApp, back: bool) {
    let (query, within) = find_request(app);
    if query.pattern.is_empty() {
        app.main_win.find_win.present();
        gtk_widget_grab_focus(app.main_win.find_entry);
        return;
    }
    let status = app.main_win.find_status_lbl;
    let re = match query.compile() {
        Ok(re) => re,
        Err(e) => return set_label_text(status, &e),
    };
    let buf = gtk_text_view_get_buffer(app.main_win.editor_tv);
    let (sel_start, sel_end) = crate::gui::nav_gtk::selection(app).unwrap_or_else(|| {
        let off = crate::gui::nav_gtk::cursor_offset(app);
        (off, off)
    });
    let matches = retroproc_editor::search::find(&app.main_win.tabs.active().text(), &re, within);
    if matches.is_empty() {
        return set_label_text(status, "Not found");
    }
    let idx = if back {
        matches.iter().rposition(|m| m.0 < sel_start).unwrap_or(matches.len() - 1)
    } else {
        // The selection is the current match unless it is empty.
        let from = if sel_end > sel_start { sel_start + 1 } else { sel_start };
        matches.iter().position(|m| m.0 >= from).unwrap_or(0)
    };
    let (start, end) = matches[idx];
    let (mut s_it, e_it) = (crate::gui::nav_gtk::iter_at(buf, start), crate::gui::nav_gtk::iter_at(buf, end));
    let lines = (gtk_text_iter_get_line(&s_it).max(0) as usize, gtk_text_iter_get_line(&e_it).max(0) as usize);
    crate::gui::nav_gutter::open_between(app, lines.0, lines.1);
    gtk_text_buffer_select_range(buf, &e_it, &s_it);
    gtk_text_view_scroll_to_iter(app.main_win.editor_tv, &mut s_it, 0.1, GFALSE, 0.0, 0.0);
    set_label_text(status, &format!("Match {} / {} (char {})", idx + 1, matches.len(), start));
    run_live_editor_check_app(app);
    crate::gui::ext::cursor_moved(app);
    app.main_win.update_editor_status();
}

unsafe fn apply_comment_block(app: &mut crate::gui::NativeGuiApp, add_comment: bool) {
    let buf = gtk_text_view_get_buffer(app.main_win.editor_tv);
    let mut s_it = GtkTextIter::default();
    let mut e_it = GtkTextIter::default();
    let (l0, l1) = if gtk_text_buffer_get_selection_bounds(buf, &mut s_it, &mut e_it) != 0 {
        (
            gtk_text_iter_get_line(&s_it).max(0) as usize,
            gtk_text_iter_get_line(&e_it).max(0) as usize,
        )
    } else {
        let cur = current_cursor_line(buf).saturating_sub(1);
        (cur, cur)
    };
    let src = get_text_view_text(app.main_win.editor_tv);
    let updated = crate::gui::editor_ops::comment_lines(&src, l0, l1, add_comment);
    app.main_win.tabs.active_mut().apply_text_replace(&updated, 0, false);
    load_active_tab_into_view(app);
    lsp_notify_change(app);
}

unsafe extern "C" fn on_find_next_clicked(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| perform_find_next(app));
}

unsafe extern "C" fn on_find_previous_clicked(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| perform_find(app, true));
}

/// Shows what would change; nothing is replaced before the user agrees in the preview.
unsafe extern "C" fn on_replace_all_clicked(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let (query, within) = find_request(app);
        let by = get_entry_text(app.main_win.replace_entry);
        let text = app.main_win.tabs.active().text();
        let status = app.main_win.find_status_lbl;
        match retroproc_editor::search::plan_replace(&text, &query, &by, within) {
            Ok(edits) if edits.is_empty() => set_label_text(status, "Not found"),
            Ok(edits) => {
                let title = crate::i18n::tf("Replace \"{}\" with \"{}\"", &[&query.pattern, &by]);
                let change = crate::gui::nav_panels::Change { title, note: String::new(), text, edits };
                crate::gui::nav_panels::show_preview(app, change);
            }
            Err(e) => set_label_text(status, &e),
        }
    });
}

unsafe extern "C" fn on_goto_line_clicked(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let raw = get_entry_text(app.main_win.goto_entry);
        if let Ok(line1) = raw.trim().parse::<usize>() {
            let line0 = line1.saturating_sub(1) as libc::c_int;
            let buf = gtk_text_view_get_buffer(app.main_win.editor_tv);
            let mut it = GtkTextIter::default();
            gtk_text_buffer_get_iter_at_line(buf, &mut it, line0);
            gtk_text_buffer_select_range(buf, &it, &it);
            gtk_text_view_scroll_to_iter(app.main_win.editor_tv, &mut it, 0.1, GFALSE, 0.0, 0.0);
            gtk_widget_grab_focus(app.main_win.editor_tv);
            set_label_text(app.main_win.find_status_lbl, &format!("Moved to line {}", line1));
            run_live_editor_check_app(app);
            app.main_win.update_editor_status();
        } else {
            set_label_text(app.main_win.find_status_lbl, "Enter a valid line number");
        }
    });
}

unsafe extern "C" fn on_print_draw_page(
    _op: *mut libc::c_void,
    ctx: *mut libc::c_void,
    page_nr: libc::c_int,
    data: gpointer,
) {
    let lines = &*(data as *const Vec<String>);
    let cr = gtk_print_context_get_cairo_context(ctx);
    let page_h = gtk_print_context_get_height(ctx).max(400.0);
    let line_h = 13.0;
    let lines_per_page = ((page_h - 36.0) / line_h).max(1.0) as usize;
    let start = (page_nr as usize) * lines_per_page;
    let end = (start + lines_per_page).min(lines.len());

    cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
    cairo_set_font(cr, crate::platform::mono_font_family(), 10.0, false);
    for (idx, line) in lines[start..end].iter().enumerate() {
        let y = 24.0 + (idx as f64) * line_h;
        cairo_text(cr, 24.0, y, &format!("{:>4}  {}", start + idx + 1, line));
    }
}

unsafe fn run_print_source(parent: *mut GtkWindow, editor_tv: *mut GtkWidget) {
    let src = get_text_view_text(editor_tv);
    let lines: Box<Vec<String>> = Box::new(src.lines().map(|l| l.to_string()).collect());
    let op = gtk_print_operation_new();
    if op.is_null() {
        return;
    }
    gtk_print_operation_set_job_name(op, cstr("RetroProc Assembly Source").as_ptr());
    let pages = ((lines.len().max(1) + 54) / 55) as libc::c_int;
    gtk_print_operation_set_n_pages(op, pages);
    let raw = Box::into_raw(lines);
    connect_signal(
        op,
        "draw-page",
        std::mem::transmute::<
            unsafe extern "C" fn(*mut libc::c_void, *mut libc::c_void, libc::c_int, gpointer),
            GCallback,
        >(on_print_draw_page),
        raw as gpointer,
    );
    let _ = gtk_print_operation_run(
        op,
        GTK_PRINT_OPERATION_ACTION_PRINT_DIALOG,
        parent,
        std::ptr::null_mut(),
    );
    drop(Box::from_raw(raw));
}

unsafe fn word_at_cursor(src: &str, off: usize) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut s = off.min(chars.len());
    while s > 0 && (chars[s - 1].is_ascii_alphanumeric() || chars[s - 1] == '_') {
        s -= 1;
    }
    let mut e = off.min(chars.len());
    while e < chars.len() && (chars[e].is_ascii_alphanumeric() || chars[e] == '_') {
        e += 1;
    }
    if s < e {
        chars[s..e].iter().collect()
    } else {
        String::new()
    }
}

unsafe fn clear_box_children(box_w: *mut GtkWidget) {
    let children = gtk_container_get_children(box_w);
    let mut cur = children;
    while !cur.is_null() {
        let w = (*cur).data as *mut GtkWidget;
        gtk_container_remove(box_w, w);
        cur = (*cur).next;
    }
    if !children.is_null() {
        g_list_free(children);
    }
}

/// Lower case for matching: I, İ, ı and i are the same letter, so "izleme" finds "İzleme".
fn fold_tr(s: &str) -> String {
    s.replace(['I', 'İ', 'ı'], "i").to_lowercase()
}

unsafe fn rebuild_palette_list(app: &mut crate::gui::NativeGuiApp) {
    clear_box_children(app.main_win.palette_list_box);
    let q = get_entry_text(app.main_win.palette_entry).to_ascii_lowercase();
    app.main_win.palette_items.clear();

    let mut found = app.main_win.commands.fuzzy_search(&q);
    if crate::i18n::is_tr() && !q.is_empty() {
        // Also match the Turkish titles shown in the palette.
        for meta in app.main_win.commands.list() {
            let tr_title = fold_tr(&crate::i18n::t(&meta.title));
            if tr_title.contains(&fold_tr(&q)) && !found.iter().any(|m| m.id == meta.id) {
                found.push(meta);
            }
        }
    }
    for meta in found {
        let title = crate::i18n::t(&meta.title);
        let lbl = if meta.shortcut_label.is_empty() {
            title.to_string()
        } else {
            format!("{}   [{}]", title, meta.shortcut_label)
        };
        app.main_win
            .palette_items
            .push((meta.id.to_string(), lbl));
    }

    for (idx, (_, label)) in app.main_win.palette_items.iter().take(200).enumerate() {
        let b = new_button(label);
        gtk_box_pack_start(app.main_win.palette_list_box, b, GFALSE, GFALSE, 0);
        connect_signal(
            b,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_palette_item_clicked,
            ),
            idx as gpointer,
        );
    }
    gtk_widget_show_all(app.main_win.palette_list_box);
}

unsafe extern "C" fn on_palette_filter_changed(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| rebuild_palette_list(app));
}

unsafe extern "C" fn on_palette_activate_first(_w: *mut GtkWidget, _data: gpointer) {
    let mut deferred_cmd = None;
    with_app_mut(|app| deferred_cmd = run_palette_item(app, 0));
    if let Some(cmd) = deferred_cmd {
        handle_main_cmd(cmd);
    }
}

unsafe extern "C" fn on_palette_item_clicked(_w: *mut GtkWidget, data: gpointer) {
    let idx = data as usize;
    let mut deferred_cmd = None;
    with_app_mut(|app| deferred_cmd = run_palette_item(app, idx));
    if let Some(cmd) = deferred_cmd {
        handle_main_cmd(cmd);
    }
}

unsafe fn run_palette_item(app: &mut crate::gui::NativeGuiApp, idx: usize) -> Option<usize> {
    let Some((key, _)) = app.main_win.palette_items.get(idx).cloned() else {
        return None;
    };
    app.main_win.palette_win.hide();
    match key.as_str() {
        "file.new" => Some(0),
        "file.open" => Some(1),
        "file.save" => Some(2),
        _ => {
            let _ = execute_editor_command(app, &key);
            None
        }
    }
}

fn normalize_tab_title(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with(".asm") || lower.ends_with(".inc") {
        Some(trimmed.to_string())
    } else {
        Some(format!("{}.asm", trimmed))
    }
}

unsafe extern "C" fn on_editor_scroll(
    _w: *mut GtkWidget,
    ev: *mut GdkEventScroll,
    _data: gpointer,
) -> gboolean {
    if ((*ev).state & 4) == 0 {
        return GFALSE;
    }
    let dir = (*ev).direction;
    let dy = (*ev).delta_y;
    let cmd = if dir == GDK_SCROLL_UP || dy < 0.0 {
        "view.zoomIn"
    } else if dir == GDK_SCROLL_DOWN || dy > 0.0 {
        "view.zoomOut"
    } else {
        return GFALSE;
    };
    with_app_mut(|app| {
        let _ = execute_editor_command(app, cmd);
    });
    GTRUE
}

unsafe extern "C" fn on_tab_switch_clicked(_w: *mut GtkWidget, data: gpointer) {
    let idx = data as usize;
    with_app_mut(|app| {
        if idx < app.main_win.tabs.tabs.len() && idx != app.main_win.tabs.active_idx {
            app.main_win.tabs.active_idx = idx;
            load_active_tab_into_view(app);
        }
    });
}

unsafe extern "C" fn on_tab_close_clicked(_w: *mut GtkWidget, _data: gpointer) {
    let mut dirty: Option<(usize, String, *mut GtkWindow)> = None;
    let mut idx = 0;
    with_app_mut(|app| {
        app.main_win.last_tab_click = None;
        app.main_win.editing_tab_idx = None;
        idx = app.main_win.tabs.active_idx;
        let tab = app.main_win.tabs.active();
        if tab.is_dirty() && app.main_win.tabs.tabs.len() > 1 {
            dirty = Some((idx, tab.title.clone(), app.main_win.win.window));
        }
    });
    if let Some((idx, title, parent)) = dirty {
        match crate::gui::session::ask_save_one(parent, &title) {
            crate::gui::session::SAVE => {
                if !save_tab(idx, false) {
                    return;
                }
            }
            crate::gui::session::DISCARD => {}
            _ => return,
        }
    }
    with_app_mut(|app| {
        // A saved file keeps its code history for the next time it is opened.
        if let Some(tab) = app.main_win.tabs.tabs.get(idx).filter(|t| !t.is_dirty()) {
            if let Some(path) = &tab.path {
                retroproc_editor::session::insert_history(
                    &mut app.main_win.saved_histories,
                    path,
                    tab.recording.to_value(&tab.title),
                );
            }
        }
        if app.main_win.tabs.close_tab(idx) {
            load_active_tab_into_view(app);
        }
    });
}

unsafe fn start_inline_tab_rename(app: &mut crate::gui::NativeGuiApp, idx: usize) {
    if idx < app.main_win.tabs.tabs.len() && app.main_win.editing_tab_idx != Some(idx) {
        app.main_win.editing_tab_idx = Some(idx);
        app.main_win.rebuild_tab_bar();
    }
}

unsafe extern "C" fn on_tab_button_press(
    _w: *mut GtkWidget,
    ev: *mut GdkEventButton,
    data: gpointer,
) -> gboolean {
    if (*ev).button != 1 {
        return GFALSE;
    }
    let idx = data as usize;
    let ev_type = (*ev).event_type;
    let ev_time = (*ev).time;
    if ev_type == GDK_BUTTON_PRESS {
        let mut is_double = false;
        with_app_mut(|app| {
            if let Some((prev_idx, prev_time)) = app.main_win.last_tab_click {
                if prev_idx == idx && ev_time.wrapping_sub(prev_time) <= 400 {
                    app.main_win.last_tab_click = None;
                    start_inline_tab_rename(app, idx);
                    is_double = true;
                    return;
                }
            }
            app.main_win.last_tab_click = Some((idx, ev_time));
        });
        return if is_double { GTRUE } else { GFALSE };
    }
    if ev_type == GDK_2BUTTON_PRESS {
        with_app_mut(|app| {
            app.main_win.last_tab_click = None;
            start_inline_tab_rename(app, idx);
        });
        return GTRUE;
    }
    GFALSE
}

unsafe fn commit_inline_tab_rename(app: &mut crate::gui::NativeGuiApp, refocus_editor: bool) {
    let Some(idx) = app.main_win.editing_tab_idx.take() else {
        return;
    };
    let entry = app.main_win.editing_tab_entry;
    app.main_win.editing_tab_entry = std::ptr::null_mut();
    if !entry.is_null() && idx < app.main_win.tabs.tabs.len() {
        let raw = get_entry_text(entry);
        if let Some(new_title) = normalize_tab_title(&raw) {
            app.main_win.tabs.tabs[idx].title = new_title;
            if idx == app.main_win.tabs.active_idx {
                lsp_notify_open(app);
            }
        }
    }
    app.main_win.rebuild_tab_bar();
    if refocus_editor {
        gtk_widget_grab_focus(app.main_win.editor_tv);
    }
}

unsafe extern "C" fn on_tab_inline_rename_commit(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| commit_inline_tab_rename(app, true));
}

unsafe extern "C" fn on_tab_inline_rename_focus_out(
    _w: *mut GtkWidget,
    _ev: *mut libc::c_void,
    _data: gpointer,
) -> gboolean {
    with_app_mut(|app| commit_inline_tab_rename(app, false));
    GFALSE
}

unsafe extern "C" fn on_tab_inline_rename_key(
    _w: *mut GtkWidget,
    ev: *mut GdkEventKey,
    _data: gpointer,
) -> gboolean {
    if (*ev).keyval == 0xFF1B {
        with_app_mut(|app| {
            app.main_win.editing_tab_idx = None;
            app.main_win.editing_tab_entry = std::ptr::null_mut();
            app.main_win.rebuild_tab_bar();
            gtk_widget_grab_focus(app.main_win.editor_tv);
        });
        return GTRUE;
    }
    GFALSE
}

pub(crate) unsafe fn execute_editor_command(app: &mut crate::gui::NativeGuiApp, cmd_id: &str) -> bool {
    let buf = gtk_text_view_get_buffer(app.main_win.editor_tv);
    let src = get_text_view_text(app.main_win.editor_tv);
    let mark = gtk_text_buffer_get_insert(buf);
    let mut off = 0usize;
    if !mark.is_null() {
        let mut it = GtkTextIter::default();
        gtk_text_buffer_get_iter_at_mark(buf, &mut it, mark);
        off = gtk_text_iter_get_offset(&it).max(0) as usize;
    }
    let (ln1, _) = ed_ops::line_col_from_char_offset(&src, off);

    match cmd_id {
        "edit.undo" => {
            if app.main_win.tabs.active_mut().undo().is_some() {
                load_active_tab_into_view(app);
                lsp_notify_change(app);
            }
        }
        "edit.redo" => {
            if app.main_win.tabs.active_mut().redo().is_some() {
                load_active_tab_into_view(app);
                lsp_notify_change(app);
            }
        }
        "edit.duplicateLine" => {
            let updated = ed_ops::duplicate_line(&src, ln1);
            app.main_win.tabs.active_mut().apply_text_replace(&updated, off, false);
            load_active_tab_into_view(app);
            lsp_notify_change(app);
        }
        "edit.moveLineUp" => {
            if let Some((updated, _, _)) = ed_ops::move_lines_up(&src, ln1, ln1) {
                app.main_win.tabs.active_mut().apply_text_replace(&updated, off, false);
                load_active_tab_into_view(app);
                lsp_notify_change(app);
            }
        }
        "edit.moveLineDown" => {
            if let Some((updated, _, _)) = ed_ops::move_lines_down(&src, ln1, ln1) {
                app.main_win.tabs.active_mut().apply_text_replace(&updated, off, false);
                load_active_tab_into_view(app);
                lsp_notify_change(app);
            }
        }
        "edit.deleteLine" => {
            let updated = ed_ops::delete_line(&src, ln1);
            app.main_win.tabs.active_mut().apply_text_replace(&updated, off, false);
            load_active_tab_into_view(app);
            lsp_notify_change(app);
        }
        "edit.joinLines" => {
            let updated = ed_ops::join_lines(&src, ln1);
            app.main_win.tabs.active_mut().apply_text_replace(&updated, off, false);
            load_active_tab_into_view(app);
            lsp_notify_change(app);
        }
        "edit.toggleComment" => {
            let (mut a, mut b) = (GtkTextIter::default(), GtkTextIter::default());
            let (mut first, mut last) = (ln1, ln1);
            if gtk_text_buffer_get_selection_bounds(buf, &mut a, &mut b) != 0 {
                // A selection ending at the start of a line does not include that line.
                let end = (gtk_text_iter_get_offset(&b).max(1) as usize).saturating_sub(1);
                let start = gtk_text_iter_get_offset(&a).max(0) as usize;
                last = ed_ops::line_col_from_char_offset(&src, end.max(start)).0;
                first = ed_ops::line_col_from_char_offset(&src, start).0;
            }
            let updated = ed_ops::toggle_comment_lines(&src, first, last);
            let selected = gtk_text_iter_get_offset(&b) > gtk_text_iter_get_offset(&a);
            replace_text_command(app, &updated, off);
            if selected {
                select_lines(buf, first, last);
            }
        }
        "edit.indentLines" | "edit.outdentLines" => {
            let (mut a, mut b) = (GtkTextIter::default(), GtkTextIter::default());
            let (mut s0, mut e0) = (off, off);
            if gtk_text_buffer_get_selection_bounds(buf, &mut a, &mut b) != 0 {
                s0 = gtk_text_iter_get_offset(&a).max(0) as usize;
                e0 = gtk_text_iter_get_offset(&b).max(0) as usize;
            }
            let st = &app.main_win.settings;
            let Some((updated, ns, ne)) = ed_ops::block_indent(
                &src,
                s0,
                e0,
                st.tab_size,
                st.use_spaces,
                cmd_id == "edit.outdentLines",
            ) else {
                return false;
            };
            app.main_win.tabs.active_mut().apply_text_replace(&updated, ns, false);
            load_active_tab_into_view(app);
            let (mut i1, mut i2) = (GtkTextIter::default(), GtkTextIter::default());
            gtk_text_buffer_get_iter_at_offset(buf, &mut i1, ns as libc::c_int);
            gtk_text_buffer_get_iter_at_offset(buf, &mut i2, ne as libc::c_int);
            gtk_text_buffer_select_range(buf, &i2, &i1);
            lsp_notify_change(app);
        }
        "edit.find" => {
            open_find(app);
        }
        "edit.findNext" => perform_find_next(app),
        "edit.gotoLine" => {
            app.main_win.find_win.present();
            gtk_widget_grab_focus(app.main_win.goto_entry);
        }
        "view.zoomIn" => {
            app.main_win.settings.zoom_in();
            app.main_win.apply_zoom_css();
            app.main_win.update_editor_status();
        }
        "view.zoomOut" => {
            app.main_win.settings.zoom_out();
            app.main_win.apply_zoom_css();
            app.main_win.update_editor_status();
        }
        "view.zoomReset" => {
            app.main_win.settings.zoom_reset();
            app.main_win.settings.font_reset(); // Ctrl+0 resets both zoom and font size
            app.main_win.apply_zoom_css();
            app.main_win.update_editor_status();
        }
        "view.toggleWrap" => {
            app.main_win.settings.word_wrap = !app.main_win.settings.word_wrap;
            gtk_text_view_set_wrap_mode(
                app.main_win.editor_tv,
                if app.main_win.settings.word_wrap { GTK_WRAP_WORD_CHAR } else { GTK_WRAP_NONE },
            );
            app.main_win.update_editor_status();
        }
        "view.commandPalette" => {
            set_entry_text(app.main_win.palette_entry, "");
            rebuild_palette_list(app);
            app.main_win.palette_win.present();
            gtk_widget_grab_focus(app.main_win.palette_entry);
        }
        "view.outline" => {
            crate::gui::nav_panels::open_outline(app);
        }
        "view.codeHistory" => app.history_win.open(&app.main_win.tabs),
        "tab.new" => {
            let n = app.main_win.tabs.tabs.len() + 1;
            app.main_win
                .tabs
                .new_tab(&format!("untitled{}.asm", n), None, "org 100h\n\nret\n");
            load_active_tab_into_view(app);
            lsp_notify_open(app);
        }
        "tab.next" => {
            app.main_win.tabs.switch_next();
            load_active_tab_into_view(app);
        }
        "lsp.completion" => crate::gui::nav_complete::trigger(app),
        "lsp.gotoDefinition" => crate::gui::nav_actions::definition(app),
        "lsp.rename" => crate::gui::nav_rename::start(app),
        "debug.continue" => return crate::gui::ext::defer("debug.run"),
        "build.compileAndEmulate" => {
            app.compile_current(true);
        }
        "help.context" => {
            let word = word_at_cursor(&src, off);
            app.help_win.open_with_query(&word);
        }
        "file.new" | "file.open" | "file.save" => return false,
        _ => return crate::gui::ext::defer(cmd_id),
    }
    true
}

pub(crate) fn gdk_keyval_to_keystroke(kv: u32, st: u32) -> Option<KeyStroke> {
    let ctrl = (st & (1 << 2)) != 0 || crate::platform::is_primary_mod(st);
    // AltGr arrives as Ctrl+Alt on Windows: that is typing (`[`, `@`, `\`), never a shortcut.
    if ctrl && (st & (1 << 3)) != 0 {
        return None;
    }
    let shift = (st & (1 << 0)) != 0 || kv == 0xFE20;
    let alt = (st & (1 << 3)) != 0;
    let name = match kv {
        0xFFBE => "f1",
        0xFFBF => "f2",
        0xFFC0 => "f3",
        0xFFC1 => "f4",
        0xFFC2 => "f5",
        0xFFC3 => "f6",
        0xFFC4 => "f7",
        0xFFC5 => "f8",
        0xFFC6 => "f9",
        0xFFC7 => "f10",
        0xFFC8 => "f11",
        0xFFC9 => "f12",
        0xFF51 => "left",
        0xFF53 => "right",
        0xFF50 => "home",
        0xFF57 => "end",
        0xFF55 => "pageup",
        0xFF56 => "pagedown",
        0xFF0D | 0xFF8D => "enter",
        // Ctrl+Shift+, and Ctrl+Shift+. give < > on US keyboards and ; : on Turkish ones.
        0x2C | 0x3C | 0x3B => ",",
        0x2E | 0x3E | 0x3A => ".",
        0x5B => "[",
        0x5D => "]",
        0xFF52 => "up",
        0xFF54 => "down",
        0xFF09 | 0xFE20 => "tab",
        0x20 => "space",
        0x2B | 0xFFAB => "+",
        0x3D => "=",
        0x2D | 0xFFAD | 0x5F => "-", // `_` is Shift+- on US and Turkish keyboards
        0x30 | 0xFFB0 => "0",
        0x2F | 0x3F => "/", // `?` is Shift+/ on US keyboards
        v if (b'a' as u32..=b'z' as u32).contains(&v) => {
            return Some(KeyStroke::new(&((v as u8 as char).to_string()), ctrl, shift, alt));
        }
        v if (b'A' as u32..=b'Z' as u32).contains(&v) => {
            return Some(KeyStroke::new(&(((v + 32) as u8 as char).to_string()), ctrl, shift, alt));
        }
        _ => return None,
    };
    Some(KeyStroke::new(name, ctrl, shift, alt))
}

unsafe extern "C" fn on_editor_key_press(
    _widget: *mut GtkWidget,
    ev: *mut GdkEventKey,
    _data: gpointer,
) -> gboolean {
    if crate::gui::ext::key_press(ev) {
        return GTRUE;
    }
    run_shortcut((*ev).keyval, (*ev).state)
}

/// Gives the editor the keyboard and makes the shortcuts work in the whole main window.
pub(crate) unsafe fn init_keyboard(w: &MainWindow) {
    gtk_widget_grab_focus(w.editor_tv);
    connect_signal(
        w.win.window,
        "key-press-event",
        std::mem::transmute::<
            unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventKey, gpointer) -> gboolean,
            GCallback,
        >(on_main_window_key_press),
        std::ptr::null_mut(),
    );
    connect_signal(
        w.win.window,
        "focus-in-event",
        std::mem::transmute::<
            unsafe extern "C" fn(*mut GtkWidget, *mut libc::c_void, gpointer) -> gboolean,
            GCallback,
        >(crate::gui::disk_watch::on_focus_in),
        std::ptr::null_mut(),
    );
}

/// Shortcuts while the keyboard is outside the editor, for example on a toolbar button. Keys that
/// type or move stay with the control, and so do Ctrl and Alt combinations in a text field.
unsafe extern "C" fn on_main_window_key_press(
    win: *mut GtkWidget,
    ev: *mut GdkEventKey,
    _data: gpointer,
) -> gboolean {
    let mut editor = std::ptr::null_mut();
    with_app(|app| editor = app.main_win.editor_tv);
    let focus = gtk_window_get_focus(win);
    if focus == editor {
        return GFALSE;
    }
    let (kv, st) = ((*ev).keyval, (*ev).state);
    let function_key = (0xFFBE..=0xFFC9).contains(&kv);
    let modifier = st & (1 << 2 | 1 << 3) != 0 || crate::platform::is_primary_mod(st);
    let is_a = |ty| !focus.is_null() && g_type_check_instance_is_a(focus as _, ty) != GFALSE;
    let in_text = is_a(gtk_entry_get_type()) || is_a(gtk_text_view_get_type());
    if function_key || modifier && !in_text {
        return run_shortcut(kv, st);
    }
    GFALSE
}

pub(crate) unsafe fn run_shortcut(kv: u32, st: u32) -> gboolean {
    if let Some(ks) = gdk_keyval_to_keystroke(kv, st) {
        let mut matched_cmd: Option<&'static str> = None;
        with_app(|app| {
            let ctx = WhenContext { debug_active: crate::gui::debug_ext::in_session(app), ..Default::default() };
            if let KeyResolveResult::Matched(cmd_id) = app.main_win.keymap.resolve(&[ks], &ctx) {
                matched_cmd = Some(cmd_id);
            }
        });
        if let Some(cmd_id) = matched_cmd {
            if cmd_id == "file.new" {
                handle_main_cmd(0);
                return GTRUE;
            }
            if cmd_id == "file.open" {
                handle_main_cmd(1);
                return GTRUE;
            }
            if cmd_id == "file.save" {
                handle_main_cmd(2);
                return GTRUE;
            }
            if crate::gui::ext::run(cmd_id) {
                return GTRUE;
            }
            let mut ran = false;
            with_app_mut(|app| {
                ran = execute_editor_command(app, cmd_id);
            });
            if ran {
                return GTRUE;
            }
        }
    }
    GFALSE
}

unsafe extern "C" fn on_editor_mark_set(
    buf: *mut GtkTextBuffer,
    _loc: *const GtkTextIter,
    mark: *mut libc::c_void,
    _data: gpointer,
) {
    if mark != gtk_text_buffer_get_insert(buf) {
        return;
    }
    let cur_line = current_cursor_line(buf);
    let prev_line = LAST_CURSOR_LINE.with(|c| c.get());
    if cur_line != prev_line {
        run_live_editor_check(buf);
    }
    update_bracket_highlight(buf);
    schedule_scroll_editor_cursor_into_view();
    with_app_mut(|app| crate::gui::ext::cursor_moved(app));
}

#[cfg(test)]
mod tests {
    use super::gdk_keyval_to_keystroke;
    use super::{filter_inactive_line_errors, fold_tr, line_char_range, normalize_tab_title};

    #[test]
    fn palette_search_ignores_turkish_i_forms() {
        assert_eq!(fold_tr("İzleme"), fold_tr("izleme"));
        assert_eq!(fold_tr("YIĞIN"), fold_tr("yığın"));
    }

    #[test]
    fn font_and_zoom_keys_resolve_on_us_and_turkish_layouts() {
        let (ctrl_shift, ctrl) = (0b101u32, 0b100u32);
        let ks = |kv, st| gdk_keyval_to_keystroke(kv, st).unwrap().to_string();
        // US: Ctrl+Shift+. is ">", Ctrl+Shift+, is "<". Turkish: ":" and ";".
        for (kv, want) in [(0x3E, "ctrl+shift+."), (0x3A, "ctrl+shift+."), (0x3C, "ctrl+shift+,"), (0x3B, "ctrl+shift+,")] {
            assert_eq!(ks(kv, ctrl_shift), want);
        }
        // Ctrl+"+" is Shift+4 on a Turkish keyboard, Ctrl+Shift+= on a US one: both are zoom.
        assert_eq!(ks(0x2B, ctrl_shift), "ctrl+shift++");
        assert_eq!(ks(0x5F, ctrl_shift), "ctrl+shift+-");
        assert_eq!(ks(0x2D, ctrl), "ctrl+-");
        // Block comment: Ctrl+Shift+/ is "?" on US keyboards, "/" (Shift+7) on Turkish ones.
        assert_eq!(ks(0x3F, ctrl_shift), "ctrl+shift+/");
        assert_eq!(ks(0x2F, ctrl_shift), "ctrl+shift+/");
        // AltGr (Ctrl+Alt on Windows) is never a shortcut.
        assert!(gdk_keyval_to_keystroke(0x5B, 0b1100).is_none());
    }

    #[test]
    fn normalize_tab_title_appends_asm_when_missing() {
        assert_eq!(normalize_tab_title("deneme"), Some("deneme.asm".to_string()));
        assert_eq!(normalize_tab_title("  deneme. "), Some("deneme.asm".to_string()));
        assert_eq!(normalize_tab_title("deneme.asm"), Some("deneme.asm".to_string()));
        assert_eq!(normalize_tab_title("deneme.ASM"), Some("deneme.ASM".to_string()));
        assert_eq!(normalize_tab_title("lib.inc"), Some("lib.inc".to_string()));
        assert_eq!(normalize_tab_title(""), None);
        assert_eq!(normalize_tab_title("..."), None);
    }

    #[test]
    fn line_char_range_finds_trimmed_span() {
        let src = "org 100h\n  mov ax, bad_sym\nhlt\n";
        assert_eq!(line_char_range(src, 1), Some((0, 8)));
        assert_eq!(line_char_range(src, 2), Some((11, 26)));
        assert_eq!(line_char_range(src, 3), Some((27, 30)));
        assert_eq!(line_char_range(src, 0), None);
        assert_eq!(line_char_range(src, 9), None);
    }

    #[test]
    fn suppresses_error_on_active_cursor_line() {
        let errs = vec![(2usize, "err2"), (5usize, "err5")];
        // While typing on line 2, line 2 error is hidden; line 5 remains visible.
        let active2 = filter_inactive_line_errors(&errs, 2, |e| e.0);
        assert_eq!(active2, vec![&(5, "err5")]);
        // After moving down to line 3, line 2 error becomes visible.
        let active3 = filter_inactive_line_errors(&errs, 3, |e| e.0);
        assert_eq!(active3, vec![&(2, "err2"), &(5, "err5")]);
    }
}

//! The editor tabs of the Options window: Editor, Appearance, Features and Shortcuts.

use crate::gui::edit_gtk::*;
use crate::gui::gtk_ffi::*;
use crate::gui::NativeGuiApp;
use retroproc_editor::CursorStyle;

pub struct OptionsUi {
    use_spaces: *mut GtkWidget,
    word_wrap: *mut GtkWidget,
    auto_indent: *mut GtkWidget,
    line_numbers: *mut GtkWidget,
    tab_size: *mut GtkWidget,
    ruler: *mut GtkWidget,
    large_paste: *mut GtkWidget,
    font_family: *mut GtkWidget,
    font_preview: *mut GtkWidget,
    font_size: *mut GtkWidget,
    zoom: *mut GtkWidget,
    line_spacing: *mut GtkWidget,
    letter_spacing: *mut GtkWidget,
    cursor: *mut GtkWidget,
    /// One check box per module setting, in the order of `ext::toggles()`.
    toggles: Vec<*mut GtkWidget>,
    preview_css: *mut GtkCssProvider,
}

pub unsafe fn append_page(nb: *mut GtkWidget, page: *mut GtkWidget, title: &str) {
    gtk_notebook_append_page(nb, page, new_label(title));
}

unsafe fn check(col: *mut GtkWidget, label: &str) -> *mut GtkWidget {
    let c = gtk_check_button_new_with_label(cstr(label).as_ptr());
    gtk_box_pack_start(col, c, GFALSE, GFALSE, 2);
    c
}

unsafe fn spin(grid: *mut GtkWidget, row: i32, label: &str, min: f64, max: f64) -> *mut GtkWidget {
    let s = gtk_spin_button_new_with_range(min, max, 1.0);
    gtk_grid_attach(grid, new_label(label), 0, row, 1, 1);
    gtk_grid_attach(grid, s, 1, row, 1, 1);
    s
}

fn page() -> (*mut GtkWidget, *mut GtkWidget) {
    unsafe {
        let col = gtk_box_new(GTK_ORIENTATION_VERTICAL, 6);
        gtk_container_set_border_width(col, 8);
        let grid = gtk_grid_new();
        gtk_grid_set_row_spacing(grid, 4);
        gtk_grid_set_column_spacing(grid, 8);
        (col, grid)
    }
}

pub unsafe fn build(nb: *mut GtkWidget) -> OptionsUi {
    // Editor
    let (col, grid) = page();
    let use_spaces = check(col, "Insert spaces instead of tabs");
    let word_wrap = check(col, "Wrap long lines");
    let auto_indent = check(col, "Keep the indent of the previous line");
    let line_numbers = check(col, "Show line numbers");
    gtk_box_pack_start(col, grid, GFALSE, GFALSE, 4);
    let tab_size = spin(grid, 0, "Tab width:", 1.0, 16.0);
    let ruler = spin(grid, 1, "Ruler column (0 = none):", 0.0, 200.0);
    let large_paste = spin(grid, 2, "Ask before pasting more than (KiB, 0 = never):", 0.0, 65536.0);
    append_page(nb, col, "Editor");

    // Appearance
    let (col, grid) = page();
    gtk_box_pack_start(col, grid, GFALSE, GFALSE, 4);
    let font_family = gtk_entry_new();
    gtk_widget_set_hexpand(font_family, GTRUE);
    gtk_grid_attach(grid, new_label("Font family:"), 0, 0, 1, 1);
    gtk_grid_attach(grid, font_family, 1, 0, 1, 1);
    let font_size = spin(grid, 1, "Font size:", 6.0, 48.0);
    let zoom = spin(grid, 2, "Zoom (%):", 50.0, 300.0);
    let line_spacing = spin(grid, 3, "Line spacing (px):", 0.0, 20.0);
    let letter_spacing = spin(grid, 4, "Letter spacing (px):", 0.0, 10.0);
    let cursor = gtk_combo_box_text_new();
    for name in ["Bar", "Block", "Underline"] {
        gtk_combo_box_text_append_text(cursor, cstr(name).as_ptr());
    }
    gtk_grid_attach(grid, new_label("Cursor:"), 0, 5, 1, 1);
    gtk_grid_attach(grid, cursor, 1, 5, 1, 1);
    let font_preview = new_label("mov ax, [bx+si]   ; çğıöşü ÇĞİÖŞÜ 0123456789");
    gtk_widget_set_name(font_preview, cstr("emu8086-font-preview").as_ptr());
    gtk_label_set_xalign(font_preview, 0.0);
    gtk_label_set_selectable(font_preview, GFALSE);
    gtk_box_pack_start(col, font_preview, GFALSE, GFALSE, 6);
    let hint = new_label("A font that is not installed is replaced by the next one in the list, and finally by the system monospace font. Separate several names with commas.");
    gtk_label_set_xalign(hint, 0.0);
    gtk_label_set_line_wrap(hint, GTRUE);
    gtk_box_pack_start(col, hint, GFALSE, GFALSE, 2);
    append_page(nb, col, "Appearance");
    let preview_css = gtk_css_provider_new();
    let screen = gdk_screen_get_default();
    if !screen.is_null() {
        gtk_style_context_add_provider_for_screen(screen, preview_css as *mut libc::c_void, GTK_STYLE_PROVIDER_PRIORITY_USER);
    }
    connect_signal(
        font_family,
        "changed",
        std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(on_font_changed),
        preview_css as gpointer,
    );

    // Features: every on/off setting of every module, whatever it is called.
    let col = gtk_box_new(GTK_ORIENTATION_VERTICAL, 4);
    gtk_container_set_border_width(col, 8);
    let toggles = crate::gui::ext::toggles().map(|t| check(col, t.label)).collect();
    let sw = gtk_scrolled_window_new(std::ptr::null_mut(), std::ptr::null_mut());
    gtk_scrolled_window_set_policy(sw, GTK_POLICY_NEVER, GTK_POLICY_AUTOMATIC);
    gtk_container_add(sw, col);
    append_page(nb, sw, "Features");

    // Shortcuts
    let (col, _) = page();
    gtk_box_pack_start(col, new_label("Every command can be given another shortcut."), GFALSE, GFALSE, 4);
    let b = new_button("Keyboard Shortcuts...");
    connect_signal(
        b,
        "clicked",
        std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(on_open_keys),
        std::ptr::null_mut(),
    );
    gtk_box_pack_start(col, b, GFALSE, GFALSE, 4);
    append_page(nb, col, "Shortcuts");

    OptionsUi {
        use_spaces,
        word_wrap,
        auto_indent,
        line_numbers,
        tab_size,
        ruler,
        large_paste,
        font_family,
        font_preview,
        font_size,
        zoom,
        line_spacing,
        letter_spacing,
        cursor,
        toggles,
        preview_css,
    }
}

unsafe extern "C" fn on_open_keys(_w: *mut GtkWidget, _d: gpointer) {
    crate::gui::edit_keys::open();
}

unsafe extern "C" fn on_font_changed(entry: *mut GtkWidget, css: gpointer) {
    let css = css as *mut GtkCssProvider;
    let text = format!(
        "#emu8086-font-preview {{ font-family: {}; }}",
        retroproc_editor::settings::css_font_stack(&get_entry_text(entry))
    );
    gtk_css_provider_load_from_data(css, cstr(&text).as_ptr(), -1, std::ptr::null_mut());
}

unsafe fn set_check(w: *mut GtkWidget, on: bool) {
    gtk_toggle_button_set_active(w, if on { GTRUE } else { GFALSE });
}

unsafe fn is_checked(w: *mut GtkWidget) -> bool {
    gtk_toggle_button_get_active(w) != 0
}

/// Shows the current settings in the widgets (called when the window opens).
pub unsafe fn load(app: &mut NativeGuiApp) {
    let o = &app.tools.edit_opts;
    let st = &app.main_win.settings;
    set_check(o.use_spaces, st.use_spaces);
    set_check(o.word_wrap, st.word_wrap);
    set_check(o.auto_indent, st.auto_indent);
    set_check(o.line_numbers, st.line_numbers);
    gtk_spin_button_set_value(o.tab_size, st.tab_size as f64);
    gtk_spin_button_set_value(o.ruler, st.ruler_column as f64);
    gtk_spin_button_set_value(o.large_paste, st.large_paste_kb as f64);
    set_entry_text(o.font_family, &st.font_family);
    gtk_spin_button_set_value(o.font_size, st.font_size as f64);
    gtk_spin_button_set_value(o.zoom, st.zoom_percent as f64);
    gtk_spin_button_set_value(o.line_spacing, st.line_spacing as f64);
    gtk_spin_button_set_value(o.letter_spacing, st.letter_spacing as f64);
    gtk_combo_box_set_active(
        o.cursor,
        match st.cursor_style {
            CursorStyle::Bar => 0,
            CursorStyle::Block => 1,
            CursorStyle::Underline => 2,
        },
    );
    for (t, w) in crate::gui::ext::toggles().zip(&o.toggles) {
        set_check(*w, st.toggles.get(t.key).copied().unwrap_or(t.default));
    }
    on_font_changed(o.font_family, o.preview_css as gpointer);
    let _ = o.font_preview;
}

/// Takes the widgets' values as the settings and puts them in effect (Save Options).
pub unsafe fn apply(app: &mut NativeGuiApp) {
    let o = &app.tools.edit_opts;
    let st = &mut app.main_win.settings;
    st.use_spaces = is_checked(o.use_spaces);
    st.word_wrap = is_checked(o.word_wrap);
    st.auto_indent = is_checked(o.auto_indent);
    st.line_numbers = is_checked(o.line_numbers);
    st.tab_size = gtk_spin_button_get_value(o.tab_size) as usize;
    st.ruler_column = gtk_spin_button_get_value(o.ruler) as u32;
    st.large_paste_kb = gtk_spin_button_get_value(o.large_paste) as u32;
    st.font_family = get_entry_text(o.font_family);
    st.font_size = gtk_spin_button_get_value(o.font_size) as u32;
    st.zoom_percent = gtk_spin_button_get_value(o.zoom) as u32;
    st.line_spacing = gtk_spin_button_get_value(o.line_spacing) as u32;
    st.letter_spacing = gtk_spin_button_get_value(o.letter_spacing) as u32;
    st.cursor_style = match gtk_combo_box_get_active(o.cursor) {
        1 => CursorStyle::Block,
        2 => CursorStyle::Underline,
        _ => CursorStyle::Bar,
    };
    for (t, w) in crate::gui::ext::toggles().zip(&o.toggles) {
        // Only the settings that differ from their default are stored.
        if is_checked(*w) == t.default {
            st.toggles.remove(t.key);
        } else {
            st.toggles.insert(t.key.to_string(), !t.default);
        }
    }
    st.sanitize();
    app.main_win.apply_zoom_css();
    crate::gui::edit_ext::apply_view(&app.main_win);
    app.main_win.update_editor_status();
    crate::gui::session::write_settings(&app.main_win.settings);
}

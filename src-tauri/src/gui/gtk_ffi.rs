#![allow(dead_code, non_camel_case_types, non_upper_case_globals)]

use libc::{c_char, c_double, c_int, c_long, c_uint, c_ulong, c_void};
use std::ffi::{CStr, CString};

pub type GtkWidget = c_void;
pub type GtkWindow = c_void;
pub type GtkContainer = c_void;
pub type GtkBox = c_void;
pub type GtkGrid = c_void;
pub type GtkLabel = c_void;
pub type GtkButton = c_void;
pub type GtkToggleButton = c_void;
pub type GtkEntry = c_void;
pub type GtkTextView = c_void;
pub type GtkTextBuffer = c_void;
pub type GtkTextTag = c_void;
pub type GtkMenuBar = c_void;
pub type GtkMenu = c_void;
pub type GtkMenuItem = c_void;
pub type GtkMenuShell = c_void;
pub type GtkScrolledWindow = c_void;
pub type GtkFrame = c_void;
pub type GtkRange = c_void;
pub type GtkScale = c_void;
pub type GtkCssProvider = c_void;
pub type GtkStyleContext = c_void;
pub type GdkScreen = c_void;
pub type GdkWindow = c_void;
pub type GObject = c_void;
pub type cairo_t = c_void;

#[repr(C)]
#[derive(Default)]
pub struct cairo_text_extents_t {
    pub x_bearing: c_double,
    pub y_bearing: c_double,
    pub width: c_double,
    pub height: c_double,
    pub x_advance: c_double,
    pub y_advance: c_double,
}
pub type cairo_surface_t = c_void;
pub type gboolean = c_int;
pub type gpointer = *mut c_void;
pub type GCallback = unsafe extern "C" fn();

pub const GFALSE: gboolean = 0;
pub const GTRUE: gboolean = 1;

pub const GTK_WINDOW_TOPLEVEL: c_int = 0;
pub const GTK_ORIENTATION_HORIZONTAL: c_int = 0;
pub const GTK_ORIENTATION_VERTICAL: c_int = 1;
pub const GTK_POLICY_AUTOMATIC: c_int = 1;
pub const GTK_POLICY_NEVER: c_int = 2;
pub const GTK_POLICY_EXTERNAL: c_int = 3;
pub const GTK_JUSTIFY_RIGHT: c_int = 1;
pub const PANGO_UNDERLINE_ERROR: c_int = 4;
pub const GTK_WRAP_NONE: c_int = 0;
pub const GTK_WRAP_WORD_CHAR: c_int = 3;
pub const GTK_STYLE_PROVIDER_PRIORITY_APPLICATION: c_uint = 600;
pub const GTK_STYLE_PROVIDER_PRIORITY_USER: c_uint = 800;

pub const CAIRO_FORMAT_ARGB32: c_int = 0;
pub const CAIRO_FONT_SLANT_NORMAL: c_int = 0;
pub const CAIRO_FONT_WEIGHT_NORMAL: c_int = 0;
pub const CAIRO_FONT_WEIGHT_BOLD: c_int = 1;

pub const GDK_BUTTON_PRESS: c_int = 4;
pub const GDK_2BUTTON_PRESS: c_int = 5;
pub const GDK_BUTTON_PRESS_MASK: c_int = 1 << 8;
pub const GDK_KEY_PRESS_MASK: c_int = 1 << 10;
pub const GDK_SCROLL_MASK: c_int = 1 << 21;
pub const GDK_SCROLL_UP: c_int = 0;
pub const GDK_SCROLL_DOWN: c_int = 1;

pub const GTK_FILE_CHOOSER_ACTION_OPEN: c_int = 0;
pub const GTK_FILE_CHOOSER_ACTION_SAVE: c_int = 1;
pub const GTK_FILE_CHOOSER_ACTION_SELECT_FOLDER: c_int = 2;
pub const GTK_RESPONSE_ACCEPT: c_int = -3;
pub const GTK_RESPONSE_CANCEL: c_int = -6;
pub const GTK_PRINT_OPERATION_ACTION_PRINT_DIALOG: c_int = 0;

#[repr(C)]
pub struct GtkTextIter {
    pub dummy1: *mut c_void,
    pub dummy2: *mut c_void,
    pub dummy3: c_int,
    pub dummy4: c_int,
    pub dummy5: c_int,
    pub dummy6: c_int,
    pub dummy7: c_int,
    pub dummy8: c_int,
    pub dummy9: *mut c_void,
    pub dummy10: *mut c_void,
    pub dummy11: c_int,
    pub dummy12: c_int,
    pub dummy13: c_int,
    pub dummy14: *mut c_void,
}

impl Default for GtkTextIter {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
pub struct GdkEventButton {
    pub event_type: c_int,
    pub window: *mut GdkWindow,
    pub send_event: i8,
    pub time: u32,
    pub x: c_double,
    pub y: c_double,
    pub axes: *mut c_double,
    pub state: c_uint,
    pub button: c_uint,
    pub device: *mut c_void,
    pub x_root: c_double,
    pub y_root: c_double,
}

#[repr(C)]
pub struct GdkEventScroll {
    pub event_type: c_int,
    pub window: *mut GdkWindow,
    pub send_event: i8,
    pub time: u32,
    pub x: c_double,
    pub y: c_double,
    pub state: c_uint,
    pub direction: c_int,
    pub device: *mut c_void,
    pub x_root: c_double,
    pub y_root: c_double,
    pub delta_x: c_double,
    pub delta_y: c_double,
}

#[repr(C)]
pub struct GdkEventKey {
    pub event_type: c_int,
    pub window: *mut GdkWindow,
    pub send_event: i8,
    pub time: u32,
    pub state: c_uint,
    pub keyval: c_uint,
    pub length: c_int,
    pub string: *mut c_char,
    pub hardware_keycode: u16,
    pub group: u8,
    pub is_modifier: c_uint,
}

#[link(name = "gtk-3")]
extern "C" {
    pub fn gtk_init(argc: *mut c_int, argv: *mut *mut *mut c_char);
    pub fn gtk_init_check(argc: *mut c_int, argv: *mut *mut *mut c_char) -> gboolean;
    pub fn gtk_main();
    pub fn gtk_main_quit();
    pub fn gtk_events_pending() -> gboolean;
    pub fn gtk_main_iteration_do(blocking: gboolean) -> gboolean;

    pub fn gtk_window_new(win_type: c_int) -> *mut GtkWidget;
    #[link_name = "gtk_window_set_title"]
    pub fn gtk_window_set_title_raw(window: *mut GtkWindow, title: *const c_char);
    pub fn gtk_window_set_default_size(window: *mut GtkWindow, width: c_int, height: c_int);
    pub fn gtk_window_resize(window: *mut GtkWindow, width: c_int, height: c_int);
    pub fn gtk_window_move(window: *mut GtkWindow, x: c_int, y: c_int);
    pub fn gtk_window_set_titlebar(window: *mut GtkWindow, titlebar: *mut GtkWidget);
    pub fn gtk_window_set_decorated(window: *mut GtkWindow, setting: gboolean);
    pub fn gtk_window_set_resizable(window: *mut GtkWindow, resizable: gboolean);
    pub fn gtk_window_iconify(window: *mut GtkWindow);
    pub fn gtk_window_deiconify(window: *mut GtkWindow);
    pub fn gtk_window_maximize(window: *mut GtkWindow);
    pub fn gtk_window_unmaximize(window: *mut GtkWindow);
    pub fn gtk_window_present(window: *mut GtkWindow);
    pub fn gtk_window_begin_move_drag(
        window: *mut GtkWindow,
        button: c_int,
        root_x: c_int,
        root_y: c_int,
        timestamp: u32,
    );

    pub fn gtk_widget_show(widget: *mut GtkWidget);
    pub fn gtk_widget_show_all(widget: *mut GtkWidget);
    pub fn gtk_widget_hide(widget: *mut GtkWidget);
    pub fn gtk_widget_destroy(widget: *mut GtkWidget);
    pub fn gtk_widget_get_visible(widget: *mut GtkWidget) -> gboolean;
    pub fn gtk_widget_set_size_request(widget: *mut GtkWidget, width: c_int, height: c_int);
    pub fn gtk_widget_get_allocated_width(widget: *mut GtkWidget) -> c_int;
    pub fn gtk_widget_get_allocated_height(widget: *mut GtkWidget) -> c_int;
    pub fn gtk_widget_queue_draw(widget: *mut GtkWidget);
    pub fn gtk_widget_draw(widget: *mut GtkWidget, cr: *mut cairo_t);
    pub fn gtk_widget_set_sensitive(widget: *mut GtkWidget, sensitive: gboolean);
    #[link_name = "gtk_widget_set_tooltip_text"]
    pub fn gtk_widget_set_tooltip_text_raw(widget: *mut GtkWidget, text: *const c_char);
    pub fn gtk_widget_add_events(widget: *mut GtkWidget, events: c_int);
    pub fn gtk_widget_set_can_focus(widget: *mut GtkWidget, can_focus: gboolean);
    pub fn gtk_widget_grab_focus(widget: *mut GtkWidget);
    pub fn gtk_widget_set_hexpand(widget: *mut GtkWidget, expand: gboolean);
    pub fn gtk_widget_set_vexpand(widget: *mut GtkWidget, expand: gboolean);
    pub fn gtk_widget_set_halign(widget: *mut GtkWidget, align: c_int);
    pub fn gtk_widget_set_valign(widget: *mut GtkWidget, align: c_int);
    pub fn gtk_widget_set_margin_start(widget: *mut GtkWidget, margin: c_int);
    pub fn gtk_widget_set_margin_end(widget: *mut GtkWidget, margin: c_int);
    pub fn gtk_widget_set_margin_top(widget: *mut GtkWidget, margin: c_int);
    pub fn gtk_widget_set_margin_bottom(widget: *mut GtkWidget, margin: c_int);
    pub fn gtk_widget_get_style_context(widget: *mut GtkWidget) -> *mut GtkStyleContext;
    pub fn gtk_widget_hide_on_delete(widget: *mut GtkWidget) -> gboolean;
    pub fn gtk_widget_set_name(widget: *mut GtkWidget, name: *const c_char);

    pub fn gtk_style_context_add_class(ctx: *mut GtkStyleContext, class_name: *const c_char);
    pub fn gtk_style_context_remove_class(ctx: *mut GtkStyleContext, class_name: *const c_char);
    pub fn gtk_style_context_add_provider_for_screen(
        screen: *mut GdkScreen,
        provider: *mut c_void,
        priority: c_uint,
    );

    pub fn gtk_css_provider_new() -> *mut GtkCssProvider;
    pub fn gtk_css_provider_load_from_data(
        provider: *mut GtkCssProvider,
        data: *const c_char,
        length: c_long,
        error: *mut *mut c_void,
    ) -> gboolean;

    pub fn gtk_container_add(container: *mut GtkContainer, widget: *mut GtkWidget);
    pub fn gtk_container_remove(container: *mut GtkContainer, widget: *mut GtkWidget);
    pub fn gtk_container_set_border_width(container: *mut GtkContainer, border_width: c_uint);
    pub fn gtk_container_get_children(container: *mut GtkContainer) -> *mut GList;

    pub fn gtk_box_new(orientation: c_int, spacing: c_int) -> *mut GtkWidget;
    pub fn gtk_box_pack_start(
        box_w: *mut GtkBox,
        child: *mut GtkWidget,
        expand: gboolean,
        fill: gboolean,
        padding: c_uint,
    );
    pub fn gtk_box_pack_end(
        box_w: *mut GtkBox,
        child: *mut GtkWidget,
        expand: gboolean,
        fill: gboolean,
        padding: c_uint,
    );

    pub fn gtk_grid_new() -> *mut GtkWidget;
    pub fn gtk_grid_attach(
        grid: *mut GtkGrid,
        child: *mut GtkWidget,
        left: c_int,
        top: c_int,
        width: c_int,
        height: c_int,
    );
    pub fn gtk_grid_set_row_spacing(grid: *mut GtkGrid, spacing: c_uint);
    pub fn gtk_grid_set_column_spacing(grid: *mut GtkGrid, spacing: c_uint);

    pub fn gtk_event_box_new() -> *mut GtkWidget;
    #[link_name = "gtk_frame_new"]
    pub fn gtk_frame_new_raw(label: *const c_char) -> *mut GtkWidget;
    pub fn gtk_separator_new(orientation: c_int) -> *mut GtkWidget;
    pub fn gtk_drawing_area_new() -> *mut GtkWidget;

    pub fn gtk_scrolled_window_new(hadj: *mut c_void, vadj: *mut c_void) -> *mut GtkWidget;
    pub fn gtk_scrolled_window_set_overlay_scrolling(sw: *mut GtkWidget, overlay: gboolean);
    pub fn gtk_scrolled_window_set_policy(
        sw: *mut GtkScrolledWindow,
        hpolicy: c_int,
        vpolicy: c_int,
    );
    pub fn gtk_scrolled_window_get_vadjustment(sw: *mut GtkScrolledWindow) -> *mut c_void;
    pub fn gtk_adjustment_set_value(adj: *mut c_void, value: c_double);
    pub fn gtk_adjustment_get_value(adj: *mut c_void) -> c_double;
    pub fn gtk_adjustment_get_page_size(adj: *mut c_void) -> c_double;

    #[link_name = "gtk_label_new"]
    pub fn gtk_label_new_raw(str_val: *const c_char) -> *mut GtkWidget;
    #[link_name = "gtk_label_set_text"]
    pub fn gtk_label_set_text_raw(label: *mut GtkLabel, str_val: *const c_char);
    pub fn gtk_label_set_xalign(label: *mut GtkLabel, xalign: f32);
    pub fn gtk_label_set_selectable(label: *mut GtkLabel, setting: gboolean);

    pub fn gtk_button_new() -> *mut GtkWidget;
    #[link_name = "gtk_button_new_with_label"]
    pub fn gtk_button_new_with_label_raw(label: *const c_char) -> *mut GtkWidget;
    #[link_name = "gtk_button_set_label"]
    pub fn gtk_button_set_label_raw(button: *mut GtkButton, label: *const c_char);

    #[link_name = "gtk_check_button_new_with_label"]
    pub fn gtk_check_button_new_with_label_raw(label: *const c_char) -> *mut GtkWidget;
    pub fn gtk_toggle_button_get_active(btn: *mut GtkToggleButton) -> gboolean;
    pub fn gtk_toggle_button_set_active(btn: *mut GtkToggleButton, active: gboolean);

    pub fn gtk_combo_box_text_new() -> *mut GtkWidget;
    #[link_name = "gtk_combo_box_text_append_text"]
    pub fn gtk_combo_box_text_append_text_raw(combo: *mut GtkWidget, text: *const c_char);
    pub fn gtk_combo_box_get_active(combo: *mut GtkWidget) -> c_int;
    pub fn gtk_combo_box_set_active(combo: *mut GtkWidget, index_: c_int);

    pub fn gtk_entry_new() -> *mut GtkWidget;
    pub fn gtk_entry_set_text(entry: *mut GtkEntry, text: *const c_char);
    pub fn gtk_entry_get_text(entry: *mut GtkEntry) -> *const c_char;
    pub fn gtk_entry_set_width_chars(entry: *mut GtkEntry, n_chars: c_int);
    pub fn gtk_entry_set_max_length(entry: *mut GtkEntry, max: c_int);
    #[link_name = "gtk_entry_set_placeholder_text"]
    pub fn gtk_entry_set_placeholder_text_raw(entry: *mut GtkEntry, text: *const c_char);
    pub fn gtk_editable_set_editable(editable: *mut c_void, is_editable: gboolean);
    pub fn gtk_editable_select_region(editable: *mut c_void, start_pos: c_int, end_pos: c_int);

    pub fn gtk_text_view_new() -> *mut GtkWidget;
    pub fn gtk_text_view_get_buffer(tv: *mut GtkTextView) -> *mut GtkTextBuffer;
    pub fn gtk_text_view_set_editable(tv: *mut GtkTextView, setting: gboolean);
    pub fn gtk_text_view_set_cursor_visible(tv: *mut GtkTextView, setting: gboolean);
    pub fn gtk_text_view_set_monospace(tv: *mut GtkTextView, monospace: gboolean);
    pub fn gtk_text_view_set_wrap_mode(tv: *mut GtkTextView, wrap_mode: c_int);
    pub fn gtk_text_view_set_justification(tv: *mut GtkTextView, justification: c_int);
    pub fn gtk_text_view_set_left_margin(tv: *mut GtkTextView, left_margin: c_int);
    pub fn gtk_text_view_set_right_margin(tv: *mut GtkTextView, right_margin: c_int);

    pub fn gtk_text_buffer_set_text(buf: *mut GtkTextBuffer, text: *const c_char, len: c_int);
    pub fn gtk_text_buffer_insert(
        buf: *mut GtkTextBuffer,
        iter: *mut GtkTextIter,
        text: *const c_char,
        len: c_int,
    );
    pub fn gtk_text_buffer_delete(
        buf: *mut GtkTextBuffer,
        start: *mut GtkTextIter,
        end: *mut GtkTextIter,
    );
    pub fn gtk_text_buffer_begin_user_action(buf: *mut GtkTextBuffer);
    pub fn gtk_text_buffer_end_user_action(buf: *mut GtkTextBuffer);
    pub fn gtk_text_buffer_get_start_iter(buf: *mut GtkTextBuffer, iter: *mut GtkTextIter);
    pub fn gtk_text_buffer_get_end_iter(buf: *mut GtkTextBuffer, iter: *mut GtkTextIter);
    pub fn gtk_text_buffer_get_text(
        buf: *mut GtkTextBuffer,
        start: *const GtkTextIter,
        end: *const GtkTextIter,
        include_hidden: gboolean,
    ) -> *mut c_char;
    pub fn gtk_text_buffer_create_tag(
        buf: *mut GtkTextBuffer,
        tag_name: *const c_char,
        first_property_name: *const c_char,
        ...
    ) -> *mut GtkTextTag;
    pub fn gtk_text_buffer_remove_all_tags(
        buf: *mut GtkTextBuffer,
        start: *const GtkTextIter,
        end: *const GtkTextIter,
    );
    pub fn gtk_text_buffer_remove_tag_by_name(
        buf: *mut GtkTextBuffer,
        name: *const c_char,
        start: *const GtkTextIter,
        end: *const GtkTextIter,
    );
    pub fn gtk_text_iter_forward_to_line_end(iter: *mut GtkTextIter) -> gboolean;
    pub fn gtk_text_buffer_apply_tag_by_name(
        buf: *mut GtkTextBuffer,
        name: *const c_char,
        start: *const GtkTextIter,
        end: *const GtkTextIter,
    );
    pub fn gtk_text_buffer_get_iter_at_offset(
        buf: *mut GtkTextBuffer,
        iter: *mut GtkTextIter,
        char_offset: c_int,
    );
    pub fn gtk_text_buffer_get_iter_at_line(
        buf: *mut GtkTextBuffer,
        iter: *mut GtkTextIter,
        line_number: c_int,
    );
    pub fn gtk_text_buffer_select_range(
        buf: *mut GtkTextBuffer,
        ins: *const GtkTextIter,
        bound: *const GtkTextIter,
    );
    pub fn gtk_text_buffer_get_selection_bounds(
        buf: *mut GtkTextBuffer,
        start: *mut GtkTextIter,
        end: *mut GtkTextIter,
    ) -> gboolean;
    pub fn gtk_text_view_scroll_to_iter(
        tv: *mut GtkTextView,
        iter: *mut GtkTextIter,
        within_margin: c_double,
        use_align: gboolean,
        xalign: c_double,
        yalign: c_double,
    ) -> gboolean;
    pub fn gtk_text_view_scroll_to_mark(
        tv: *mut GtkTextView,
        mark: *mut c_void,
        within_margin: c_double,
        use_align: gboolean,
        xalign: c_double,
        yalign: c_double,
    );
    pub fn gtk_text_buffer_get_insert(buf: *mut GtkTextBuffer) -> *mut c_void;
    pub fn gtk_text_buffer_get_iter_at_mark(
        buf: *mut GtkTextBuffer,
        iter: *mut GtkTextIter,
        mark: *mut c_void,
    );
    pub fn gtk_text_iter_get_line(iter: *const GtkTextIter) -> c_int;
    pub fn gtk_text_iter_get_offset(iter: *const GtkTextIter) -> c_int;

    pub fn gtk_menu_bar_new() -> *mut GtkWidget;
    pub fn gtk_menu_new() -> *mut GtkWidget;
    #[link_name = "gtk_menu_item_new_with_label"]
    pub fn gtk_menu_item_new_with_label_raw(label: *const c_char) -> *mut GtkWidget;
    pub fn gtk_separator_menu_item_new() -> *mut GtkWidget;
    pub fn gtk_menu_item_set_submenu(item: *mut GtkMenuItem, submenu: *mut GtkWidget);
    pub fn gtk_menu_shell_append(shell: *mut GtkMenuShell, child: *mut GtkWidget);

    pub fn gtk_scale_new_with_range(
        orientation: c_int,
        min: c_double,
        max: c_double,
        step: c_double,
    ) -> *mut GtkWidget;
    pub fn gtk_range_get_value(range: *mut GtkRange) -> c_double;
    pub fn gtk_range_set_value(range: *mut GtkRange, value: c_double);
    pub fn gtk_scale_set_draw_value(scale: *mut GtkScale, draw_value: gboolean);

    pub fn gtk_file_chooser_dialog_new(
        title: *const c_char,
        parent: *mut GtkWindow,
        action: c_int,
        first_button_text: *const c_char,
        ...
    ) -> *mut GtkWidget;
    pub fn gtk_file_chooser_get_filename(chooser: *mut c_void) -> *mut c_char;
    pub fn gtk_file_chooser_set_current_name(chooser: *mut c_void, name: *const c_char);
    pub fn gtk_file_chooser_set_do_overwrite_confirmation(chooser: *mut c_void, confirm: gboolean);
    pub fn gtk_dialog_run(dialog: *mut c_void) -> c_int;
    #[link_name = "gtk_dialog_add_button"]
    pub fn gtk_dialog_add_button_raw(dialog: *mut c_void, text: *const c_char, response_id: c_int) -> *mut GtkWidget;
    pub fn gtk_message_dialog_new(
        parent: *mut GtkWindow,
        flags: c_int,
        msg_type: c_int,
        buttons: c_int,
        message_format: *const c_char,
        ...
    ) -> *mut GtkWidget;
    pub fn gtk_print_operation_new() -> *mut c_void;
    pub fn gtk_print_operation_set_n_pages(op: *mut c_void, n_pages: c_int);
    pub fn gtk_print_operation_set_job_name(op: *mut c_void, job_name: *const c_char);
    pub fn gtk_print_operation_run(
        op: *mut c_void,
        action: c_int,
        parent: *mut GtkWindow,
        error: *mut *mut c_void,
    ) -> c_int;
    pub fn gtk_print_context_get_cairo_context(context: *mut c_void) -> *mut cairo_t;
    pub fn gtk_print_context_get_height(context: *mut c_void) -> c_double;
}

pub unsafe fn show_info_dialog(parent: *mut GtkWindow, title: &str, message: &str) {
    let fmt = cstr("%s");
    let msg = cstr(&crate::i18n::t_dyn(message));
    let ttl = cstr(title);
    // GTK_DIALOG_MODAL = 1, GTK_MESSAGE_INFO = 0, GTK_BUTTONS_OK = 1
    let dlg = gtk_message_dialog_new(parent, 1, 0, 1, fmt.as_ptr(), msg.as_ptr());
    gtk_window_set_title(dlg, ttl.as_ptr());
    gtk_dialog_run(dlg);
    gtk_widget_destroy(dlg);
}

pub unsafe fn show_error_dialog(parent: *mut GtkWindow, title: &str, message: &str) {
    let fmt = cstr("%s");
    let msg = cstr(&crate::i18n::t_dyn(message));
    let ttl = cstr(title);
    // GTK_DIALOG_MODAL = 1, GTK_MESSAGE_ERROR = 3, GTK_BUTTONS_OK = 1
    let dlg = gtk_message_dialog_new(parent, 1, 3, 1, fmt.as_ptr(), msg.as_ptr());
    gtk_window_set_title(dlg, ttl.as_ptr());
    gtk_dialog_run(dlg);
    gtk_widget_destroy(dlg);
}

/// Modal question with custom buttons `(label, response)`. Returns the response, or -1 when the
/// dialog was closed without a choice.
pub unsafe fn ask_dialog(parent: *mut GtkWindow, title: &str, message: &str, buttons: &[(&str, c_int)]) -> c_int {
    let fmt = cstr("%s");
    let msg = cstr(&crate::i18n::t_dyn(message));
    // GTK_DIALOG_MODAL = 1, GTK_MESSAGE_QUESTION = 2, GTK_BUTTONS_NONE = 0
    let dlg = gtk_message_dialog_new(parent, 1, 2, 0, fmt.as_ptr(), msg.as_ptr());
    gtk_window_set_title(dlg, cstr(title).as_ptr());
    for (label, id) in buttons {
        gtk_dialog_add_button(dlg, cstr(label).as_ptr(), *id);
    }
    let r = gtk_dialog_run(dlg);
    gtk_widget_destroy(dlg);
    if buttons.iter().any(|(_, id)| *id == r) { r } else { -1 }
}

#[link(name = "gdk-3")]
extern "C" {
    pub fn gdk_screen_get_default() -> *mut GdkScreen;
    pub fn gdk_screen_get_width(screen: *mut GdkScreen) -> c_int;
    pub fn gdk_screen_get_height(screen: *mut GdkScreen) -> c_int;
}

pub unsafe fn screen_work_area() -> (i32, i32) {
    let screen = gdk_screen_get_default();
    if screen.is_null() {
        return (1600, 900);
    }
    let w = gdk_screen_get_width(screen);
    let h = gdk_screen_get_height(screen);
    if w >= 800 && h >= 600 {
        (w as i32, h as i32)
    } else {
        (1600, 900)
    }
}

#[link(name = "gobject-2.0")]
extern "C" {
    pub fn g_signal_connect_data(
        instance: *mut GObject,
        detailed_signal: *const c_char,
        c_handler: GCallback,
        data: gpointer,
        destroy_data: *mut c_void,
        connect_flags: c_int,
    ) -> c_ulong;
}

#[repr(C)]
pub struct GList {
    pub data: gpointer,
    pub next: *mut GList,
    pub prev: *mut GList,
}

#[link(name = "glib-2.0")]
extern "C" {
    pub fn g_free(mem: gpointer);
    pub fn g_list_free(list: *mut GList);
    pub fn g_timeout_add(
        interval: c_uint,
        function: unsafe extern "C" fn(gpointer) -> gboolean,
        data: gpointer,
    ) -> c_uint;
    pub fn g_idle_add(
        function: unsafe extern "C" fn(gpointer) -> gboolean,
        data: gpointer,
    ) -> c_uint;
    pub fn g_source_remove(tag: c_uint) -> gboolean;
}

#[link(name = "cairo")]
extern "C" {
    pub fn cairo_image_surface_create(
        format: c_int,
        width: c_int,
        height: c_int,
    ) -> *mut cairo_surface_t;
    pub fn cairo_surface_write_to_png(
        surface: *mut cairo_surface_t,
        filename: *const c_char,
    ) -> c_int;
    pub fn cairo_surface_destroy(surface: *mut cairo_surface_t);
    pub fn cairo_create(target: *mut cairo_surface_t) -> *mut cairo_t;
    pub fn cairo_destroy(cr: *mut cairo_t);
    pub fn cairo_set_source_rgb(cr: *mut cairo_t, r: c_double, g: c_double, b: c_double);
    pub fn cairo_set_source_rgba(
        cr: *mut cairo_t,
        r: c_double,
        g: c_double,
        b: c_double,
        a: c_double,
    );
    pub fn cairo_rectangle(
        cr: *mut cairo_t,
        x: c_double,
        y: c_double,
        w: c_double,
        h: c_double,
    );
    pub fn cairo_fill(cr: *mut cairo_t);
    pub fn cairo_stroke(cr: *mut cairo_t);
    pub fn cairo_paint(cr: *mut cairo_t);
    pub fn cairo_move_to(cr: *mut cairo_t, x: c_double, y: c_double);
    pub fn cairo_line_to(cr: *mut cairo_t, x: c_double, y: c_double);
    pub fn cairo_arc(
        cr: *mut cairo_t,
        xc: c_double,
        yc: c_double,
        radius: c_double,
        angle1: c_double,
        angle2: c_double,
    );
    pub fn cairo_set_line_width(cr: *mut cairo_t, width: c_double);
    pub fn cairo_select_font_face(
        cr: *mut cairo_t,
        family: *const c_char,
        slant: c_int,
        weight: c_int,
    );
    pub fn cairo_set_font_size(cr: *mut cairo_t, size: c_double);
    pub fn cairo_show_text(cr: *mut cairo_t, utf8: *const c_char);
    pub fn cairo_text_extents(
        cr: *mut cairo_t,
        utf8: *const c_char,
        extents: *mut cairo_text_extents_t,
    );
    pub fn cairo_save(cr: *mut cairo_t);
    pub fn cairo_restore(cr: *mut cairo_t);
    pub fn cairo_translate(cr: *mut cairo_t, tx: c_double, ty: c_double);
}

#[inline]
pub fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_else(|_| CString::new("").unwrap())
}

pub unsafe fn add_class(widget: *mut GtkWidget, class_name: &str) {
    let ctx = gtk_widget_get_style_context(widget);
    let c = cstr(class_name);
    gtk_style_context_add_class(ctx, c.as_ptr());
}

pub unsafe fn set_label_text(label: *mut GtkWidget, text: &str) {
    let c = cstr(text);
    gtk_label_set_text(label, c.as_ptr());
}

pub unsafe fn set_entry_text(entry: *mut GtkWidget, text: &str) {
    let c = cstr(text);
    gtk_entry_set_text(entry, c.as_ptr());
}

pub unsafe fn get_entry_text(entry: *mut GtkWidget) -> String {
    let p = gtk_entry_get_text(entry);
    if p.is_null() {
        String::new()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

pub unsafe fn set_text_view_text(tv: *mut GtkWidget, text: &str) {
    let buf = gtk_text_view_get_buffer(tv);
    let c = cstr(text);
    gtk_text_buffer_set_text(buf, c.as_ptr(), -1);
}

/// Incrementally applies `new_text` to `tv` by deleting and inserting only the changed span,
/// preserving scroll position and avoiding full-buffer resets.
pub unsafe fn apply_text_view_diff(tv: *mut GtkWidget, new_text: &str) {
    let old_text = get_text_view_text(tv);
    if old_text == new_text {
        return;
    }
    let old_chars: Vec<char> = old_text.chars().collect();
    let new_chars: Vec<char> = new_text.chars().collect();
    let mut prefix = 0usize;
    while prefix < old_chars.len() && prefix < new_chars.len() && old_chars[prefix] == new_chars[prefix] {
        prefix += 1;
    }
    let mut old_end = old_chars.len();
    let mut new_end = new_chars.len();
    while old_end > prefix && new_end > prefix && old_chars[old_end - 1] == new_chars[new_end - 1] {
        old_end -= 1;
        new_end -= 1;
    }
    let inserted: String = new_chars[prefix..new_end].iter().collect();
    let buf = gtk_text_view_get_buffer(tv);
    let mut s_it = GtkTextIter::default();
    let mut e_it = GtkTextIter::default();
    gtk_text_buffer_begin_user_action(buf);
    if old_end > prefix {
        gtk_text_buffer_get_iter_at_offset(buf, &mut s_it, prefix as c_int);
        gtk_text_buffer_get_iter_at_offset(buf, &mut e_it, old_end as c_int);
        gtk_text_buffer_delete(buf, &mut s_it, &mut e_it);
    }
    if !inserted.is_empty() {
        gtk_text_buffer_get_iter_at_offset(buf, &mut s_it, prefix as c_int);
        let c = cstr(&inserted);
        gtk_text_buffer_insert(buf, &mut s_it, c.as_ptr(), -1);
    }
    gtk_text_buffer_end_user_action(buf);
}

pub unsafe fn get_text_view_text(tv: *mut GtkWidget) -> String {
    let buf = gtk_text_view_get_buffer(tv);
    let mut start = GtkTextIter::default();
    let mut end = GtkTextIter::default();
    gtk_text_buffer_get_start_iter(buf, &mut start);
    gtk_text_buffer_get_end_iter(buf, &mut end);
    let p = gtk_text_buffer_get_text(buf, &start, &end, GFALSE);
    if p.is_null() {
        return String::new();
    }
    let s = CStr::from_ptr(p).to_string_lossy().into_owned();
    g_free(p as gpointer);
    s
}

pub unsafe fn connect_signal(
    widget: *mut GtkWidget,
    signal: &str,
    handler: GCallback,
    data: gpointer,
) -> c_ulong {
    let s = cstr(signal);
    g_signal_connect_data(widget, s.as_ptr(), handler, data, std::ptr::null_mut(), 0)
}

pub unsafe fn cairo_text(cr: *mut cairo_t, x: f64, y: f64, text: &str) {
    let c = cstr(text);
    cairo_move_to(cr, x, y);
    cairo_show_text(cr, c.as_ptr());
}

pub unsafe fn cairo_set_font(cr: *mut cairo_t, family: &str, size: f64, bold: bool) {
    let c = cstr(family);
    cairo_select_font_face(
        cr,
        c.as_ptr(),
        CAIRO_FONT_SLANT_NORMAL,
        if bold {
            CAIRO_FONT_WEIGHT_BOLD
        } else {
            CAIRO_FONT_WEIGHT_NORMAL
        },
    );
    cairo_set_font_size(cr, size);
}

pub unsafe fn new_button(label: &str) -> *mut GtkWidget {
    let c = cstr(label);
    gtk_button_new_with_label(c.as_ptr())
}

pub unsafe fn new_label(text: &str) -> *mut GtkWidget {
    let c = cstr(text);
    gtk_label_new(c.as_ptr())
}

pub unsafe fn new_menu_item(label: &str) -> *mut GtkWidget {
    let c = cstr(label);
    gtk_menu_item_new_with_label(c.as_ptr())
}

pub unsafe fn capture_widget_png(widget: *mut GtkWidget, path: &str) -> Result<(), String> {
    let mut w = gtk_widget_get_allocated_width(widget);
    let mut h = gtk_widget_get_allocated_height(widget);
    if w <= 1 {
        w = 640;
    }
    if h <= 1 {
        h = 480;
    }
    let surface = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, w, h);
    if surface.is_null() {
        return Err("cairo_image_surface_create failed".into());
    }
    let cr = cairo_create(surface);
    gtk_widget_draw(widget, cr);
    let cpath = cstr(path);
    let status = cairo_surface_write_to_png(surface, cpath.as_ptr());
    cairo_destroy(cr);
    cairo_surface_destroy(surface);
    if status == 0 {
        Ok(())
    } else {
        Err(format!("cairo_surface_write_to_png failed with status {}", status))
    }
}

pub unsafe fn flush_gtk_events() {
    for _ in 0..6 {
        let mut guard = 0;
        while gtk_events_pending() != 0 && guard < 2000 {
            gtk_main_iteration_do(GFALSE);
            guard += 1;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

// ---- i18n: translating wrappers; the raw FFI symbols are renamed `*_raw`. ----

unsafe fn i18n_c(p: *const c_char, dynamic: bool) -> Option<CString> {
    if p.is_null() || !crate::i18n::is_tr() {
        return None;
    }
    let s = CStr::from_ptr(p).to_string_lossy();
    let r = if dynamic { crate::i18n::t_dyn(&s) } else { crate::i18n::t(&s) };
    match r {
        std::borrow::Cow::Owned(o) => Some(cstr(&o)),
        std::borrow::Cow::Borrowed(b) if b != s.as_ref() => Some(cstr(b)),
        _ => None,
    }
}

pub unsafe fn gtk_frame_new(label: *const c_char) -> *mut GtkWidget {
    let tc = i18n_c(label, false);
    gtk_frame_new_raw(tc.as_ref().map_or(label, |c| c.as_ptr()))
}

pub unsafe fn gtk_label_set_text(label: *mut GtkLabel, str_val: *const c_char) {
    let tc = i18n_c(str_val, true);
    gtk_label_set_text_raw(label, tc.as_ref().map_or(str_val, |c| c.as_ptr()))
}

pub unsafe fn gtk_label_new(str_val: *const c_char) -> *mut GtkWidget {
    let tc = i18n_c(str_val, true);
    gtk_label_new_raw(tc.as_ref().map_or(str_val, |c| c.as_ptr()))
}

pub unsafe fn gtk_menu_item_new_with_label(label: *const c_char) -> *mut GtkWidget {
    let tc = i18n_c(label, false);
    gtk_menu_item_new_with_label_raw(tc.as_ref().map_or(label, |c| c.as_ptr()))
}

pub unsafe fn gtk_button_new_with_label(label: *const c_char) -> *mut GtkWidget {
    let tc = i18n_c(label, false);
    gtk_button_new_with_label_raw(tc.as_ref().map_or(label, |c| c.as_ptr()))
}

pub unsafe fn gtk_button_set_label(button: *mut GtkButton, label: *const c_char) {
    let tc = i18n_c(label, false);
    gtk_button_set_label_raw(button, tc.as_ref().map_or(label, |c| c.as_ptr()))
}

pub unsafe fn gtk_check_button_new_with_label(label: *const c_char) -> *mut GtkWidget {
    let tc = i18n_c(label, false);
    gtk_check_button_new_with_label_raw(tc.as_ref().map_or(label, |c| c.as_ptr()))
}

pub unsafe fn gtk_widget_set_tooltip_text(widget: *mut GtkWidget, text: *const c_char) {
    let tc = i18n_c(text, true);
    gtk_widget_set_tooltip_text_raw(widget, tc.as_ref().map_or(text, |c| c.as_ptr()))
}

pub unsafe fn gtk_window_set_title(window: *mut GtkWindow, title: *const c_char) {
    let tc = i18n_c(title, true);
    gtk_window_set_title_raw(window, tc.as_ref().map_or(title, |c| c.as_ptr()))
}

pub unsafe fn gtk_entry_set_placeholder_text(entry: *mut GtkEntry, text: *const c_char) {
    let tc = i18n_c(text, false);
    gtk_entry_set_placeholder_text_raw(entry, tc.as_ref().map_or(text, |c| c.as_ptr()))
}

pub unsafe fn gtk_combo_box_text_append_text(combo: *mut GtkWidget, text: *const c_char) {
    let tc = i18n_c(text, false);
    gtk_combo_box_text_append_text_raw(combo, tc.as_ref().map_or(text, |c| c.as_ptr()))
}

pub unsafe fn gtk_dialog_add_button(dialog: *mut c_void, text: *const c_char, response_id: c_int) -> *mut GtkWidget {
    let tc = i18n_c(text, false);
    gtk_dialog_add_button_raw(dialog, tc.as_ref().map_or(text, |c| c.as_ptr()), response_id)
}

/// `cstr` of the translated string (for variadic FFI calls such as file chooser dialogs).
pub fn cstr_t(s: &str) -> CString {
    cstr(&crate::i18n::t(s))
}

/// Sets compiler-output text, translating each line that matches a known message.
pub unsafe fn set_output_text(tv: *mut GtkWidget, text: &str) {
    if !crate::i18n::is_tr() {
        return set_text_view_text(tv, text);
    }
    let translated: Vec<String> = text.split('\n').map(|l| crate::i18n::t_dyn(l).into_owned()).collect();
    set_text_view_text(tv, &translated.join("\n"));
}

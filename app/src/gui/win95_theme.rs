//! Authentic Windows 95 / Win32 GTK3 Theme + Reusable `Win95Window` wrapper
//! with effective Minimize (`_`), Maximize/Restore (`□`/`❐`), and Close (`X`) buttons.

use crate::gui::gtk_ffi::*;
use libc::{c_int, c_void};
use std::cell::Cell;
use std::rc::Rc;

pub const GTK_BUTTONBOX_CENTER: c_int = 5;

extern "C" {
    fn gtk_settings_get_default() -> *mut c_void;
    fn g_object_set(object: *mut c_void, first_property: *const libc::c_char, ...);
}

const WIN95_CSS: &str = r#"
* {
    border-radius: 0px;
    font-family: "Helvetica Neue", "Tahoma", "MS Sans Serif", "DejaVu Sans", sans-serif;
    font-size: 11px;
    box-shadow: none;
    text-shadow: none;
    caret-color: #000000;
    -gtk-secondary-caret-color: #000080;
}

selection,
entry selection,
textview text selection,
label selection,
treeview.view:selected,
treeview.view:selected:focus {
    background-color: #000080;
    color: #FFFFFF;
}

window, .background {
    background-color: #C0C0C0;
    color: #000000;
}

.win95-outer {
    background-color: #C0C0C0;
    border-top: 2px solid #FFFFFF;
    border-left: 2px solid #FFFFFF;
    border-right: 2px solid #404040;
    border-bottom: 2px solid #404040;
}

.win95-titlebar {
    background-image: linear-gradient(to right, #000080, #1084D0);
    color: #FFFFFF;
    padding: 2px 4px;
    min-height: 22px;
}

.win95-title-label {
    color: #FFFFFF;
    font-weight: bold;
    font-size: 11px;
    padding-left: 4px;
}

.win95-title-version {
    color: #E8F4FF;
    background-color: rgba(0, 0, 56, 0.42);
    border-top: 1px solid #0B3E78;
    border-left: 1px solid #0B3E78;
    border-right: 1px solid #6BB5F0;
    border-bottom: 1px solid #6BB5F0;
    font-family: "Menlo", "Consolas", "DejaVu Sans Mono", "Courier New", monospace;
    font-size: 10px;
    font-weight: bold;
    padding: 1px 6px;
    margin-right: 4px;
}

button {
    background-color: #C0C0C0;
    background-image: none;
    color: #000000;
    border-top: 2px solid #FFFFFF;
    border-left: 2px solid #FFFFFF;
    border-right: 2px solid #404040;
    border-bottom: 2px solid #404040;
    padding: 2px 7px;
    min-height: 20px;
    min-width: 18px;
}

button:hover {
    background-color: #D4D0C8;
}

button:active {
    background-color: #B8B8B8;
    border-top: 2px solid #404040;
    border-left: 2px solid #404040;
    border-right: 2px solid #FFFFFF;
    border-bottom: 2px solid #FFFFFF;
    padding: 3px 6px 1px 8px;
}

.win95-ctrl-btn {
    background-color: #C0C0C0;
    color: #000000;
    font-weight: bold;
    font-size: 11px;
    padding: 0px 4px;
    min-width: 18px;
    min-height: 16px;
    margin-left: 2px;
    border-top: 2px solid #FFFFFF;
    border-left: 2px solid #FFFFFF;
    border-right: 2px solid #404040;
    border-bottom: 2px solid #404040;
}

.win95-ctrl-btn:active {
    border-top: 2px solid #404040;
    border-left: 2px solid #404040;
    border-right: 2px solid #FFFFFF;
    border-bottom: 2px solid #FFFFFF;
}

.win95-sunken {
    background-color: #FFFFFF;
    color: #000000;
    border-top: 2px solid #808080;
    border-left: 2px solid #808080;
    border-right: 2px solid #FFFFFF;
    border-bottom: 2px solid #FFFFFF;
}

.win95-status {
    background-color: #C0C0C0;
    color: #000000;
    border-top: 1px solid #808080;
    border-left: 1px solid #808080;
    border-right: 1px solid #FFFFFF;
    border-bottom: 1px solid #FFFFFF;
    padding: 2px 6px;
}

.win95-status-button, .win95-status-button:active {
    padding: 0px 6px;
    min-height: 0;
}

.win95-notice {
    background-color: #FFFFE1;
    border: 1px solid #808080;
    padding: 2px 3px;
}

.win95-heading {
    font-size: 18px;
    font-weight: bold;
    color: #000080;
}

.win95-strong {
    font-weight: bold;
}

.win95-notice label {
    color: #000000;
}

.win95-taskbar {
    background-color: #C0C0C0;
    border-top: 2px solid #FFFFFF;
    padding: 2px 4px;
}

.win95-toolbar {
    background-color: #C0C0C0;
    border-bottom: 1px solid #808080;
    padding: 2px 3px;
}

.win95-toolbar button {
    padding: 2px 4px;
}

menubar {
    background-color: #C0C0C0;
    color: #000000;
    border-bottom: 1px solid #808080;
    padding: 1px 2px;
}

menubar > menuitem {
    padding: 2px 6px;
    color: #000000;
}

menubar > menuitem:hover {
    background-color: #000080;
    color: #FFFFFF;
}

menu {
    background-color: #C0C0C0;
    color: #000000;
    border-top: 2px solid #FFFFFF;
    border-left: 2px solid #FFFFFF;
    border-right: 2px solid #404040;
    border-bottom: 2px solid #404040;
    padding: 2px;
}

menu > menuitem {
    padding: 3px 14px;
    color: #000000;
}

menu > menuitem:hover {
    background-color: #000080;
    color: #FFFFFF;
}

entry {
    background-color: #FFFFFF;
    color: #000000;
    caret-color: #000000;
    border-top: 2px solid #808080;
    border-left: 2px solid #808080;
    border-right: 2px solid #FFFFFF;
    border-bottom: 2px solid #FFFFFF;
    padding: 2px 4px;
    min-height: 20px;
    font-family: "Menlo", "Consolas", "DejaVu Sans Mono", "Courier New", monospace;
    font-size: 11px;
}

notebook, notebook > stack {
    background-color: #C0C0C0;
    color: #000000;
}
notebook {
    border: none;
}
notebook > stack {
    border-style: solid;
    border-width: 2px;
    border-color: #FFFFFF #404040 #404040 #FFFFFF;
}
notebook > header, notebook > header > tabs {
    background: none;
    border: none;
    box-shadow: none;
    margin: 0;
    padding: 0;
}
notebook > header > tabs > tab, notebook > header > tabs > tab:hover {
    background: #C0C0C0;
    color: #000000;
    border-style: solid;
    border-width: 2px 2px 0 2px;
    border-color: #FFFFFF #404040 #404040 #FFFFFF;
    border-radius: 2px 2px 0 0;
    box-shadow: none;
    margin: 2px 0 0 0;
    padding: 2px 8px;
    min-height: 18px;
    font-weight: normal;
}
notebook > header > tabs > tab:checked {
    margin: 0;
    padding: 3px 10px;
    font-weight: bold;
}

textview, textview text, textview text:focus {
    background-color: #FFFFFF;
    color: #000000;
    caret-color: #000000;
    -GtkWidget-cursor-aspect-ratio: 0.08;
    font-family: "Menlo", "Consolas", "DejaVu Sans Mono", "Courier New", monospace;
    font-size: 12px;
}

.win95-gutter-wrap {
    background-color: #D4D0C8;
    border-right: 1px solid #808080;
}

.win95-gutter, .win95-gutter text {
    background-color: #D4D0C8;
    color: #404040;
    font-family: "Menlo", "Consolas", "DejaVu Sans Mono", "Courier New", monospace;
    font-size: 12px;
}

frame > border {
    border-top: 1px solid #808080;
    border-left: 1px solid #808080;
    border-right: 1px solid #FFFFFF;
    border-bottom: 1px solid #FFFFFF;
}

checkbutton {
    color: #000000;
}

checkbutton check {
    background-color: #FFFFFF;
    background-image: none;
    border-radius: 0;
    min-width: 13px;
    min-height: 13px;
    border-top: 1px solid #808080;
    border-left: 1px solid #808080;
    border-right: 1px solid #FFFFFF;
    border-bottom: 1px solid #FFFFFF;
    box-shadow: inset 1px 1px 0 #000000;
    color: #000000;
}

checkbutton check:checked {
    background-color: #FFFFFF;
    background-image: none;
    color: #000000;
    -gtk-icon-source: -gtk-icontheme("object-select-symbolic");
}

.mono {
    font-family: "Menlo", "Consolas", "DejaVu Sans Mono", "Courier New", monospace;
    font-size: 11px;
}

.win95-reg-changed {
    background-color: #FFF3B0;
    color: #900000;
    border: 1px solid #C02020;
}

.hist-pasted, .hist-likely, .hist-initial, .hist-tool {
    border: 1px solid #808080;
    padding: 0px 5px;
}
.hist-pasted { background-color: #FFB98A; }
.hist-likely { background-color: #FFF08A; }
.hist-initial { background-color: #DCDCDC; }
.hist-tool { background-color: #CFE4FF; }

combobox {
    -GtkComboBox-appears-as-list: true;
}

/* ---- Parts GTK draws itself: lists, tooltips, scroll bars, sliders, dialogs ---- */
button { font-weight: bold; }
button:disabled, button:disabled label { color: #808080; }
separator { background-color: #808080; }

treeview.view, .view, list, row, placessidebar, placessidebar list {
    background-color: #FFFFFF;
    color: #000000;
}
row:selected, row:selected label, row:selected image { background-color: #000080; color: #FFFFFF; }
placessidebar { border-right: 1px solid #808080; }

combobox window.popup, combobox window.popup > frame > border { border: 1px solid #000000; }

popover, popover.background { background-color: #C0C0C0; border: 1px solid #404040; }

tooltip, tooltip.background {
    background-color: #FFFFE1;
    border: 1px solid #000000;
    padding: 2px 4px;
}
tooltip * { background-color: transparent; color: #000000; padding: 0; }

scrollbar {
    -GtkScrollbar-has-backward-stepper: true;
    -GtkScrollbar-has-forward-stepper: true;
    background-color: #E0E0E0;
    border: none;
}
scrollbar trough { background-color: #E0E0E0; border: none; }
scrollbar slider, scrollbar button {
    min-width: 12px;
    min-height: 12px;
    margin: 0;
    padding: 0;
    background-color: #C0C0C0;
    border-top: 2px solid #FFFFFF;
    border-left: 2px solid #FFFFFF;
    border-right: 2px solid #404040;
    border-bottom: 2px solid #404040;
}
scrollbar.vertical slider { min-height: 18px; }
scrollbar.horizontal slider { min-width: 18px; }
scrollbar.vertical button.up { -gtk-icon-source: -gtk-icontheme("pan-up-symbolic"); }
scrollbar.vertical button.down { -gtk-icon-source: -gtk-icontheme("pan-down-symbolic"); }
scrollbar.horizontal button.up { -gtk-icon-source: -gtk-icontheme("pan-start-symbolic"); }
scrollbar.horizontal button.down { -gtk-icon-source: -gtk-icontheme("pan-end-symbolic"); }
scrolledwindow junction { background-color: #C0C0C0; border: none; }

scale trough {
    min-height: 2px;
    background-color: #808080;
    border-top: 1px solid #404040;
    border-left: 1px solid #404040;
    border-right: 1px solid #FFFFFF;
    border-bottom: 1px solid #FFFFFF;
}
scale highlight { background-color: transparent; border: none; }
scale slider {
    min-width: 7px;
    min-height: 16px;
    margin: -9px 0;
    background-color: #C0C0C0;
    background-image: none;
    border-top: 2px solid #FFFFFF;
    border-left: 2px solid #FFFFFF;
    border-right: 2px solid #404040;
    border-bottom: 2px solid #404040;
}

.dialog-vbox {
    background-color: #C0C0C0;
    border-top: 2px solid #FFFFFF;
    border-left: 2px solid #FFFFFF;
    border-right: 2px solid #404040;
    border-bottom: 2px solid #404040;
}
.dialog-action-area { padding: 4px; }
.dialog-action-area button, messagedialog .dialog-action-area button {
    min-width: 70px;
    margin: 4px;
    padding: 2px 7px;
    border-top: 2px solid #FFFFFF;
    border-left: 2px solid #FFFFFF;
    border-right: 2px solid #404040;
    border-bottom: 2px solid #404040;
}
"#;

pub unsafe fn install_win95_theme() {
    // Start from GTK's built-in light theme, so the user's desktop theme never shows through
    // where the CSS above says nothing.
    let settings = gtk_settings_get_default();
    if !settings.is_null() {
        g_object_set(
            settings,
            cstr("gtk-theme-name").as_ptr(),
            cstr("Adwaita").as_ptr(),
            cstr("gtk-application-prefer-dark-theme").as_ptr(),
            GFALSE,
            cstr("gtk-dialogs-use-header").as_ptr(),
            GFALSE,
            cstr("gtk-overlay-scrolling").as_ptr(),
            GFALSE,
            std::ptr::null::<libc::c_char>(),
        );
    }
    crate::gui::win95_dialogs::install_context_menu_hook();
    let provider = gtk_css_provider_new();
    let c_css = cstr(WIN95_CSS);
    gtk_css_provider_load_from_data(provider, c_css.as_ptr(), -1, std::ptr::null_mut());
    let screen = gdk_screen_get_default();
    if !screen.is_null() {
        gtk_style_context_add_provider_for_screen(
            screen,
            provider,
            GTK_STYLE_PROVIDER_PRIORITY_USER,
        );
    }
}

/// Shared state for a Win95Window's titlebar buttons (Minimize / Maximize / Close).
struct Win95CtrlState {
    window: *mut GtkWidget,
    max_btn: *mut GtkWidget,
    default_w: c_int,
    default_h: c_int,
    is_main: bool,
    is_maximized: Cell<bool>,
    is_minimized: Cell<bool>,
    _id: String,
    on_state_change: Option<fn()>,
}

/// The blue title bar with icon and title. Returns the event box and the box for the buttons.
pub unsafe fn new_titlebar(title: &str) -> (*mut GtkWidget, *mut GtkWidget) {
    let title_ev = gtk_event_box_new();
    gtk_widget_add_events(title_ev, GDK_BUTTON_PRESS_MASK);
    let title_bar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 2);
    add_class(title_bar, "win95-titlebar");

    // 16x16 Win95 app icon (drawn with Cairo)
    let icon_da = gtk_drawing_area_new();
    gtk_widget_set_size_request(icon_da, 16, 16);
    connect_signal(
        icon_da,
        "draw",
        std::mem::transmute::<
            unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
            GCallback,
        >(draw_win95_icon),
        std::ptr::null_mut(),
    );
    gtk_box_pack_start(title_bar, icon_da, GFALSE, GFALSE, 2);

    let title_lbl = new_label(title);
    add_class(title_lbl, "win95-title-label");
    gtk_label_set_xalign(title_lbl, 0.0);
    gtk_box_pack_start(title_bar, title_lbl, GTRUE, GTRUE, 2);
    gtk_container_add(title_ev, title_bar);
    (title_ev, title_bar)
}

/// Reusable Windows 95 top-level window wrapper with custom `#000080` titlebar
/// and working `_` (Minimize), `□`/`❐` (Maximize/Restore), and `X` (Close) buttons.
#[derive(Clone)]
pub struct Win95Window {
    pub id: String,
    pub title: String,
    pub window: *mut GtkWidget,
    pub content_box: *mut GtkWidget,
    state: Rc<Win95CtrlState>,
}

impl Win95Window {
    pub unsafe fn new(
        id: &str,
        title: &str,
        default_w: c_int,
        default_h: c_int,
        is_main: bool,
        on_state_change: Option<fn()>,
    ) -> Self {
        let win = gtk_window_new(GTK_WINDOW_TOPLEVEL);
        let title = crate::i18n::t_dyn(title);
        let os_title = if is_main {
            format!("{} v{}", title, env!("CARGO_PKG_VERSION"))
        } else {
            title.to_string()
        };
        let c_title = cstr(&os_title);
        gtk_window_set_title(win, c_title.as_ptr());
        gtk_window_set_default_size(win, default_w, default_h);
        gtk_window_set_resizable(win, GTRUE);

        // Outer Win95 3D bevel container
        let outer = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
        add_class(outer, "win95-outer");

        let (title_ev, title_bar) = new_titlebar(&title);

        // Classic 3D Win95 window buttons: Minimize (_), Maximize (□), Close (X)
        let btn_min = new_button("_");
        add_class(btn_min, "win95-ctrl-btn");
        let tt_min = cstr("Minimize (Alta Al)");
        gtk_widget_set_tooltip_text(btn_min, tt_min.as_ptr());

        let btn_max = new_button("□");
        add_class(btn_max, "win95-ctrl-btn");
        let tt_max = cstr("Maximize / Restore (Büyüt)");
        gtk_widget_set_tooltip_text(btn_max, tt_max.as_ptr());

        let btn_close = new_button("X");
        add_class(btn_close, "win95-ctrl-btn");
        let tt_close = cstr("Close (Kapat)");
        gtk_widget_set_tooltip_text(btn_close, tt_close.as_ptr());

        gtk_box_pack_end(title_bar, btn_close, GFALSE, GFALSE, 0);
        gtk_box_pack_end(title_bar, btn_max, GFALSE, GFALSE, 0);
        gtk_box_pack_end(title_bar, btn_min, GFALSE, GFALSE, 0);
        if is_main {
            let ver_text = format!("v{}", env!("CARGO_PKG_VERSION"));
            let ver_lbl = new_label(&ver_text);
            add_class(ver_lbl, "win95-title-version");
            let ver_tip = cstr(&format!("RetroProc v{}", env!("CARGO_PKG_VERSION")));
            gtk_widget_set_tooltip_text(ver_lbl, ver_tip.as_ptr());
            gtk_box_pack_end(title_bar, ver_lbl, GFALSE, GFALSE, 2);
        }

        // Install custom Win95 titlebar as the window's native header/titlebar
        gtk_window_set_titlebar(win, title_ev);

        // Content box inside outer frame
        let content_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 2);
        gtk_box_pack_start(outer, content_box, GTRUE, GTRUE, 0);
        gtk_container_add(win, outer);

        let state = Rc::new(Win95CtrlState {
            window: win,
            max_btn: btn_max,
            default_w,
            default_h,
            is_main,
            is_maximized: Cell::new(false),
            is_minimized: Cell::new(false),
            _id: id.to_string(),
            on_state_change,
        });

        let raw_ptr = Rc::as_ptr(&state) as gpointer;

        // Wire Minimize button
        connect_signal(
            btn_min,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_minimize_clicked,
            ),
            raw_ptr,
        );
        // Wire Maximize / Restore button
        connect_signal(
            btn_max,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_maximize_clicked,
            ),
            raw_ptr,
        );
        // Wire Close button
        connect_signal(
            btn_close,
            "clicked",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                on_close_clicked,
            ),
            raw_ptr,
        );
        // Wire Titlebar drag & double-click maximize
        connect_signal(
            title_ev,
            "button-press-event",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventButton, gpointer) -> gboolean,
                GCallback,
            >(on_titlebar_press),
            raw_ptr,
        );

        // Hook OS delete-event: quit for main window, hide cleanly for sub-windows
        if is_main {
            connect_signal(
                win,
                "destroy",
                std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(
                    on_main_destroy,
                ),
                std::ptr::null_mut(),
            );
            connect_signal(
                win,
                "delete-event",
                std::mem::transmute::<
                    unsafe extern "C" fn(*mut GtkWidget, *mut c_void, gpointer) -> gboolean,
                    GCallback,
                >(on_main_delete),
                std::ptr::null_mut(),
            );
        } else {
            connect_signal(
                win,
                "delete-event",
                std::mem::transmute::<
                    unsafe extern "C" fn(*mut GtkWidget, *mut c_void, gpointer) -> gboolean,
                    GCallback,
                >(on_subwindow_delete),
                raw_ptr,
            );
        }

        Self {
            id: id.to_string(),
            title: title.to_string(),
            window: win,
            content_box,
            state,
        }
    }

    pub unsafe fn present(&self) {
        self.state.is_minimized.set(false);
        gtk_window_deiconify(self.window);
        gtk_widget_show_all(self.window);
        gtk_window_present(self.window);
        if let Some(cb) = self.state.on_state_change {
            cb();
        }
    }

    pub fn default_size(&self) -> (i32, i32) {
        (self.state.default_w as i32, self.state.default_h as i32)
    }

    pub unsafe fn move_to(&self, x: i32, y: i32) {
        if !self.state.is_maximized.get() {
            gtk_window_move(self.window, x as c_int, y as c_int);
        }
    }

    pub unsafe fn present_at(&self, x: i32, y: i32) {
        self.move_to(x, y);
        self.present();
        self.move_to(x, y);
    }

    pub unsafe fn hide(&self) {
        self.state.is_minimized.set(false);
        gtk_widget_hide(self.window);
        if let Some(cb) = self.state.on_state_change {
            cb();
        }
    }

    pub unsafe fn is_visible(&self) -> bool {
        gtk_widget_get_visible(self.window) != 0
    }

    pub fn is_minimized(&self) -> bool {
        self.state.is_minimized.get()
    }
}

unsafe extern "C" fn draw_win95_icon(
    _widget: *mut GtkWidget,
    cr: *mut cairo_t,
    _data: gpointer,
) -> gboolean {
    // Classic miniature 8086 chip icon in Win95 titlebar
    cairo_set_source_rgb(cr, 0.85, 0.85, 0.85);
    cairo_rectangle(cr, 1.0, 1.0, 14.0, 14.0);
    cairo_fill(cr);
    cairo_set_source_rgb(cr, 0.0, 0.0, 0.5);
    cairo_rectangle(cr, 3.0, 3.0, 10.0, 10.0);
    cairo_fill(cr);
    cairo_set_source_rgb(cr, 1.0, 0.85, 0.0);
    cairo_rectangle(cr, 5.0, 5.0, 6.0, 6.0);
    cairo_fill(cr);
    GFALSE
}

unsafe extern "C" fn on_minimize_clicked(_btn: *mut GtkWidget, data: gpointer) {
    let st = &*(data as *const Win95CtrlState);
    st.is_minimized.set(true);
    gtk_window_iconify(st.window);
    if let Some(cb) = st.on_state_change {
        cb();
    }
}

unsafe fn toggle_maximize(st: &Win95CtrlState) {
    let currently_max = st.is_maximized.get();
    if !currently_max {
        st.is_maximized.set(true);
        gtk_window_maximize(st.window);
        let c = cstr("❐");
        gtk_button_set_label(st.max_btn, c.as_ptr());
    } else {
        st.is_maximized.set(false);
        gtk_window_unmaximize(st.window);
        gtk_window_resize(st.window, st.default_w, st.default_h);
        let c = cstr("□");
        gtk_button_set_label(st.max_btn, c.as_ptr());
    }
}

unsafe extern "C" fn on_maximize_clicked(_btn: *mut GtkWidget, data: gpointer) {
    let st = &*(data as *const Win95CtrlState);
    toggle_maximize(st);
}

unsafe extern "C" fn on_close_clicked(_btn: *mut GtkWidget, data: gpointer) {
    let st = &*(data as *const Win95CtrlState);
    if st.is_main {
        crate::gui::session::request_quit();
    } else {
        st.is_minimized.set(false);
        gtk_widget_hide(st.window);
        if let Some(cb) = st.on_state_change {
            cb();
        }
    }
}

unsafe extern "C" fn on_titlebar_press(
    _w: *mut GtkWidget,
    ev: *mut GdkEventButton,
    data: gpointer,
) -> gboolean {
    let st = &*(data as *const Win95CtrlState);
    let e = &*ev;
    if e.button == 1 {
        if e.event_type == GDK_2BUTTON_PRESS {
            toggle_maximize(st);
            return GTRUE;
        }
        if e.event_type == GDK_BUTTON_PRESS {
            gtk_window_begin_move_drag(
                st.window,
                e.button as c_int,
                e.x_root as c_int,
                e.y_root as c_int,
                e.time,
            );
            return GTRUE;
        }
    }
    GFALSE
}

unsafe extern "C" fn on_main_destroy(_w: *mut GtkWidget, _data: gpointer) {
    gtk_main_quit();
}

/// Closing the main window asks about unsaved tabs first; it quits only when the user agrees.
unsafe extern "C" fn on_main_delete(_w: *mut GtkWidget, _ev: *mut c_void, _data: gpointer) -> gboolean {
    crate::gui::session::request_quit();
    GTRUE
}

unsafe extern "C" fn on_subwindow_delete(
    w: *mut GtkWidget,
    _ev: *mut c_void,
    data: gpointer,
) -> gboolean {
    let st = &*(data as *const Win95CtrlState);
    st.is_minimized.set(false);
    gtk_widget_hide(w);
    if let Some(cb) = st.on_state_change {
        cb();
    }
    GTRUE
}

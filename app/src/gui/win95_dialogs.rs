//! Gives GTK's own dialogs and text context menus the Win95 frame and the app's language.

use crate::gui::gtk_ffi::*;
use crate::gui::win95_theme::{new_titlebar, GTK_BUTTONBOX_CENTER};
use libc::{c_char, c_int, c_uint, c_void};
use std::ffi::CStr;

#[repr(C)]
struct GValue {
    g_type: usize,
    data: [u64; 2],
}

extern "C" {
    fn g_type_check_instance_is_a(instance: *mut c_void, iface_type: usize) -> gboolean;
    fn g_type_class_ref(g_type: usize) -> *mut c_void;
    fn g_signal_lookup(name: *const c_char, itype: usize) -> c_uint;
    fn g_signal_add_emission_hook(
        signal_id: c_uint,
        detail: c_uint,
        hook: unsafe extern "C" fn(*mut c_void, c_uint, *const GValue, gpointer) -> gboolean,
        data: gpointer,
        destroy: *mut c_void,
    ) -> libc::c_ulong;
    fn g_value_get_object(value: *const GValue) -> *mut c_void;
    fn gtk_label_get_type() -> usize;
    fn gtk_container_get_type() -> usize;
    fn gtk_file_chooser_get_type() -> usize;
    fn gtk_text_view_get_type() -> usize;
    fn gtk_entry_get_type() -> usize;
    fn gtk_label_get_text(label: *mut GtkWidget) -> *const c_char;
    #[link_name = "gtk_label_set_text"]
    fn label_set_text_raw(label: *mut GtkWidget, text: *const c_char);
    fn gtk_container_forall(
        container: *mut GtkWidget,
        callback: unsafe extern "C" fn(*mut GtkWidget, gpointer),
        data: gpointer,
    );
    fn gtk_widget_get_ancestor(w: *mut GtkWidget, widget_type: usize) -> *mut GtkWidget;
    fn gtk_menu_item_get_type() -> usize;
    fn gtk_window_get_title(win: *mut GtkWindow) -> *const c_char;
    fn gtk_dialog_response(dialog: *mut c_void, response: c_int);
    fn gtk_dialog_get_action_area(dialog: *mut c_void) -> *mut GtkWidget;
    fn gtk_button_box_set_layout(bbox: *mut GtkWidget, layout: c_int);
    fn gtk_message_dialog_set_image(dialog: *mut c_void, image: *mut GtkWidget);
    #[link_name = "gtk_dialog_run"]
    fn dialog_run_raw(dialog: *mut c_void) -> c_int;
}

/// Texts GTK writes itself. They are not in `i18n::tr::TABLE` because they are matched against every
/// label of a dialog, folder names included, so the list is kept to GTK's own words.
const STOCK_TR: &[(&str, &str)] = &[
    ("Cut", "Kes"),
    ("Copy", "Kopyala"),
    ("Paste", "Yapıştır"),
    ("Delete", "Sil"),
    ("Select All", "Tümünü Seç"),
    ("Name", "Ad"),
    ("Name:", "Ad:"),
    ("Size", "Boyut"),
    ("Type", "Tür"),
    ("Modified", "Değiştirilme"),
    ("Location", "Konum"),
    ("Location:", "Konum:"),
    ("Recent", "Son Kullanılanlar"),
    ("Home", "Ev"),
    ("Trash", "Çöp"),
    ("Other Locations", "Diğer Konumlar"),
    ("Folder Name", "Klasör Adı"),
    ("Create", "Oluştur"),
];

fn stock_tr(text: &str) -> Option<&'static str> {
    STOCK_TR.iter().find(|(en, _)| *en == text).map(|(_, tr)| *tr)
}

/// Translates the labels below `w`. With non-null `in_menu` it also hides the emoji item.
unsafe extern "C" fn localize(w: *mut GtkWidget, in_menu: gpointer) {
    if g_type_check_instance_is_a(w, gtk_label_get_type()) != 0 {
        let text = CStr::from_ptr(gtk_label_get_text(w)).to_string_lossy().into_owned();
        if !in_menu.is_null() && text.to_lowercase().contains("emoji") {
            let item = gtk_widget_get_ancestor(w, gtk_menu_item_get_type());
            if !item.is_null() {
                gtk_widget_hide(item);
            }
        } else if crate::i18n::is_tr() {
            if let Some(tr) = stock_tr(&text) {
                label_set_text_raw(w, cstr(tr).as_ptr());
            }
        }
    } else if g_type_check_instance_is_a(w, gtk_container_get_type()) != 0 {
        gtk_container_forall(w, localize, in_menu);
    }
}

unsafe extern "C" fn on_populate_popup(
    _hint: *mut c_void,
    _n: c_uint,
    params: *const GValue,
    _data: gpointer,
) -> gboolean {
    let menu = g_value_get_object(params.add(1));
    if !menu.is_null() {
        localize(menu, menu);
    }
    GTRUE
}

/// Cleans the right-click menu of every text view and entry. Call once, after `gtk_init`.
pub unsafe fn install_context_menu_hook() {
    for t in [gtk_text_view_get_type(), gtk_entry_get_type()] {
        g_type_class_ref(t);
        let id = g_signal_lookup(cstr("populate-popup").as_ptr(), t);
        g_signal_add_emission_hook(id, 0, on_populate_popup, std::ptr::null_mut(), std::ptr::null_mut());
    }
}

unsafe extern "C" fn on_dialog_close(_btn: *mut GtkWidget, dlg: gpointer) {
    // GTK_RESPONSE_DELETE_EVENT
    gtk_dialog_response(dlg, -4);
}

unsafe extern "C" fn on_dialog_titlebar_press(
    _w: *mut GtkWidget,
    ev: *mut GdkEventButton,
    dlg: gpointer,
) -> gboolean {
    let e = &*ev;
    if e.button == 1 && e.event_type == GDK_BUTTON_PRESS {
        gtk_window_begin_move_drag(dlg, e.button as c_int, e.x_root as c_int, e.y_root as c_int, e.time);
    }
    GTRUE
}

/// The file chooser rebuilds its places list and column titles after it opens, so this runs on
/// every draw. It changes nothing once the labels are translated.
unsafe extern "C" fn on_chooser_draw(dlg: *mut GtkWidget, _cr: *mut cairo_t, _data: gpointer) -> gboolean {
    gtk_container_forall(dlg, localize, std::ptr::null_mut());
    GFALSE
}

/// GTK would ask with its own unframed, English dialog.
unsafe extern "C" fn on_confirm_overwrite(dlg: *mut GtkWidget, _data: gpointer) -> c_int {
    let p = gtk_file_chooser_get_filename(dlg);
    if p.is_null() {
        return 0; // GTK_FILE_CHOOSER_CONFIRMATION_CONFIRM: let GTK ask
    }
    let path = CStr::from_ptr(p).to_string_lossy().into_owned();
    g_free(p as gpointer);
    let name = path.rsplit(['/', '\\']).next().unwrap_or(&path);
    let msg = format!("{name} already exists. Replace it?");
    match ask_dialog(dlg, "Replace File", &msg, &[("Replace", 1), ("Cancel", 2)]) {
        1 => 1, // ACCEPT_FILENAME
        _ => 2, // SELECT_AGAIN
    }
}

/// `gtk_dialog_run` for every dialog of the app: adds the Win95 title bar first.
/// The dialog must not have been shown yet.
pub unsafe fn gtk_dialog_run(dlg: *mut c_void) -> c_int {
    let title = gtk_window_get_title(dlg);
    let title = if title.is_null() { String::new() } else { CStr::from_ptr(title).to_string_lossy().into_owned() };
    let (title_ev, bar) = new_titlebar(&title);
    let close = new_button("X");
    add_class(close, "win95-ctrl-btn");
    gtk_box_pack_end(bar, close, GFALSE, GFALSE, 0);
    connect_signal(
        close,
        "clicked",
        std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(on_dialog_close),
        dlg,
    );
    connect_signal(
        title_ev,
        "button-press-event",
        std::mem::transmute::<
            unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventButton, gpointer) -> gboolean,
            GCallback,
        >(on_dialog_titlebar_press),
        dlg,
    );
    gtk_widget_show_all(title_ev);
    gtk_window_set_titlebar(dlg, title_ev);
    if g_type_check_instance_is_a(dlg, gtk_file_chooser_get_type()) != 0 {
        connect_signal(
            dlg,
            "draw",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
                GCallback,
            >(on_chooser_draw),
            std::ptr::null_mut(),
        );
        connect_signal(
            dlg,
            "confirm-overwrite",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer) -> c_int, GCallback>(
                on_confirm_overwrite,
            ),
            std::ptr::null_mut(),
        );
    }
    dialog_run_raw(dlg)
}

/// 32x32 message icon; `kind` is the GtkMessageType (0 info, 2 question, 3 error).
unsafe extern "C" fn draw_message_icon(_w: *mut GtkWidget, cr: *mut cairo_t, kind: gpointer) -> gboolean {
    let error = kind as usize == 3;
    if error {
        cairo_set_source_rgb(cr, 1.0, 0.0, 0.0);
    } else {
        cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
    }
    cairo_arc(cr, 16.0, 16.0, 14.0, 0.0, std::f64::consts::TAU);
    cairo_fill(cr);
    cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
    cairo_set_line_width(cr, 1.0);
    cairo_arc(cr, 16.0, 16.0, 14.0, 0.0, std::f64::consts::TAU);
    cairo_stroke(cr);
    if error {
        cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
        cairo_set_line_width(cr, 4.0);
        for (x0, x1) in [(10.0, 22.0), (22.0, 10.0)] {
            cairo_move_to(cr, x0, 10.0);
            cairo_line_to(cr, x1, 22.0);
            cairo_stroke(cr);
        }
    } else {
        let text = if kind as usize == 2 { "?" } else { "i" };
        cairo_set_source_rgb(cr, 0.0, 0.0, 0.8);
        cairo_select_font_face(cr, cstr("serif").as_ptr(), 0, 1);
        cairo_set_font_size(cr, 22.0);
        let mut ext = cairo_text_extents_t::default();
        cairo_text_extents(cr, cstr(text).as_ptr(), &mut ext);
        cairo_move_to(cr, 16.0 - ext.x_bearing - ext.width / 2.0, 16.0 - ext.y_bearing - ext.height / 2.0);
        cairo_show_text(cr, cstr(text).as_ptr());
    }
    GFALSE
}

/// A modal message box without buttons. `kind` is the GtkMessageType.
unsafe fn message_box(parent: *mut GtkWindow, kind: c_int, title: &str, message: &str) -> *mut GtkWidget {
    let msg = cstr(&crate::i18n::t_dyn(message));
    // GTK_DIALOG_MODAL = 1, GTK_BUTTONS_NONE = 0
    let dlg = gtk_message_dialog_new(parent, 1, kind, 0, cstr("%s").as_ptr(), msg.as_ptr());
    gtk_window_set_title(dlg, cstr(title).as_ptr());
    let icon = gtk_drawing_area_new();
    gtk_widget_set_size_request(icon, 32, 32);
    connect_signal(
        icon,
        "draw",
        std::mem::transmute::<
            unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean,
            GCallback,
        >(draw_message_icon),
        kind as usize as gpointer,
    );
    gtk_widget_show_all(icon);
    gtk_message_dialog_set_image(dlg, icon);
    gtk_button_box_set_layout(gtk_dialog_get_action_area(dlg), GTK_BUTTONBOX_CENTER);
    dlg
}

unsafe fn show_message(parent: *mut GtkWindow, kind: c_int, title: &str, message: &str) {
    let dlg = message_box(parent, kind, title, message);
    gtk_dialog_add_button(dlg, cstr("OK").as_ptr(), 1);
    gtk_dialog_run(dlg);
    gtk_widget_destroy(dlg);
}

pub unsafe fn show_info_dialog(parent: *mut GtkWindow, title: &str, message: &str) {
    show_message(parent, 0, title, message);
}

pub unsafe fn show_error_dialog(parent: *mut GtkWindow, title: &str, message: &str) {
    show_message(parent, 3, title, message);
}

/// `ask_dialog` with a ticked box for each item; also returns which boxes were left ticked.
pub unsafe fn ask_list_dialog(
    parent: *mut GtkWindow,
    title: &str,
    message: &str,
    items: &[String],
    buttons: &[(&str, c_int)],
) -> (c_int, Vec<bool>) {
    extern "C" {
        fn gtk_dialog_get_content_area(dialog: *mut c_void) -> *mut GtkWidget;
    }
    const VISIBLE: usize = 10;
    let dlg = message_box(parent, 2, title, message);
    let list = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
    gtk_container_set_border_width(list, 8);
    let boxes: Vec<_> = items
        .iter()
        .map(|item| {
            let b = gtk_check_button_new_with_label_raw(cstr(item).as_ptr());
            gtk_toggle_button_set_active(b, GTRUE);
            gtk_box_pack_start(list, b, GFALSE, GFALSE, 0);
            b
        })
        .collect();
    let area = if items.len() > VISIBLE {
        let sw = gtk_scrolled_window_new(std::ptr::null_mut(), std::ptr::null_mut());
        gtk_scrolled_window_set_policy(sw, GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
        gtk_widget_set_size_request(sw, 420, 240);
        gtk_container_add(sw, list);
        sw
    } else {
        list
    };
    gtk_box_pack_start(gtk_dialog_get_content_area(dlg), area, GTRUE, GTRUE, 0);
    gtk_widget_show_all(area);
    for (label, id) in buttons {
        gtk_dialog_add_button(dlg, cstr(label).as_ptr(), *id);
    }
    let r = gtk_dialog_run(dlg);
    let ticked = boxes.iter().map(|b| gtk_toggle_button_get_active(*b) == GTRUE).collect();
    gtk_widget_destroy(dlg);
    (r, ticked)
}

/// Modal question with custom buttons `(label, response)`. Returns the response, or -1 when the
/// dialog was closed without a choice.
pub unsafe fn ask_dialog(parent: *mut GtkWindow, title: &str, message: &str, buttons: &[(&str, c_int)]) -> c_int {
    let dlg = message_box(parent, 2, title, message);
    for (label, id) in buttons {
        gtk_dialog_add_button(dlg, cstr(label).as_ptr(), *id);
    }
    let r = gtk_dialog_run(dlg);
    gtk_widget_destroy(dlg);
    if buttons.iter().any(|(_, id)| *id == r) { r } else { -1 }
}

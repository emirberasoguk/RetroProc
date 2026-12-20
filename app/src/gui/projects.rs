//! Projects folder: first-launch prompt, folder chooser and helpers.

use crate::gui::gtk_ffi::*;
use crate::gui::{with_app, with_app_mut};
use std::ffi::{c_char, c_void, CStr};

extern "C" {
    fn g_get_user_special_dir(directory: i32) -> *const c_char;
    fn gtk_widget_get_toplevel(w: *mut GtkWidget) -> *mut GtkWindow;
    fn gtk_window_set_transient_for(w: *mut GtkWidget, parent: *mut GtkWindow);
    fn gtk_window_set_modal(w: *mut GtkWidget, modal: gboolean);
    fn gtk_dialog_new() -> *mut GtkWidget;
    fn gtk_dialog_get_content_area(dialog: *mut c_void) -> *mut GtkWidget;
    fn gtk_file_chooser_set_current_folder(chooser: *mut c_void, name: *const c_char) -> gboolean;
}

const G_USER_DIRECTORY_DOCUMENTS: i32 = 1;
const RESPONSE_OK: i32 = 1;

/// Default projects folder: <Documents>/RetroProc, falling back to $HOME/RetroProc.
pub fn default_projects_dir() -> String {
    let docs = unsafe {
        let p = g_get_user_special_dir(G_USER_DIRECTORY_DOCUMENTS);
        if p.is_null() { None } else { Some(CStr::from_ptr(p).to_string_lossy().into_owned()) }
    };
    let base = docs
        .filter(|d| !d.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(Into::into))
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    base.join("RetroProc").to_string_lossy().into_owned()
}

/// Configured projects folder, created if it was removed. None when unset.
pub fn projects_dir() -> Option<String> {
    let mut dir = String::new();
    with_app(|app| dir = app.config.projects_dir.clone());
    if dir.is_empty() {
        return None;
    }
    let _ = std::fs::create_dir_all(&dir);
    Some(dir)
}

/// Points a file chooser at the projects folder.
pub unsafe fn chooser_start_in_projects(dlg: *mut GtkWidget) {
    if let Some(dir) = projects_dir() {
        gtk_file_chooser_set_current_folder(dlg, cstr(&dir).as_ptr());
    }
}

/// Folder chooser that writes the picked path into `entry` (signal data = entry).
pub unsafe extern "C" fn on_browse_clicked(w: *mut GtkWidget, entry: gpointer) {
    let entry = entry as *mut GtkWidget;
    let parent = gtk_widget_get_toplevel(w);
    let dlg = gtk_file_chooser_dialog_new(
        cstr_t("Select Projects Folder").as_ptr(),
        parent,
        GTK_FILE_CHOOSER_ACTION_SELECT_FOLDER,
        cstr_t("Cancel").as_ptr(),
        GTK_RESPONSE_CANCEL,
        cstr_t("Select").as_ptr(),
        GTK_RESPONSE_ACCEPT,
        std::ptr::null::<c_char>(),
    );
    let cur = get_entry_text(entry);
    if std::path::Path::new(&cur).is_dir() {
        gtk_file_chooser_set_current_folder(dlg, cstr(&cur).as_ptr());
    }
    if gtk_dialog_run(dlg) == GTK_RESPONSE_ACCEPT {
        let p = gtk_file_chooser_get_filename(dlg);
        if !p.is_null() {
            set_entry_text(entry, &CStr::from_ptr(p).to_string_lossy());
            g_free(p as gpointer);
        }
    }
    gtk_widget_destroy(dlg);
}

/// First launch only: asks where programs should be saved.
pub unsafe fn ask_projects_dir_on_first_launch() {
    let mut parent = std::ptr::null_mut();
    let mut need = false;
    with_app(|app| {
        parent = app.main_win.win.window;
        need = app.config.projects_dir.is_empty();
    });
    if !need {
        return;
    }
    let default = default_projects_dir();
    let dlg = gtk_dialog_new();
    gtk_window_set_title(dlg as *mut GtkWindow, cstr("Projects Folder").as_ptr());
    gtk_window_set_transient_for(dlg, parent);
    gtk_window_set_modal(dlg, GTRUE);
    gtk_dialog_add_button(dlg, cstr("OK").as_ptr(), RESPONSE_OK);
    let area = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
    gtk_container_set_border_width(area, 10);
    gtk_box_pack_start(gtk_dialog_get_content_area(dlg), area, GTRUE, GTRUE, 0);
    gtk_box_pack_start(area, new_label("Where should your programs be saved?"), GFALSE, GFALSE, 4);
    let row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
    let entry = gtk_entry_new();
    gtk_widget_set_hexpand(entry, GTRUE);
    gtk_entry_set_width_chars(entry, 40);
    set_entry_text(entry, &default);
    let browse = new_button("Browse...");
    connect_signal(
        browse,
        "clicked",
        std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(on_browse_clicked),
        entry as gpointer,
    );
    gtk_box_pack_start(row, entry, GTRUE, GTRUE, 0);
    gtk_box_pack_start(row, browse, GFALSE, GFALSE, 0);
    gtk_box_pack_start(area, row, GFALSE, GFALSE, 4);
    gtk_widget_show_all(area);
    gtk_dialog_run(dlg);
    // Closing without OK still uses the default so we never ask again.
    let mut dir = get_entry_text(entry).trim().to_string();
    if dir.is_empty() {
        dir = default;
    }
    gtk_widget_destroy(dlg);
    let _ = std::fs::create_dir_all(&dir);
    with_app_mut(|app| {
        app.config.projects_dir = dir;
        let _ = app.config.save();
    });
}

//! Projects folder: default, folder chooser and helpers.

use crate::gui::gtk_ffi::*;
use crate::gui::{with_app, with_app_mut, NativeGuiApp};
use std::ffi::{c_char, c_void, CStr};

extern "C" {
    fn g_get_user_special_dir(directory: i32) -> *const c_char;
    fn gtk_widget_get_toplevel(w: *mut GtkWidget) -> *mut GtkWindow;
    fn gtk_file_chooser_set_current_folder(chooser: *mut c_void, name: *const c_char) -> gboolean;
}

const G_USER_DIRECTORY_DOCUMENTS: i32 = 1;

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

/// First launch: programs are saved in the default folder until another one is chosen in the
/// Welcome window or in Options.
pub unsafe fn choose_default_projects_dir() {
    with_app_mut(|app| {
        if app.config.projects_dir.is_empty() {
            set_projects_dir(app, default_projects_dir());
        }
    });
}

/// The folder itself is made when it is first used.
pub unsafe fn set_projects_dir(app: &mut NativeGuiApp, dir: String) {
    set_entry_text(app.tools.opt_projects_entry, &dir);
    app.config.projects_dir = dir;
    let _ = app.config.save();
}

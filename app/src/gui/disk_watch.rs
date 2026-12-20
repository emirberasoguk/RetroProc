//! Tells the user that another program changed the file of the active tab, when they come back to
//! the editor or switch to that tab. Saving asks again on its own (`frm_main::save_tab`).

use crate::gui::frm_main::{load_active_tab_into_view, lsp_notify_change};
use crate::gui::gtk_ffi::*;
use crate::gui::{with_app, with_app_mut};
use retroproc_editor::encoding::{Encoding, ExternalChange, FileMeta};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::time::SystemTime;

type Stamp = (Option<SystemTime>, u64);

thread_local! {
    static QUEUED: Cell<bool> = const { Cell::new(false) };
    /// File versions the user was already asked about, by path.
    static ASKED: RefCell<HashMap<String, Stamp>> = RefCell::new(HashMap::new());
}

fn stamp(path: &str) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok(), m.len()))
}

/// Does not ask about the current version of `path` again.
pub fn mark_asked(path: &str) {
    if let Some(s) = stamp(path) {
        ASKED.with(|a| a.borrow_mut().insert(path.to_string(), s));
    }
}

/// Checks the active tab once GTK is idle; the app may be borrowed now.
pub unsafe fn queue_check() {
    if !QUEUED.with(|q| q.replace(true)) {
        g_idle_add(on_check, std::ptr::null_mut());
    }
}

pub unsafe extern "C" fn on_focus_in(_w: *mut GtkWidget, _ev: *mut libc::c_void, _d: gpointer) -> gboolean {
    queue_check();
    GFALSE
}

/// Title and path of the active tab, and whether it has unsaved changes, when its file changed on
/// disk in a way the user was not asked about yet.
pub fn changed_tab() -> Option<(String, String, bool)> {
    let mut out = None;
    with_app(|app| {
        let tab = app.main_win.tabs.active();
        let Some(path) = &tab.path else { return };
        if tab.file.external_change(Path::new(path)) == ExternalChange::Modified {
            out = Some((tab.title.clone(), path.clone(), tab.is_dirty()));
        }
    });
    out.filter(|(_, path, _)| ASKED.with(|a| a.borrow().get(path).copied()) != stamp(path))
}

unsafe extern "C" fn on_check(_d: gpointer) -> gboolean {
    QUEUED.with(|q| q.set(false));
    // Another question is open; its window gives the focus back when it closes.
    if !gtk_grab_get_current().is_null() {
        return GFALSE;
    }
    let Some((title, path, dirty)) = changed_tab() else { return GFALSE };
    mark_asked(&path);
    let mut parent = std::ptr::null_mut();
    with_app(|app| parent = app.main_win.win.window);
    let text = if dirty {
        format!("{title} was changed by another program.\n\nReload it? Your unsaved changes are replaced; Undo brings them back.")
    } else {
        format!("{title} was changed by another program.\n\nReload it?")
    };
    if ask_dialog(parent, "RetroProc", &text, &[("Reload", 1), ("Keep Mine", 2)]) == 1 {
        reload(&path);
    }
    GFALSE
}

/// Reads `path` again into its tab, as one step that Undo takes back.
pub unsafe fn reload(path: &str) {
    let (text, meta) = match FileMeta::read(Path::new(path)) {
        Ok(v) => v,
        Err(e) => {
            let mut parent = std::ptr::null_mut();
            with_app(|app| parent = app.main_win.win.window);
            show_error_dialog(parent, "Open File Error", &e);
            return;
        }
    };
    with_app_mut(|app| {
        let tab = app.main_win.tabs.active_mut();
        if tab.path.as_deref() != Some(path) {
            return;
        }
        // Reading cannot recognise these two; keep what the user chose.
        let (text, meta) = match tab.file.encoding {
            enc @ (Encoding::Cp437 | Encoding::Windows1254) => meta.reinterpret(enc).unwrap_or((text, meta)),
            _ => (text, meta),
        };
        let cursor = tab.selection.primary().head.min(text.chars().count());
        tab.apply_text_replace(&text, cursor, false);
        tab.mark_saved(None, None);
        tab.file = meta;
        load_active_tab_into_view(app);
        lsp_notify_change(app);
    });
}

//! Unsaved-changes prompts, session restore and crash recovery for the editor tabs.

use crate::gui::frm_main::{load_active_tab_into_view, lsp_notify_open, read_asm_file, read_asm_file_meta, save_tab};
use crate::gui::gtk_ffi::*;
use crate::gui::{with_app, with_app_mut};
use retroproc_editor::session::{recovery_snapshot, write_atomic};
use retroproc_editor::{Selection, Session, SessionTab};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;

pub const SAVE: i32 = 1;
pub const DISCARD: i32 = 2;
const RECOVERY_INTERVAL_MS: u32 = 30_000;

thread_local! {
    static QUITTING: Cell<bool> = const { Cell::new(false) };
    /// Last recovery snapshot written, so an unchanged one is not written again.
    static LAST_SNAPSHOT: RefCell<String> = RefCell::new("[]".into());
}

fn session_path() -> PathBuf {
    crate::platform::config_dir().join("session.json")
}

fn settings_path() -> PathBuf {
    crate::platform::config_dir().join("settings.json")
}

thread_local! {
    /// Text of `settings.json` as last read or written, so an unchanged one is not rewritten.
    static LAST_SETTINGS: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Writes `settings.json` when the settings changed since it was last written.
pub fn write_settings(settings: &retroproc_editor::EditorSettings) {
    let text = settings.to_json_pretty();
    LAST_SETTINGS.with(|last| {
        if *last.borrow() != text {
            let _ = std::fs::create_dir_all(crate::platform::config_dir());
            if write_atomic(&settings_path(), text.as_bytes()).is_ok() {
                *last.borrow_mut() = text;
            }
        }
    });
}

/// Like `write_settings`, for callers that do not hold the app.
pub unsafe fn save_settings() {
    with_app(|app| write_settings(&app.main_win.settings));
}

fn recovery_path() -> PathBuf {
    crate::platform::config_dir().join("recovery.json")
}

pub unsafe fn ask_save_one(parent: *mut GtkWindow, title: &str) -> i32 {
    ask_dialog(
        parent,
        "RetroProc",
        &format!("Save changes to {title}?"),
        &[("Save", SAVE), ("Don't Save", DISCARD), ("Cancel", GTK_RESPONSE_CANCEL)],
    )
}

/// Main window close, File > Exit: asks about unsaved tabs, then stores the session and quits.
pub unsafe fn request_quit() {
    if QUITTING.with(|q| q.replace(true)) {
        return;
    }
    if confirm_unsaved() {
        finish_quit();
    } else {
        QUITTING.with(|q| q.set(false));
    }
}

/// False when the user cancelled, here or in a Save As dialog.
unsafe fn confirm_unsaved() -> bool {
    let mut parent = std::ptr::null_mut();
    let mut dirty: Vec<(usize, String, Option<String>)> = Vec::new();
    with_app(|app| {
        parent = app.main_win.win.window;
        dirty = app
            .main_win
            .tabs
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.is_dirty())
            .map(|(i, t)| (i, t.title.clone(), t.path.clone()))
            .collect();
    });
    let choice = match dirty.as_slice() {
        [] => return true,
        [(_, title, _)] => ask_save_one(parent, title),
        many => {
            // Two files of the same name are told apart by their folders.
            let names: Vec<String> = many
                .iter()
                .map(|(_, title, path)| match path {
                    Some(p) if many.iter().filter(|m| m.1 == *title).count() > 1 => p.clone(),
                    _ => title.clone(),
                })
                .collect();
            let (choice, ticked) = crate::gui::win95_dialogs::ask_list_dialog(
                parent,
                "RetroProc",
                "Which files should be saved?\n\nChanges in the files without a tick are lost.",
                &names,
                &[("Save Selected", SAVE), ("Don't Save Any", DISCARD), ("Cancel", GTK_RESPONSE_CANCEL)],
            );
            let mut ticked = ticked.into_iter();
            dirty.retain(|_| ticked.next() == Some(true));
            choice
        }
    };
    match choice {
        SAVE => dirty.iter().all(|(idx, ..)| save_tab(*idx, false)),
        DISCARD => true,
        _ => false,
    }
}

unsafe fn finish_quit() {
    crate::gui::ext::save_layout();
    save_settings();
    with_app_mut(|app| {
        let buf = gtk_text_view_get_buffer(app.main_win.editor_tv);
        let mut it = GtkTextIter::default();
        gtk_text_buffer_get_iter_at_mark(buf, &mut it, gtk_text_buffer_get_insert(buf));
        app.main_win.tabs.active_mut().selection = Selection::point(gtk_text_iter_get_offset(&it).max(0) as usize);
        // The settings live in settings.json, not in the session.
        let session = Session::capture(
            &app.main_win.tabs,
            &Default::default(),
            std::mem::take(&mut app.main_win.saved_histories),
        );
        let _ = std::fs::create_dir_all(crate::platform::config_dir());
        if let Err(e) = write_atomic(&session_path(), session.to_json().as_bytes()) {
            eprintln!("session not saved: {e}");
        }
    });
    let _ = std::fs::remove_file(recovery_path());
    gtk_main_quit();
}

/// Brings back the last session's tabs and editor settings, then starts crash recovery.
pub unsafe fn restore_on_startup() {
    // Oversized files are ignored (the app starts with a fresh session).
    let session = retroproc_editor::session::read_capped(&session_path())
        .ok()
        .and_then(|s| Session::from_json(&s));
    // settings.json wins. Without one, the settings of an older session.json move over.
    let loaded = retroproc_editor::settings::load_settings_file(&settings_path());
    let settings = match (&session, loaded.found) {
        (Some(s), false) => s.settings.clone(),
        _ => loaded.settings.clone(),
    };
    let warning = loaded.warning.clone();
    with_app_mut(|app| {
        let mw = &mut app.main_win;
        mw.settings = settings;
        mw.apply_zoom_css();
        gtk_text_view_set_wrap_mode(
            mw.editor_tv,
            if mw.settings.word_wrap { GTK_WRAP_WORD_CHAR } else { GTK_WRAP_NONE },
        );
    });
    with_app_mut(|app| crate::gui::edit_ext::apply_keymap(app));
    save_settings();
    if let Some(w) = warning {
        let mut parent = std::ptr::null_mut();
        with_app(|app| parent = app.main_win.win.window);
        show_error_dialog(parent, "Settings", &w);
    }
    if let Some(session) = session {
        with_app_mut(|app| {
            let mw = &mut app.main_win;
            gtk_text_view_set_wrap_mode(
                mw.editor_tv,
                if mw.settings.word_wrap { GTK_WRAP_WORD_CHAR } else { GTK_WRAP_NONE },
            );
            if let Some(mut tabs) = session.restore_tabs(|p| read_asm_file(p).ok()) {
                for tab in tabs.tabs.iter_mut() {
                    // Remember how the file is stored, so saving it keeps its encoding.
                    if let Some(Ok((text, meta))) = tab.path.as_deref().map(read_asm_file_meta) {
                        if text == tab.text() {
                            tab.file = meta;
                        }
                    }
                }
                mw.tabs = tabs;
            }
            mw.saved_histories = session.histories;
            app.current_file = app.main_win.tabs.active().path.clone();
            load_active_tab_into_view(app);
            lsp_notify_open(app);
        });
    } else {
        with_app_mut(|app| crate::gui::frm_main::run_live_editor_check_app(app));
    }
    with_app(|app| crate::gui::customize::apply(app)); // the settings are known only now
    crate::gui::ext::load_layout();
    g_idle_add(on_recovery_prompt, std::ptr::null_mut());
    g_timeout_add(RECOVERY_INTERVAL_MS, on_recovery_tick, std::ptr::null_mut());
}

unsafe extern "C" fn on_recovery_prompt(_data: gpointer) -> gboolean {
    let path = recovery_path();
    let tabs: Vec<SessionTab> = retroproc_editor::session::read_capped(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if tabs.is_empty() {
        let _ = std::fs::remove_file(&path);
        return GFALSE;
    }
    let mut parent = std::ptr::null_mut();
    with_app(|app| parent = app.main_win.win.window);
    let names: Vec<&str> = tabs.iter().map(|t| t.title.as_str()).collect();
    let answer = ask_dialog(
        parent,
        "Recover",
        &format!("Recover unsaved work from the last session?\n\n{}", names.join("\n")),
        &[("Yes", SAVE), ("No", DISCARD)],
    );
    let _ = std::fs::remove_file(&path);
    if answer != SAVE {
        return GFALSE;
    }
    with_app_mut(|app| {
        let mgr = &mut app.main_win.tabs;
        for t in tabs {
            let text = t.text.unwrap_or_default();
            let open = t.path.as_ref().and_then(|p| mgr.tabs.iter().position(|x| x.path.as_ref() == Some(p)));
            match open {
                Some(i) => mgr.active_idx = i,
                None => {
                    let disk = t.path.as_deref().and_then(|p| read_asm_file(p).ok()).unwrap_or_default();
                    mgr.new_tab(&t.title, t.path.clone(), &disk);
                }
            }
            // Applied as an edit, so the tab shows as unsaved.
            mgr.active_mut().apply_text_replace(&text, t.cursor.min(text.chars().count()), false);
        }
        app.current_file = app.main_win.tabs.active().path.clone();
        load_active_tab_into_view(app);
        lsp_notify_open(app);
        set_label_text(app.main_win.status_lbl, "Recovered unsaved work from the last session");
    });
    GFALSE
}

unsafe extern "C" fn on_recovery_tick(_data: gpointer) -> gboolean {
    crate::gui::ext::save_layout();
    save_settings();
    with_app(|app| {
        let snap = serde_json::to_string(&recovery_snapshot(&app.main_win.tabs)).unwrap_or_default();
        LAST_SNAPSHOT.with(|last| {
            if *last.borrow() == snap {
                return;
            }
            let path = recovery_path();
            let ok = if snap.len() as u64 > retroproc_editor::recording::MAX_FILE_BYTES {
                true // too big to be read back; skip instead of writing a file that is refused
            } else if snap == "[]" {
                std::fs::remove_file(&path).is_ok() || !path.exists()
            } else {
                let _ = std::fs::create_dir_all(crate::platform::config_dir());
                write_atomic(&path, snap.as_bytes()).is_ok()
            };
            if ok {
                *last.borrow_mut() = snap;
            }
        });
    });
    GTRUE
}

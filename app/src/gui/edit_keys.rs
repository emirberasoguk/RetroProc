//! The keyboard shortcuts window: press a key to assign it, import and export the keymap.

use crate::gui::edit_ext::{apply_keymap, default_key_entries, key_entries};
use crate::gui::edit_gtk::*;
use crate::gui::gtk_ffi::*;
use crate::gui::win95_theme::Win95Window;
use crate::gui::{with_app, with_app_mut};
use retroproc_editor::keymap;
use std::cell::RefCell;

pub struct KeysWindow {
    pub win: Win95Window,
    rows: *mut GtkWidget,
    info: *mut GtkWidget,
}

thread_local! {
    /// Command of each row button, by row number.
    static ROWS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    /// The small "press a key" window and the command it is for.
    static CAPTURE: RefCell<Option<(Win95Window, &'static str)>> = const { RefCell::new(None) };
}

fn changed() {
    with_app(|app| unsafe { app.refresh_taskbar() });
}

pub unsafe fn open() {
    with_app_mut(|app| {
        if app.edit_ext.keys_win.is_none() {
            app.edit_ext.keys_win = Some(build());
        }
    });
    refresh();
    with_app(|app| {
        if let Some(k) = &app.edit_ext.keys_win {
            k.win.present();
        }
    });
}

unsafe fn build() -> KeysWindow {
    let win = Win95Window::new("shortcuts", "Keyboard Shortcuts", 560, 520, false, Some(changed));
    let col = gtk_box_new(GTK_ORIENTATION_VERTICAL, 4);
    gtk_container_set_border_width(col, 8);
    let hint = new_label("Click a shortcut, then press the new keys. Ctrl+Alt is kept for AltGr.");
    gtk_label_set_xalign(hint, 0.0);
    gtk_label_set_line_wrap(hint, GTRUE);
    gtk_box_pack_start(col, hint, GFALSE, GFALSE, 2);
    let sw = gtk_scrolled_window_new(std::ptr::null_mut(), std::ptr::null_mut());
    gtk_scrolled_window_set_policy(sw, GTK_POLICY_NEVER, GTK_POLICY_AUTOMATIC);
    let rows = gtk_box_new(GTK_ORIENTATION_VERTICAL, 2);
    gtk_container_add(sw, rows);
    gtk_box_pack_start(col, sw, GTRUE, GTRUE, 2);
    let info = new_label("");
    add_class(info, "win95-status");
    gtk_label_set_xalign(info, 0.0);
    gtk_box_pack_start(col, info, GFALSE, GFALSE, 2);
    let bar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
    for (label, f) in [
        ("Import...", on_import as unsafe extern "C" fn(*mut GtkWidget, gpointer)),
        ("Export...", on_export),
        ("Reset All", on_reset_all),
    ] {
        let b = new_button(label);
        connect_signal(b, "clicked", std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(f), std::ptr::null_mut());
        gtk_box_pack_start(bar, b, GFALSE, GFALSE, 2);
    }
    gtk_box_pack_start(col, bar, GFALSE, GFALSE, 2);
    gtk_box_pack_start(win.content_box, col, GTRUE, GTRUE, 2);
    KeysWindow { win, rows, info }
}

/// Rebuilds the rows from the current keymap.
pub unsafe fn refresh() {
    let mut data: Option<(*mut GtkWidget, *mut GtkWidget, Vec<(&'static str, String, String, bool)>)> = None;
    with_app(|app| {
        let Some(k) = &app.edit_ext.keys_win else { return };
        let entries = key_entries(&app.main_win.settings, &app.main_win.commands);
        let defaults = default_key_entries(&app.main_win.commands);
        let rows = app
            .main_win
            .commands
            .list()
            .iter()
            .map(|m| {
                let keys: Vec<String> = entries.iter().filter(|e| e.command == m.id).map(|e| keymap::label(&e.keys)).collect();
                let changed = app.main_win.settings.keymap.contains_key(m.id)
                    && entries.iter().filter(|e| e.command == m.id).map(|e| e.keys.clone()).collect::<Vec<_>>()
                        != defaults.iter().filter(|e| e.command == m.id).map(|e| e.keys.clone()).collect::<Vec<_>>();
                (m.id, m.title.clone(), keys.join(", "), changed)
            })
            .collect();
        data = Some((k.rows, k.info, rows));
    });
    let Some((rows_box, info, rows)) = data else { return };
    let kids = gtk_container_get_children(rows_box);
    let mut cur = kids;
    while !cur.is_null() {
        gtk_widget_destroy((*cur).data as *mut GtkWidget);
        cur = (*cur).next;
    }
    if !kids.is_null() {
        g_list_free(kids);
    }
    ROWS.with(|r| r.borrow_mut().clear());
    for (id, title, keys, changed) in rows {
        let idx = ROWS.with(|r| {
            r.borrow_mut().push(id);
            r.borrow().len() - 1
        });
        let h = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
        let l = new_label(&title);
        gtk_label_set_xalign(l, 0.0);
        gtk_widget_set_size_request(l, 280, -1);
        let shown = if keys.is_empty() { "-".to_string() } else { keys };
        let b = new_button(&if changed { format!("{shown} *") } else { shown });
        gtk_widget_set_size_request(b, 170, -1);
        connect_signal(b, "clicked", std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(on_assign), idx as gpointer);
        let r = new_button("Reset");
        connect_signal(r, "clicked", std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(on_reset_one), idx as gpointer);
        gtk_box_pack_start(h, l, GFALSE, GFALSE, 2);
        gtk_box_pack_start(h, b, GFALSE, GFALSE, 2);
        gtk_box_pack_start(h, r, GFALSE, GFALSE, 2);
        gtk_box_pack_start(rows_box, h, GFALSE, GFALSE, 0);
    }
    gtk_widget_show_all(rows_box);
    let _ = info;
}

unsafe fn say(text: &str) {
    with_app(|app| {
        if let Some(k) = &app.edit_ext.keys_win {
            set_label_text(k.info, text);
        }
    });
}

unsafe fn parent() -> *mut GtkWindow {
    let mut p = std::ptr::null_mut();
    with_app(|app| p = app.edit_ext.keys_win.as_ref().map_or(app.main_win.win.window, |k| k.win.window));
    p
}

unsafe extern "C" fn on_assign(_w: *mut GtkWidget, data: gpointer) {
    let Some(id) = ROWS.with(|r| r.borrow().get(data as usize).copied()) else { return };
    let mut title = String::new();
    with_app(|app| title = app.main_win.commands.get(id).map(|m| m.title.clone()).unwrap_or_default());
    let win = Win95Window::new("keycapture", "Press a shortcut", 360, 120, false, None);
    let col = gtk_box_new(GTK_ORIENTATION_VERTICAL, 6);
    gtk_container_set_border_width(col, 12);
    let l = new_label(&format!("{}\n{}", crate::i18n::t_dyn(&title), crate::i18n::t("Press the new shortcut. Esc cancels, Backspace removes it.")));
    gtk_box_pack_start(col, l, GTRUE, GTRUE, 2);
    gtk_box_pack_start(win.content_box, col, GTRUE, GTRUE, 2);
    gtk_widget_add_events(win.window, GDK_KEY_PRESS_MASK);
    connect_signal(
        win.window,
        "key-press-event",
        std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventKey, gpointer) -> gboolean, GCallback>(on_capture_key),
        std::ptr::null_mut(),
    );
    gtk_window_set_modal(win.window, GTRUE);
    gtk_window_set_transient_for(win.window, parent());
    win.present();
    CAPTURE.with(|c| *c.borrow_mut() = Some((win, id)));
}

fn is_modifier(kv: u32) -> bool {
    matches!(kv, 0xFFE1..=0xFFEE | 0xFE03 | 0xFF7E)
}

unsafe extern "C" fn on_capture_key(_w: *mut GtkWidget, ev: *mut GdkEventKey, _d: gpointer) -> gboolean {
    let (kv, st) = ((*ev).keyval, (*ev).state);
    if is_modifier(kv) {
        return GTRUE;
    }
    let Some((_, id)) = CAPTURE.with(|c| c.borrow().as_ref().map(|(w, id)| (w.window, *id))) else { return GTRUE };
    let mods = st & ((1 << 2) | (1 << 3) | 1);
    let close = || {
        if let Some((w, _)) = CAPTURE.with(|c| c.borrow_mut().take()) {
            gtk_widget_hide(w.window);
            gtk_window_set_modal(w.window, GFALSE);
        }
    };
    if kv == 0xFF1B && mods == 0 {
        close();
        return GTRUE;
    }
    if kv == 0xFF08 && mods == 0 {
        close();
        set_keys(id, vec![]);
        return GTRUE;
    }
    match crate::gui::frm_main::gdk_keyval_to_keystroke(kv, st) {
        Some(ks) if !keymap::is_reserved(&ks) => {
            close();
            assign(id, ks);
        }
        _ => say("That combination cannot be a shortcut (Ctrl+Alt is AltGr)."),
    }
    GTRUE
}

/// Saves the new keys of one command and puts them in effect.
unsafe fn set_keys(id: &'static str, keys: Vec<String>) {
    with_app_mut(|app| {
        app.main_win.settings.keymap.insert(id.to_string(), keys);
        apply_keymap(app);
    });
    crate::gui::session::save_settings();
    refresh();
}

unsafe fn assign(id: &'static str, ks: retroproc_editor::KeyStroke) {
    let mut clash: Vec<(&'static str, String)> = Vec::new();
    with_app(|app| {
        let entries = key_entries(&app.main_win.settings, &app.main_win.commands);
        for c in keymap::conflicts_with(&entries, id, &ks) {
            let title = app.main_win.commands.get(c).map(|m| crate::i18n::t_dyn(&m.title).into_owned()).unwrap_or_else(|| c.to_string());
            clash.push((c, title));
        }
    });
    if !clash.is_empty() {
        let names: Vec<&str> = clash.iter().map(|(_, t)| t.as_str()).collect();
        let answer = ask_dialog(
            parent(),
            "Keyboard Shortcuts",
            &format!("{} is already used by:\n{}\n\nAssign it here and remove it there?", keymap::label(&ks), names.join("\n")),
            &[("Reassign", 1), ("Cancel", GTK_RESPONSE_CANCEL)],
        );
        if answer != 1 {
            return;
        }
        // Take the key away from the others, keeping their remaining keys.
        with_app_mut(|app| {
            let entries = key_entries(&app.main_win.settings, &app.main_win.commands);
            for (c, _) in &clash {
                let rest: Vec<String> = entries.iter().filter(|e| e.command == *c && e.keys != ks).map(|e| e.keys.to_string()).collect();
                app.main_win.settings.keymap.insert(c.to_string(), rest);
            }
        });
    }
    set_keys(id, vec![ks.to_string()]);
}

unsafe extern "C" fn on_reset_one(_w: *mut GtkWidget, data: gpointer) {
    let Some(id) = ROWS.with(|r| r.borrow().get(data as usize).copied()) else { return };
    with_app_mut(|app| {
        app.main_win.settings.keymap.remove(id);
        apply_keymap(app);
    });
    crate::gui::session::save_settings();
    refresh();
}

unsafe extern "C" fn on_reset_all(_w: *mut GtkWidget, _d: gpointer) {
    with_app_mut(|app| {
        app.main_win.settings.keymap.clear();
        apply_keymap(app);
    });
    crate::gui::session::save_settings();
    refresh();
    say("All shortcuts are back to their defaults.");
}

unsafe fn choose_file(save: bool) -> Option<String> {
    let dlg = gtk_file_chooser_dialog_new(
        cstr_t(if save { "Export Shortcuts" } else { "Import Shortcuts" }).as_ptr(),
        parent(),
        if save { GTK_FILE_CHOOSER_ACTION_SAVE } else { GTK_FILE_CHOOSER_ACTION_OPEN },
        cstr_t("Cancel").as_ptr(),
        GTK_RESPONSE_CANCEL,
        cstr_t(if save { "Save" } else { "Open" }).as_ptr(),
        GTK_RESPONSE_ACCEPT,
        std::ptr::null::<libc::c_char>(),
    );
    if save {
        gtk_file_chooser_set_current_name(dlg, cstr("keymap.json").as_ptr());
        gtk_file_chooser_set_do_overwrite_confirmation(dlg, GTRUE);
    }
    let mut chosen = None;
    if gtk_dialog_run(dlg) == GTK_RESPONSE_ACCEPT {
        let p = gtk_file_chooser_get_filename(dlg);
        if !p.is_null() {
            chosen = Some(std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned());
            g_free(p as gpointer);
        }
    }
    gtk_widget_destroy(dlg);
    chosen
}

unsafe extern "C" fn on_export(_w: *mut GtkWidget, _d: gpointer) {
    let Some(path) = choose_file(true) else { return };
    let mut json = String::new();
    with_app(|app| json = keymap::export_json(&key_entries(&app.main_win.settings, &app.main_win.commands)));
    match std::fs::write(&path, json) {
        Ok(()) => say(&format!("Saved: {path}")),
        Err(e) => show_error_dialog(parent(), "Export Shortcuts", &e.to_string()),
    }
}

unsafe extern "C" fn on_import(_w: *mut GtkWidget, _d: gpointer) {
    let Some(path) = choose_file(false) else { return };
    let text = match retroproc_editor::session::read_capped(std::path::Path::new(&path)) {
        Ok(t) => t,
        Err(e) => return show_error_dialog(parent(), "Import Shortcuts", &e),
    };
    let mut result: Result<keymap::Overrides, String> = Err(String::new());
    with_app(|app| result = keymap::import_json(&text, &default_key_entries(&app.main_win.commands)));
    let overrides = match result {
        Ok(o) => o,
        Err(e) => return show_error_dialog(parent(), "Import Shortcuts", &e),
    };
    let mut clashes = String::new();
    with_app_mut(|app| {
        app.main_win.settings.keymap = overrides;
        apply_keymap(app);
        let entries = key_entries(&app.main_win.settings, &app.main_win.commands);
        for (k, ids) in keymap::conflicts(&entries) {
            clashes.push_str(&format!("{}: {}\n", keymap::label(&k), ids.join(", ")));
        }
    });
    crate::gui::session::save_settings();
    refresh();
    if clashes.is_empty() {
        say("Shortcuts imported.");
    } else {
        show_error_dialog(parent(), "Import Shortcuts", &format!("These shortcuts are used twice:\n{clashes}"));
    }
}

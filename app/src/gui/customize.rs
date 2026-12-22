//! The Customize window: which toolbar buttons and areas the main window and the emulator show.
//! The menus always stay, so everything can be turned on again.

use crate::gui::asm_gtk::gtk_widget_set_no_show_all;
use crate::gui::ext::Cmd;
use crate::gui::gtk_ffi::*;
use crate::gui::nav_gtk::on_click;
use crate::gui::session::write_settings;
use crate::gui::win95_theme::Win95Window;
use crate::gui::{with_app, with_app_mut, NativeGuiApp};

pub const COMMANDS: &[Cmd] =
    &[Cmd { id: "view.customize", title: "Customize Buttons and Areas...", keys: "", menu: "View" }];

/// Something that can be turned off. Both windows list the widgets under the same keys.
pub struct Part {
    /// Also the key in `settings.json`.
    pub key: &'static str,
    pub label: &'static str,
    pub default: bool,
}

const fn on(key: &'static str, label: &'static str) -> Part {
    Part { key, label, default: true }
}

const fn off(key: &'static str, label: &'static str) -> Part {
    Part { key, label, default: false }
}

type Section = (&'static str, &'static [Part]);

/// One column of the window for each of the two windows.
const COLUMNS: [(&str, [Section; 2]); 2] = [
    (
        "Main Window",
        [
            (
                "Toolbar buttons",
                &[
                    off("main.new", "New"),
                    on("main.open", "Open"),
                    on("main.save", "Save"),
                    on("main.undo", "Undo"),
                    on("main.redo", "Redo"),
                    on("main.compile", "Compile"),
                    on("main.emulate", "Emulate"),
                    off("main.breakpoint", "Breakpoint"),
                    on("main.problems", "Problems"),
                    on("main.history", "History"),
                    on("main.examples", "Examples"),
                    on("main.help", "Help"),
                ],
            ),
            (
                "Areas",
                &[
                    on("main.toolbar", "Toolbar"),
                    on("main.tabs", "Tab bar"),
                    on("main.output", "Output box"),
                    on("main.status", "Status bar and zoom"),
                    on("main.windows", "Window list"),
                ],
            ),
        ],
    ),
    (
        "Emulator",
        [
            (
                "Buttons",
                &[
                    on("emu.back", "Step Back"),
                    on("emu.step", "Step Forward"),
                    on("emu.run", "Run"),
                    on("emu.reset", "Reset"),
                    on("emu.delay", "Delay slider"),
                    on("emu.screen", "Screen"),
                    on("emu.flags", "Flags"),
                    on("emu.stack", "Stack"),
                    on("emu.vars", "Vars"),
                    on("emu.memory", "Memory"),
                    on("emu.source", "Source"),
                ],
            ),
            (
                "Areas",
                &[
                    on("emu.toolbar", "Toolbar"),
                    on("emu.registers", "Registers"),
                    on("emu.memlist", "Memory List"),
                    on("emu.disasm", "Disassembly"),
                    on("emu.quick", "Quick view bar"),
                    on("emu.status", "Status bar"),
                ],
            ),
        ],
    ),
];

pub fn parts() -> impl Iterator<Item = &'static Part> {
    COLUMNS.iter().flat_map(|(_, sections)| sections).flat_map(|(_, parts)| *parts)
}

pub struct Customize {
    pub win: Win95Window,
    /// In the order of `parts()`.
    checks: Vec<*mut GtkWidget>,
}

fn on_window_state() {
    unsafe { with_app(|a| a.refresh_taskbar()) }
}

unsafe fn strong_label(text: &str) -> *mut GtkWidget {
    let l = new_label(text);
    gtk_label_set_xalign(l, 0.0);
    add_class(l, "win95-strong");
    l
}

pub unsafe fn init(app: &mut NativeGuiApp) {
    let win = Win95Window::new("customize", "Customize Buttons and Areas", 420, 440, false, Some(on_window_state));
    let page = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
    gtk_container_set_border_width(page, 10);
    let columns = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 10);
    let mut checks = Vec::new();
    for (title, sections) in &COLUMNS {
        let frame = gtk_frame_new(cstr(title).as_ptr());
        let col = gtk_box_new(GTK_ORIENTATION_VERTICAL, 2);
        gtk_container_set_border_width(col, 8);
        for (heading, parts) in sections {
            gtk_box_pack_start(col, strong_label(heading), GFALSE, GFALSE, 4);
            for part in *parts {
                let c = gtk_check_button_new_with_label(cstr(part.label).as_ptr());
                on_click(c, "toggled", on_toggled, part as *const Part as gpointer);
                gtk_box_pack_start(col, c, GFALSE, GFALSE, 0);
                checks.push(c);
            }
        }
        gtk_container_add(frame, col);
        gtk_box_pack_start(columns, frame, GTRUE, GTRUE, 0);
    }
    gtk_box_pack_start(page, columns, GTRUE, GTRUE, 0);
    let row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
    let reset = new_button("Default Layout");
    on_click(reset, "clicked", on_reset, std::ptr::null_mut());
    let close = new_button("Close");
    on_click(close, "clicked", on_close, std::ptr::null_mut());
    gtk_box_pack_start(row, reset, GFALSE, GFALSE, 0);
    gtk_box_pack_end(row, close, GFALSE, GFALSE, 0);
    gtk_box_pack_start(page, row, GFALSE, GFALSE, 0);
    gtk_box_pack_start(win.content_box, page, GTRUE, GTRUE, 0);
    app.customize = Some(Customize { win, checks });
    apply(app);
}

pub fn windows(app: &NativeGuiApp) -> Option<&Win95Window> {
    app.customize.as_ref().map(|c| &c.win)
}

pub unsafe fn run(id: &str) -> bool {
    if id != "view.customize" {
        return false;
    }
    // The check boxes report the change, which does nothing while the app is in use.
    with_app_mut(|app| show_checks(app));
    with_app(|app| {
        if let Some(c) = &app.customize {
            c.win.present();
        }
    });
    true
}

fn is_on(app: &NativeGuiApp, part: &Part) -> bool {
    app.main_win.settings.toggles.get(part.key).copied().unwrap_or(part.default)
}

unsafe fn show_checks(app: &NativeGuiApp) {
    let Some(c) = &app.customize else { return };
    for (part, w) in parts().zip(&c.checks) {
        gtk_toggle_button_set_active(*w, if is_on(app, part) { GTRUE } else { GFALSE });
    }
}

/// `no_show_all` keeps a part hidden when its window is presented, which shows all widgets.
unsafe fn set_shown(w: *mut GtkWidget, shown: bool) {
    gtk_widget_set_no_show_all(w, if shown { GFALSE } else { GTRUE });
    if shown {
        gtk_widget_show_all(w);
    } else {
        gtk_widget_hide(w);
    }
}

/// Shows and hides the parts. The tutorial points at the default ones, so they are all there
/// while it runs.
pub unsafe fn apply(app: &NativeGuiApp) {
    let tutorial = app.tutorial.step.is_some();
    let shown = |key: &str| parts().find(|p| p.key == key).is_none_or(|p| is_on(app, p) || (tutorial && p.default));
    // Zen mode hides the areas of the main window itself and calls this when it ends.
    if !app.edit_ext.zen {
        for (key, w) in app.main_win.parts.iter() {
            set_shown(*w, shown(key));
        }
        let mut before = false;
        for (line, keys) in &app.main_win.tool_groups {
            let any = keys.iter().any(|k| shown(k));
            if !line.is_null() {
                set_shown(*line, any && before);
            }
            before |= any;
        }
    }
    for (key, w) in app.emu_win.parts.iter() {
        set_shown(*w, shown(key));
    }
    let buttons = ["emu.back", "emu.step", "emu.run", "emu.reset"].iter().any(|k| shown(k));
    set_shown(app.emu_win.tool_line, buttons && shown("emu.delay"));
}

unsafe extern "C" fn on_toggled(w: *mut GtkWidget, data: gpointer) {
    let part = &*(data as *const Part);
    let shown = gtk_toggle_button_get_active(w) != 0;
    with_app_mut(|app| {
        let toggles = &mut app.main_win.settings.toggles;
        if shown == part.default {
            toggles.remove(part.key);
        } else {
            toggles.insert(part.key.to_string(), shown);
        }
        write_settings(&app.main_win.settings);
        apply(app);
    });
}

unsafe extern "C" fn on_reset(_w: *mut GtkWidget, _d: gpointer) {
    with_app_mut(|app| {
        app.main_win.settings.toggles.retain(|key, _| parts().all(|p| p.key != key));
        write_settings(&app.main_win.settings);
        show_checks(app);
        apply(app);
    });
}

unsafe extern "C" fn on_close(_w: *mut GtkWidget, _d: gpointer) {
    with_app(|app| {
        if let Some(c) = &app.customize {
            c.win.hide();
            app.refresh_taskbar();
        }
    });
}

/// Packs a toolbar so that a right click on it opens the window; returns the outer widget.
pub unsafe fn with_right_click(toolbar: *mut GtkWidget) -> *mut GtkWidget {
    let outer = gtk_event_box_new();
    gtk_container_add(outer, toolbar);
    gtk_widget_add_events(outer, GDK_BUTTON_PRESS_MASK);
    connect_signal(
        outer,
        "button-press-event",
        std::mem::transmute::<
            unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventButton, gpointer) -> gboolean,
            GCallback,
        >(on_toolbar_press),
        std::ptr::null_mut(),
    );
    gtk_widget_set_tooltip_text(outer, cstr("Right-click to choose the buttons").as_ptr());
    outer
}

unsafe extern "C" fn on_toolbar_press(_w: *mut GtkWidget, ev: *mut GdkEventButton, _d: gpointer) -> gboolean {
    if (*ev).button != 3 {
        return GFALSE;
    }
    run("view.customize");
    GTRUE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_are_unique_and_translated() {
        let known: std::collections::HashSet<_> = crate::i18n::entries().map(|(en, _)| *en).collect();
        let mut keys = std::collections::HashSet::new();
        for p in parts() {
            assert!(keys.insert(p.key), "duplicate part {}", p.key);
            assert!(known.contains(p.label), "no translation for {:?}", p.label);
        }
    }
}

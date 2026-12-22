//! The Welcome window: tutorial, examples, lessons, recent files, tip of the day and the
//! projects folder. It opens at startup until that is turned off, and from the Help menu.

use crate::gui::asm_gtk::gtk_label_set_max_width_chars;
use crate::gui::edit_gtk::gtk_label_set_line_wrap;
use crate::gui::ext::Cmd;
use crate::gui::frm_main::{on_open_recent, MainWindow};
use crate::gui::gtk_ffi::*;
use crate::gui::nav_gtk::on_click;
use crate::gui::win95_theme::Win95Window;
use crate::gui::{projects, tutorial, with_app, with_app_mut, NativeGuiApp};

pub const COMMANDS: &[Cmd] = &[
    Cmd { id: "help.welcome", title: "Welcome Window", keys: "", menu: "Help" },
    Cmd { id: "help.tutorial", title: "Start the Tutorial", keys: "", menu: "Help" },
];

/// The Turkish texts are in `i18n/tr_tour.rs`.
pub const TIPS: &[&str] = &[
    "F2 renames a label or variable everywhere while you type.",
    "Shift+F9 sets a breakpoint with a condition, such as CX == 0.",
    "Type com on an empty line and press Tab to insert a whole program.",
    "Step Back takes back the last instruction, with its registers and memory.",
    "F4 replays how the code in the tab was written.",
    "Rest the mouse on an instruction to read what it does.",
    "Alt+Enter offers a quick fix for the line, such as adding BYTE PTR.",
    "Ctrl+K turns the selected lines into comments and back.",
    "Alt+Shift+F lines up the code. The program keeps its bytes.",
    "Ctrl+Shift+P opens a list of every command.",
    "View > Addresses and Bytes On/Off shows the machine code next to each line.",
    "A program that ends with RET or INT 20h does not run on into its data.",
];

const RECENT_SHOWN: usize = 5;

pub struct Welcome {
    pub win: Win95Window,
    tip: *mut GtkWidget,
    tip_idx: usize,
    recent: *mut GtkWidget,
    folder: *mut GtkWidget,
}

fn on_window_state() {
    unsafe { with_app(|a| a.refresh_taskbar()) }
}

unsafe fn left_label(text: &str) -> *mut GtkWidget {
    let l = new_label(text);
    gtk_label_set_xalign(l, 0.0);
    l
}

pub unsafe fn init(app: &mut NativeGuiApp) {
    let win = Win95Window::new("welcome", "Welcome", 540, 400, false, Some(on_window_state));
    let page = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
    gtk_container_set_border_width(page, 10);
    let title = left_label("Welcome to RetroProc");
    add_class(title, "win95-heading");
    gtk_box_pack_start(page, title, GFALSE, GFALSE, 0);

    let top = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 10);
    let tip_box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
    add_class(tip_box, "win95-notice");
    let did_you_know = left_label("Did you know...");
    add_class(did_you_know, "win95-strong");
    let day = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400);
    let tip_idx = day as usize % TIPS.len();
    let tip = left_label(TIPS[tip_idx]);
    gtk_label_set_line_wrap(tip, GTRUE);
    gtk_label_set_max_width_chars(tip, 40);
    for l in [did_you_know, tip] {
        gtk_box_pack_start(tip_box, l, GFALSE, GFALSE, 4);
    }
    gtk_box_pack_start(top, tip_box, GTRUE, GTRUE, 0);
    let buttons = gtk_box_new(GTK_ORIENTATION_VERTICAL, 4);
    let start = new_button("Start the Tutorial");
    crate::gui::ext::connect_command(start, "help.tutorial");
    let examples = gtk_menu_button_new();
    gtk_container_add(examples, new_label("Examples"));
    let menu = MainWindow::build_examples_menu();
    gtk_widget_show_all(menu);
    gtk_menu_button_set_popup(examples, menu);
    let lessons = new_button("Lessons");
    on_click(lessons, "clicked", on_lessons, std::ptr::null_mut());
    let next = new_button("Next Tip");
    on_click(next, "clicked", on_next_tip, std::ptr::null_mut());
    for b in [start, examples, lessons, next] {
        gtk_box_pack_start(buttons, b, GFALSE, GFALSE, 0);
    }
    gtk_box_pack_start(top, buttons, GFALSE, GFALSE, 0);
    gtk_box_pack_start(page, top, GFALSE, GFALSE, 0);

    let recent_title = left_label("Recent Files");
    add_class(recent_title, "win95-strong");
    gtk_box_pack_start(page, recent_title, GFALSE, GFALSE, 0);
    let recent = gtk_box_new(GTK_ORIENTATION_VERTICAL, 2);
    gtk_box_pack_start(page, recent, GTRUE, GTRUE, 0);

    let row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
    let folder = gtk_entry_new();
    let browse = new_button("Browse...");
    on_click(browse, "clicked", projects::on_browse_clicked, folder as gpointer);
    gtk_box_pack_start(row, new_label("Projects folder:"), GFALSE, GFALSE, 0);
    gtk_box_pack_start(row, folder, GTRUE, GTRUE, 0);
    gtk_box_pack_start(row, browse, GFALSE, GFALSE, 0);
    gtk_box_pack_start(page, row, GFALSE, GFALSE, 0);

    let bottom = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
    let at_start = gtk_check_button_new_with_label(cstr("Show this window at startup").as_ptr());
    gtk_toggle_button_set_active(at_start, if app.config.show_welcome { GTRUE } else { GFALSE });
    on_click(at_start, "toggled", on_at_start, std::ptr::null_mut());
    let close = new_button("Close");
    on_click(close, "clicked", on_close, std::ptr::null_mut());
    gtk_box_pack_start(bottom, at_start, GTRUE, GTRUE, 0);
    gtk_box_pack_start(bottom, close, GFALSE, GFALSE, 0);
    gtk_box_pack_start(page, bottom, GFALSE, GFALSE, 0);
    gtk_box_pack_start(win.content_box, page, GTRUE, GTRUE, 0);

    on_click(folder, "changed", on_folder_changed, std::ptr::null_mut());
    app.welcome = Some(Welcome { win, tip, tip_idx, recent, folder });
}

pub fn windows(app: &NativeGuiApp) -> Option<&Win95Window> {
    app.welcome.as_ref().map(|w| &w.win)
}

pub unsafe fn open() {
    let mut folder = std::ptr::null_mut();
    with_app(|app| folder = app.welcome.as_ref().map_or(folder, |w| w.folder));
    if folder.is_null() {
        return;
    }
    let mut dir = String::new();
    with_app(|app| dir = app.config.projects_dir.clone());
    // Outside `with_app`, because the entry reports the change.
    set_entry_text(folder, &dir);
    with_app(|app| {
        let Some(w) = &app.welcome else { return };
        w.list_recent(&app.config.recent_files);
        w.win.present();
    });
}

pub unsafe fn open_at_startup() {
    let mut wanted = false;
    with_app(|app| wanted = app.config.show_welcome);
    if wanted {
        open();
        // Over the main window, which starts at the top left.
        with_app(|app| {
            if let Some(w) = &app.welcome {
                w.win.move_to(230, 150);
            }
        });
    }
}

impl Welcome {
    unsafe fn list_recent(&self, files: &[String]) {
        let kids = gtk_container_get_children(self.recent);
        let mut cur = kids;
        while !cur.is_null() {
            gtk_container_remove(self.recent, (*cur).data as *mut GtkWidget);
            cur = (*cur).next;
        }
        if !kids.is_null() {
            g_list_free(kids);
        }
        if files.is_empty() {
            gtk_box_pack_start(self.recent, left_label("Files that you open or save are listed here."), GFALSE, GFALSE, 0);
        }
        for (i, path) in files.iter().take(RECENT_SHOWN).enumerate() {
            let l = left_label(path);
            gtk_label_set_ellipsize(l, 1); // PANGO_ELLIPSIZE_START: the file name matters most
            let b = gtk_button_new();
            gtk_container_add(b, l);
            on_click(b, "clicked", on_open_recent, i as gpointer);
            gtk_box_pack_start(self.recent, b, GFALSE, GFALSE, 0);
        }
    }
}

pub unsafe fn run(id: &str) -> bool {
    match id {
        "help.welcome" => open(),
        "help.tutorial" => tutorial::start(),
        _ => return false,
    }
    true
}

/// A file or an example was chosen, so the window has done its job.
pub unsafe fn tab_shown(app: &NativeGuiApp) {
    if let Some(w) = app.welcome.as_ref().filter(|w| w.win.is_visible()) {
        w.win.hide();
        // The window reports it too, but not while the app is in use.
        app.refresh_taskbar();
    }
}

unsafe extern "C" fn on_close(_w: *mut GtkWidget, _d: gpointer) {
    with_app(|app| tab_shown(app));
}

unsafe extern "C" fn on_lessons(_w: *mut GtkWidget, _d: gpointer) {
    with_app(|app| app.help_win.open_lessons());
}

unsafe extern "C" fn on_next_tip(_w: *mut GtkWidget, _d: gpointer) {
    with_app_mut(|app| {
        if let Some(w) = &mut app.welcome {
            w.tip_idx = (w.tip_idx + 1) % TIPS.len();
            set_label_text(w.tip, TIPS[w.tip_idx]);
        }
    });
}

unsafe extern "C" fn on_at_start(w: *mut GtkWidget, _d: gpointer) {
    let on = gtk_toggle_button_get_active(w) != 0;
    with_app_mut(|app| {
        app.config.show_welcome = on;
        let _ = app.config.save();
    });
}

unsafe extern "C" fn on_folder_changed(w: *mut GtkWidget, _d: gpointer) {
    let dir = get_entry_text(w).trim().to_string();
    with_app_mut(|app| {
        if !dir.is_empty() && dir != app.config.projects_dir {
            projects::set_projects_dir(app, dir);
        }
    });
}

//! Debugging inside the editor: breakpoints, the current line, watches, live values, and the
//! window layout that is kept between sessions. Called from `gui/ext.rs`.

use crate::assembler::assemble;
use crate::cpu::breakpoints::{code_lines, nearest_code_line, BreakpointRule, Goal, Stop};
use crate::cpu::Cpu8086;
use crate::gui::device_hint::DeviceHint;
use crate::gui::debug_list::{Bp, Breakpoints, LineMap, Program, ADDRESSES};
use crate::gui::ext::{enabled, Cmd, Toggle};
use crate::gui::gtk_ffi::*;
use crate::gui::win95_theme::Win95Window;
use crate::gui::{frm_main, nav_actions, nav_gtk, nav_gutter, nav_list, nav_panels, with_app, with_app_mut, NativeGuiApp};
use crate::i18n::{t, tf};
use crate::types::{phys_addr, AssemblerResult};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

pub const COMMANDS: &[Cmd] = &[
    Cmd { id: "debug.run", title: "Run / Continue Program", keys: "", menu: "Run" },
    Cmd { id: "debug.pause", title: "Pause", keys: "f6", menu: "Run" },
    Cmd { id: "debug.stop", title: "Stop Debugging", keys: "shift+f5", menu: "Run" },
    Cmd { id: "debug.restart", title: "Restart Program", keys: "ctrl+shift+f5", menu: "Run" },
    Cmd { id: "debug.stepOver", title: "Step Over", keys: "f10", menu: "Run" },
    Cmd { id: "debug.stepInto", title: "Step Into", keys: "f8", menu: "Run" },
    Cmd { id: "debug.stepBack", title: "Step Back", keys: "", menu: "Run" },
    Cmd { id: "debug.stepOut", title: "Step Out", keys: "shift+f8", menu: "Run" },
    Cmd { id: "debug.toggleBreakpoint", title: "Toggle Breakpoint", keys: "f9", menu: "Run" },
    Cmd { id: "debug.editBreakpoint", title: "Conditional Breakpoint...", keys: "shift+f9", menu: "Run" },
    Cmd { id: "debug.panel", title: "Watches and Breakpoints", keys: "", menu: "Run" },
];

const MARGIN: &str = "debug.margin";
pub const BYTES: &str = "debug.bytes";
const REOPEN: &str = "debug.reopen";

pub const TOGGLES: &[Toggle] = &[
    Toggle { key: MARGIN, label: "Breakpoint margin in the editor", default: true },
    Toggle { key: BYTES, label: "Machine code bytes in Disassembly", default: false },
    Toggle { key: REOPEN, label: "Reopen the windows of the last session", default: true },
];

/// One column for breakpoints, the current line, problems and bookmarks.
const MARGIN_W: i32 = 18;
const MARK_X: f64 = MARGIN_W as f64 / 2.0;
const ROW_H: f64 = 18.0;
const HISTORY_MAX: usize = 64 * 1024;

type Click = unsafe extern "C" fn(*mut GtkWidget, gpointer);
type Draw = unsafe extern "C" fn(*mut GtkWidget, *mut cairo_t, gpointer) -> gboolean;
type Button = unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventButton, gpointer) -> gboolean;
type Key = unsafe extern "C" fn(*mut GtkWidget, *mut GdkEventKey, gpointer) -> gboolean;

#[repr(C)]
#[derive(Default)]
struct Rect {
    x: libc::c_int,
    y: libc::c_int,
    w: libc::c_int,
    h: libc::c_int,
}

/// `GTK_TEXT_WINDOW_WIDGET`
const WIDGET_COORDS: libc::c_int = 1;

extern "C" {
    fn gtk_text_view_get_visible_rect(tv: *mut GtkWidget, rect: *mut Rect);
    fn gtk_text_view_get_line_at_y(tv: *mut GtkWidget, it: *mut GtkTextIter, y: libc::c_int, top: *mut libc::c_int);
    fn gtk_text_view_get_line_yrange(tv: *mut GtkWidget, it: *const GtkTextIter, y: *mut libc::c_int, h: *mut libc::c_int);
    fn gtk_text_view_buffer_to_window_coords(
        tv: *mut GtkWidget, win: libc::c_int, x: libc::c_int, y: libc::c_int, wx: *mut libc::c_int, wy: *mut libc::c_int,
    );
    fn gtk_widget_translate_coordinates(
        from: *mut GtkWidget, to: *mut GtkWidget, x: libc::c_int, y: libc::c_int, dx: *mut libc::c_int, dy: *mut libc::c_int,
    ) -> gboolean;
    fn gtk_menu_popup_at_pointer(menu: *mut GtkWidget, trigger_event: *const libc::c_void);
    fn gtk_window_get_position(window: *mut GtkWidget, x: *mut libc::c_int, y: *mut libc::c_int);
    fn gtk_window_get_size(window: *mut GtkWidget, w: *mut libc::c_int, h: *mut libc::c_int);
    fn gtk_window_is_maximized(window: *mut GtkWidget) -> gboolean;
    fn gtk_settings_get_default() -> gpointer;
    fn g_object_set(object: gpointer, name: *const libc::c_char, ...);
}

struct Ui {
    margin: *mut GtkWidget,
    panel: Win95Window,
    watch_entry: *mut GtkWidget,
    watch_canvas: *mut GtkWidget,
    bp_canvas: *mut GtkWidget,
    panel_status: *mut GtkWidget,
    edit: Win95Window,
    edit_where: *mut GtkWidget,
    edit_condition: *mut GtkWidget,
    edit_hits: *mut GtkWidget,
    edit_log: *mut GtkWidget,
    edit_enabled: *mut GtkWidget,
    edit_error: *mut GtkWidget,
}

#[derive(Default)]
pub struct State {
    ui: Option<Ui>,
    pub breakpoints: Breakpoints,
    pub program: Option<Program>,
    /// Text of the active tab when it was last looked at, to follow the edits.
    text: String,
    text_tab: Option<usize>,
    /// Lines of the active tab that hold an instruction, from the last check without errors.
    code: BTreeMap<usize, usize>,
    watches: Vec<String>,
    watch_sel: Option<usize>,
    /// The watch that the entry changes instead of adding a new one.
    watch_edit: Option<usize>,
    bp_sel: usize,
    /// Breakpoint in the edit window: key and line.
    editing: (String, usize),
    menu_line: Cell<usize>,
    /// Last known place of every window that was opened: x, y, width, height.
    places: RefCell<BTreeMap<String, [i32; 4]>>,
    /// Emulator windows to open with the emulator, from the last session.
    reopen: Option<Vec<String>>,
    /// The log window was opened for this program.
    log_shown: bool,
    device_hint: Option<DeviceHint>,
}

impl State {
    pub fn device_hint(&mut self) -> Option<&mut DeviceHint> {
        self.device_hint.as_mut()
    }

    pub fn windows(&self) -> Vec<&Win95Window> {
        self.ui.iter().flat_map(|u| [&u.panel, &u.edit]).collect()
    }

    /// Breakpoint on an address of the loaded program, for the emulator windows.
    pub fn at(&self, addr: usize) -> Option<&Bp> {
        let own = self.program.as_ref().and_then(|p| self.breakpoints.get(&p.key, p.line_at(addr)?));
        own.or_else(|| self.breakpoints.get(ADDRESSES, addr))
    }
}

// ---- Widgets ----

unsafe fn on_click(w: *mut GtkWidget, signal: &str, f: Click, data: gpointer) {
    connect_signal(w, signal, std::mem::transmute::<Click, GCallback>(f), data);
}

unsafe fn canvas(parent: *mut GtkWidget, h: i32, draw: Draw, click: Button, key: Key) -> *mut GtkWidget {
    let sw = gtk_scrolled_window_new(std::ptr::null_mut(), std::ptr::null_mut());
    gtk_scrolled_window_set_policy(sw, GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
    add_class(sw, "win95-sunken");
    gtk_widget_set_size_request(sw, 400, h);
    let da = gtk_drawing_area_new();
    gtk_widget_set_can_focus(da, GTRUE);
    gtk_widget_add_events(da, GDK_BUTTON_PRESS_MASK | GDK_KEY_PRESS_MASK);
    connect_signal(da, "draw", std::mem::transmute::<Draw, GCallback>(draw), std::ptr::null_mut());
    connect_signal(da, "button-press-event", std::mem::transmute::<Button, GCallback>(click), std::ptr::null_mut());
    connect_signal(da, "key-press-event", std::mem::transmute::<Key, GCallback>(key), std::ptr::null_mut());
    gtk_container_add(sw, da);
    gtk_box_pack_start(parent, sw, GTRUE, GTRUE, 2);
    da
}

fn on_window_change() {
    crate::gui::on_window_state_changed();
}

unsafe fn button_row(parent: *mut GtkWidget, buttons: &[(&str, Click)]) {
    let row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
    for (label, f) in buttons {
        let b = new_button(label);
        on_click(b, "clicked", *f, std::ptr::null_mut());
        gtk_box_pack_start(row, b, GFALSE, GFALSE, 2);
    }
    gtk_box_pack_start(parent, row, GFALSE, GFALSE, 2);
}

unsafe fn left_label(text: &str) -> *mut GtkWidget {
    let l = new_label(text);
    gtk_label_set_xalign(l, 0.0);
    l
}

pub unsafe fn init(app: &mut NativeGuiApp) {
    app.debug_ext.device_hint = Some(DeviceHint::new(app.main_win.notice_box));
    let tv = app.main_win.editor_tv;
    let margin = gtk_drawing_area_new();
    gtk_widget_set_size_request(margin, MARGIN_W, -1);
    gtk_widget_add_events(margin, GDK_BUTTON_PRESS_MASK);
    connect_signal(margin, "draw", std::mem::transmute::<Draw, GCallback>(on_margin_draw), std::ptr::null_mut());
    // The line numbers take the same clicks: the margin alone is hard to hit.
    for w in [margin, app.main_win.line_num_tv] {
        nav_gtk::on_tooltip(w, on_margin_tooltip, std::ptr::null_mut());
        connect_signal(w, "button-press-event", std::mem::transmute::<Button, GCallback>(on_margin_click), std::ptr::null_mut());
    }
    gtk_box_pack_end(app.main_win.gutter_box, margin, GFALSE, GFALSE, 0);
    // The text view is drawn again after every scroll, edit and fold.
    connect_signal(tv, "draw", std::mem::transmute::<Draw, GCallback>(on_text_drawn), margin);

    let panel = Win95Window::new("debug_panel", "watches and breakpoints", 460, 460, false, Some(on_window_change));
    let vb = gtk_box_new(GTK_ORIENTATION_VERTICAL, 2);
    gtk_container_set_border_width(vb, 6);
    let top = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
    let watch_entry = gtk_entry_new();
    gtk_widget_set_hexpand(watch_entry, GTRUE);
    gtk_entry_set_placeholder_text(watch_entry, cstr("AX, [DS:SI], word ptr [BX+2], counter*2").as_ptr());
    let add = new_button("Add");
    gtk_box_pack_start(top, new_label("Watch:"), GFALSE, GFALSE, 2);
    gtk_box_pack_start(top, watch_entry, GTRUE, GTRUE, 2);
    gtk_box_pack_start(top, add, GFALSE, GFALSE, 2);
    gtk_box_pack_start(vb, top, GFALSE, GFALSE, 2);
    on_click(watch_entry, "activate", on_watch_add, std::ptr::null_mut());
    on_click(add, "clicked", on_watch_add, std::ptr::null_mut());
    let watch_canvas = canvas(vb, 150, on_watch_draw, on_watch_click, on_watch_key);
    button_row(vb, &[("Edit...", on_watch_edit), ("Remove", on_watch_remove)]);
    let bp_canvas = canvas(vb, 150, on_bp_draw, on_bp_click, on_bp_key);
    button_row(vb, &[("Go to", on_bp_goto), ("Edit...", on_bp_edit), ("Remove", on_bp_remove), ("Remove All", on_bp_clear)]);
    gtk_box_pack_start(panel.content_box, vb, GTRUE, GTRUE, 0);
    let panel_status = left_label("");
    add_class(panel_status, "win95-status");
    gtk_box_pack_start(panel.content_box, panel_status, GFALSE, GFALSE, 2);

    let edit = Win95Window::new("debug_bp_edit", "breakpoint", 420, 290, false, Some(on_window_change));
    let vb = gtk_box_new(GTK_ORIENTATION_VERTICAL, 3);
    gtk_container_set_border_width(vb, 8);
    let edit_where = left_label("");
    let edit_enabled = gtk_check_button_new_with_label(cstr("Enabled").as_ptr());
    let [edit_condition, edit_hits, edit_log] = [(); 3].map(|_| gtk_entry_new());
    gtk_box_pack_start(vb, edit_where, GFALSE, GFALSE, 2);
    gtk_box_pack_start(vb, edit_enabled, GFALSE, GFALSE, 2);
    for (label, entry, hint) in [
        ("Stop only when this is true:", edit_condition, "CX == 0 && [SI] != '$'"),
        ("Stop from this hit on (5, =5, %5 for every 5th):", edit_hits, "5"),
        ("Write this to the debug log instead of stopping:", edit_log, "ax={AX} count={counter}"),
    ] {
        gtk_entry_set_placeholder_text(entry, cstr(hint).as_ptr());
        gtk_box_pack_start(vb, left_label(label), GFALSE, GFALSE, 0);
        gtk_box_pack_start(vb, entry, GFALSE, GFALSE, 0);
        on_click(entry, "activate", on_edit_ok, std::ptr::null_mut());
    }
    button_row(vb, &[("OK", on_edit_ok), ("Cancel", on_edit_cancel)]);
    gtk_box_pack_start(edit.content_box, vb, GTRUE, GTRUE, 0);
    let edit_error = left_label("");
    add_class(edit_error, "win95-status");
    gtk_box_pack_start(edit.content_box, edit_error, GFALSE, GFALSE, 2);
    connect_signal(
        edit.window,
        "key-press-event",
        std::mem::transmute::<Key, GCallback>(on_edit_key),
        std::ptr::null_mut(),
    );

    // F10 is "step over" here; GTK gives it to the menu bar unless told otherwise.
    g_object_set(
        gtk_settings_get_default(),
        cstr("gtk-menu-bar-accel").as_ptr(),
        cstr("<Control>F10").as_ptr(),
        std::ptr::null::<libc::c_char>(),
    );

    app.debug_ext.ui = Some(Ui {
        margin,
        panel,
        watch_entry,
        watch_canvas,
        bp_canvas,
        panel_status,
        edit,
        edit_where,
        edit_condition,
        edit_hits,
        edit_log,
        edit_enabled,
        edit_error,
    });
}

/// Shows the margin when breakpoints or marks are on, and draws it again.
pub unsafe fn refresh_margin(app: &NativeGuiApp) {
    let Some(ui) = &app.debug_ext.ui else { return };
    let want = enabled(app, MARGIN) || nav_gutter::marks_on(app);
    if want != (gtk_widget_get_visible(ui.margin) != 0) {
        if want { gtk_widget_show(ui.margin) } else { gtk_widget_hide(ui.margin) }
    }
    gtk_widget_queue_draw(ui.margin);
}

/// Draws everything that shows breakpoints again.
unsafe fn redraw(app: &NativeGuiApp) {
    let Some(ui) = &app.debug_ext.ui else { return };
    refresh_margin(app);
    for w in [app.emu_win.disasm_canvas, app.aux.orig_canvas] {
        gtk_widget_queue_draw(w);
    }
    let s = &app.debug_ext;
    let count: usize = s.breakpoints.files.values().map(Vec::len).sum();
    for (w, rows) in [(ui.watch_canvas, s.watches.len()), (ui.bp_canvas, count)] {
        gtk_widget_set_size_request(w, 380, ((rows + 1) as f64 * ROW_H) as libc::c_int);
        gtk_widget_queue_draw(w);
    }
}

// ---- Hooks ----

/// Catches up with the tabs and the text. `src` is the text of the active tab.
unsafe fn sync(app: &mut NativeGuiApp, src: &str) {
    let tabs = &app.main_win.tabs;
    let id = tabs.active().id;
    let list: Vec<_> = tabs.tabs.iter().map(|t| (t.id, t.path.as_deref(), t.title.as_str())).collect();
    let s = &mut app.debug_ext;
    let mut changed = false;
    for (old, new) in s.breakpoints.sync_tabs(&list) {
        changed = true;
        if let Some(p) = s.program.as_mut().filter(|p| p.key == old) {
            p.key = new;
        }
    }
    if s.text_tab != Some(id) {
        s.text_tab = Some(id);
        s.text = src.to_string();
        s.code.clear();
    } else if s.text != src {
        let key = s.breakpoints.tab_key(id).to_string();
        let map = LineMap::new(&s.text, src);
        s.breakpoints.follow_edit(&key, &map);
        s.code = s.code.iter().filter_map(|(&l, &a)| Some((map.get(l)?, a))).collect();
        if let Some(p) = s.program.as_mut().filter(|p| p.key == key) {
            p.follow_edit(&map);
        }
        s.text = src.to_string();
        changed = true;
    }
    if changed {
        push(app);
    }
}

unsafe fn sync_now(app: &mut NativeGuiApp) -> String {
    let src = get_text_view_text(app.main_win.editor_tv);
    sync(app, &src);
    app.debug_ext.breakpoints.tab_key(app.main_win.tabs.active().id).to_string()
}

/// Hands the list to the CPU.
unsafe fn push(app: &mut NativeGuiApp) {
    let s = &app.debug_ext;
    let wanted = s.breakpoints.in_program(s.program.as_ref());
    app.cpu.retain_breakpoints(|a| wanted.contains_key(&a));
    for (addr, rule) in wanted {
        app.cpu.set_breakpoint(addr, rule);
    }
    redraw(app);
}

/// Removes the breakpoints of the active tab.
pub unsafe fn clear_tab(app: &mut NativeGuiApp) {
    let key = sync_now(app);
    app.debug_ext.breakpoints.files.remove(&key);
    push(app);
}

pub unsafe fn text_changed(_app: &mut NativeGuiApp) {}

pub unsafe fn after_check(app: &mut NativeGuiApp, src: &str, asm: &AssemblerResult) {
    sync(app, src);
    if asm.ok {
        app.debug_ext.code = code_lines(asm);
    }
    redraw(app);
}

pub unsafe fn tab_shown(app: &mut NativeGuiApp) {
    sync_now(app);
    redraw(app);
}

pub unsafe fn cpu_refreshed(app: &mut NativeGuiApp) {
    let zen = app.edit_ext.zen;
    if let Some(h) = &mut app.debug_ext.device_hint {
        h.refresh(&app.dev_wins, zen);
    }
    let lines = app.cpu.take_breakpoint_log();
    if !lines.is_empty() {
        let aux = &mut app.aux;
        for l in &lines {
            aux.debug_history.push_str(l);
            aux.debug_history.push('\n');
        }
        if aux.debug_history.len() > HISTORY_MAX {
            let from = aux.debug_history.len() - HISTORY_MAX / 2;
            let cut = aux.debug_history.bytes().skip(from).position(|b| b == b'\n').map_or(0, |i| from + i + 1);
            aux.debug_history.drain(..cut);
        }
        set_text_view_text(aux.debug_log_tv, &aux.debug_history);
        let buf = gtk_text_view_get_buffer(aux.debug_log_tv);
        gtk_text_view_scroll_to_mark(aux.debug_log_tv, gtk_text_buffer_get_insert(buf), 0.0, GFALSE, 0.0, 0.0);
        if !std::mem::replace(&mut app.debug_ext.log_shown, true) {
            app.aux.debug_win.present();
        }
    }
    redraw(app);
}

pub unsafe fn cursor_moved(_app: &mut NativeGuiApp) {}

/// A program was compiled from the active tab and is in the CPU.
pub unsafe fn program_loaded(app: &mut NativeGuiApp, opens_emulator: bool) {
    let key = sync_now(app);
    let lines = app.last_asm.as_ref().map(code_lines).unwrap_or_default();
    let count = app.last_source.split('\n').count();
    app.debug_ext.program = Some(Program::new(key, lines, count));
    app.debug_ext.log_shown = false;
    app.emu_win.stop_note.clear();
    push(app);
    if let Some(h) = &mut app.debug_ext.device_hint {
        h.program_loaded(&app.last_source);
    }
    if opens_emulator {
        if let Some(ids) = app.debug_ext.reopen.take().filter(|_| enabled(app, REOPEN)) {
            for w in emulator_windows(app).into_iter().filter(|w| ids.contains(&w.id)) {
                w.present();
            }
        }
    }
}

/// The last compilation failed, so the lines no longer say anything about the CPU.
pub unsafe fn program_gone(app: &mut NativeGuiApp) {
    app.debug_ext.program = None;
    if let Some(h) = &mut app.debug_ext.device_hint {
        h.dismiss();
    }
    push(app);
}

/// A state file was loaded. Its program is ours only when it is the one compiled last.
pub unsafe fn state_loaded(app: &mut NativeGuiApp) {
    let same = match (app.cpu.loaded_program(), &app.last_asm) {
        (Some(a), Some(b)) => a.binary == b.binary && a.load_segment == b.load_segment,
        _ => false,
    };
    if !same {
        app.debug_ext.program = None;
    }
    push(app);
}

/// A run stopped on its own; tells why.
pub unsafe fn stopped(app: &mut NativeGuiApp, stop: Stop) {
    let error = app.cpu.take_breakpoint_error();
    let note = match stop {
        Stop::Breakpoint => match error {
            Some(e) => format!("{}: {}", t("Breakpoint"), crate::i18n::t_dyn(&e)),
            None => t("Breakpoint").into_owned(),
        },
        Stop::Watchpoint(addr) => format!("{} {addr:05X}h", t("Watchpoint")),
        Stop::Condition => t("Stop condition").into_owned(),
        Stop::Halted => return set_label_text(app.main_win.status_lbl, "Program ended"),
        _ => return set_label_text(app.main_win.status_lbl, "Paused"),
    };
    set_label_text(app.main_win.status_lbl, &tf("Stopped: {}", &[&note]));
    app.emu_win.stop_note = note;
}

// ---- Breakpoint list ----

/// False when no instruction follows `line`. Without a compiled program every line is accepted.
fn can_stop(code: &BTreeMap<usize, usize>, line: usize) -> bool {
    code.is_empty() || nearest_code_line(code, line).is_some()
}

fn has_error(app: &NativeGuiApp, line: usize) -> bool {
    nav_actions::problems(app).iter().any(|p| !p.warning && p.line + 1 == line)
}

/// Adds or removes the breakpoint of an editor line.
unsafe fn toggle_line(app: &mut NativeGuiApp, line: usize) {
    let key = sync_now(app);
    let s = &mut app.debug_ext;
    if s.breakpoints.get(&key, line).is_some() {
        s.breakpoints.remove(&key, line);
    } else {
        if !can_stop(&s.code, line) {
            set_label_text(app.main_win.status_lbl, "No instruction on this line or after it, a breakpoint would never stop");
            return;
        }
        let line = nearest_code_line(&s.code, line).map_or(line, |(l, _)| l);
        if s.breakpoints.get(&key, line).is_none() {
            s.breakpoints.set(&key, Bp::at(line));
        }
    }
    push(app);
}

/// Adds or removes the breakpoint of an address; the one of the source line when it has one.
pub unsafe fn toggle_address(app: &mut NativeGuiApp, addr: usize) {
    sync_now(app);
    let s = &mut app.debug_ext;
    let (key, line) = match s.program.as_ref().and_then(|p| Some((p.key.clone(), p.line_at(addr)?))) {
        Some(at) if s.breakpoints.get(ADDRESSES, addr).is_none() => at,
        _ => (ADDRESSES.to_string(), addr),
    };
    s.breakpoints.toggle(&key, line);
    push(app);
}

unsafe fn cursor_line(app: &NativeGuiApp) -> usize {
    let buf = gtk_text_view_get_buffer(app.main_win.editor_tv);
    let mut it = GtkTextIter::default();
    gtk_text_buffer_get_iter_at_mark(buf, &mut it, gtk_text_buffer_get_insert(buf));
    gtk_text_iter_get_line(&it).max(0) as usize + 1
}

/// `dosya.asm:12`, or the address.
fn place_name(key: &str, line: usize) -> String {
    if key == ADDRESSES {
        return format!("{line:05X}h");
    }
    let name = key.strip_prefix("untitled:").unwrap_or(key);
    let name = std::path::Path::new(name).file_name().map_or(name.into(), |n| n.to_string_lossy());
    format!("{name}:{line}")
}

unsafe fn open_edit(app: &mut NativeGuiApp, key: String, line: usize) {
    let Some(ui) = &app.debug_ext.ui else { return };
    let bp = app.debug_ext.breakpoints.get(&key, line).cloned().unwrap_or_else(|| Bp::at(line));
    set_label_text(ui.edit_where, &tf("Breakpoint at {}", &[&place_name(&key, line)]));
    set_entry_text(ui.edit_condition, &bp.rule.condition);
    set_entry_text(ui.edit_hits, &bp.rule.hits);
    set_entry_text(ui.edit_log, &bp.rule.log);
    gtk_toggle_button_set_active(ui.edit_enabled, if bp.enabled { GTRUE } else { GFALSE });
    set_label_text(ui.edit_error, "");
    ui.edit.present();
    gtk_widget_grab_focus(ui.edit_condition);
    app.debug_ext.editing = (key, line);
}

/// Checks a rule against the names of the program it is for.
fn check_rule(app: &NativeGuiApp, key: &str, rule: &BreakpointRule) -> Result<(), String> {
    let loaded = app.debug_ext.program.as_ref().is_some_and(|p| p.key == key);
    if rule.is_plain() || loaded || key == ADDRESSES {
        return app.cpu.check_rule(rule);
    }
    let mut cpu = Cpu8086::new();
    let text = app.main_win.tabs.tabs.iter().find(|t| app.debug_ext.breakpoints.tab_key(t.id) == key).map(|t| t.text());
    let asm = text.map(|t| assemble(&t)).filter(|a| a.ok);
    let known = asm.is_some();
    if let Some(asm) = asm {
        cpu.load_program(&asm);
    }
    // Names are unknown while the source has errors.
    cpu.check_rule(rule).or_else(|e| if !known && e.starts_with("Unknown name") { Ok(()) } else { Err(e) })
}

unsafe extern "C" fn on_edit_ok(_w: *mut GtkWidget, _d: gpointer) {
    with_app_mut(|app| {
        let (key, line) = app.debug_ext.editing.clone();
        let Some(ui) = &app.debug_ext.ui else { return };
        let bp = Bp {
            line,
            enabled: gtk_toggle_button_get_active(ui.edit_enabled) != 0,
            rule: BreakpointRule {
                condition: get_entry_text(ui.edit_condition).trim().into(),
                hits: get_entry_text(ui.edit_hits).trim().into(),
                log: get_entry_text(ui.edit_log),
            },
        };
        match check_rule(app, &key, &bp.rule) {
            Err(e) => set_label_text(ui.edit_error, &e),
            Ok(()) => {
                ui.edit.hide();
                app.debug_ext.breakpoints.set(&key, bp);
                push(app);
            }
        }
    });
}

unsafe extern "C" fn on_edit_cancel(_w: *mut GtkWidget, _d: gpointer) {
    with_app(|app| {
        if let Some(ui) = &app.debug_ext.ui {
            ui.edit.hide();
        }
    });
}

unsafe extern "C" fn on_edit_key(w: *mut GtkWidget, ev: *mut GdkEventKey, d: gpointer) -> gboolean {
    if (*ev).keyval != 0xFF1B {
        return GFALSE;
    }
    on_edit_cancel(w, d);
    GTRUE
}

// ---- Margin ----

/// The mark of a breakpoint: full = stops, with a bar = has a condition or hit count, diamond =
/// writes to the log, hollow = disabled. Grey when no instruction follows its line.
pub unsafe fn draw_mark(cr: *mut cairo_t, x: f64, y: f64, r: f64, bp: &Bp, valid: bool) {
    let (red, rest) = if valid { (0.82, 0.08) } else { (0.55, 0.55) };
    cairo_set_source_rgb(cr, red, rest, rest);
    if bp.rule.log.is_empty() {
        cairo_arc(cr, x, y, r, 0.0, 2.0 * std::f64::consts::PI);
    } else {
        cairo_move_to(cr, x, y - r - 1.0);
        for (dx, dy) in [(r + 1.0, 0.0), (0.0, r + 1.0), (-r - 1.0, 0.0), (0.0, -r - 1.0)] {
            cairo_line_to(cr, x + dx, y + dy);
        }
    }
    if !bp.enabled {
        cairo_set_line_width(cr, 1.5);
        cairo_stroke(cr);
        return;
    }
    cairo_fill(cr);
    if !bp.rule.condition.is_empty() || !bp.rule.hits.is_empty() {
        cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
        cairo_rectangle(cr, x - r * 0.55, y - 2.0, r * 1.1, 1.3);
        cairo_rectangle(cr, x - r * 0.55, y + 0.8, r * 1.1, 1.3);
        cairo_fill(cr);
    }
}

unsafe extern "C" fn on_text_drawn(_tv: *mut GtkWidget, _cr: *mut cairo_t, margin: gpointer) -> gboolean {
    gtk_widget_queue_draw(margin as *mut GtkWidget);
    GFALSE
}

/// Top and height of an editor line in the margin, or `None` when it is folded or not laid out.
unsafe fn line_in_margin(tv: *mut GtkWidget, margin: *mut GtkWidget, line: usize) -> Option<(f64, f64)> {
    let mut it = GtkTextIter::default();
    gtk_text_buffer_get_iter_at_line(gtk_text_view_get_buffer(tv), &mut it, line.checked_sub(1)? as libc::c_int);
    if gtk_text_iter_get_line(&it) as usize + 1 != line {
        return None;
    }
    let (mut y, mut h, mut wx, mut wy, mut mx, mut my) = (0, 0, 0, 0, 0, 0);
    gtk_text_view_get_line_yrange(tv, &it, &mut y, &mut h);
    gtk_text_view_buffer_to_window_coords(tv, WIDGET_COORDS, 0, y, &mut wx, &mut wy);
    let ok = gtk_widget_translate_coordinates(tv, margin, 0, wy, &mut mx, &mut my);
    (ok != 0 && h > 0).then_some((my as f64, h as f64))
}

unsafe extern "C" fn on_margin_draw(w: *mut GtkWidget, cr: *mut cairo_t, _d: gpointer) -> gboolean {
    let height = gtk_widget_get_allocated_height(w) as f64;
    cairo_set_source_rgb(cr, 0.831, 0.816, 0.784);
    cairo_rectangle(cr, 0.0, 0.0, MARGIN_W as f64, height);
    cairo_fill(cr);
    with_app(|app| {
        let tv = app.main_win.editor_tv;
        let s = &app.debug_ext;
        let bps = if enabled(app, MARGIN) {
            s.breakpoints.list(s.breakpoints.tab_key(app.main_win.tabs.active().id))
        } else {
            Default::default()
        };
        let marks = if nav_gutter::marks_on(app) { nav_gutter::marks(app, w) } else { Vec::new() };
        for (line, mark, y, h) in &marks {
            // An error hides the breakpoint: the program does not run before it is fixed.
            if *mark == nav_list::Mark::Error || !bps.iter().any(|b| b.line == line + 1) {
                nav_list::draw_mark(cr, *mark, MARK_X - 5.5, (y + (h.min(22.0) - 11.0) / 2.0).round());
            }
        }
        for bp in bps {
            if marks.iter().any(|m| m.0 + 1 == bp.line && m.1 == nav_list::Mark::Error) {
                continue;
            }
            let Some((y, h)) = line_in_margin(tv, w, bp.line) else { continue };
            if y + h > 0.0 && y < height {
                let valid = can_stop(&s.code, bp.line);
                draw_mark(cr, MARK_X, y + h / 2.0, (h * 0.34).clamp(3.0, 5.5), bp, valid);
                let badge = match marks.iter().find(|m| m.0 + 1 == bp.line).map(|m| m.1) {
                    Some(nav_list::Mark::Warning) => (0.95, 0.75, 0.0),
                    Some(nav_list::Mark::Bookmark) => (0.06, 0.3, 0.8),
                    _ => continue,
                };
                for (r, (red, green, blue)) in [(3.5, (0.831, 0.816, 0.784)), (2.5, badge)] {
                    cairo_set_source_rgb(cr, red, green, blue);
                    cairo_arc(cr, MARK_X + 3.5, y + h / 2.0 + 3.5, r, 0.0, std::f64::consts::TAU);
                    cairo_fill(cr);
                }
            }
        }
        if let Some((y, h)) = app.editor_exec_line.get().and_then(|l| line_in_margin(tv, w, l)) {
            let (y, r) = (y + h / 2.0, (h * 0.34).clamp(3.0, 6.0));
            // The light edge keeps the arrow apart from a breakpoint under it.
            for (r, (red, green, blue)) in [(r + 1.5, (1.0, 1.0, 1.0)), (r, (0.0, 0.0, 0.6))] {
                let x = MARK_X - r / 2.0;
                cairo_set_source_rgb(cr, red, green, blue);
                cairo_move_to(cr, x, y - r);
                cairo_line_to(cr, x + r, y);
                cairo_line_to(cr, x, y + r);
                cairo_fill(cr);
            }
        }
    });
    GFALSE
}

/// The editor line at a height of the margin.
unsafe fn line_at_margin(app: &NativeGuiApp, margin: *mut GtkWidget, y: f64) -> Option<usize> {
    let tv = app.main_win.editor_tv;
    let mut view = Rect::default();
    gtk_text_view_get_visible_rect(tv, &mut view);
    let mut it = GtkTextIter::default();
    let (mut wx, mut wy, mut mx, mut my) = (0, 0, 0, 0);
    gtk_text_view_buffer_to_window_coords(tv, WIDGET_COORDS, 0, view.y, &mut wx, &mut wy);
    gtk_widget_translate_coordinates(tv, margin, 0, wy, &mut mx, &mut my);
    let buffer_y = view.y + y as libc::c_int - my;
    let (mut top, mut h) = (0, 0);
    gtk_text_view_get_line_at_y(tv, &mut it, buffer_y, std::ptr::null_mut());
    gtk_text_view_get_line_yrange(tv, &it, &mut top, &mut h);
    (buffer_y < top + h).then(|| gtk_text_iter_get_line(&it) as usize + 1)
}

unsafe extern "C" fn on_margin_tooltip(
    w: *mut GtkWidget,
    _x: libc::c_int,
    y: libc::c_int,
    _keyboard: gboolean,
    tip: *mut libc::c_void,
    _d: gpointer,
) -> gboolean {
    let mut text = String::new();
    with_app(|app| {
        let line = line_at_margin(app, w, y as f64);
        text = line.map_or(String::new(), |l| nav_gutter::problem_text(app, l - 1));
        if text.is_empty() && enabled(app, MARGIN) {
            let s = &app.debug_ext;
            let key = s.breakpoints.tab_key(app.main_win.tabs.active().id);
            let dead = line.is_some_and(|l| !can_stop(&s.code, l) && s.breakpoints.get(key, l).is_some());
            text = t(if dead {
                "This breakpoint never stops: no instruction on this line or after it. Click to remove it."
            } else {
                "Click: breakpoint, right click: options"
            })
            .to_string();
        }
    });
    if text.is_empty() {
        return GFALSE;
    }
    nav_gtk::gtk_tooltip_set_markup(tip, cstr(&text).as_ptr());
    GTRUE
}

unsafe extern "C" fn on_margin_click(w: *mut GtkWidget, ev: *mut GdkEventButton, _d: gpointer) -> gboolean {
    if (*ev).event_type != GDK_BUTTON_PRESS {
        return GTRUE;
    }
    let mut menu = None;
    with_app_mut(|app| {
        let Some(line) = line_at_margin(app, w, (*ev).y) else { return };
        let margin = enabled(app, MARGIN);
        if (*ev).button == 1 && (has_error(app, line) || !margin && !nav_gutter::problem_text(app, line - 1).is_empty()) {
            nav_panels::open_problems_at(app, line - 1);
        } else if !margin {
        } else if (*ev).button == 1 {
            toggle_line(app, line);
        } else if (*ev).button == 3 {
            let key = sync_now(app);
            app.debug_ext.menu_line.set(line);
            menu = Some(app.debug_ext.breakpoints.get(&key, line).map(|b| b.enabled));
        }
    });
    if let Some(state) = menu {
        let items: &[(&str, usize)] = match state {
            None => &[("Add Breakpoint", 0), ("Add Conditional Breakpoint...", 1)],
            Some(true) => &[("Edit Breakpoint...", 1), ("Disable Breakpoint", 2), ("Remove Breakpoint", 0)],
            Some(false) => &[("Edit Breakpoint...", 1), ("Enable Breakpoint", 2), ("Remove Breakpoint", 0)],
        };
        let m = gtk_menu_new();
        for (label, id) in items {
            let it = new_menu_item(label);
            on_click(it, "activate", on_margin_menu, *id as gpointer);
            gtk_menu_shell_append(m, it);
        }
        gtk_widget_show_all(m);
        gtk_menu_popup_at_pointer(m, ev as *const libc::c_void);
    }
    GTRUE
}

unsafe extern "C" fn on_margin_menu(_w: *mut GtkWidget, data: gpointer) {
    with_app_mut(|app| {
        let line = app.debug_ext.menu_line.get();
        match data as usize {
            0 => toggle_line(app, line),
            1 => edit_line(app, line),
            _ => {
                let key = sync_now(app);
                flip(app, &key, line);
            }
        }
    });
}

unsafe fn edit_line(app: &mut NativeGuiApp, line: usize) {
    let key = sync_now(app);
    let s = &app.debug_ext;
    let line = match s.breakpoints.get(&key, line) {
        Some(_) => line,
        None => nearest_code_line(&s.code, line).map_or(line, |(l, _)| l),
    };
    open_edit(app, key, line);
}

/// Turns a breakpoint on or off.
unsafe fn flip(app: &mut NativeGuiApp, key: &str, line: usize) {
    if let Some(mut bp) = app.debug_ext.breakpoints.get(key, line).cloned() {
        bp.enabled = !bp.enabled;
        app.debug_ext.breakpoints.set(key, bp);
        push(app);
    }
}

// ---- Panel ----

unsafe fn draw_rows(w: *mut GtkWidget, cr: *mut cairo_t, head: [&str; 2], split: f64, sel: Option<usize>, rows: &[(String, String)]) {
    let width = gtk_widget_get_allocated_width(w) as f64;
    let height = gtk_widget_get_allocated_height(w) as f64;
    cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
    cairo_rectangle(cr, 0.0, 0.0, width, height);
    cairo_fill(cr);
    cairo_set_source_rgb(cr, 0.83, 0.82, 0.78);
    cairo_rectangle(cr, 0.0, 0.0, width, ROW_H);
    cairo_fill(cr);
    cairo_set_source_rgb(cr, 0.0, 0.0, 0.0);
    cairo_set_font(cr, crate::platform::mono_font_family(), 11.0, true);
    cairo_text(cr, 24.0, 13.0, &t(head[0]));
    cairo_text(cr, split, 13.0, &t(head[1]));
    cairo_set_font(cr, crate::platform::mono_font_family(), 11.0, false);
    for (i, (a, b)) in rows.iter().enumerate() {
        let y = (i + 1) as f64 * ROW_H;
        let selected = sel == Some(i);
        if selected {
            cairo_set_source_rgb(cr, 0.0, 0.0, 0.5);
            cairo_rectangle(cr, 0.0, y, width, ROW_H);
            cairo_fill(cr);
        }
        let c = if selected { 1.0 } else { 0.0 };
        cairo_set_source_rgb(cr, c, c, c);
        for (x, text, end) in [(24.0, a, split - 6.0), (split, b, width)] {
            cairo_save(cr);
            cairo_rectangle(cr, x, y, end - x, ROW_H);
            cairo_clip(cr);
            cairo_text(cr, x, y + 13.0, text);
            cairo_restore(cr);
        }
    }
}

extern "C" {
    fn cairo_clip(cr: *mut cairo_t);
}

fn row_at(y: f64) -> Option<usize> {
    (y >= ROW_H).then(|| (y / ROW_H) as usize - 1)
}

unsafe extern "C" fn on_watch_draw(w: *mut GtkWidget, cr: *mut cairo_t, _d: gpointer) -> gboolean {
    with_app(|app| {
        let s = &app.debug_ext;
        let value = |e: &String| match app.cpu.describe(e) {
            _ if app.cpu.loaded_program().is_none() => t("(no program)").into_owned(),
            Ok(v) => v,
            Err(e) => format!("<{}>", crate::i18n::t_dyn(&e)),
        };
        let rows: Vec<_> = s.watches.iter().map(|e| (e.clone(), value(e))).collect();
        draw_rows(w, cr, ["Expression", "Value"], 190.0, s.watch_sel, &rows);
    });
    GFALSE
}

unsafe extern "C" fn on_watch_click(w: *mut GtkWidget, ev: *mut GdkEventButton, d: gpointer) -> gboolean {
    gtk_widget_grab_focus(w);
    with_app_mut(|app| {
        app.debug_ext.watch_sel = row_at((*ev).y).filter(|&i| i < app.debug_ext.watches.len());
        gtk_widget_queue_draw(w);
    });
    if (*ev).event_type == GDK_2BUTTON_PRESS {
        on_watch_edit(w, d);
    }
    GTRUE
}

/// Up, Down, and Delete in a list: the new selection.
fn list_key(kv: u32, sel: usize, len: usize) -> Option<usize> {
    match kv {
        0xFF52 => Some(sel.saturating_sub(1)),
        0xFF54 => Some((sel + 1).min(len.saturating_sub(1))),
        _ => None,
    }
}

unsafe extern "C" fn on_watch_key(w: *mut GtkWidget, ev: *mut GdkEventKey, d: gpointer) -> gboolean {
    match (*ev).keyval {
        0xFFFF => on_watch_remove(w, d),
        0xFF0D | 0xFF8D => on_watch_edit(w, d),
        kv => {
            let mut used = GFALSE;
            with_app_mut(|app| {
                let s = &mut app.debug_ext;
                if let Some(i) = list_key(kv, s.watch_sel.unwrap_or(0), s.watches.len()) {
                    s.watch_sel = Some(i);
                    used = GTRUE;
                    gtk_widget_queue_draw(w);
                }
            });
            return used;
        }
    }
    GTRUE
}

unsafe extern "C" fn on_watch_add(_w: *mut GtkWidget, _d: gpointer) {
    with_app_mut(|app| {
        let Some(ui) = &app.debug_ext.ui else { return };
        let text = get_entry_text(ui.watch_entry).trim().to_string();
        if text.is_empty() {
            return;
        }
        // Unknown names may belong to a program that is not loaded yet.
        if let Err(e) = app.cpu.check_expr(&text).or_else(|e| if e.starts_with("Unknown name") { Ok(()) } else { Err(e) }) {
            set_label_text(ui.panel_status, &e);
            return;
        }
        set_label_text(ui.panel_status, "");
        set_entry_text(ui.watch_entry, "");
        let s = &mut app.debug_ext;
        let edited = s.watch_edit.take();
        match edited.and_then(|i| s.watches.get_mut(i)) {
            Some(old) => *old = text,
            None => s.watches.push(text),
        }
        s.watch_sel = Some(edited.unwrap_or(s.watches.len() - 1));
        redraw(app);
    });
}

unsafe extern "C" fn on_watch_edit(_w: *mut GtkWidget, _d: gpointer) {
    with_app_mut(|app| {
        let s = &mut app.debug_ext;
        let (Some(ui), Some(i)) = (&s.ui, s.watch_sel) else { return };
        if let Some(text) = s.watches.get(i) {
            set_entry_text(ui.watch_entry, text);
            gtk_widget_grab_focus(ui.watch_entry);
            s.watch_edit = Some(i);
        }
    });
}

unsafe extern "C" fn on_watch_remove(_w: *mut GtkWidget, _d: gpointer) {
    with_app_mut(|app| {
        let s = &mut app.debug_ext;
        if let Some(i) = s.watch_sel.filter(|&i| i < s.watches.len()) {
            s.watches.remove(i);
            s.watch_edit = None;
            s.watch_sel = s.watches.len().checked_sub(1).map(|last| i.min(last));
            redraw(app);
        }
    });
}

/// Every breakpoint in the order of the list: key and line.
fn bp_rows(s: &State) -> Vec<(String, usize)> {
    s.breakpoints.files.iter().flat_map(|(k, l)| l.iter().map(|b| (k.clone(), b.line))).collect()
}

unsafe extern "C" fn on_bp_draw(w: *mut GtkWidget, cr: *mut cairo_t, _d: gpointer) -> gboolean {
    with_app(|app| {
        let s = &app.debug_ext;
        let bps: Vec<(&String, &Bp)> = s.breakpoints.files.iter().flat_map(|(k, l)| l.iter().map(move |b| (k, b))).collect();
        let (hits, log) = (format!("{} ", t("hits")), format!("{}: ", t("log")));
        let rows: Vec<_> = bps.iter().map(|(k, b)| (place_name(k, b.line), b.summary(&hits, &log))).collect();
        draw_rows(w, cr, ["Breakpoint", "Condition"], 190.0, Some(s.bp_sel), &rows);
        for (i, (_, bp)) in bps.iter().enumerate() {
            draw_mark(cr, 12.0, (i as f64 + 1.5) * ROW_H, 5.0, bp, true);
        }
    });
    GFALSE
}

/// Runs `f` on the selected breakpoint.
unsafe fn with_selected(f: impl FnOnce(&mut NativeGuiApp, String, usize)) {
    with_app_mut(|app| {
        let (rows, sel) = (bp_rows(&app.debug_ext), app.debug_ext.bp_sel);
        if let Some((key, line)) = rows.into_iter().nth(sel) {
            f(app, key, line);
        }
    });
}

unsafe extern "C" fn on_bp_click(w: *mut GtkWidget, ev: *mut GdkEventButton, d: gpointer) -> gboolean {
    gtk_widget_grab_focus(w);
    let Some(i) = row_at((*ev).y) else { return GTRUE };
    with_app_mut(|app| {
        app.debug_ext.bp_sel = i;
        gtk_widget_queue_draw(w);
    });
    if (*ev).event_type == GDK_2BUTTON_PRESS {
        on_bp_edit(w, d);
    } else if (*ev).event_type == GDK_BUTTON_PRESS && (*ev).x < 22.0 {
        with_selected(|app, key, line| flip(app, &key, line));
    }
    GTRUE
}

unsafe extern "C" fn on_bp_key(w: *mut GtkWidget, ev: *mut GdkEventKey, d: gpointer) -> gboolean {
    match (*ev).keyval {
        0xFFFF => on_bp_remove(w, d),
        0xFF0D | 0xFF8D => on_bp_goto(w, d),
        0x20 => with_selected(|app, key, line| flip(app, &key, line)),
        kv => {
            let mut used = GFALSE;
            with_app_mut(|app| {
                let len = bp_rows(&app.debug_ext).len();
                if let Some(i) = list_key(kv, app.debug_ext.bp_sel, len) {
                    app.debug_ext.bp_sel = i;
                    used = GTRUE;
                    gtk_widget_queue_draw(w);
                }
            });
            return used;
        }
    }
    GTRUE
}

unsafe extern "C" fn on_bp_edit(_w: *mut GtkWidget, _d: gpointer) {
    with_selected(|app, key, line| open_edit(app, key, line));
}

unsafe extern "C" fn on_bp_remove(_w: *mut GtkWidget, _d: gpointer) {
    with_selected(|app, key, line| {
        app.debug_ext.breakpoints.remove(&key, line);
        app.debug_ext.bp_sel = app.debug_ext.bp_sel.min(bp_rows(&app.debug_ext).len().saturating_sub(1));
        push(app);
    });
}

unsafe extern "C" fn on_bp_clear(_w: *mut GtkWidget, _d: gpointer) {
    with_app_mut(|app| {
        app.debug_ext.breakpoints.files.clear();
        push(app);
    });
}

unsafe extern "C" fn on_bp_goto(_w: *mut GtkWidget, _d: gpointer) {
    with_selected(|app, key, line| {
        if key == ADDRESSES {
            app.emu_win.show_code_at(&app.cpu, line);
            app.emu_win.win.present();
            return;
        }
        let open = app.main_win.tabs.tabs.iter().position(|t| app.debug_ext.breakpoints.tab_key(t.id) == key);
        let Some(idx) = open else {
            if let Some(ui) = &app.debug_ext.ui {
                set_label_text(ui.panel_status, "The file is not open");
            }
            return;
        };
        if idx != app.main_win.tabs.active_idx {
            app.main_win.tabs.active_idx = idx;
            frm_main::load_active_tab_into_view(app);
        }
        let tv = app.main_win.editor_tv;
        let buf = gtk_text_view_get_buffer(tv);
        let mut it = GtkTextIter::default();
        gtk_text_buffer_get_iter_at_line(buf, &mut it, line as libc::c_int - 1);
        gtk_text_buffer_select_range(buf, &it, &it);
        gtk_text_view_scroll_to_mark(tv, gtk_text_buffer_get_insert(buf), 0.1, GFALSE, 0.0, 0.0);
        app.main_win.win.present();
        gtk_widget_grab_focus(tv);
    });
}

// ---- Commands ----

/// Steps from the editor. Without a program it compiles and waits at the first instruction.
unsafe fn step(goal: fn(&Cpu8086) -> Goal) {
    with_app_mut(|app| {
        if app.debug_ext.program.is_none() {
            app.compile_current(true);
        } else {
            step_now(app, goal);
        }
    });
}

/// One step of any kind, for the editor and the emulator window. Nothing happens after the end.
pub unsafe fn step_now(app: &mut NativeGuiApp, goal: fn(&Cpu8086) -> Goal) {
    app.stop_running();
    if !app.cpu.has_ended() {
        let goal = goal(&app.cpu);
        app.run_towards(goal);
    }
    app.refresh_all();
}

/// The emulator is open with the program the editor shows, so F5 goes on instead of compiling.
pub unsafe fn in_session(app: &NativeGuiApp) -> bool {
    app.debug_ext.program.is_some()
        && app.emu_win.win.is_visible()
        && app.main_win.tabs.active().text() == app.last_source
}

/// F5 in the emulator window; the editor decides the same way through its keymap.
pub unsafe fn continue_or_compile() {
    let mut go_on = false;
    with_app(|app| go_on = in_session(app));
    if go_on {
        run("debug.run");
    } else {
        with_app_mut(|app| app.compile_current(true));
    }
}

pub unsafe fn run(id: &str) -> bool {
    match id {
        "debug.run" | "debug.continue" => with_app_mut(|app| {
            if app.debug_ext.program.is_none() {
                app.compile_current(true);
            }
            if app.debug_ext.program.is_some() && !app.running {
                app.pending_goal = None;
                app.start_running();
                app.refresh_all();
            }
        }),
        "debug.pause" => with_app_mut(|app| {
            if app.running {
                app.stop_running();
                app.refresh_all();
            }
        }),
        "debug.stop" => with_app_mut(|app| {
            app.stop_running();
            app.cpu.reload();
            app.devices.reset(&mut app.cpu.port_bus, true);
            app.emu_win.win.hide();
            app.refresh_all();
        }),
        "debug.restart" => with_app_mut(|app| {
            let running = app.running;
            app.compile_current(true);
            if running && app.debug_ext.program.is_some() {
                app.start_running();
                app.refresh_all();
            }
        }),
        "debug.stepOver" => step(Cpu8086::over_goal),
        "debug.stepInto" => step(|_| Goal::Step),
        "debug.stepBack" => with_app_mut(|app| {
            app.stop_running();
            let done = app.debug_ext.program.is_some() && app.cpu.step_back();
            app.refresh_all();
            if !done {
                set_label_text(app.main_win.status_lbl, "There is no step to take back");
            }
        }),
        "debug.stepOut" => step(Cpu8086::out_goal),
        "debug.toggleBreakpoint" => with_app_mut(|app| toggle_line(app, cursor_line(app))),
        "debug.editBreakpoint" => with_app_mut(|app| edit_line(app, cursor_line(app))),
        "debug.panel" => with_app(|app| {
            if let Some(ui) = &app.debug_ext.ui {
                ui.panel.present();
            }
        }),
        _ => return false,
    }
    true
}

pub unsafe fn key_press(_ev: *mut GdkEventKey) -> bool {
    false
}

/// Live value of a register, flag or variable for the editor tooltip, while a program is loaded.
/// `nav_ext` owns the tooltip and shows this above the documentation.
pub fn hover_value(app: &NativeGuiApp, word: &str) -> Option<String> {
    let s = &app.debug_ext;
    let here = s.breakpoints.tab_key(app.main_win.tabs.active().id);
    let shown = unsafe { app.emu_win.win.is_visible() };
    let named = word.starts_with(|c: char| c.is_alphabetic() || c == '_');
    if !shown || !named || s.program.as_ref()?.key != here {
        return None;
    }
    Some(format!("{word} = {}", app.cpu.describe(word).ok()?))
}

/// Breakpoint at CS:IP, for F2 in the emulator window.
pub unsafe fn toggle_at_ip(app: &mut NativeGuiApp) {
    let addr = phys_addr(app.cpu.regs.cs, app.cpu.regs.ip);
    toggle_address(app, addr);
}

// ---- Layout ----

/// Windows that show the running program; they open with the emulator.
fn emulator_windows(app: &NativeGuiApp) -> Vec<&Win95Window> {
    let a = &app.aux;
    vec![
        &app.screen_win.win, &a.flags_win, &a.flag_analyzer_win, &a.alu_win, &a.fpu_win, &a.stack_win, &a.vars_win,
        &a.mem_win, &a.ext_win, &a.orig_win, &a.sym_win, &a.list_win, &a.debug_win, &a.dta_win,
    ]
}

/// Keeps a saved window on the screen, also when that is smaller than it was.
fn fit(place: [i32; 4], (sw, sh): (i32, i32)) -> [i32; 4] {
    let [x, y, w, h] = place;
    let (w, h) = (w.clamp(80, sw.max(80)), h.clamp(60, sh.max(60)));
    [x.clamp(0, (sw - w).max(0)), y.clamp(0, (sh - h).max(0)), w, h]
}

pub fn save(app: &NativeGuiApp) -> Value {
    let s = &app.debug_ext;
    let mut places = s.places.borrow_mut();
    let open = |w: &Win95Window| unsafe { w.is_visible() };
    for w in app.all_windows_shown() {
        let (mut x, mut y, mut cw, mut ch) = (0, 0, 0, 0);
        unsafe {
            if gtk_window_is_maximized(w.window) != 0 {
                continue;
            }
            gtk_window_get_position(w.window, &mut x, &mut y);
            gtk_window_get_size(w.window, &mut cw, &mut ch);
        }
        places.insert(w.id.clone(), [x, y, cw, ch]);
    }
    // The emulator was not opened in this session, so the windows of the last one still count.
    let windows = match &s.reopen {
        Some(ids) => ids.clone(),
        None => emulator_windows(app).into_iter().filter(|w| open(w)).map(|w| w.id.clone()).collect(),
    };
    let files: BTreeMap<_, _> = s.breakpoints.files.iter().filter(|(k, _)| *k != ADDRESSES).collect();
    json!({
        "breakpoints": files,
        "watches": s.watches,
        "places": *places,
        "open": windows,
        "panel": s.ui.as_ref().is_some_and(|u| open(&u.panel)),
    })
}

fn read<T: serde::de::DeserializeOwned + Default>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap_or_default()
}

pub unsafe fn load(app: &mut NativeGuiApp, v: &Value) {
    let s = &mut app.debug_ext;
    s.breakpoints.files = read(&v["breakpoints"]);
    s.breakpoints.files.retain(|k, l| k != ADDRESSES && !l.is_empty());
    s.watches = read(&v["watches"]);
    s.reopen = v["open"].as_array().map(|_| read(&v["open"]));
    let places: BTreeMap<String, [i32; 4]> = read(&v["places"]);
    if enabled(app, REOPEN) {
        let screen = screen_work_area();
        for w in app.all_windows() {
            if let Some(&place) = places.get(&w.id) {
                let [x, y, cw, ch] = fit(place, screen);
                gtk_window_resize(w.window, cw, ch);
                w.move_to(x, y);
            }
        }
        if let Some(ui) = app.debug_ext.ui.as_ref().filter(|_| v["panel"] == true) {
            ui.panel.present();
        }
    }
    *app.debug_ext.places.borrow_mut() = places;
    sync_now(app);
    push(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_stay_on_the_screen() {
        assert_eq!(fit([10, 20, 300, 200], (1600, 1000)), [10, 20, 300, 200]);
        assert_eq!(fit([1500, 990, 300, 200], (1600, 1000)), [1300, 800, 300, 200]);
        assert_eq!(fit([-50, 0, 4000, 3000], (800, 600)), [0, 0, 800, 600]);
    }

    #[test]
    fn places_have_short_names() {
        assert_eq!(place_name("/home/x/odev.asm", 12), "odev.asm:12");
        assert_eq!(place_name("untitled:a.asm", 3), "a.asm:3");
        assert_eq!(place_name(ADDRESSES, 0x7105), "07105h");
    }
}

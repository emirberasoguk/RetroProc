//! The tutorial: a bubble points at a button or a line, and the next step comes when the user
//! has really done what it asks for. It teaches the program; the lessons in Help teach assembly.

use crate::cpu::breakpoints::Goal;
use crate::gui::asm_gtk::*;
use crate::gui::edit_gtk::gtk_label_set_line_wrap;
use crate::gui::frm_main::load_active_tab_into_view;
use crate::gui::gtk_ffi::*;
use crate::gui::nav_gtk::on_click;
use crate::gui::{customize, debug_ext, with_app_mut, NativeGuiApp};
use crate::types::{phys_addr, AssemblerResult};

const START: &str = "org 100h\n\nret\n";
const WRITTEN: &str = "org 100h\nmov ax, 5\nret\n";
const WRONG: &str = "mov bl, 300";
const FIXED: &str = "org 100h\nmov ax, 5\nmov bl, 30\nret\n";

/// Title and text of each step. The Turkish texts are in `i18n/tr_tour.rs`.
pub const STEPS: [(&str, &str); 10] = [
    (
        "Write an instruction",
        "A program is a list of instructions, one on each line. The processor runs them from top to bottom.\n\nType this on the empty line 2:\n\nmov ax, 5\n\nMOV copies the value on the right into the place on the left. AX is a register: a small store of 16 bits inside the processor.\n\norg 100h says where the program starts in memory, and ret ends it.",
    ),
    (
        "Compile",
        "The processor cannot read text. Compiling turns each instruction into bytes: mov ax, 5 becomes B8 05 00.\n\nPress Compile. The box below the editor shows how many bytes the program has, or what is wrong with it.",
    ),
    (
        "Fix an error",
        "Line 3 is new and has an error. The code is checked while you type, so the line has a red mark and the box below says what is wrong.\n\nBL is the lower half of BX. It holds one byte, 0 to 255, and 300 does not fit.\n\nChange 300 to 30.",
    ),
    (
        "Open the emulator",
        "The emulator is an 8086 made of software. It shows what a real chip hides.\n\nPress Emulate, or the F5 key. You will see the registers on the left, the memory in the middle and your program on the right.\n\nThe yellow line is the next one to run. It has not run yet.",
    ),
    (
        "Run one instruction",
        "Press Step Forward. Only the yellow line runs.\n\nWatch two registers on the left. AX becomes 0005. IP goes from 0100 to 0103: it holds the address of the next instruction, and this one was 3 bytes long.",
    ),
    (
        "Read a hexadecimal number",
        "Press Step Forward again. This time mov bl, 30 runs.\n\nThe L box of BX shows 1E, not 30. The emulator writes numbers in hexadecimal, with 16 digits from 0 to F: 1E is 1 x 16 + 14 = 30.\n\nThe editor shows the same conversion at the end of the line.",
    ),
    (
        "Go back",
        "Press Step Back. The last instruction is undone: BL is 00 again and IP points to mov bl, 30.\n\nA real processor cannot do this. Use it when you missed what an instruction changed.",
    ),
    (
        "Stop at a line",
        "Nobody steps through a long program line by line. A breakpoint stops it where you want to look.\n\nClick the line number 4: a red dot appears. Then press F5.\n\nThe lines above run at full speed, and the program waits before it runs ret.",
    ),
    (
        "Use a device",
        "A program talks to devices through numbered ports, and OUT sends a value to one. The LED display listens on port 199.\n\nAdd this line above ret:\n\nout 199, ax\n\nThen press Emulate, and Run in the emulator. The display opens and shows 5, the value of AX.",
    ),
    (
        "Write on the screen",
        "INT calls a service that is already in the computer. INT 10h is the screen: AH chooses the service (0Eh prints one character) and AL holds the character.\n\nAdd these lines above ret:\n\nmov ah, 0Eh\nmov al, 'A'\nint 10h\n\nPress Emulate, then Run. The screen opens and shows the letter.",
    ),
];
const DONE: (&str, &str) = (
    "Done!",
    "You can write, compile, run and debug a program now.\n\nGood next steps:\n- Rest the mouse on an instruction in the editor to read what it does.\n- Try the programs under Examples in the toolbar.\n- The lessons go on with memory, arrays and procedures.",
);
/// The LED display stays in view for this long before the editor comes to the front again.
const LOOK_MS: u32 = 2500;
const DEVICE_STEP: usize = 8;

#[derive(Default)]
pub struct State {
    /// Counted from 0; `STEPS.len()` is the last bubble. `None` when the tutorial is not running.
    pub step: Option<usize>,
    tab: usize,
    bubble: Option<*mut GtkWidget>,
    /// The last live check found no error.
    clean: bool,
}

/// A line without its comment, in lower case and without spaces: `mov ax, 5` -> `movax,5`.
fn squeeze(line: &str) -> String {
    let code = line.split(';').next().unwrap_or("");
    code.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase()
}

fn has_line(text: &str, wanted: &[&str]) -> bool {
    text.lines().map(squeeze).any(|l| wanted.contains(&l.as_str()))
}

unsafe fn is_done(app: &NativeGuiApp, step: usize) -> bool {
    let tab = app.main_win.tabs.active();
    if tab.id != app.tutorial.tab {
        return false;
    }
    let text = tab.text();
    let loaded = app.debug_ext.program.is_some() && app.last_source == text;
    let (ax, ip) = (app.cpu.regs.ax, app.cpu.regs.ip);
    match step {
        0 => app.tutorial.clean && has_line(&text, &["movax,5", "movax,5h", "movax,05h", "movax,0005h"]),
        1 => loaded,
        2 => app.tutorial.clean && text.lines().any(|l| squeeze(l).starts_with("movbl,")),
        3 => loaded && app.emu_win.win.is_visible(),
        4 => loaded && ax == 5 && ip != 0x100,
        5 => loaded && ip == 0x105,
        6 => loaded && ip < 0x105,
        7 => loaded && !app.running && ip > 0x103 && app.debug_ext.at(phys_addr(app.cpu.regs.cs, ip)).is_some(),
        DEVICE_STEP => loaded && has_line(&text, &["out199,ax", "out0c7h,ax"]) && app.devices.led_display.value == 5,
        9 => loaded && app.cpu.screen.stdout_log.contains('A'),
        _ => false,
    }
}

pub unsafe fn start() {
    with_app_mut(|app| {
        close_bubble(app);
        app.stop_running();
        app.tutorial.tab = app.main_win.tabs.new_tab("tutorial.asm", None, START);
        load_active_tab_into_view(app);
        // Breakpoints of an earlier run belong to a tab with the same name.
        debug_ext::clear_tab(app);
        show(app, 0);
    });
}

/// Brings the tutorial's tab to the front, or makes it again with `text` when it was closed.
unsafe fn show_tab(app: &mut NativeGuiApp, text: &str) {
    let tabs = &mut app.main_win.tabs;
    match tabs.tabs.iter().position(|t| t.id == app.tutorial.tab) {
        Some(i) if i == tabs.active_idx => return,
        Some(i) => tabs.active_idx = i,
        None => app.tutorial.tab = tabs.new_tab("tutorial.asm", None, text),
    }
    load_active_tab_into_view(app);
}

unsafe fn set_text(app: &mut NativeGuiApp, text: &str) {
    show_tab(app, text);
    app.main_win.tabs.active_mut().apply_text_replace(text, 0, false);
    load_active_tab_into_view(app);
}

/// The widget a step points at, and the line (from 0) when that is the editor.
fn target(app: &NativeGuiApp, step: usize) -> (*mut GtkWidget, Option<usize>) {
    let mw = &app.main_win;
    match step {
        0 => (mw.editor_tv, Some(1)),
        1 => (mw.tool_button(3), None),
        2 => (mw.editor_tv, Some(2)),
        3 => (mw.tool_button(5), None),
        4 | 5 => (app.emu_win.btn_step, None),
        6 => (app.emu_win.btn_back, None),
        7..=9 => {
            let text = mw.tabs.active().text();
            (mw.editor_tv, Some(text.lines().position(|l| squeeze(l) == "ret").unwrap_or(3)))
        }
        _ => (app.screen_win.win.content_box, None),
    }
}

unsafe fn show(app: &mut NativeGuiApp, step: usize) {
    close_bubble(app);
    app.tutorial.step = Some(step);
    customize::apply(app); // a button that is turned off cannot be pointed at
    if step == 2 {
        let text = app.main_win.tabs.active().text();
        let mut lines: Vec<&str> = text.lines().collect();
        lines.insert(lines.len().min(2), WRONG);
        set_text(app, &format!("{}\n", lines.join("\n")));
    }
    let (widget, line) = target(app, step);
    if matches!(step, 0..=3 | 7..=9) {
        show_tab(app, FIXED);
        app.main_win.win.present();
        gtk_widget_grab_focus(app.main_win.editor_tv);
    } else if step < STEPS.len() {
        app.emu_win.win.present();
    } else {
        app.screen_win.win.present(); // with the letter of the last step
    }
    if let Some(line) = line {
        go_to_line(app.main_win.editor_tv, line);
    }

    let (title, body) = STEPS.get(step).copied().unwrap_or(DONE);
    let last = step >= STEPS.len();
    let page = gtk_box_new(GTK_ORIENTATION_VERTICAL, 6);
    gtk_container_set_border_width(page, 10);
    let title = crate::i18n::t(title).into_owned();
    let head = if last {
        title
    } else {
        crate::i18n::tf("Step {} of {}: {}", &[&(step + 1).to_string(), &STEPS.len().to_string(), &title])
    };
    let (head, text) = (new_label(&head), new_label(body));
    add_class(head, "win95-strong");
    gtk_label_set_line_wrap(text, GTRUE);
    gtk_label_set_max_width_chars(text, 52);
    for l in [head, text] {
        gtk_label_set_xalign(l, 0.0);
        gtk_box_pack_start(page, l, GFALSE, GFALSE, 0);
    }
    let row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
    let (first, f) = if last { ("Open the Lessons", on_lessons as ClickFn) } else { ("Skip This Step", on_skip as ClickFn) };
    for (label, f) in [(first, f), (if last { "Close" } else { "End the Tutorial" }, on_end as ClickFn)] {
        let b = new_button(label);
        on_click(b, "clicked", f, std::ptr::null_mut());
        gtk_box_pack_start(row, b, GFALSE, GFALSE, 0);
    }
    gtk_box_pack_start(page, row, GFALSE, GFALSE, 0);
    gtk_widget_show_all(page);

    let bubble = gtk_popover_new(widget);
    gtk_popover_set_modal(bubble, GFALSE);
    // Below, but in the emulator to the right: the registers under the buttons must stay visible.
    gtk_popover_set_position(bubble, if matches!(step, 4..=6) { 1 } else { 3 });
    gtk_container_add(bubble, page);
    app.tutorial.bubble = Some(bubble);
    // New text has no position until it is laid out.
    g_timeout_add(100, on_popup, step as gpointer);
}

unsafe extern "C" fn on_popup(data: gpointer) -> gboolean {
    with_app_mut(|app| {
        let Some(bubble) = app.tutorial.bubble.filter(|_| app.tutorial.step == Some(data as usize)) else { return };
        if target(app, data as usize).1.is_some() {
            let mut r = cursor_rect(app.main_win.editor_tv);
            r.x += 60; // so the arrow does not hide the start of the line
            gtk_popover_set_pointing_to(bubble, &r);
        } else if data as usize == STEPS.len() {
            // Inside the screen, below its first lines.
            gtk_popover_set_pointing_to(bubble, &GdkRectangle { x: 260, y: 80, width: 1, height: 1 });
        }
        gtk_popover_popup(bubble);
    });
    GFALSE
}

unsafe fn close_bubble(app: &mut NativeGuiApp) {
    app.tutorial.step = None;
    if let Some(b) = app.tutorial.bubble.take() {
        gtk_widget_destroy(b);
    }
}

pub unsafe fn after_check(app: &mut NativeGuiApp, asm: &AssemblerResult) {
    app.tutorial.clean = asm.ok;
    check(app);
}

/// Called when the text or the CPU may have changed. The next bubble comes once GTK is idle,
/// because this runs in the middle of other work.
pub unsafe fn check(app: &NativeGuiApp) {
    if let Some(step) = app.tutorial.step.filter(|s| is_done(app, *s)) {
        if step == DEVICE_STEP {
            g_timeout_add(LOOK_MS, on_next, step as gpointer);
        } else {
            g_idle_add(on_next, step as gpointer);
        }
    }
}

/// `data` is the step that is done; a second call for the same step does nothing.
unsafe extern "C" fn on_next(data: gpointer) -> gboolean {
    let step = data as usize;
    with_app_mut(|app| {
        if app.tutorial.step == Some(step) {
            show(app, step + 1);
        }
    });
    GFALSE
}

/// Does the step for the user, so that the next one finds what it needs.
pub(crate) unsafe extern "C" fn on_skip(_w: *mut GtkWidget, _d: gpointer) {
    with_app_mut(|app| {
        let Some(step) = app.tutorial.step else { return };
        match step {
            0 => set_text(app, WRITTEN),
            2 => set_text(app, FIXED),
            3 => app.compile_current(true),
            4 | 5 => debug_ext::step_now(app, |_| Goal::Step),
            6 => {
                app.cpu.step_back();
                app.refresh_all();
            }
            _ => {}
        }
        g_idle_add(on_next, step as gpointer);
    });
}

unsafe extern "C" fn on_end(_w: *mut GtkWidget, _d: gpointer) {
    with_app_mut(|app| {
        close_bubble(app);
        customize::apply(app);
    });
}

unsafe extern "C" fn on_lessons(_w: *mut GtkWidget, _d: gpointer) {
    with_app_mut(|app| {
        close_bubble(app);
        customize::apply(app);
        app.help_win.open_lessons();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_accepts_other_spacing_and_comments() {
        assert!(has_line("org 100h\n  MOV  AX ,5 ; five\n", &["movax,5"]));
        assert!(!has_line("mov ax, 50\n; mov ax, 5\n", &["movax,5"]));
    }

    #[test]
    fn the_programs_are_what_the_steps_say() {
        use crate::assembler::assemble;
        assert!([START, WRITTEN, FIXED].iter().all(|s| assemble(s).ok));
        assert!(!assemble(&FIXED.replace("mov bl, 30", WRONG)).ok);
    }

    #[test]
    fn every_text_is_translated() {
        let known: std::collections::HashSet<_> = crate::i18n::entries().map(|(en, _)| *en).collect();
        let texts = STEPS.iter().chain([&DONE]).flat_map(|(a, b)| [*a, *b]).chain(crate::gui::welcome::TIPS.iter().copied());
        for t in texts {
            assert!(known.contains(t), "no translation for {t:?}");
        }
    }
}

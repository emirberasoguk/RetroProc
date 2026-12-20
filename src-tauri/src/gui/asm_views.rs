//! Windows about the assembled program: symbol table, listing and macro expansion. They follow
//! the text while it is edited; after an error they keep the last version that assembled.

use crate::assembler::{assemble, preprocessor::preprocess};
use crate::gui::asm_gtk::*;
use crate::gui::gtk_ffi::*;
use crate::gui::win95_theme::Win95Window;
use crate::gui::{with_app, with_app_mut};
use crate::i18n::{t, tf};
use crate::types::{hex4, AssemblerResult, ListingEntry};
use libc::{c_int, c_void};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

pub struct Views {
    pub symbols: Win95Window,
    sym_tv: *mut GtkWidget,
    sym_store: *mut c_void,
    sym_info: *mut GtkWidget,
    /// Names by the row number in column `SYM_ID`.
    names: Vec<String>,
    pub listing: Win95Window,
    list_store: *mut c_void,
    list_info: *mut GtkWidget,
    pub macros: Win95Window,
    macro_tv: *mut GtkWidget,
}

const SYM_SIZE: c_int = 3;
const SYM_LINE: c_int = 5;
const SYM_ADDR: c_int = 6;
const SYM_ID: c_int = 7;

/// What the scroll and selection handlers need; the app may be borrowed when they run.
struct ListingView {
    window: Win95Window,
    tv: *mut GtkWidget,
    editor: *mut GtkWidget,
    /// Source line of each row.
    lines: Vec<usize>,
}

thread_local! {
    static LISTING: RefCell<Option<ListingView>> = const { RefCell::new(None) };
    /// Set while the table is moved from here, so that it does not move the editor back.
    static SYNCING: Cell<bool> = const { Cell::new(false) };
    static CLICKED: Cell<Option<Instant>> = const { Cell::new(None) };
}

impl Views {
    pub unsafe fn new(editor: *mut GtkWidget, on_state_change: Option<fn()>) -> Self {
        let symbols = Win95Window::new("asm_symbols", "Symbol Table", 620, 420, false, on_state_change);
        let (sw, sym_tv, sym_store) = new_table(
            &[
                G_TYPE_STRING,
                G_TYPE_STRING,
                G_TYPE_STRING,
                G_TYPE_INT,
                G_TYPE_STRING,
                G_TYPE_INT,
                G_TYPE_INT,
                G_TYPE_INT,
            ],
            &[
                Column { title: "Name", source: 0, sort: 0, width: 170, mono: true },
                Column { title: "Kind", source: 1, sort: 1, width: 90, mono: false },
                Column { title: "Address", source: 2, sort: SYM_ADDR, width: 100, mono: true },
                Column { title: "Size", source: SYM_SIZE, sort: SYM_SIZE, width: 60, mono: false },
                Column { title: "Value", source: 4, sort: 4, width: 110, mono: true },
                Column { title: "Line", source: SYM_LINE, sort: SYM_LINE, width: 60, mono: false },
            ],
        );
        gtk_tree_view_set_search_column(sym_tv, 0);
        on_signal_activated(sym_tv, on_symbol_activated);
        let sym_info = info_label();
        gtk_box_pack_start(symbols.content_box, sym_info, GFALSE, GFALSE, 2);
        gtk_box_pack_start(symbols.content_box, sw, GTRUE, GTRUE, 2);
        let row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        for (label, cb) in [("Go to Definition", on_symbol_goto as ClickFn), ("Show in Variables", on_symbol_vars)] {
            let b = new_button(label);
            on_signal(b, "clicked", cb);
            gtk_box_pack_start(row, b, GFALSE, GFALSE, 2);
        }
        gtk_box_pack_start(symbols.content_box, row, GFALSE, GFALSE, 2);

        let listing = Win95Window::new("asm_listing", "Listing", 700, 480, false, on_state_change);
        let (sw, tv, list_store) = new_table(
            &[G_TYPE_INT, G_TYPE_STRING, G_TYPE_STRING, G_TYPE_STRING],
            &[
                Column { title: "Line", source: 0, sort: -1, width: 55, mono: false },
                Column { title: "Address", source: 1, sort: -1, width: 100, mono: true },
                Column { title: "Bytes", source: 2, sort: -1, width: 210, mono: true },
                Column { title: "Source", source: 3, sort: -1, width: 420, mono: true },
            ],
        );
        gtk_tree_view_set_search_column(tv, 3);
        on_signal(tv, "cursor-changed", on_listing_row);
        let list_info = info_label();
        gtk_box_pack_start(listing.content_box, list_info, GFALSE, GFALSE, 2);
        gtk_box_pack_start(listing.content_box, sw, GTRUE, GTRUE, 2);
        LISTING.with(|l| {
            *l.borrow_mut() = Some(ListingView { window: listing.clone(), tv, editor, lines: Vec::new() });
        });

        let macros = Win95Window::new("asm_macro", "Macro Expansion", 560, 320, false, on_state_change);
        let macro_tv = gtk_text_view_new();
        gtk_text_view_set_monospace(macro_tv, GTRUE);
        gtk_text_view_set_editable(macro_tv, GFALSE);
        let sw = gtk_scrolled_window_new(std::ptr::null_mut(), std::ptr::null_mut());
        gtk_scrolled_window_set_policy(sw, GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
        add_class(sw, "win95-sunken");
        gtk_container_add(sw, macro_tv);
        gtk_box_pack_start(macros.content_box, sw, GTRUE, GTRUE, 2);

        Self {
            symbols,
            sym_tv,
            sym_store,
            sym_info,
            names: Vec::new(),
            listing,
            list_store,
            list_info,
            macros,
            macro_tv,
        }
    }

    /// Refills the windows that are open.
    pub unsafe fn refresh(&mut self, asm: &AssemblerResult) {
        if !asm.ok {
            let text = t("The program has errors; this is the last version that assembled.");
            for (w, l) in [(&self.symbols, self.sym_info), (&self.listing, self.list_info)] {
                if w.is_visible() {
                    set_label_text(l, &text);
                }
            }
            return;
        }
        if self.symbols.is_visible() {
            self.fill_symbols(asm);
        }
        if self.listing.is_visible() {
            self.fill_listing(asm);
        }
    }

    unsafe fn fill_symbols(&mut self, asm: &AssemblerResult) {
        set_label_text(self.sym_info, &summary(asm));
        self.names.clear();
        gtk_tree_view_set_model(self.sym_tv, std::ptr::null_mut());
        gtk_list_store_clear(self.sym_store);
        for s in &asm.symbols {
            let place = s.kind != "equ";
            let address = if place { format!("{}:{}", hex4(s.segment), hex4(s.offset)) } else { String::new() };
            let value = match s.value.filter(|_| s.kind == "equ") {
                Some(v) => format!("{} ({v})", hex4(v as u16)),
                None => String::new(),
            };
            gtk_list_store_insert_with_values(
                self.sym_store,
                std::ptr::null_mut(),
                -1,
                0 as c_int,
                cstr(&s.name).as_ptr(),
                1 as c_int,
                cstr(&t(kind_name(&s.kind))).as_ptr(),
                2 as c_int,
                cstr(&address).as_ptr(),
                SYM_SIZE,
                if s.kind == "var" { (s.size as c_int) * (s.elements.max(1) as c_int) } else { 0 },
                4 as c_int,
                cstr(&value).as_ptr(),
                SYM_LINE,
                s.line as c_int,
                SYM_ADDR,
                if place { s.phys_addr as c_int } else { -1 },
                SYM_ID,
                self.names.len() as c_int,
                -1 as c_int,
            );
            self.names.push(s.name.clone());
        }
        gtk_tree_view_set_model(self.sym_tv, self.sym_store);
    }

    unsafe fn fill_listing(&mut self, asm: &AssemblerResult) {
        set_label_text(self.list_info, &summary(asm));
        SYNCING.with(|s| s.set(true));
        let tv = LISTING.with(|l| l.borrow().as_ref().map(|l| l.tv)).unwrap_or(std::ptr::null_mut());
        gtk_tree_view_set_model(tv, std::ptr::null_mut());
        gtk_list_store_clear(self.list_store);
        for e in &asm.listing {
            gtk_list_store_insert_with_values(
                self.list_store,
                std::ptr::null_mut(),
                -1,
                0 as c_int,
                e.line as c_int,
                1 as c_int,
                cstr(&format!("{}:{}", hex4(e.segment), hex4(e.offset))).as_ptr(),
                2 as c_int,
                cstr(&bytes_text(e, 8)).as_ptr(),
                3 as c_int,
                cstr(&e.source.replace('\t', "    ")).as_ptr(),
                -1 as c_int,
            );
        }
        gtk_tree_view_set_model(tv, self.list_store);
        LISTING.with(|l| {
            if let Some(l) = l.borrow_mut().as_mut() {
                l.lines = asm.listing.iter().map(|e| e.line).collect();
            }
        });
        SYNCING.with(|s| s.set(false));
    }
}

unsafe fn info_label() -> *mut GtkWidget {
    let l = new_label("");
    gtk_label_set_xalign(l, 0.0);
    add_class(l, "win95-status");
    l
}

unsafe fn on_signal_activated(
    tv: *mut GtkWidget,
    cb: unsafe extern "C" fn(*mut GtkWidget, gpointer, gpointer, gpointer),
) {
    connect_signal(
        tv,
        "row-activated",
        std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer, gpointer, gpointer), GCallback>(cb),
        std::ptr::null_mut(),
    );
}

fn kind_name(kind: &str) -> &'static str {
    match kind {
        "var" => "Variable",
        "label" => "Label",
        "proc" => "Procedure",
        "equ" => "Constant",
        _ => "Segment",
    }
}

fn bytes_text(e: &ListingEntry, max: usize) -> String {
    let mut s: String = e.bytes.iter().take(max).map(|b| format!("{b:02X} ")).collect();
    if e.bytes.len() > max {
        s.push_str("..");
    }
    s.trim_end().to_string()
}

/// The map of the program in one line.
fn summary(asm: &AssemblerResult) -> String {
    let r = &asm.initial_registers;
    tf(
        ".{}, {} bytes | loaded at {} | starts at {} | stack {} | {} symbols",
        &[
            asm.format.as_str(),
            &asm.binary.len().to_string(),
            &format!("{}:{}", hex4(asm.load_segment), hex4(asm.load_offset)),
            &format!("{}:{}", hex4(r.cs), hex4(r.ip)),
            &format!("{}:{}", hex4(r.ss), hex4(r.sp)),
            &asm.symbols.len().to_string(),
        ],
    )
}

pub unsafe fn open(symbols: bool) {
    with_app_mut(|app| {
        let asm = assemble(&get_text_view_text(app.main_win.editor_tv));
        let Some(v) = app.asm_ext.views.as_mut() else { return };
        if symbols { &v.symbols } else { &v.listing }.present();
        v.refresh(&asm);
        app.refresh_taskbar();
    });
    follow_cursor();
}

// ---- Listing and editor move together ----

/// Scrolls the listing to the first line the editor shows.
pub unsafe fn follow_scroll() {
    let just_clicked = CLICKED.with(|c| c.get()).is_some_and(|t| t.elapsed() < Duration::from_millis(400));
    if just_clicked {
        return;
    }
    with_listing(|l| {
        if let Some(first) = lines_in_view(l.editor).first() {
            scroll_to_row(l.tv, row_of(&l.lines, first.line + 1));
        }
    });
}

/// Selects the row of the line with the cursor.
pub unsafe fn follow_cursor() {
    with_listing(|l| {
        let line = gtk_text_iter_get_line(&cursor_iter(gtk_text_view_get_buffer(l.editor))) as usize + 1;
        select_row(l.tv, row_of(&l.lines, line));
    });
}

unsafe fn with_listing(f: impl FnOnce(&ListingView)) {
    if SYNCING.with(|s| s.get()) {
        return;
    }
    LISTING.with(|l| {
        let Ok(l) = l.try_borrow() else { return };
        if let Some(l) = l.as_ref().filter(|l| !l.lines.is_empty() && l.window.is_visible()) {
            SYNCING.with(|s| s.set(true));
            f(l);
            SYNCING.with(|s| s.set(false));
        }
    });
}

/// First row at or after a source line. Rows follow the source except for included text.
fn row_of(lines: &[usize], line: usize) -> usize {
    lines.iter().position(|&l| l >= line).unwrap_or(lines.len() - 1)
}

unsafe extern "C" fn on_listing_row(tv: *mut GtkWidget, _data: gpointer) {
    if SYNCING.with(|s| s.get()) {
        return;
    }
    let editor = LISTING.with(|l| l.try_borrow().ok().and_then(|l| l.as_ref().map(|l| l.editor)));
    if let (Some(editor), Some(line)) = (editor, selected_int(tv, 0).filter(|&l| l > 0)) {
        CLICKED.with(|c| c.set(Some(Instant::now())));
        SYNCING.with(|s| s.set(true));
        go_to_line(editor, line as usize - 1);
        SYNCING.with(|s| s.set(false));
    }
}

// ---- Symbol table actions ----

unsafe fn selected_symbol() -> Option<(String, usize)> {
    let mut found = None;
    with_app(|a| {
        let Some(v) = a.asm_ext.views.as_ref() else { return };
        if let (Some(id), Some(line)) = (selected_int(v.sym_tv, SYM_ID), selected_int(v.sym_tv, SYM_LINE)) {
            found = v.names.get(id as usize).map(|n| (n.clone(), line.max(0) as usize));
        }
    });
    found
}

unsafe extern "C" fn on_symbol_activated(_tv: *mut GtkWidget, _path: gpointer, _col: gpointer, data: gpointer) {
    on_symbol_goto(std::ptr::null_mut(), data);
}

unsafe extern "C" fn on_symbol_goto(_w: *mut GtkWidget, _data: gpointer) {
    if let Some((_, line)) = selected_symbol().filter(|s| s.1 > 0) {
        let mut editor = std::ptr::null_mut();
        with_app(|a| {
            editor = a.main_win.editor_tv;
            a.main_win.win.present();
        });
        go_to_line(editor, line - 1);
        gtk_widget_grab_focus(editor);
    }
}

unsafe extern "C" fn on_symbol_vars(_w: *mut GtkWidget, _data: gpointer) {
    let Some((name, _)) = selected_symbol() else { return };
    with_app_mut(|a| {
        let row = a.aux.vars_state.rows.iter().position(|r| r.name.eq_ignore_ascii_case(&name));
        let Some(row) = row else {
            let text =
                tf("{} is not in the Variables window; it lists variables and constants after Compile.", &[&name]);
            if let Some(v) = &a.asm_ext.views {
                set_label_text(v.sym_info, &text);
            }
            return;
        };
        let vars = &mut a.aux.vars_state;
        vars.show_equ |= vars.rows[row].kind == "equ";
        vars.filter.clear();
        vars.selected = Some(row);
        a.aux.sync_vars_toolbar();
        a.aux.resize_vars_canvas();
        a.aux.scroll_vars_selection_into_view();
        a.aux.vars_win.present();
        gtk_widget_queue_draw(a.aux.vars_win.window);
        a.refresh_taskbar();
    });
}

// ---- Macro expansion ----

/// What a macro call on a source line turns into, as listing text. `None` if it is no macro call.
pub fn expansion_text(src: &str, line: usize) -> Option<String> {
    let lines = preprocess(src).lines;
    let mut calls = lines.iter().filter(|l| l.line_num == line && l.from_macro && !l.clean.is_empty()).peekable();
    calls.peek()?;
    let asm = assemble(src);
    let rows: Vec<&ListingEntry> = asm.listing.iter().filter(|e| e.line == line).collect();
    let mut next = 0;
    let mut out = String::new();
    for l in calls {
        // The listing also has the call itself, and no row for lines after an error.
        let mut prefix = String::new();
        if let Some(k) = rows[next..].iter().position(|e| e.source.trim() == l.clean.trim()) {
            let e = rows[next + k];
            next += k + 1;
            if !e.bytes.is_empty() {
                prefix = format!("{}:{}  {}", hex4(e.segment), hex4(e.offset), bytes_text(e, 6));
            }
        }
        out.push_str(&format!("{prefix:<32} {}\n", l.clean));
    }
    Some(out)
}

pub unsafe fn show_macro() {
    let mut info = None;
    with_app_mut(|app| {
        let editor = app.main_win.editor_tv;
        let src = get_text_view_text(editor);
        let line = gtk_text_iter_get_line(&cursor_iter(gtk_text_view_get_buffer(editor))) as usize;
        match (expansion_text(&src, line + 1), app.asm_ext.views.as_ref()) {
            (Some(text), Some(v)) => {
                let call = src.lines().nth(line).unwrap_or("").trim().to_string();
                set_text_view_text(v.macro_tv, &format!("; {call}\n{text}"));
                v.macros.present();
                app.refresh_taskbar();
            }
            _ => info = Some(app.main_win.win.window),
        }
    });
    if let Some(parent) = info {
        crate::gui::win95_dialogs::show_info_dialog(
            parent,
            "Macro Expansion",
            "There is no macro call on this line. Put the cursor on a line such as PRINT 'text' or on a call of your own macro.",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macro_calls_show_their_lines_with_bytes() {
        let src = "m macro a\nlocal l\nmov ax, a\nl: inc ax\nendm\norg 100h\nm 5\nret";
        let text = expansion_text(src, 7).unwrap();
        assert!(text.contains("B8 05 00"), "{text}");
        assert!(text.to_ascii_lowercase().contains("mov ax, 5"), "{text}");
        assert!(text.contains("40"), "{text}");
        assert_eq!(expansion_text(src, 8), None);
        assert!(expansion_text("include 'emu8086.inc'\nputc 'a'\nret", 2)
            .unwrap()
            .to_ascii_lowercase()
            .contains("int 10h"));
    }

    #[test]
    fn listing_rows_by_line() {
        let lines = [1, 3, 3, 7];
        assert_eq!([1, 2, 3, 5, 9].map(|l| row_of(&lines, l)), [0, 1, 1, 3, 3]);
    }
}

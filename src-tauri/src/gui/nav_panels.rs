//! The windows Problems, Outline, Results (references and bookmarks) and Preview.

use crate::asm_scan::{self, SymKind};
use crate::gui::gtk_ffi::*;
use crate::gui::nav_actions::{self, problems};
use crate::gui::nav_ext::{key_of, title_of};
use crate::gui::nav_gtk::*;
use crate::gui::nav_list::{connect_window_keys, list_window, no_toggle, List, Mark, Row};
use crate::gui::win95_theme::Win95Window;
use crate::gui::{with_app_mut, NativeGuiApp};
use emu8086_editor::nav::Loc;
use emu8086_editor::search::{self, Edit};
use std::collections::HashSet;

pub struct Panel {
    pub win: Win95Window,
    pub list: &'static List,
    pub status: *mut GtkWidget,
}

impl Panel {
    unsafe fn set(&self, rows: Vec<Row>, status: &str) {
        self.list.set_rows(rows);
        set_label_text(self.status, status);
    }
}

pub struct Panels {
    pub problems: Panel,
    errors_cb: *mut GtkWidget,
    warnings_cb: *mut GtkWidget,
    pub outline: Panel,
    outline_entry: *mut GtkWidget,
    /// Upper-case names of the closed blocks of the outline
    closed: HashSet<String>,
    pub results: Panel,
    pub preview: Panel,
    change: Option<Change>,
}

/// Edits that wait for the user's consent in the Preview window.
pub struct Change {
    pub title: String,
    pub note: String,
    /// The text the edits were made for
    pub text: String,
    pub edits: Vec<Edit>,
}

unsafe fn go(row: &Row) {
    if let Some(loc) = &row.loc {
        nav_actions::goto(loc);
    }
}

pub unsafe fn build() -> Panels {
    let bar = || gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);

    let list = List::new(go, no_toggle);
    let top = bar();
    let check = |label: &str| {
        let cb = gtk_check_button_new_with_label(cstr(label).as_ptr());
        gtk_toggle_button_set_active(cb, GTRUE);
        on_click(cb, "toggled", on_filter, std::ptr::null_mut());
        gtk_box_pack_start(top, cb, GFALSE, GFALSE, 2);
        cb
    };
    let (errors_cb, warnings_cb) = (check("Errors"), check("Warnings"));
    let (win, status) = list_window("nav_problems", "Problems", (560, 240), &[top], list);
    connect_window_keys(&win, list, true);
    let problems = Panel { win, list, status };

    let list = List::new(go, on_outline_toggle);
    let outline_entry = gtk_entry_new();
    gtk_entry_set_placeholder_text(outline_entry, cstr("Filter symbols...").as_ptr());
    on_click(outline_entry, "changed", on_filter, std::ptr::null_mut());
    let (win, status) = list_window("nav_outline", "Outline", (340, 420), &[outline_entry], list);
    connect_window_keys(&win, list, true);
    let outline = Panel { win, list, status };

    let list = List::new(go, no_toggle);
    let (win, status) = list_window("nav_results", "References", (560, 300), &[], list);
    connect_window_keys(&win, list, true);
    let results = Panel { win, list, status };

    let list = List::new(go, no_toggle);
    let buttons = bar();
    let (win, status) = list_window("nav_preview", "Preview Changes", (620, 360), &[], list);
    let (ok, cancel) = (new_button("Apply"), new_button("Cancel"));
    on_click(ok, "clicked", on_apply, std::ptr::null_mut());
    on_click(cancel, "clicked", on_cancel, std::ptr::null_mut());
    gtk_box_pack_end(buttons, cancel, GFALSE, GFALSE, 2);
    gtk_box_pack_end(buttons, ok, GFALSE, GFALSE, 2);
    gtk_box_pack_start(win.content_box, buttons, GFALSE, GFALSE, 2);
    connect_window_keys(&win, list, false);
    let preview = Panel { win, list, status };

    Panels {
        problems,
        errors_cb,
        warnings_cb,
        outline,
        outline_entry,
        closed: HashSet::new(),
        results,
        preview,
        change: None,
    }
}

unsafe extern "C" fn on_filter(_w: *mut GtkWidget, _d: gpointer) {
    with_app_mut(|app| refresh(app));
}

/// Fills the open panels that follow the text.
pub unsafe fn refresh(app: &mut NativeGuiApp) {
    refresh_problems(app);
    refresh_outline(app);
}

pub unsafe fn refresh_problems(app: &mut NativeGuiApp) {
    gtk_widget_queue_draw(app.nav_ext.gutter.canvas);
    let Some(p) = &app.nav_ext.panels else { return };
    if !p.problems.win.is_visible() {
        return;
    }
    let all = problems(app).to_vec();
    let errors = all.iter().filter(|p| !p.warning).count();
    let on = |cb| gtk_toggle_button_get_active(cb) != 0;
    let (show_errors, show_warnings) = (on(p.errors_cb), on(p.warnings_cb));
    let key = key_of(app.main_win.tabs.active());
    let rows = all
        .iter()
        .filter(|p| if p.warning { show_warnings } else { show_errors })
        .map(|p| Row {
            text: crate::i18n::tf("Line {}", &[&(p.line + 1).to_string()]),
            detail: p.message.clone(),
            mark: if p.warning { Mark::Warning } else { Mark::Error },
            loc: Some(Loc { key: key.clone(), line: p.line, col: 0 }),
            ..Default::default()
        })
        .collect();
    let counts = [errors.to_string(), (all.len() - errors).to_string()];
    let status = format!("{}: {}", title_of(&key, app), crate::i18n::tf("{} errors, {} warnings", &[&counts[0], &counts[1]]));
    p.problems.set(rows, &status);
}

pub fn symbol_mark(kind: SymKind) -> Mark {
    crate::gui::nav_complete::sym_mark(kind)
}

/// Rows of the outline tree. `bad` are the lines with errors.
fn outline_rows(text: &str, key: &str, filter: &str, closed: &HashSet<String>, bad: &[usize]) -> Vec<Row> {
    let syms = asm_scan::scan(text);
    let filter = filter.to_lowercase();
    let mut rows = Vec::new();
    let mut hidden_to = 0;
    for (i, s) in syms.iter().enumerate() {
        if !filter.is_empty() && !s.name.to_lowercase().contains(&filter) {
            continue;
        }
        let parent = syms.get(i + 1).is_some_and(|n| n.depth > s.depth && n.line <= s.end);
        let open = !closed.contains(&s.name.to_ascii_uppercase());
        if filter.is_empty() {
            if s.line < hidden_to {
                continue;
            }
            if parent && !open {
                hidden_to = s.end;
            }
        }
        rows.push(Row {
            text: s.name.clone(),
            detail: format!("{}  {}", crate::i18n::t(s.kind.name()), s.line + 1),
            mark: symbol_mark(s.kind),
            depth: if filter.is_empty() { s.depth } else { 0 },
            open: (filter.is_empty() && parent).then_some(open),
            errors: bad.iter().filter(|l| (s.line..=s.end).contains(l)).count(),
            bold: matches!(s.kind, SymKind::Proc | SymKind::Macro | SymKind::Segment),
            loc: Some(Loc { key: key.to_string(), line: s.line, col: s.col }),
            ..Default::default()
        });
    }
    rows
}

unsafe fn refresh_outline(app: &mut NativeGuiApp) {
    let Some(p) = &app.nav_ext.panels else { return };
    if !p.outline.win.is_visible() {
        return;
    }
    let bad: Vec<usize> = problems(app).iter().filter(|p| !p.warning).map(|p| p.line).collect();
    let tab = app.main_win.tabs.active();
    let rows = outline_rows(&tab.text(), &key_of(tab), get_entry_text(p.outline_entry).trim(), &p.closed, &bad);
    let mut status = format!("{}: {}", title_of(&key_of(tab), app), crate::i18n::tf("{} symbols", &[&rows.len().to_string()]));
    if !bad.is_empty() {
        status += &format!(", {}", crate::i18n::tf("{} errors", &[&bad.len().to_string()]));
    }
    p.outline.set(rows, &status);
}

unsafe fn on_outline_toggle(row: &Row) {
    with_app_mut(|app| {
        if let Some(p) = &mut app.nav_ext.panels {
            let name = row.text.to_ascii_uppercase();
            if !p.closed.remove(&name) {
                p.closed.insert(name);
            }
        }
        refresh_outline(app);
    });
}

pub unsafe fn open_outline(app: &mut NativeGuiApp) {
    if let Some(p) = &app.nav_ext.panels {
        p.outline.win.present();
        set_entry_text(p.outline_entry, "");
        gtk_widget_grab_focus(p.outline_entry);
    }
    refresh_outline(app);
}

pub unsafe fn open_problems(app: &mut NativeGuiApp) {
    if let Some(p) = &app.nav_ext.panels {
        p.problems.win.present();
        gtk_widget_grab_focus(p.problems.list.canvas);
    }
    refresh_problems(app);
}

/// Opens Problems with the first problem of `line` selected.
pub unsafe fn open_problems_at(app: &mut NativeGuiApp, line: usize) {
    open_problems(app);
    let idx = problems(app).iter().position(|p| p.line == line);
    if let (Some(p), Some(i)) = (&app.nav_ext.panels, idx) {
        p.problems.list.select(i);
    }
}

pub unsafe fn show_results(app: &mut NativeGuiApp, title: &str, rows: Vec<Row>, status: &str) {
    if let Some(p) = &app.nav_ext.panels {
        gtk_window_set_title(p.results.win.window, cstr(title).as_ptr());
        p.results.win.present();
        p.results.set(rows, status);
        p.results.list.select(0);
        gtk_widget_grab_focus(p.results.list.canvas);
    }
}

pub unsafe fn show_preview(app: &mut NativeGuiApp, change: Change) {
    let key = key_of(app.main_win.tabs.active());
    let Some(p) = &mut app.nav_ext.panels else { return };
    let lines = search::preview(&change.text, &change.edits);
    let mut rows = Vec::new();
    for l in &lines {
        for (sign, text, mark) in [
            ('-', &l.before, Mark::Letter('-', (0.75, 0.0, 0.0))),
            ('+', &l.after, Mark::Letter('+', (0.0, 0.45, 0.2))),
        ] {
            rows.push(Row {
                text: if sign == '-' { format!("{:>5}  {text}", l.line + 1) } else { format!("       {text}") },
                mark,
                loc: Some(Loc { key: key.clone(), line: l.line, col: 0 }),
                ..Default::default()
            });
        }
    }
    let counts = [change.edits.len().to_string(), lines.len().to_string()];
    let mut status = format!("{}: {}", change.title, crate::i18n::tf("{} changes on {} lines", &[&counts[0], &counts[1]]));
    if !change.note.is_empty() {
        status = format!("{status}. {}", change.note);
    }
    if rows.len() > crate::gui::nav_list::MAX_ROWS {
        status = format!("{status}. {}", crate::i18n::t("Only the first changes are listed."));
    }
    p.preview.win.present();
    p.preview.set(rows, &status);
    p.preview.list.select(0);
    gtk_widget_grab_focus(p.preview.list.canvas);
    p.change = Some(change);
}

unsafe extern "C" fn on_cancel(_w: *mut GtkWidget, _d: gpointer) {
    with_app_mut(|app| {
        if let Some(p) = &mut app.nav_ext.panels {
            p.change = None;
            p.preview.win.hide();
        }
    });
}

unsafe extern "C" fn on_apply(_w: *mut GtkWidget, _d: gpointer) {
    with_app_mut(|app| {
        let Some(p) = &mut app.nav_ext.panels else { return };
        let Some(change) = p.change.take() else { return };
        if app.main_win.tabs.active().text() != change.text {
            p.preview.set(Vec::new(), "The text changed since this preview. Start the change again.");
            return;
        }
        p.preview.win.hide();
        nav_actions::apply_edits(app, &change.edits);
        let done = crate::i18n::tf("{} changes made; Ctrl+Z takes them back", &[&change.edits.len().to_string()]);
        set_label_text(app.main_win.status_lbl, &done);
        gtk_widget_grab_focus(app.main_win.editor_tv);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_tree() {
        let src = "n db 1\ntop proc\na:\n bad\nb:\ntop endp\nson:";
        let names = |filter: &str, closed: &[&str]| {
            let closed = closed.iter().map(|s| s.to_string()).collect();
            outline_rows(src, "k", filter, &closed, &[3])
                .into_iter()
                .map(|r| (r.text, r.depth, r.open, r.errors))
                .collect::<Vec<_>>()
        };
        let row = |n: &str, d, o, e| (n.to_string(), d, o, e);
        let top = row("top", 0, Some(true), 1);
        assert_eq!(names("", &[]), [row("n", 0, None, 0), top, row("a", 1, None, 0), row("b", 1, None, 0), row("son", 0, None, 0)]);
        assert_eq!(names("", &["TOP"]), [row("n", 0, None, 0), row("top", 0, Some(false), 1), row("son", 0, None, 0)]);
        assert_eq!(names("B", &["TOP"]), [row("b", 0, None, 0)]);
    }
}

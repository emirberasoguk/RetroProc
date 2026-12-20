//! Quick open (Ctrl+P) with symbols, and search in all files (Ctrl+Shift+F).
//! Folders are read on a worker thread; its result is taken over in the main loop.

use crate::asm_scan::{self, Sym};
use crate::gui::gtk_ffi::*;
use crate::gui::nav_ext::{key_of, title_of};
use crate::gui::nav_gtk::*;
use crate::gui::nav_list::{connect_window_keys, list_window, no_toggle, List, Mark, Row, MAX_ROWS};
use crate::gui::nav_panels::{symbol_mark, Panel};
use crate::gui::{frm_main, nav_actions, with_app_mut, NativeGuiApp};
use emu8086_editor::nav::{fuzzy_score, Loc};
use emu8086_editor::search::{self, Hit, NameFilter, Query, Regex};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

const SOURCE_FILES: &str = "*.asm *.inc";
const HITS_PER_FILE: usize = 200;

struct FileSyms {
    key: String,
    name: String,
    syms: Vec<Sym>,
}

struct Found {
    /// (key, name, hits)
    files: Vec<(String, String, Vec<Hit>)>,
    looked_at: usize,
    cut: bool,
}

pub struct Search {
    pub quick: Panel,
    quick_entry: *mut GtkWidget,
    files: Vec<FileSyms>,
    files_rx: Option<Receiver<Vec<FileSyms>>>,
    pub project: Panel,
    entry: *mut GtkWidget,
    folder: *mut GtkWidget,
    filter: *mut GtkWidget,
    case_cb: *mut GtkWidget,
    regex_cb: *mut GtkWidget,
    word_cb: *mut GtkWidget,
    found_rx: Option<Receiver<Found>>,
    stop: Arc<AtomicBool>,
}

pub unsafe fn build() -> Search {
    let list = List::new(pick, no_toggle);
    let quick_entry = gtk_entry_new();
    gtk_entry_set_placeholder_text(quick_entry, cstr("File name, @symbol, #symbol in all files, :line").as_ptr());
    on_click(quick_entry, "changed", on_quick_changed, std::ptr::null_mut());
    let (win, status) = list_window("nav_quick_open", "Quick Open", (520, 340), &[quick_entry], list);
    connect_window_keys(&win, list, true);
    let quick = Panel { win, list, status };

    let list = List::new(pick, no_toggle);
    let grid = gtk_grid_new();
    gtk_grid_set_row_spacing(grid, 4);
    gtk_grid_set_column_spacing(grid, 6);
    let (entry, folder, filter) = (gtk_entry_new(), gtk_entry_new(), gtk_entry_new());
    set_entry_text(filter, SOURCE_FILES);
    for (row, (label, e)) in [("Find:", entry), ("Folder:", folder), ("Files:", filter)].into_iter().enumerate() {
        gtk_widget_set_hexpand(e, GTRUE);
        on_click(e, "activate", on_search, std::ptr::null_mut());
        gtk_grid_attach(grid, new_label(label), 0, row as i32, 1, 1);
        gtk_grid_attach(grid, e, 1, row as i32, 1, 1);
    }
    let (go, browse) = (new_button("Search"), new_button("Browse..."));
    on_click(go, "clicked", on_search, std::ptr::null_mut());
    on_click(browse, "clicked", crate::gui::projects::on_browse_clicked, folder as gpointer);
    gtk_grid_attach(grid, go, 2, 0, 1, 1);
    gtk_grid_attach(grid, browse, 2, 1, 1, 1);
    let opts = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
    let check = |label: &str| {
        let cb = gtk_check_button_new_with_label(cstr(label).as_ptr());
        gtk_box_pack_start(opts, cb, GFALSE, GFALSE, 0);
        cb
    };
    let (case_cb, regex_cb, word_cb) = (check("Match case"), check("Regex"), check("Whole word"));
    let (win, status) = list_window("nav_project_search", "Search in Files", (640, 420), &[grid, opts], list);
    connect_window_keys(&win, list, false);
    let project = Panel { win, list, status };

    Search {
        quick,
        quick_entry,
        files: Vec::new(),
        files_rx: None,
        project,
        entry,
        folder,
        filter,
        case_cb,
        regex_cb,
        word_cb,
        found_rx: None,
        stop: Default::default(),
    }
}

/// Opens the place of a row; quick open closes once something was chosen.
unsafe fn pick(row: &Row) {
    let Some(loc) = &row.loc else { return };
    with_app_mut(|app| {
        if let Some(s) = &app.nav_ext.search {
            s.quick.win.hide();
        }
    });
    if !nav_actions::goto(loc) {
        with_app_mut(|app| set_label_text(app.main_win.status_lbl, "The file could not be opened"));
    }
}

/// Text of the open tabs by key; it wins over what is on the disk.
fn open_texts(app: &NativeGuiApp) -> BTreeMap<String, (String, String)> {
    app.main_win.tabs.tabs.iter().map(|t| (key_of(t), (t.title.clone(), t.text()))).collect()
}

/// The projects folder and the folder of the active file, without one inside the other.
fn roots(app: &NativeGuiApp, projects: Option<String>) -> Vec<PathBuf> {
    let own = app.main_win.tabs.active().path.as_ref().and_then(|p| Path::new(p).parent().map(Path::to_path_buf));
    let mut out: Vec<PathBuf> = projects.map(PathBuf::from).into_iter().collect();
    if let Some(own) = own.filter(|o| !o.as_os_str().is_empty() && !out.iter().any(|r| o.starts_with(r))) {
        out.retain(|r| !r.starts_with(&own));
        out.push(own);
    }
    out
}

fn read(path: &Path) -> Option<String> {
    search::is_searchable(path).then(|| frm_main::read_asm_file(&path.to_string_lossy()).ok()).flatten()
}

unsafe extern "C" fn on_done(_d: gpointer) -> gboolean {
    let mut ran = false;
    with_app_mut(|app| {
        ran = true;
        take_files(app);
        take_found(app);
    });
    if !ran {
        g_timeout_add(200, on_done, std::ptr::null_mut());
    }
    GFALSE
}

// ---- Quick open ----

/// Opens the window with `prefix` typed in. The app is not borrowed.
pub unsafe fn open_quick(prefix: &str) {
    let projects = crate::gui::projects::projects_dir();
    let mut entry = std::ptr::null_mut();
    with_app_mut(|app| {
        let roots = roots(app, projects);
        let open = open_texts(app);
        let recent = app.config.recent_files.clone();
        let Some(s) = &mut app.nav_ext.search else { return };
        let (tx, rx) = mpsc::channel();
        s.files_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(collect_files(&roots, &recent, open));
            unsafe { g_idle_add(on_done, std::ptr::null_mut()) };
        });
        s.quick.win.present();
        entry = s.quick_entry;
    });
    if !entry.is_null() {
        set_entry_text(entry, prefix);
        gtk_widget_grab_focus(entry);
        gtk_editable_select_region(entry, prefix.len() as i32, -1);
        with_app_mut(|app| refresh_quick(app));
    }
}

fn collect_files(roots: &[PathBuf], recent: &[String], mut open: BTreeMap<String, (String, String)>) -> Vec<FileSyms> {
    let mut out: Vec<FileSyms> = Vec::new();
    let mut add = |key: String, name: String, text: &str| {
        if !out.iter().any(|f| f.key == key) {
            out.push(FileSyms { key, name, syms: asm_scan::scan(text) });
        }
    };
    let filter = NameFilter::new(SOURCE_FILES);
    let none = AtomicBool::new(false);
    for root in roots {
        for path in search::list_files(root, &filter, &none).0 {
            let key = path.to_string_lossy().into_owned();
            let name = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().into_owned();
            match open.remove(&key) {
                Some((_, text)) => add(key, name, &text),
                None => add(key, name, &read(&path).unwrap_or_default()),
            }
        }
    }
    for (key, (title, text)) in open {
        add(key, title, &text);
    }
    for path in recent {
        if let Some(text) = read(Path::new(path)) {
            add(path.clone(), path.clone(), &text);
        }
    }
    out
}

unsafe fn take_files(app: &mut NativeGuiApp) {
    let Some(s) = &mut app.nav_ext.search else { return };
    let Some(Ok(files)) = s.files_rx.as_ref().map(|rx| rx.try_recv()) else { return };
    s.files_rx = None;
    s.files = files;
    refresh_quick(app);
}

unsafe extern "C" fn on_quick_changed(_w: *mut GtkWidget, _d: gpointer) {
    with_app_mut(|app| refresh_quick(app));
}

fn sym_row(s: &Sym, key: &str, file: &str) -> Row {
    Row {
        text: s.name.clone(),
        detail: format!("{}  {file}:{}", crate::i18n::t(s.kind.name()), s.line + 1),
        mark: symbol_mark(s.kind),
        loc: Some(Loc { key: key.to_string(), line: s.line, col: s.col }),
        ..Default::default()
    }
}

/// Keeps the rows that match, best first.
fn best(query: &str, rows: impl Iterator<Item = Row>) -> Vec<Row> {
    let mut scored: Vec<(i32, Row)> = rows
        .filter_map(|r| {
            // A match in the file name counts more than one in its folder.
            let file = r.text.rsplit(['/', '\\']).next().unwrap_or(&r.text);
            let name = fuzzy_score(query, file).map(|s| s + 100);
            name.max(fuzzy_score(query, &r.text)).map(|s| (s, r))
        })
        .collect();
    scored.sort_by_key(|(s, _)| -*s);
    scored.into_iter().map(|(_, r)| r).collect()
}

unsafe fn refresh_quick(app: &mut NativeGuiApp) {
    let Some(s) = &app.nav_ext.search else { return };
    if !s.quick.win.is_visible() {
        return;
    }
    let typed = get_entry_text(s.quick_entry);
    let query = typed.trim();
    let tab = app.main_win.tabs.active();
    let key = key_of(tab);
    let rows = if let Some(q) = query.strip_prefix('@') {
        let name = title_of(&key, app);
        best(q, asm_scan::scan(&tab.text()).iter().map(|s| sym_row(s, &key, &name)))
    } else if let Some(q) = query.strip_prefix('#') {
        best(q, s.files.iter().flat_map(|f| f.syms.iter().map(move |s| sym_row(s, &f.key, &f.name))))
    } else if let Some(q) = query.strip_prefix(':') {
        let text = tab.text();
        let line = q.parse::<usize>().ok().filter(|n| (1..=text.split('\n').count()).contains(n));
        line.map(|n| Row {
            text: crate::i18n::tf("Line {}", &[&n.to_string()]),
            detail: text.split('\n').nth(n - 1).unwrap_or("").trim().to_string(),
            loc: Some(Loc { key, line: n - 1, col: 0 }),
            ..Default::default()
        })
        .into_iter()
        .collect()
    } else {
        best(
            query,
            s.files.iter().map(|f| Row {
                text: f.name.clone(),
                mark: if f.key == key { Mark::Bookmark } else { Mark::None },
                // Keeps the cursor of an open file where it was
                loc: Some(cursor_loc(app, &f.key)),
                ..Default::default()
            }),
        )
    };
    let status = if s.files_rx.is_some() {
        "Reading the folder...".to_string()
    } else {
        crate::i18n::tf("{} results", &[&rows.len().to_string()])
    };
    set_label_text(s.quick.status, &status);
    s.quick.list.set_rows(rows);
    s.quick.list.select(0);
}

fn cursor_loc(app: &NativeGuiApp, key: &str) -> Loc {
    let tab = app.main_win.tabs.tabs.iter().find(|t| key_of(t) == key);
    let (line, col) = tab.map_or((0, 0), |t| {
        let text = t.text();
        let (line, _, col) = line_at(&text, t.selection.primary().head);
        (line, col)
    });
    Loc { key: key.to_string(), line, col }
}

// ---- Search in files ----

/// Opens the window; a selection becomes the search text. The app is not borrowed.
pub unsafe fn open_project() {
    let projects = crate::gui::projects::projects_dir();
    with_app_mut(|app| {
        let text = app.main_win.tabs.active().text();
        let picked: Option<String> = selection(app).map(|(a, b)| text.chars().skip(a).take(b - a).collect());
        let root = roots(app, projects).first().map(|p| p.to_string_lossy().into_owned());
        let Some(s) = &app.nav_ext.search else { return };
        if let Some(t) = picked.filter(|t| !t.contains('\n')) {
            set_entry_text(s.entry, &t);
        }
        if get_entry_text(s.folder).is_empty() {
            set_entry_text(s.folder, &root.unwrap_or_default());
        }
        s.project.win.present();
        gtk_widget_grab_focus(s.entry);
    });
}

unsafe fn set_panel(p: &Panel, rows: Vec<Row>, status: &str) {
    p.list.set_rows(rows);
    set_label_text(p.status, status);
}

unsafe extern "C" fn on_search(_w: *mut GtkWidget, _d: gpointer) {
    with_app_mut(|app| start_search(app));
}

unsafe fn start_search(app: &mut NativeGuiApp) {
    let open = open_texts(app);
    let Some(s) = &mut app.nav_ext.search else { return };
    s.stop.store(true, Ordering::Relaxed);
    s.found_rx = None;
    let on = |cb| gtk_toggle_button_get_active(cb) != 0;
    let query = Query { pattern: get_entry_text(s.entry), case: on(s.case_cb), regex: on(s.regex_cb), word: on(s.word_cb) };
    let root = PathBuf::from(get_entry_text(s.folder).trim());
    if query.pattern.is_empty() {
        set_panel(&s.project, Vec::new(), "Type the text to search for");
        return;
    }
    let re = match query.compile() {
        Ok(re) => re,
        Err(e) => return set_panel(&s.project, Vec::new(), &e),
    };
    if !root.is_dir() {
        return set_panel(&s.project, Vec::new(), "The folder does not exist");
    }
    s.stop = Default::default();
    let (stop, filter) = (s.stop.clone(), get_entry_text(s.filter));
    let (tx, rx) = mpsc::channel();
    s.found_rx = Some(rx);
    set_panel(&s.project, Vec::new(), "Searching...");
    std::thread::spawn(move || {
        let found = search_files(&root, &NameFilter::new(&filter), &re, open, &stop);
        if !stop.load(Ordering::Relaxed) && tx.send(found).is_ok() {
            unsafe { g_idle_add(on_done, std::ptr::null_mut()) };
        }
    });
}

fn search_files(
    root: &Path,
    filter: &NameFilter,
    re: &Regex,
    mut open: BTreeMap<String, (String, String)>,
    stop: &AtomicBool,
) -> Found {
    let (paths, mut cut) = search::list_files(root, filter, stop);
    let mut files = Vec::new();
    let (mut rows, mut looked_at) = (0, 0);
    let on_disk = paths.iter().map(|p| {
        let name = p.strip_prefix(root).unwrap_or(p).to_string_lossy().into_owned();
        (p.to_string_lossy().into_owned(), name, Some(p))
    });
    // Tabs without a file belong to no folder, so they are always searched.
    let unsaved: Vec<_> = open.iter().filter(|(k, _)| k.starts_with('#')).map(|(k, v)| (k.clone(), v.0.clone(), None)).collect();
    for (key, name, path) in unsaved.into_iter().chain(on_disk) {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let Some(text) = open.remove(&key).map(|o| o.1).or_else(|| path.and_then(|p| read(p))) else { continue };
        looked_at += 1;
        let hits = search::line_hits(&text, re, HITS_PER_FILE);
        if hits.is_empty() {
            continue;
        }
        cut |= hits.len() == HITS_PER_FILE;
        rows += hits.len() + 1;
        files.push((key, name, hits));
        if rows >= MAX_ROWS {
            cut = true;
            break;
        }
    }
    Found { files, looked_at, cut }
}

unsafe fn take_found(app: &mut NativeGuiApp) {
    let Some(s) = &mut app.nav_ext.search else { return };
    let Some(Ok(found)) = s.found_rx.as_ref().map(|rx| rx.try_recv()) else { return };
    s.found_rx = None;
    let total: usize = found.files.iter().map(|f| f.2.len()).sum();
    let mut rows = Vec::new();
    for (key, name, hits) in &found.files {
        rows.push(Row {
            text: name.clone(),
            detail: format!("({})", hits.len()),
            bold: true,
            loc: Some(Loc { key: key.clone(), line: hits[0].line, col: hits[0].start }),
            ..Default::default()
        });
        rows.extend(hits.iter().map(|h| Row {
            text: format!("{:>5}", h.line + 1),
            detail: h.text.trim().chars().take(200).collect(),
            depth: 1,
            loc: Some(Loc { key: key.clone(), line: h.line, col: h.start }),
            ..Default::default()
        }));
    }
    let counts = [total, found.files.len(), found.looked_at].map(|n| n.to_string());
    let mut status = crate::i18n::tf("{} lines in {} files ({} files searched)", &[&counts[0], &counts[1], &counts[2]]);
    if found.cut {
        status = format!("{status}. {}", crate::i18n::t("Too many results; only a part is listed."));
    }
    s.project.list.select(0);
    set_panel(&s.project, rows, &status);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_the_disk_and_open_tabs() {
        let dir = std::env::temp_dir().join(format!("emu8086-nav-search-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("alt")).unwrap();
        std::fs::write(dir.join("a.asm"), "mov ax, 1\nnop\nMOV bx, 2").unwrap();
        std::fs::write(dir.join("alt/b.inc"), "topla proc\n mov cx, 3\nret\ntopla endp").unwrap();
        std::fs::write(dir.join("c.txt"), "mov").unwrap();
        std::fs::write(dir.join("d.asm"), b"mov\0").unwrap();
        let a = dir.join("a.asm").to_string_lossy().into_owned();
        let open: BTreeMap<_, _> =
            [(a, ("a.asm".into(), "nop".into())), ("#3".into(), ("untitled3.asm".into(), "x: mov si, di".into()))].into();
        let re = Query { pattern: "mov".into(), case: false, regex: false, word: true }.compile().unwrap();
        let found = search_files(&dir, &NameFilter::new(SOURCE_FILES), &re, open.clone(), &AtomicBool::new(false));
        let got: Vec<_> = found.files.iter().map(|f| (f.1.replace('\\', "/"), f.2[0].line, f.2[0].start)).collect();
        assert_eq!(got, [("untitled3.asm".to_string(), 0, 3), ("alt/b.inc".to_string(), 1, 1)]);
        assert!(!found.cut);

        let files = collect_files(&[dir.clone()], &[], open);
        let syms: Vec<_> = files.iter().flat_map(|f| &f.syms).map(|s| s.name.as_str()).collect();
        assert!(syms.contains(&"topla") && syms.contains(&"x"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_file_name_counts_more_than_its_folder() {
        let row = |t: &str| Row { text: t.into(), ..Default::default() };
        let got = best("top", ["topla/zeta.asm", "a/topla.asm", "x.asm"].map(row).into_iter());
        assert_eq!(got.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["a/topla.asm", "topla/zeta.asm"]);
    }
}

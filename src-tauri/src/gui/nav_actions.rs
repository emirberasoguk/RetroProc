//! What happens with the answers of the language server, and the local means used without one:
//! hover, colours, go to definition, references, rename and quick fixes.

use crate::asm_scan::{self, SymKind};
use crate::gui::frm_main;
use crate::gui::gtk_ffi::*;
use crate::gui::nav_ext::{self, key_of, title_of};
use crate::gui::nav_gtk::*;
use crate::gui::nav_list::{Mark, Row};
use crate::gui::nav_lsp::{self, Want};
use crate::gui::nav_panels::{self, Change};
use crate::gui::{with_app_mut, NativeGuiApp};
use crate::types::AssemblerResult;
use emu8086_editor::lsp_client::{char_to_utf16, uri_to_path, utf16_to_char};
use emu8086_editor::nav::Loc;
use emu8086_editor::search::{self, Edit};
use libc::{c_int, c_void};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct State {
    /// Hover text by (line, start column) of the word; forgotten when the text changes.
    pub hover: HashMap<(usize, usize), Option<String>>,
    fixes: Vec<(String, Vec<Edit>)>,
    /// `nav_ext.rev` of the last request for colours
    coloured: usize,
    pub problems: Vec<Problem>,
    /// `nav_ext.rev` the problems are for
    checked: usize,
}

thread_local! {
    static ASSEMBLED: RefCell<Option<(String, Rc<AssemblerResult>, Duration)>> = const { RefCell::new(None) };
    static LOCAL: RefCell<Vec<Want>> = const { RefCell::new(Vec::new()) };
}

/// The assembly result of `src`; the last one is kept, as several windows ask for the same text.
pub fn assembled(src: &str) -> Rc<AssemblerResult> {
    ASSEMBLED.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((text, res, _)) = &*c {
            if text == src {
                return res.clone();
            }
        }
        let start = Instant::now();
        let res = Rc::new(crate::assembler::assemble(src));
        *c = Some((src.to_string(), res.clone(), start.elapsed()));
        res
    })
}

/// Whether the last check was quick enough to run in the middle of typing.
pub fn check_is_quick() -> bool {
    ASSEMBLED.with(|c| c.borrow().as_ref().is_none_or(|(_, _, t)| *t < Duration::from_millis(30)))
}

/// Asks the server; without one the local answer comes from the main loop, so that callers may
/// hold the app in both cases.
unsafe fn ask(app: &mut NativeGuiApp, want: Want, method: &str, params: Value) {
    if !nav_lsp::ask(app, want.clone(), method, params) {
        LOCAL.with(|l| l.borrow_mut().push(want));
        g_idle_add(on_local, std::ptr::null_mut());
    }
}

unsafe extern "C" fn on_local(_d: gpointer) -> gboolean {
    for want in LOCAL.with(|l| std::mem::take(&mut *l.borrow_mut())) {
        answered(want, None);
    }
    GFALSE
}

/// The answer to `want`, or `None` to use local means. The app is not borrowed.
pub unsafe fn answered(want: Want, res: Option<Value>) {
    match want {
        Want::Completion { manual } => with_app_mut(|app| crate::gui::nav_complete::answered(app, manual, res)),
        Want::Semantic => with_app_mut(|app| colours_answered(app, res)),
        Want::Hover { line, start } => {
            with_app_mut(|app| {
                let md = match &res {
                    Some(v) => v["contents"]["value"].as_str().or(v["contents"].as_str()).map(str::to_string),
                    None => local_hover(app, line, start),
                };
                app.nav_ext.acts.hover.insert((line, start), md.filter(|m| !m.trim().is_empty()));
            });
            gtk_widget_trigger_tooltip_query(editor_tv());
        }
        Want::Definition { word } => definition_answered(&word, res),
        Want::References { word } => with_app_mut(|app| references_answered(app, &word, res)),
        Want::Rename { word, new } => with_app_mut(|app| rename_answered(app, &word, &new, res)),
        Want::CodeAction => with_app_mut(|app| fixes_answered(app, res)),
    }
}

/// The word at the cursor of the editor.
pub unsafe fn cursor_word(app: &NativeGuiApp) -> Option<String> {
    let text = app.main_win.tabs.active().text();
    let (_, line, col) = line_at(&text, cursor_offset(app));
    word_at(line, col).map(|r| slice(line, r))
}

unsafe fn say(app: &NativeGuiApp, text: &str) {
    set_label_text(app.main_win.status_lbl, text);
}

// ---- Errors ----

#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    /// 0-based
    pub line: usize,
    pub warning: bool,
    pub message: String,
}

/// Problems of the active tab as of the last check.
pub fn problems(app: &NativeGuiApp) -> &[Problem] {
    &app.nav_ext.acts.problems
}

/// Collects the problems of the assembler and the server after a check, without those of the line
/// that is being typed. A list for older text is kept until the next check.
pub fn collect_problems(app: &mut NativeGuiApp, checked: bool) {
    if !checked && app.nav_ext.acts.checked != app.nav_ext.rev {
        return;
    }
    let typing = frm_main::typing_line();
    let mut out: Vec<Problem> = Vec::new();
    let server = app.main_win.lsp_client.as_ref().and_then(|c| c.diagnostics(&nav_lsp::doc_uri(app))).unwrap_or_default();
    let local = assembled(&app.main_win.tabs.active().text());
    let all = local
        .errors
        .iter()
        .map(|e| (e.line, e.severity == "warning", e.message.as_str()))
        .chain(server.iter().map(|d| (d.line as usize, d.warning, d.message.as_str())));
    for (line1, warning, message) in all {
        let message = crate::i18n::t_dyn(message).into_owned();
        let line = line1.saturating_sub(1);
        if line1 != typing && !out.iter().any(|p| p.line == line && p.message == message) {
            out.push(Problem { line, warning, message });
        }
    }
    out.sort_by_key(|p| (p.line, p.warning));
    app.nav_ext.acts.problems = out;
    app.nav_ext.acts.checked = app.nav_ext.rev;
}

// ---- Hover ----

pub unsafe extern "C" fn on_hover(
    tv: *mut GtkWidget,
    x: c_int,
    y: c_int,
    keyboard: gboolean,
    tip: *mut c_void,
    _d: gpointer,
) -> gboolean {
    let (mut bx, mut by) = (0, 0);
    let mut it = GtkTextIter::default();
    gtk_text_view_window_to_buffer_coords(tv, GTK_TEXT_WINDOW_WIDGET, x, y, &mut bx, &mut by);
    if keyboard != 0 || gtk_text_view_get_iter_at_location(tv, &mut it, bx, by) == 0 {
        return GFALSE;
    }
    let off = gtk_text_iter_get_offset(&it).max(0) as usize;
    let mut markup = String::new();
    with_app_mut(|app| {
        if !crate::gui::ext::enabled(app, "nav.hover") || crate::gui::nav_complete::is_open(app) {
            return;
        }
        let text = app.main_win.tabs.active().text();
        let (n, line, col) = line_at(&text, off);
        let mut parts: Vec<String> = problems(app)
            .iter()
            .filter(|p| p.line == n)
            .map(|p| {
                let colour = if p.warning { "#806000" } else { "#C00000" };
                format!("<span foreground=\"{colour}\">{}</span>", escape(&p.message))
            })
            .collect();
        if let Some(range) = word_at(line, col) {
            parts.extend(crate::gui::debug_ext::hover_value(app, &slice(line, range)).map(|v| md_to_markup(&v)));
            let want = Want::Hover { line: n, start: range.0 };
            match app.nav_ext.acts.hover.get(&(n, range.0)) {
                Some(doc) => parts.extend(doc.as_deref().map(md_to_markup)),
                None if nav_lsp::waiting(app, &want) => {}
                None => {
                    let params = nav_lsp::position(app, &text, off);
                    ask(app, want, "textDocument/hover", params);
                }
            }
        }
        markup = parts.join("\n\n");
    });
    if markup.is_empty() {
        return GFALSE;
    }
    gtk_tooltip_set_markup(tip, cstr(&markup).as_ptr());
    GTRUE
}

fn local_hover(app: &NativeGuiApp, line: usize, start: usize) -> Option<String> {
    let text = app.main_win.tabs.active().text();
    let l = text.split('\n').nth(line)?;
    let name = slice(l, word_at(l, start)?);
    let s = asm_scan::scan(&text).into_iter().find(|s| s.name.eq_ignore_ascii_case(&name))?;
    let def = text.split('\n').nth(s.line)?.trim();
    Some(format!("**{}** ({}, {})\n\n`{def}`", s.name, s.kind.name(), crate::i18n::tf("line {}", &[&(s.line + 1).to_string()])))
}

// ---- Colours of labels, procedures, macros and data ----

pub const COLOUR_TAGS: [(&str, &str); 6] = [
    ("sem_label", "#7A00A8"),
    ("sem_proc", "#A0006E"),
    ("sem_macro", "#B04000"),
    ("sem_data", "#005F87"),
    ("sem_const", "#5F5F00"),
    ("sem_segment", "#444444"),
];

fn colour_tag(kind: SymKind) -> &'static str {
    match kind {
        SymKind::Label => "sem_label",
        SymKind::Proc => "sem_proc",
        SymKind::Macro => "sem_macro",
        SymKind::Data => "sem_data",
        SymKind::Const => "sem_const",
        SymKind::Segment => "sem_segment",
    }
}

unsafe fn colours_on(app: &NativeGuiApp) -> bool {
    app.config.syntax_highlighting && crate::gui::ext::enabled(app, "nav.semantic")
}

/// Asks for the colours of the active tab when its text changed since the last time.
pub unsafe fn request_colours(app: &mut NativeGuiApp) {
    if !colours_on(app) {
        apply_colours(app, &[]);
        app.nav_ext.acts.coloured = usize::MAX;
    } else if app.nav_ext.acts.coloured != app.nav_ext.rev {
        app.nav_ext.acts.coloured = app.nav_ext.rev;
        let params = json!({ "textDocument": { "uri": nav_lsp::doc_uri(app) } });
        ask(app, Want::Semantic, "textDocument/semanticTokens/full", params);
    }
}

unsafe fn colours_answered(app: &mut NativeGuiApp, res: Option<Value>) {
    if !colours_on(app) {
        return;
    }
    let text = app.main_win.tabs.active().text();
    let legend = app.main_win.lsp_client.as_ref().map(|c| c.semantic_legend().to_vec()).unwrap_or_default();
    let spans = match res.as_ref().and_then(|v| v["data"].as_array()) {
        Some(data) => decode_tokens(&text, data, &legend),
        None => local_colours(&text),
    };
    apply_colours(app, &spans);
}

/// Server tokens as (start, end, tag) in characters.
fn decode_tokens(text: &str, data: &[Value], legend: &[String]) -> Vec<(usize, usize, &'static str)> {
    let mut lines = text.split('\n');
    let mut cur = lines.next().unwrap_or("");
    let (mut base, mut col) = (0usize, 0u32);
    let mut out = Vec::new();
    for t in data.chunks_exact(5) {
        let n = |i: usize| t[i].as_u64().unwrap_or(0) as u32;
        for _ in 0..n(0) {
            base += cur.chars().count() + 1;
            let Some(next) = lines.next() else { return out };
            cur = next;
            col = 0;
        }
        col += n(1);
        let tag = match legend.get(n(3) as usize).map(String::as_str) {
            Some("label") => "sem_label",
            Some("function") => "sem_proc",
            Some("macro") => "sem_macro",
            Some("property") => "sem_data",
            Some("enumMember") => "sem_const",
            Some("namespace") => "sem_segment",
            _ => continue,
        };
        out.push((base + utf16_to_char(cur, col), base + utf16_to_char(cur, col + n(2)), tag));
    }
    out
}

fn local_colours(text: &str) -> Vec<(usize, usize, &'static str)> {
    let kinds: HashMap<String, SymKind> =
        asm_scan::scan(text).into_iter().map(|s| (s.name.to_ascii_uppercase(), s.kind)).collect();
    let mut base = 0;
    let mut out = Vec::new();
    for line in text.split('\n') {
        let chars: Vec<char> = line.chars().collect();
        for (a, b) in asm_scan::words(&chars) {
            if let Some(k) = kinds.get(&chars[a..b].iter().collect::<String>().to_ascii_uppercase()) {
                out.push((base + a, base + b, colour_tag(*k)));
            }
        }
        base += chars.len() + 1;
    }
    out
}

unsafe fn apply_colours(app: &NativeGuiApp, spans: &[(usize, usize, &'static str)]) {
    let buf = gtk_text_view_get_buffer(app.main_win.editor_tv);
    let (mut s, mut e) = (GtkTextIter::default(), GtkTextIter::default());
    gtk_text_buffer_get_start_iter(buf, &mut s);
    gtk_text_buffer_get_end_iter(buf, &mut e);
    for (name, _) in COLOUR_TAGS {
        gtk_text_buffer_remove_tag_by_name(buf, cstr(name).as_ptr(), &s, &e);
    }
    for (a, b, tag) in spans {
        gtk_text_buffer_apply_tag_by_name(buf, cstr(tag).as_ptr(), &iter_at(buf, *a), &iter_at(buf, *b));
    }
}

// ---- Going to places ----

/// Opens the file of `loc` if needed and puts the cursor there. The app must not be borrowed:
/// the signals of the text view do the live check and the history.
pub unsafe fn goto(loc: &Loc) -> bool {
    let mut ok = false;
    let mut tv = std::ptr::null_mut();
    with_app_mut(|app| {
        tv = app.main_win.editor_tv;
        app.nav_ext.quiet = true;
        let tabs = &app.main_win.tabs;
        ok = if let Some(i) = tabs.tabs.iter().position(|t| key_of(t) == loc.key) {
            if i != tabs.active_idx {
                app.main_win.tabs.active_idx = i;
                frm_main::load_active_tab_into_view(app);
            }
            true
        } else if loc.key.starts_with('#') {
            false
        } else {
            match frm_main::nav_open_file(app, &loc.key) {
                Ok(()) => true,
                Err(e) => {
                    say(app, &e);
                    false
                }
            }
        };
        app.nav_ext.quiet = false;
        if ok {
            app.nav_ext.history.mark_jump();
            crate::gui::nav_gutter::open_at(app, loc.line);
            app.main_win.win.present();
        }
    });
    if ok {
        let buf = gtk_text_view_get_buffer(tv);
        let line = full_text(buf).split('\n').nth(loc.line).map_or(0, |l| l.chars().count());
        let mut it = iter_at_line(buf, loc.line);
        let it2 = iter_at(buf, gtk_text_iter_get_offset(&it).max(0) as usize + loc.col.min(line));
        gtk_text_buffer_select_range(buf, &it2, &it2);
        gtk_text_view_scroll_to_iter(tv, &mut it, 0.1, GFALSE, 0.0, 0.0);
        gtk_widget_grab_focus(tv);
        with_app_mut(|app| nav_ext::visit(app));
    }
    ok
}

pub unsafe fn definition(app: &mut NativeGuiApp) {
    let Some(word) = cursor_word(app) else { return };
    let text = app.main_win.tabs.active().text();
    let params = nav_lsp::position(app, &text, cursor_offset(app));
    ask(app, Want::Definition { word }, "textDocument/definition", params);
}

unsafe fn definition_answered(word: &str, res: Option<Value>) {
    let mut target = None;
    with_app_mut(|app| {
        let here = key_of(app.main_win.tabs.active());
        let text = app.main_win.tabs.active().text();
        let server = res.as_ref().map(|v| if v.is_array() { &v[0] } else { v }).filter(|v| v["uri"].is_string());
        target = match server {
            Some(v) if v["uri"] == nav_lsp::doc_uri(app) => {
                let line = v["range"]["start"]["line"].as_u64().unwrap_or(0) as usize;
                let l = text.split('\n').nth(line).unwrap_or("");
                let col = utf16_to_char(l, v["range"]["start"]["character"].as_u64().unwrap_or(0) as u32);
                Some(Loc { key: here, line, col })
            }
            Some(v) => v["uri"].as_str().and_then(uri_to_path).map(|key| Loc {
                key,
                line: v["range"]["start"]["line"].as_u64().unwrap_or(0) as usize,
                col: 0,
            }),
            None => std::iter::once((here, text.clone())).chain(included(app, &text)).find_map(|(key, t)| {
                let s = asm_scan::scan(&t).into_iter().find(|s| s.name.eq_ignore_ascii_case(word))?;
                Some(Loc { key, line: s.line, col: s.col })
            }),
        };
        if target.is_none() {
            say(app, &format!("No definition found for \"{word}\""));
        }
    });
    if let Some(loc) = target {
        goto(&loc);
    }
}

/// (path, text) of the files that `text` includes, looked up next to the active file and in the
/// projects folder. Text of open tabs wins over the disk.
fn included(app: &NativeGuiApp, text: &str) -> Vec<(String, String)> {
    let own = app.main_win.tabs.active().path.as_ref().and_then(|p| std::path::Path::new(p).parent().map(|d| d.to_path_buf()));
    let dirs: Vec<_> = own.into_iter().chain([std::path::PathBuf::from(&app.config.projects_dir)]).collect();
    asm_scan::includes(text)
        .iter()
        .filter_map(|name| {
            let name = name.replace('\\', "/");
            let path = dirs.iter().map(|d| d.join(&name)).find(|p| search::is_searchable(p))?;
            let path = path.to_string_lossy().into_owned();
            let open = app.main_win.tabs.tabs.iter().find(|t| t.path.as_deref() == Some(&path));
            let text = open.map(|t| t.text()).or_else(|| frm_main::read_asm_file(&path).ok())?;
            Some((path, text))
        })
        .collect()
}

pub unsafe fn references(app: &mut NativeGuiApp) {
    let Some(word) = cursor_word(app) else {
        say(app, "Put the cursor on a name first");
        return;
    };
    let text = app.main_win.tabs.active().text();
    let mut params = nav_lsp::position(app, &text, cursor_offset(app));
    params["context"] = json!({ "includeDeclaration": true });
    ask(app, Want::References { word }, "textDocument/references", params);
}

unsafe fn references_answered(app: &mut NativeGuiApp, word: &str, res: Option<Value>) {
    let text = app.main_win.tabs.active().text();
    let lines: Vec<&str> = text.split('\n').collect();
    let uri = nav_lsp::doc_uri(app);
    let mut here: Vec<(usize, usize)> = res
        .as_ref()
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter(|v| v["uri"] == uri.as_str())
        .filter_map(|v| {
            let line = v["range"]["start"]["line"].as_u64()? as usize;
            Some((line, utf16_to_char(lines.get(line)?, v["range"]["start"]["character"].as_u64()? as u32)))
        })
        .collect();
    if here.is_empty() {
        here = asm_scan::occurrences(&text, word).iter().map(|o| (o.0, o.1)).collect();
    }
    here.sort_unstable();
    here.dedup();
    let tab = app.main_win.tabs.active();
    let mut files = vec![(key_of(tab), title_of(&key_of(tab), app), text.clone(), here)];
    for (path, t) in included(app, &text) {
        let hits: Vec<_> = asm_scan::occurrences(&t, word).iter().map(|o| (o.0, o.1)).collect();
        let name = title_of(&path, app);
        files.push((path, name, t, hits));
    }
    let total: usize = files.iter().map(|f| f.3.len()).sum();
    let mut rows = Vec::new();
    for (key, name, t, hits) in files.iter().filter(|f| !f.3.is_empty()) {
        let lines: Vec<&str> = t.split('\n').collect();
        let defs: Vec<usize> =
            asm_scan::scan(t).iter().filter(|s| s.name.eq_ignore_ascii_case(word)).map(|s| s.line).collect();
        for (line, col) in hits {
            rows.push(Row {
                text: format!("{name}:{}", line + 1),
                detail: lines.get(*line).map_or(String::new(), |l| l.trim().to_string()),
                mark: if defs.contains(line) { Mark::Letter('D', (0.0, 0.45, 0.2)) } else { Mark::None },
                loc: Some(Loc { key: key.clone(), line: *line, col: *col }),
                ..Default::default()
            });
        }
    }
    let status = crate::i18n::tf("{} references to \"{}\"", &[&total.to_string(), word]);
    nav_panels::show_results(app, "References", rows, &status);
}

// ---- Changes to the text ----

/// One undo step.
pub unsafe fn apply_edits(app: &mut NativeGuiApp, edits: &[Edit]) {
    let cursor = search::map_offset(edits, cursor_offset(app));
    let tab = app.main_win.tabs.active_mut();
    let new = search::apply_edits(&tab.text(), edits);
    tab.apply_text_replace(&new, cursor, false);
    frm_main::load_active_tab_into_view(app);
    nav_lsp::sync(app);
}

/// Text edits of a server answer for the active document.
fn parse_edits(v: &Value, uri: &str, text: &str) -> Vec<Edit> {
    let lines: Vec<&str> = text.split('\n').collect();
    let at = |p: &Value| {
        let line = p["line"].as_u64().unwrap_or(0) as usize;
        let col = utf16_to_char(lines.get(line).unwrap_or(&""), p["character"].as_u64().unwrap_or(0) as u32);
        offset_of(text, line, col)
    };
    let mut out: Vec<Edit> = v["changes"][uri]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| Edit {
            start: at(&e["range"]["start"]),
            end: at(&e["range"]["end"]),
            text: e["newText"].as_str().unwrap_or("").to_string(),
        })
        .collect();
    out.sort_by_key(|e| e.start);
    out
}

/// Starts a rename of the word at the cursor; an error is a message for the user.
pub unsafe fn rename(app: &mut NativeGuiApp, new: &str) -> Result<(), &'static str> {
    let Some(word) = cursor_word(app) else { return Err("Put the cursor on a name first") };
    if !new.starts_with(asm_scan::is_ident_start) || !new.chars().all(asm_scan::is_ident) {
        return Err("A name starts with a letter or _ and holds only letters, digits and _ . @ $");
    }
    if frm_main::highlighted_words().any(|w| w.eq_ignore_ascii_case(new)) {
        return Err("That name is an instruction, a register or a directive");
    }
    if new == word {
        return Ok(());
    }
    let text = app.main_win.tabs.active().text();
    let mut params = nav_lsp::position(app, &text, cursor_offset(app));
    params["newName"] = json!(new);
    ask(app, Want::Rename { word, new: new.to_string() }, "textDocument/rename", params);
    Ok(())
}

unsafe fn rename_answered(app: &mut NativeGuiApp, word: &str, new: &str, res: Option<Value>) {
    let text = app.main_win.tabs.active().text();
    let mut edits = res.map(|v| parse_edits(&v, &nav_lsp::doc_uri(app), &text)).unwrap_or_default();
    if edits.is_empty() {
        edits = asm_scan::occurrences(&text, word)
            .iter()
            .map(|(l, a, b)| Edit { start: offset_of(&text, *l, *a), end: offset_of(&text, *l, *b), text: new.into() })
            .collect();
    }
    let taken = !new.eq_ignore_ascii_case(word) && !asm_scan::occurrences(&text, new).is_empty();
    let note = if taken { crate::i18n::tf("Careful: \"{}\" is already used in this file.", &[new]) } else { String::new() };
    let title = crate::i18n::tf("Rename {} to {}", &[word, new]);
    nav_panels::show_preview(app, Change { title, note, text, edits });
}

pub unsafe fn code_actions(app: &mut NativeGuiApp) {
    let text = app.main_win.tabs.active().text();
    let (a, b) = selection(app).unwrap_or_else(|| (cursor_offset(app), cursor_offset(app)));
    let at = |o: usize| {
        let (line, l, col) = line_at(&text, o);
        json!({ "line": line, "character": char_to_utf16(l, col) })
    };
    let params = json!({
        "textDocument": { "uri": nav_lsp::doc_uri(app) },
        "range": { "start": at(a), "end": at(b) },
        "context": { "diagnostics": [] }
    });
    ask(app, Want::CodeAction, "textDocument/codeAction", params);
}

unsafe fn fixes_answered(app: &mut NativeGuiApp, res: Option<Value>) {
    let Some(res) = res else {
        say(app, "Quick fixes need the language server, which is not running");
        return;
    };
    let text = app.main_win.tabs.active().text();
    let uri = nav_lsp::doc_uri(app);
    let fixes: Vec<_> = res
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| Some((a["title"].as_str()?.to_string(), parse_edits(&a["edit"], &uri, &text))))
        .filter(|(_, e)| !e.is_empty())
        .collect();
    if fixes.is_empty() {
        say(app, "No quick fix for this line");
        return;
    }
    let titles = fixes.iter().map(|f| f.0.clone()).collect();
    app.nav_ext.acts.fixes = fixes;
    crate::gui::nav_complete::show_fixes(app, titles);
}

/// Applies a quick fix from the popup. The app is not borrowed.
pub unsafe fn apply_fix(n: usize) {
    with_app_mut(|app| {
        if let Some((title, edits)) = app.nav_ext.acts.fixes.get(n).cloned() {
            apply_edits(app, &edits);
            say(app, &title);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_tokens_become_character_spans() {
        let legend: Vec<String> = ["keyword", "label", "property"].map(String::from).to_vec();
        let text = "; ğ😀\nson: jmp son\nsayı db 1";
        let data: Vec<Value> = [1, 0, 3, 1, 0, 0, 5, 3, 0, 0, 0, 4, 3, 1, 0, 1, 0, 4, 2, 0].map(|n: u32| json!(n)).to_vec();
        assert_eq!(decode_tokens(text, &data, &legend), [(5, 8, "sem_label"), (14, 17, "sem_label"), (18, 22, "sem_data")]);
    }

    #[test]
    fn local_colours_follow_the_definitions() {
        let got = local_colours("n db 1 ; n\ntop proc\nmov al, N\nret\ntop endp");
        assert_eq!(got, [(0, 1, "sem_data"), (11, 14, "sem_proc"), (28, 29, "sem_data"), (34, 37, "sem_proc")]);
    }

    #[test]
    fn edits_count_utf16_units() {
        let v = json!({ "changes": { "u": [{
            "range": { "start": { "line": 1, "character": 3 }, "end": { "line": 1, "character": 4 } }, "newText": "x"
        }]}});
        assert_eq!(parse_edits(&v, "u", "a\n😀 b"), [Edit { start: 4, end: 5, text: "x".into() }]);
        assert!(parse_edits(&v, "other", "a").is_empty());
    }
}

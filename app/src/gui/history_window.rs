//! Code History (F4): replays how the active tab was written and marks pasted code.

use crate::gui::gtk_ffi::*;
use crate::gui::win95_theme::Win95Window;
use crate::gui::{with_app, with_app_mut};
use retroproc_editor::{EditKind, EditorTab, Origin, Recording, Replay, TabManager};
use std::rc::Rc;
use std::time::Instant;

const SPEEDS: [(&str, f64); 5] = [("1x", 1.0), ("2x", 2.0), ("4x", 4.0), ("8x", 8.0), ("16x", 16.0)];
const SLIDER_MAX: f64 = 1000.0;
/// Typing with shorter pauses than this is shown as one timeline row.
const TYPING_PAUSE_MS: u64 = 3_000;

pub struct HistoryWindow {
    pub win: Win95Window,
    code_tv: *mut GtkWidget,
    timeline_tv: *mut GtkWidget,
    play_btn: *mut GtkWidget,
    live_cb: *mut GtkWidget,
    speed_combo: *mut GtkWidget,
    slider: *mut GtkWidget,
    time_lbl: *mut GtkWidget,
    summary_lbl: *mut GtkWidget,
    tab_id: usize,
    live: bool,
    playing: bool,
    last_tick: Instant,
    play_ms: f64,
    /// State shown in the code pane.
    shown: Replay,
    /// State after the last event: final statistics and the timeline.
    full: Replay,
    timeline: String,
    rows: Vec<Row>,
    /// A history opened from a JSON file, shown instead of a tab until Live is turned back on.
    loaded: Option<(String, Rc<Recording>)>,
}

/// Consecutive events `start..end` shown as one timeline line.
#[derive(Debug, PartialEq, Eq)]
struct Row {
    start: usize,
    end: usize,
    kind: EditKind,
}

fn build_rows(rec: &Recording, kinds: &[EditKind]) -> Vec<Row> {
    use EditKind::{Deleted, LikelyPasted, Typed};
    let mut rows: Vec<Row> = Vec::new();
    for (i, &kind) in kinds.iter().enumerate() {
        if let Some(last) = rows.last_mut() {
            let close = rec.events[i].t_ms.saturating_sub(rec.events[i - 1].t_ms) < TYPING_PAUSE_MS;
            let joins = matches!(
                (last.kind, kind),
                (Typed | Deleted, Typed | Deleted) | (LikelyPasted, LikelyPasted)
            );
            if close && joins {
                last.end = i + 1;
                if kind == Typed {
                    last.kind = Typed;
                }
                continue;
            }
        }
        rows.push(Row { start: i, end: i + 1, kind });
    }
    rows
}

fn kind_label(kind: EditKind) -> &'static str {
    match kind {
        EditKind::Typed => "Typed",
        EditKind::Deleted => "Deleted",
        EditKind::Pasted => "PASTED",
        EditKind::OwnPaste => "Moved/copied",
        EditKind::LikelyPasted => "LIKELY PASTED",
        EditKind::Completion => "Completion",
        EditKind::Command => "Edit command",
        EditKind::Undo => "Undo",
        EditKind::Redo => "Redo",
    }
}

fn kind_tag(kind: EditKind) -> Option<&'static str> {
    match kind {
        EditKind::Pasted => Some("pasted"),
        EditKind::LikelyPasted => Some("likely"),
        _ => None,
    }
}

fn origin_tag(origin: Origin) -> Option<&'static str> {
    match origin {
        Origin::Typed => None,
        Origin::Pasted => Some("pasted"),
        Origin::LikelyPasted => Some("likely"),
        Origin::Tool => Some("tool"),
        Origin::Initial => Some("initial"),
    }
}

fn clock(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

fn row_text(rec: &Recording, row: &Row) -> String {
    let events = &rec.events[row.start..row.end];
    let added: usize = events.iter().map(|e| e.inserted.chars().count()).sum();
    let removed: usize = events.iter().map(|e| e.removed.chars().count()).sum();
    // The longest Turkish label is 16 characters, the longest English one 13.
    let width = if crate::i18n::is_tr() { 16 } else { 13 };
    let mut out = format!("{:>7}  {:<width$} +{} -{}", clock(events[0].t_ms), crate::i18n::t(kind_label(row.kind)), added, removed);
    if kind_tag(row.kind).is_some() {
        let text: String = events.iter().map(|e| e.inserted.as_str()).collect();
        let first = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
        let lines = crate::i18n::tf("[{} ln]", &[&text.lines().count().to_string()]);
        out.push_str(&format!("  {lines}  {}", first.chars().take(28).collect::<String>()));
    }
    out
}

unsafe fn apply_tag(buf: *mut GtkTextBuffer, tag: &str, start: usize, end: usize) {
    let mut s = GtkTextIter::default();
    let mut e = GtkTextIter::default();
    gtk_text_buffer_get_iter_at_offset(buf, &mut s, start as libc::c_int);
    gtk_text_buffer_get_iter_at_offset(buf, &mut e, end as libc::c_int);
    gtk_text_buffer_apply_tag_by_name(buf, cstr(tag).as_ptr(), &s, &e);
}

/// A read-only monospace pane whose buffer knows the origin colours.
unsafe fn new_pane() -> (*mut GtkWidget, *mut GtkWidget) {
    let sw = gtk_scrolled_window_new(std::ptr::null_mut(), std::ptr::null_mut());
    gtk_scrolled_window_set_policy(sw, GTK_POLICY_AUTOMATIC, GTK_POLICY_AUTOMATIC);
    add_class(sw, "win95-sunken");
    let tv = gtk_text_view_new();
    gtk_text_view_set_monospace(tv, GTRUE);
    gtk_text_view_set_editable(tv, GFALSE);
    gtk_text_view_set_cursor_visible(tv, GFALSE);
    gtk_text_view_set_left_margin(tv, 4);
    for (name, color) in [
        ("pasted", "#FFB98A"),
        ("likely", "#FFF08A"),
        ("initial", "#DCDCDC"),
        ("tool", "#CFE4FF"),
    ] {
        gtk_text_buffer_create_tag(
            gtk_text_view_get_buffer(tv),
            cstr(name).as_ptr(),
            cstr("background").as_ptr(),
            cstr(color).as_ptr(),
            std::ptr::null::<libc::c_char>(),
        );
    }
    gtk_container_add(sw, tv);
    (sw, tv)
}

unsafe fn connect(w: *mut GtkWidget, signal: &str, f: unsafe extern "C" fn(*mut GtkWidget, gpointer)) {
    connect_signal(
        w,
        signal,
        std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(f),
        std::ptr::null_mut(),
    );
}

impl HistoryWindow {
    pub unsafe fn new(on_state_change: fn()) -> Self {
        let win = Win95Window::new("code_history", "Code History", 900, 520, false, Some(on_state_change));

        let bar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        add_class(bar, "win95-toolbar");
        let play_btn = new_button("▶ Play");
        gtk_widget_set_size_request(play_btn, 70, -1);
        let speed_combo = gtk_combo_box_text_new();
        for (label, _) in SPEEDS {
            gtk_combo_box_text_append_text(speed_combo, cstr(label).as_ptr());
        }
        gtk_combo_box_set_active(speed_combo, 2);
        let slider = gtk_scale_new_with_range(GTK_ORIENTATION_HORIZONTAL, 0.0, SLIDER_MAX, 1.0);
        gtk_scale_set_draw_value(slider, GFALSE);
        gtk_widget_set_tooltip_text(slider, cstr("Pauses are shortened to 2 seconds").as_ptr());
        let time_lbl = new_label("00:00 / 00:00");
        let live_cb = gtk_check_button_new_with_label(cstr("Live").as_ptr());
        gtk_widget_set_tooltip_text(live_cb, cstr("Follow the code as it is being written").as_ptr());
        let export_btn = new_button("Export JSON...");
        let open_btn = new_button("Open JSON...");
        for w in [play_btn, speed_combo] {
            gtk_box_pack_start(bar, w, GFALSE, GFALSE, 1);
        }
        gtk_box_pack_start(bar, slider, GTRUE, GTRUE, 2);
        for w in [time_lbl, live_cb, open_btn, export_btn] {
            gtk_box_pack_start(bar, w, GFALSE, GFALSE, 2);
        }
        gtk_box_pack_start(win.content_box, bar, GFALSE, GFALSE, 0);

        let panes = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 3);
        let (code_sw, code_tv) = new_pane();
        let (timeline_sw, timeline_tv) = new_pane();
        gtk_widget_set_size_request(timeline_sw, 400, -1);
        gtk_widget_set_tooltip_text(timeline_tv, cstr("Click a row to jump there").as_ptr());
        gtk_box_pack_start(panes, code_sw, GTRUE, GTRUE, 0);
        gtk_box_pack_start(panes, timeline_sw, GFALSE, GFALSE, 0);
        gtk_box_pack_start(win.content_box, panes, GTRUE, GTRUE, 0);

        let legend = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        for (text, class) in [
            ("Pasted", "hist-pasted"),
            ("Likely pasted", "hist-likely"),
            ("Editor command", "hist-tool"),
            ("There at the start", "hist-initial"),
        ] {
            let l = new_label(text);
            add_class(l, class);
            gtk_box_pack_start(legend, l, GFALSE, GFALSE, 0);
        }
        gtk_box_pack_start(legend, new_label("No colour: typed"), GFALSE, GFALSE, 4);
        gtk_box_pack_start(win.content_box, legend, GFALSE, GFALSE, 2);

        let summary_lbl = new_label("");
        add_class(summary_lbl, "win95-status");
        gtk_label_set_xalign(summary_lbl, 0.0);
        gtk_box_pack_start(win.content_box, summary_lbl, GFALSE, GFALSE, 1);

        connect(play_btn, "clicked", on_play);
        connect(live_cb, "toggled", on_live_toggled);
        connect(slider, "value-changed", on_slider);
        connect(export_btn, "clicked", on_export);
        connect(open_btn, "clicked", on_open_json);
        connect_signal(
            gtk_text_view_get_buffer(timeline_tv),
            "mark-set",
            std::mem::transmute::<
                unsafe extern "C" fn(*mut GtkTextBuffer, *const GtkTextIter, *mut libc::c_void, gpointer),
                GCallback,
            >(on_timeline_mark_set),
            std::ptr::null_mut(),
        );

        Self {
            win,
            code_tv,
            timeline_tv,
            play_btn,
            live_cb,
            speed_combo,
            slider,
            time_lbl,
            summary_lbl,
            tab_id: 0,
            live: true,
            playing: false,
            last_tick: Instant::now(),
            play_ms: 0.0,
            shown: Replay::default(),
            full: Replay::default(),
            timeline: String::new(),
            rows: Vec::new(),
            loaded: None,
        }
    }

    /// Opens on the active tab, following it live.
    pub unsafe fn open(&mut self, tabs: &TabManager) {
        self.live = true;
        self.playing = false;
        self.win.present();
        self.refresh(tabs);
    }

    fn tab<'a>(&self, tabs: &'a TabManager) -> &'a EditorTab {
        tabs.tabs.iter().find(|t| t.id == self.tab_id).unwrap_or_else(|| tabs.active())
    }

    /// Title and recording on screen: the opened file, or the tab.
    fn source<'a>(&'a self, tabs: &'a TabManager) -> (&'a str, &'a Recording) {
        match &self.loaded {
            Some((title, rec)) => (title, rec),
            None => {
                let tab = self.tab(tabs);
                (&tab.title, &tab.recording)
            }
        }
    }

    /// Redraws everything. Does nothing while the window is closed.
    pub unsafe fn refresh(&mut self, tabs: &TabManager) {
        if !self.win.is_visible() {
            return;
        }
        if self.live {
            self.loaded = None;
        }
        let loaded = self.loaded.clone();
        let (title, rec) = match &loaded {
            Some((title, rec)) => (format!("{title} (opened from file)"), &**rec),
            None => {
                // Live view follows the active tab; a replay stays on its tab until that tab is closed.
                let tab = if self.live { tabs.active() } else { self.tab(tabs) };
                if tab.id != self.tab_id {
                    self.tab_id = tab.id;
                    self.playing = false;
                }
                (tab.title.clone(), &tab.recording)
            }
        };
        let times = rec.playback_times();
        let total = times.last().copied().unwrap_or(0) as f64;
        if self.live || self.play_ms >= total {
            self.play_ms = total;
            self.playing = false;
        }
        let shown_n = times.partition_point(|t| *t as f64 <= self.play_ms);
        self.shown.seek(rec, shown_n);
        self.full.seek(rec, rec.events.len());

        self.draw_code(rec, shown_n);
        self.draw_timeline(rec);

        gtk_range_set_value(self.slider, if total > 0.0 { self.play_ms / total * SLIDER_MAX } else { 0.0 });
        set_label_text(
            self.time_lbl,
            &format!("{} / {}", clock(self.play_ms as u64), clock(total as u64)),
        );
        gtk_toggle_button_set_active(self.live_cb, if self.live { GTRUE } else { GFALSE });
        let label = if self.playing { "❚❚ Pause" } else { "▶ Play" };
        gtk_button_set_label(self.play_btn, cstr(label).as_ptr());

        let counts = Recording::origin_counts(&self.full);
        let all = counts.iter().map(|(_, n)| n).sum::<usize>().max(1);
        let [typed, pasted, likely, tool, initial] = counts.map(|(_, n)| n * 100 / all);
        set_label_text(
            self.summary_lbl,
            &format!(
                "{}  |  Current code: typed {}%, pasted {}%, likely pasted {}%, editor command {}%, there at the start {}%",
                title, typed, pasted, likely, tool, initial
            ),
        );
    }

    unsafe fn draw_code(&self, rec: &Recording, shown_n: usize) {
        apply_text_view_diff(self.code_tv, &self.shown.text());
        let buf = gtk_text_view_get_buffer(self.code_tv);
        let mut s = GtkTextIter::default();
        let mut e = GtkTextIter::default();
        gtk_text_buffer_get_start_iter(buf, &mut s);
        gtk_text_buffer_get_end_iter(buf, &mut e);
        gtk_text_buffer_remove_all_tags(buf, &s, &e);
        let mut start = 0;
        for run in self.shown.origins.chunk_by(|a, b| a == b) {
            if let Some(tag) = origin_tag(run[0]) {
                apply_tag(buf, tag, start, start + run.len());
            }
            start += run.len();
        }
        if let Some(ev) = shown_n.checked_sub(1).map(|i| &rec.events[i]) {
            let caret = ev.pos + ev.inserted.chars().count();
            gtk_text_buffer_get_iter_at_offset(buf, &mut s, caret as libc::c_int);
            gtk_text_buffer_select_range(buf, &s, &s);
            let mark = gtk_text_buffer_get_insert(buf);
            gtk_text_view_scroll_to_mark(self.code_tv, mark, 0.08, GFALSE, 0.0, 0.0);
        }
    }

    unsafe fn draw_timeline(&mut self, rec: &Recording) {
        self.rows = build_rows(rec, &self.full.kinds);
        let mut text = if rec.initial.is_empty() {
            format!("{:>7}  {}", clock(0), crate::i18n::t("Empty file"))
        } else {
            format!("{:>7}  {}", clock(0), crate::i18n::tf("Opened with {} lines", &[&rec.initial.lines().count().to_string()]))
        };
        for row in &self.rows {
            text.push('\n');
            text.push_str(&row_text(rec, row));
        }
        if text == self.timeline {
            return;
        }
        apply_text_view_diff(self.timeline_tv, &text);
        let buf = gtk_text_view_get_buffer(self.timeline_tv);
        let mut s = GtkTextIter::default();
        let mut e = GtkTextIter::default();
        gtk_text_buffer_get_start_iter(buf, &mut s);
        gtk_text_buffer_get_end_iter(buf, &mut e);
        gtk_text_buffer_remove_all_tags(buf, &s, &e);
        let mut at = 0;
        for (i, line) in text.split('\n').enumerate() {
            let len = line.chars().count();
            if let Some(tag) = i.checked_sub(1).and_then(|r| kind_tag(self.rows[r].kind)) {
                apply_tag(buf, tag, at, at + len);
            }
            at += len + 1;
        }
        if self.live {
            gtk_text_buffer_get_iter_at_line(buf, &mut s, self.rows.len() as libc::c_int);
            gtk_text_buffer_select_range(buf, &s, &s);
            let mark = gtk_text_buffer_get_insert(buf);
            gtk_text_view_scroll_to_mark(self.timeline_tv, mark, 0.0, GFALSE, 0.0, 0.0);
        }
        self.timeline = text;
    }
}

unsafe extern "C" fn on_play(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let h = &mut app.history_win;
        if h.playing {
            h.playing = false;
        } else {
            let times = h.source(&app.main_win.tabs).1.playback_times();
            let Some(&total) = times.last() else {
                return;
            };
            if h.live || h.play_ms >= total as f64 {
                h.play_ms = 0.0;
            }
            h.live = false;
            h.playing = true;
            h.last_tick = Instant::now();
            g_timeout_add(33, on_play_tick, std::ptr::null_mut());
        }
        h.refresh(&app.main_win.tabs);
    });
}

unsafe extern "C" fn on_play_tick(_data: gpointer) -> gboolean {
    let mut keep = false;
    with_app_mut(|app| {
        let h = &mut app.history_win;
        if !h.win.is_visible() {
            h.playing = false;
        }
        if h.playing {
            let speed = SPEEDS[gtk_combo_box_get_active(h.speed_combo).max(0) as usize].1;
            h.play_ms += h.last_tick.elapsed().as_secs_f64() * 1000.0 * speed;
            h.last_tick = Instant::now();
            h.refresh(&app.main_win.tabs);
        }
        keep = h.playing;
    });
    if keep { GTRUE } else { GFALSE }
}

// `refresh` sets the slider, the checkbox and the timeline itself. Those signals arrive while the
// app is borrowed, so `with_app_mut` drops them and only the user's own input gets through.

unsafe extern "C" fn on_live_toggled(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let h = &mut app.history_win;
        h.live = gtk_toggle_button_get_active(h.live_cb) != 0;
        h.refresh(&app.main_win.tabs);
    });
}

unsafe extern "C" fn on_slider(_w: *mut GtkWidget, _data: gpointer) {
    with_app_mut(|app| {
        let h = &mut app.history_win;
        let times = h.source(&app.main_win.tabs).1.playback_times();
        let total = times.last().copied().unwrap_or(0) as f64;
        h.live = false;
        h.play_ms = gtk_range_get_value(h.slider) / SLIDER_MAX * total;
        h.refresh(&app.main_win.tabs);
    });
}

unsafe extern "C" fn on_timeline_mark_set(
    buf: *mut GtkTextBuffer,
    iter: *const GtkTextIter,
    mark: *mut libc::c_void,
    _data: gpointer,
) {
    if mark != gtk_text_buffer_get_insert(buf) {
        return;
    }
    let line = gtk_text_iter_get_line(iter).max(0) as usize;
    with_app_mut(|app| {
        let h = &mut app.history_win;
        let times = h.source(&app.main_win.tabs).1.playback_times();
        // Line 0 is the opening text, before any event.
        let target = line.checked_sub(1).and_then(|r| h.rows.get(r)).map(|r| times[r.start] as f64);
        h.live = false;
        h.play_ms = target.unwrap_or(-1.0);
        h.refresh(&app.main_win.tabs);
    });
}

unsafe extern "C" fn on_export(_w: *mut GtkWidget, _data: gpointer) {
    let mut export: Option<(*mut GtkWidget, String, String)> = None;
    with_app(|app| {
        let h = &app.history_win;
        let (title, rec) = h.source(&app.main_win.tabs);
        export = Some((h.win.window, title.to_string(), rec.to_json(title)));
    });
    let Some((parent, title, json)) = export else {
        return;
    };
    let dlg = gtk_file_chooser_dialog_new(
        cstr_t("Export Code History").as_ptr(),
        parent,
        GTK_FILE_CHOOSER_ACTION_SAVE,
        cstr_t("Cancel").as_ptr(),
        GTK_RESPONSE_CANCEL,
        cstr_t("Export").as_ptr(),
        GTK_RESPONSE_ACCEPT,
        std::ptr::null::<libc::c_char>(),
    );
    let stem = title.trim_end_matches(".asm");
    gtk_file_chooser_set_current_name(dlg, cstr(&format!("{stem}.history.json")).as_ptr());
    gtk_file_chooser_set_do_overwrite_confirmation(dlg, GTRUE);
    let mut chosen: Option<String> = None;
    if gtk_dialog_run(dlg) == GTK_RESPONSE_ACCEPT {
        let p = gtk_file_chooser_get_filename(dlg);
        if !p.is_null() {
            chosen = Some(std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned());
            g_free(p as gpointer);
        }
    }
    gtk_widget_destroy(dlg);
    if let Some(path) = chosen {
        match std::fs::write(&path, json) {
            Ok(()) => with_app(|app| {
                set_label_text(app.history_win.summary_lbl, &format!("Exported: {path}"));
            }),
            Err(e) => show_error_dialog(parent, "Export Error", &e.to_string()),
        }
    }
}

unsafe extern "C" fn on_open_json(_w: *mut GtkWidget, _data: gpointer) {
    let mut parent = std::ptr::null_mut();
    with_app(|app| parent = app.history_win.win.window);
    let dlg = gtk_file_chooser_dialog_new(
        cstr_t("Open Code History").as_ptr(),
        parent,
        GTK_FILE_CHOOSER_ACTION_OPEN,
        cstr_t("Cancel").as_ptr(),
        GTK_RESPONSE_CANCEL,
        cstr_t("Open").as_ptr(),
        GTK_RESPONSE_ACCEPT,
        std::ptr::null::<libc::c_char>(),
    );
    let mut chosen: Option<String> = None;
    if gtk_dialog_run(dlg) == GTK_RESPONSE_ACCEPT {
        let p = gtk_file_chooser_get_filename(dlg);
        if !p.is_null() {
            chosen = Some(std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned());
            g_free(p as gpointer);
        }
    }
    gtk_widget_destroy(dlg);
    let Some(path) = chosen else {
        return;
    };
    let loaded = retroproc_editor::session::read_capped(std::path::Path::new(&path))
        .and_then(|json| Recording::from_json(&json));
    match loaded {
        Ok((title, rec)) => with_app_mut(|app| {
            let h = &mut app.history_win;
            let title = if title.is_empty() { path.clone() } else { title };
            h.loaded = Some((title, Rc::new(rec)));
            h.live = false;
            h.playing = false;
            h.play_ms = 0.0;
            h.refresh(&app.main_win.tabs);
        }),
        Err(e) => show_error_dialog(parent, "Open Code History", &format!("{path}: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use retroproc_editor::EditSource;

    #[test]
    fn timeline_groups_typing_and_isolates_pastes() {
        let mut rec = Recording::new("");
        let steps = [
            (0, "", "r", EditSource::User),
            (100, "r", "rt", EditSource::User),
            (200, "rt", "r", EditSource::User),
            (300, "r", "re", EditSource::User),
            (400, "re", "re\nhlt\n", EditSource::Paste),
            (9_000, "re\nhlt\n", "re\nhlt\nx", EditSource::User),
        ];
        for (t, before, after, source) in steps {
            rec.record_at(t, before, after, Some(after.len()), source);
        }
        let mut full = Replay::default();
        full.seek(&rec, rec.events.len());
        let rows = build_rows(&rec, &full.kinds);
        let got: Vec<_> = rows.iter().map(|r| (r.start, r.end, r.kind)).collect();
        assert_eq!(got, [(0, 4, EditKind::Typed), (4, 5, EditKind::Pasted), (5, 6, EditKind::Typed)]);
        assert_eq!(row_text(&rec, &rows[0]), "  00:00  Typed         +3 -1");
        assert!(row_text(&rec, &rows[1]).ends_with("hlt"));
        assert_eq!(clock(3_725_000), "1:02:05");
    }
}

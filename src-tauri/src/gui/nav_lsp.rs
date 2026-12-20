//! The editor's side of the language server: document sync, requests without waiting, restart.
//!
//! Nothing here blocks. A request is remembered in `State::pending`; the client's reader thread
//! wakes the main loop, which hands the answer to `nav_actions::answered`. Without a server, on an
//! error or when it takes too long, the same function runs with `None` and uses local means.

use crate::gui::gtk_ffi::*;
use crate::gui::nav_gtk::line_at;
use crate::gui::{with_app_mut, NativeGuiApp};
use emu8086_editor::lsp_client::{char_to_utf16, path_to_uri, LspCall, LspClient};
use serde_json::{json, Value};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

/// A server that keeps dying is started again this many times in `DEATH_WINDOW`.
const MAX_RESTARTS: usize = 3;
const DEATH_WINDOW: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, PartialEq)]
pub enum Want {
    Completion { manual: bool },
    Hover { line: usize, start: usize },
    Semantic,
    Definition { word: String },
    References { word: String },
    Rename { word: String, new: String },
    CodeAction,
}

impl Want {
    /// How long to wait before local means take over.
    fn patience_ms(&self) -> u32 {
        match self {
            Want::Completion { .. } => 250,
            Want::Semantic | Want::Hover { .. } => 3000,
            _ => 600,
        }
    }
}

struct Pending {
    id: usize,
    want: Want,
    call: LspCall,
    uri: String,
    version: i32,
}

#[derive(Default)]
pub struct State {
    pending: Vec<Pending>,
    last_id: usize,
    deaths: Vec<Instant>,
    starting: Option<Receiver<Result<LspClient, String>>>,
}

pub fn doc_uri(app: &NativeGuiApp) -> String {
    let tab = app.main_win.tabs.active();
    path_to_uri(tab.path.as_deref().unwrap_or(&tab.title))
}

/// Sends the active tab's text to the server if it changed.
pub fn sync(app: &mut NativeGuiApp) {
    let uri = doc_uri(app);
    let text = app.main_win.tabs.active().text();
    if let Some(client) = &mut app.main_win.lsp_client {
        if let Ok(version) = client.sync(&uri, &text) {
            app.main_win.lsp_doc_version = version;
        }
    }
}

/// Closes documents whose tab is gone.
pub fn close_unused(app: &mut NativeGuiApp) {
    let open: Vec<String> =
        app.main_win.tabs.tabs.iter().map(|t| path_to_uri(t.path.as_deref().unwrap_or(&t.title))).collect();
    if let Some(client) = &mut app.main_win.lsp_client {
        client.close_others(|uri| open.iter().any(|o| o == uri));
    }
}

/// `textDocument` and `position` of a character offset in the active tab.
pub fn position(app: &NativeGuiApp, text: &str, offset: usize) -> Value {
    let (line, l, col) = line_at(text, offset);
    json!({
        "textDocument": { "uri": doc_uri(app) },
        "position": { "line": line, "character": char_to_utf16(l, col) }
    })
}

/// Starts a request about the active tab; an older one of the same kind is cancelled.
/// False when there is no server to ask.
pub unsafe fn ask(app: &mut NativeGuiApp, want: Want, method: &str, params: Value) -> bool {
    sync(app);
    cancel(app, |w| std::mem::discriminant(w) == std::mem::discriminant(&want));
    let uri = doc_uri(app);
    let version = app.main_win.lsp_doc_version;
    let Some(client) = &mut app.main_win.lsp_client else {
        return false;
    };
    let Ok(call) = client.start(method, params) else {
        return false;
    };
    let st = &mut app.nav_ext.lsp;
    st.last_id += 1;
    g_timeout_add(want.patience_ms(), on_too_long, st.last_id as gpointer);
    st.pending.push(Pending { id: st.last_id, want, call, uri, version });
    true
}

pub fn cancel(app: &mut NativeGuiApp, which: impl Fn(&Want) -> bool) {
    let (gone, keep): (Vec<_>, Vec<_>) = app.nav_ext.lsp.pending.drain(..).partition(|p| which(&p.want));
    app.nav_ext.lsp.pending = keep;
    if let Some(client) = &mut app.main_win.lsp_client {
        for p in gone {
            client.cancel(p.call);
        }
    }
}

pub fn waiting(app: &NativeGuiApp, want: &Want) -> bool {
    app.nav_ext.lsp.pending.iter().any(|p| p.want == *want)
}

unsafe extern "C" fn on_too_long(id: gpointer) -> gboolean {
    let mut late = None;
    with_app_mut(|app| {
        let st = &mut app.nav_ext.lsp;
        if let Some(i) = st.pending.iter().position(|p| p.id == id as usize) {
            let p = st.pending.remove(i);
            let current = p.uri == doc_uri(app) && p.version == app.main_win.lsp_doc_version;
            if let Some(client) = &mut app.main_win.lsp_client {
                client.cancel(p.call);
            }
            late = current.then_some(p.want);
        }
    });
    if let Some(want) = late {
        crate::gui::nav_actions::answered(want, None);
    }
    GFALSE
}

static WAKE_QUEUED: AtomicBool = AtomicBool::new(false);

/// Called on the client's reader thread; `g_idle_add` may be used from any thread.
fn wake() {
    if !WAKE_QUEUED.swap(true, Ordering::SeqCst) {
        unsafe { g_idle_add(on_wake, std::ptr::null_mut()) };
    }
}

pub fn attach(client: &LspClient) {
    client.set_waker(wake);
    // Messages that came before the waker was set
    wake();
}

unsafe extern "C" fn on_wake(_data: gpointer) -> gboolean {
    WAKE_QUEUED.store(false, Ordering::SeqCst);
    let mut ran = false;
    let mut done = Vec::new();
    let mut died = false;
    with_app_mut(|app| {
        ran = true;
        died = app.main_win.lsp_client.as_ref().is_some_and(|c| !c.is_alive());
        let uri = doc_uri(app);
        let version = app.main_win.lsp_doc_version;
        app.nav_ext.lsp.pending.retain(|p| {
            let Some(res) = p.call.poll() else { return true };
            // An answer about older text is dropped.
            if p.uri == uri && p.version == version {
                done.push((p.want.clone(), res.ok()));
            }
            false
        });
        if died {
            app.main_win.lsp_client = None;
            server_died(app);
            app.main_win.update_editor_status();
        }
        crate::gui::nav_actions::collect_problems(app, false);
        crate::gui::nav_panels::refresh(app);
    });
    if !ran {
        // A dialog is open while the app is borrowed; look again later.
        g_timeout_add(200, on_wake_again, std::ptr::null_mut());
        return GFALSE;
    }
    for (want, res) in done {
        crate::gui::nav_actions::answered(want, res);
    }
    GFALSE
}

unsafe extern "C" fn on_wake_again(_data: gpointer) -> gboolean {
    wake();
    GFALSE
}

unsafe fn server_died(app: &mut NativeGuiApp) {
    let st = &mut app.nav_ext.lsp;
    st.deaths.retain(|t| t.elapsed() < DEATH_WINDOW);
    st.deaths.push(Instant::now());
    let n = st.deaths.len();
    if n <= MAX_RESTARTS {
        set_label_text(app.main_win.status_lbl, "The language server stopped; starting it again...");
        g_timeout_add(1000 << n, on_restart, std::ptr::null_mut());
    } else {
        set_output_text(
            app.main_win.output_tv,
            "The language server keeps stopping. Editing goes on without it; \"Restart Language Server\" in the command palette tries again.",
        );
    }
}

unsafe extern "C" fn on_restart(_data: gpointer) -> gboolean {
    with_app_mut(|app| start(app));
    GFALSE
}

/// Starts a server in the background unless one runs or is starting.
unsafe fn start(app: &mut NativeGuiApp) {
    if app.main_win.lsp_client.is_some() || app.nav_ext.lsp.starting.is_some() {
        return;
    }
    let (tx, rx) = mpsc::channel();
    app.nav_ext.lsp.starting = Some(rx);
    let locale = crate::i18n::code(crate::i18n::lang());
    std::thread::spawn(move || {
        let _ = tx.send(LspClient::spawn_auto_with_locale(Some(locale)));
        unsafe { g_idle_add(on_started, std::ptr::null_mut()) };
    });
}

unsafe extern "C" fn on_started(_data: gpointer) -> gboolean {
    let mut ran = false;
    with_app_mut(|app| {
        ran = true;
        match app.nav_ext.lsp.starting.take().and_then(|rx| rx.try_recv().ok()) {
            Some(Ok(client)) => {
                attach(&client);
                app.main_win.lsp_client = Some(client);
                sync(app);
                crate::gui::nav_actions::request_colours(app);
            }
            Some(Err(e)) => {
                eprintln!("language server: {e}");
                server_died(app);
            }
            None => {}
        }
        app.main_win.update_editor_status();
    });
    if !ran {
        g_timeout_add(200, on_started, std::ptr::null_mut());
    }
    GFALSE
}

/// The palette command: forgets earlier failures and starts a new server.
pub unsafe fn restart(app: &mut NativeGuiApp) {
    cancel(app, |_| true);
    app.nav_ext.lsp.deaths.clear();
    app.main_win.lsp_client = None;
    start(app);
}

thread_local! {
    static CHECK_TIMER: Cell<u32> = const { Cell::new(0) };
}

/// Runs the live check once typing pauses.
pub unsafe fn check_later() {
    cancel_check();
    CHECK_TIMER.with(|t| t.set(g_timeout_add(300, on_check, std::ptr::null_mut())));
}

pub unsafe fn cancel_check() {
    let id = CHECK_TIMER.with(|t| t.replace(0));
    if id != 0 {
        g_source_remove(id);
    }
}

unsafe extern "C" fn on_check(_data: gpointer) -> gboolean {
    let mut ran = false;
    with_app_mut(|app| {
        ran = true;
        CHECK_TIMER.with(|t| t.set(0));
        crate::gui::frm_main::run_live_editor_check_app(app);
    });
    if ran { GFALSE } else { GTRUE }
}

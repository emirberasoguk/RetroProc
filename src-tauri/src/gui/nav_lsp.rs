//! The editor's side of the language server: document sync, requests without waiting, restart.

use crate::gui::NativeGuiApp;
use emu8086_editor::lsp_client::path_to_uri;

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

//! Hook points between the main window and the feature modules (`edit_ext`, `nav_ext`,
//! `debug_ext`, `asm_ext`). Shared code calls the functions here; each module brings its own
//! commands, settings, windows and state, so features stay out of `frm_main.rs`.

use crate::gui::gtk_ffi::*;
use crate::gui::win95_theme::Win95Window;
use crate::gui::{asm_ext, customize, debug_ext, edit_ext, nav_ext, tutorial, welcome, with_app, with_app_mut, NativeGuiApp};
use crate::types::AssemblerResult;
use retroproc_editor::session::{read_capped, write_atomic};
use retroproc_editor::{CommandMeta, CommandRegistry, KeyStroke, KeyTrie};
use serde_json::Value;
use std::cell::{Cell, RefCell};

/// A command of a feature module. It is listed in the palette, in `menu` and in the keymap.
pub struct Cmd {
    pub id: &'static str,
    /// English title; the Turkish one comes from the module's i18n table.
    pub title: &'static str,
    /// Default shortcut such as `"ctrl+shift+f"`; empty for none.
    pub keys: &'static str,
    /// Title of the menu ("Edit") or of a submenu in it ("Edit/Lines"); empty to leave it out of the menus.
    pub menu: &'static str,
}

/// An on/off setting of a feature module, shown in the Options window.
pub struct Toggle {
    pub key: &'static str,
    pub label: &'static str,
    pub default: bool,
}

pub fn commands() -> impl Iterator<Item = &'static Cmd> {
    edit_ext::COMMANDS
        .iter()
        .chain(nav_ext::COMMANDS)
        .chain(debug_ext::COMMANDS)
        .chain(asm_ext::COMMANDS)
        .chain(welcome::COMMANDS)
        .chain(customize::COMMANDS)
}

pub fn toggles() -> impl Iterator<Item = &'static Toggle> {
    edit_ext::TOGGLES
        .iter()
        .chain(nav_ext::TOGGLES)
        .chain(debug_ext::TOGGLES)
        .chain(asm_ext::TOGGLES)
}

/// Whether a module's setting is on.
pub fn enabled(app: &NativeGuiApp, key: &str) -> bool {
    let default = toggles().find(|t| t.key == key).is_some_and(|t| t.default);
    app.main_win.settings.toggles.get(key).copied().unwrap_or(default)
}

/// Parses `"ctrl+shift+f"`. The key itself may be `+` (`"ctrl++"`).
pub fn parse_keys(s: &str) -> Option<KeyStroke> {
    let (mut rest, mut ctrl, mut shift, mut alt) = (s, false, false, false);
    loop {
        if let Some(r) = rest.strip_prefix("ctrl+") {
            (rest, ctrl) = (r, true);
        } else if let Some(r) = rest.strip_prefix("shift+") {
            (rest, shift) = (r, true);
        } else if let Some(r) = rest.strip_prefix("alt+") {
            (rest, alt) = (r, true);
        } else {
            break;
        }
    }
    (!rest.is_empty()).then(|| KeyStroke::new(rest, ctrl, shift, alt))
}

/// `"ctrl+shift+f"` -> `"Ctrl+Shift+F"`.
pub fn keys_label(s: &str) -> String {
    let mut up = true;
    s.chars()
        .map(|c| {
            let out = if up { c.to_ascii_uppercase() } else { c };
            up = c == '+';
            out
        })
        .collect()
}

pub fn register(registry: &mut CommandRegistry, keymap: &mut KeyTrie) {
    for c in commands() {
        registry.register(CommandMeta {
            id: c.id,
            title: c.title.into(),
            category: c.menu.split('/').next().unwrap_or_default().into(),
            shortcut_label: keys_label(c.keys),
        });
        if let Some(ks) = parse_keys(c.keys) {
            keymap.bind(&[ks], c.id, retroproc_editor::commands::WhenExpr::Always);
        }
    }
}

/// The menu itself for "Edit"; for "Edit/Lines" its submenu "Lines", made when it is first used.
/// `append_submenus` puts them into the menu, below the single items.
pub unsafe fn submenu(groups: &mut Vec<(&'static str, *mut GtkWidget)>, menu: *mut GtkWidget, path: &'static str) -> *mut GtkWidget {
    let Some((_, name)) = path.split_once('/') else {
        return menu;
    };
    if let Some((_, sub)) = groups.iter().find(|(n, _)| *n == name) {
        return *sub;
    }
    let sub = gtk_menu_new();
    groups.push((name, sub));
    sub
}

pub unsafe fn append_submenus(groups: &[(&'static str, *mut GtkWidget)], menu: *mut GtkWidget) {
    if !groups.is_empty() {
        gtk_menu_shell_append(menu, gtk_separator_menu_item_new());
    }
    for (name, sub) in groups {
        let root = new_menu_item(name);
        gtk_menu_item_set_submenu(root, *sub);
        gtk_menu_shell_append(menu, root);
    }
}

pub unsafe fn append_menu_items(menu: &str, top: *mut GtkWidget, groups: &mut Vec<(&'static str, *mut GtkWidget)>) {
    for c in commands().filter(|c| c.menu.split('/').next() == Some(menu)) {
        let sub = submenu(groups, top, c.menu);
        let title = crate::i18n::t(c.title);
        let label = if c.keys.is_empty() { title.to_string() } else { format!("{title} ({})", keys_label(c.keys)) };
        let it = new_menu_item(&label);
        gtk_menu_shell_append(sub, it);
        connect_signal(
            it,
            "activate",
            std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(on_menu_cmd),
            c as *const Cmd as gpointer,
        );
    }
}

/// Makes a button run a module command.
pub unsafe fn connect_command(button: *mut GtkWidget, id: &str) {
    let c = commands().find(|c| c.id == id).expect("a module command");
    connect_signal(
        button,
        "clicked",
        std::mem::transmute::<unsafe extern "C" fn(*mut GtkWidget, gpointer), GCallback>(on_menu_cmd),
        c as *const Cmd as gpointer,
    );
}

unsafe extern "C" fn on_menu_cmd(_w: *mut GtkWidget, data: gpointer) {
    run((*(data as *const Cmd)).id);
}

/// Runs a module command. The app must not be borrowed, so commands may open dialogs.
pub unsafe fn run(id: &str) -> bool {
    edit_ext::run(id) || nav_ext::run(id) || debug_ext::run(id) || asm_ext::run(id) || welcome::run(id) || customize::run(id)
}

/// Like `run`, for callers that still hold the app: the command runs once they are done.
pub unsafe fn defer(id: &str) -> bool {
    let Some(c) = commands().find(|c| c.id == id) else {
        return false;
    };
    g_idle_add(on_deferred, c as *const Cmd as gpointer);
    true
}

unsafe extern "C" fn on_deferred(data: gpointer) -> gboolean {
    run((*(data as *const Cmd)).id);
    GFALSE
}

/// Called once, after the app exists and before the session is restored.
pub unsafe fn init() {
    with_app_mut(|app| {
        edit_ext::init(app);
        nav_ext::init(app);
        debug_ext::init(app);
        asm_ext::init(app);
        welcome::init(app);
        let _ = gtk_widget_show_all(app.main_win.gutter_box);
        // The line numbers are in that box too and may be turned off.
        edit_ext::apply_view(&app.main_win);
        customize::init(app);
    });
}

pub fn windows(app: &NativeGuiApp) -> Vec<&Win95Window> {
    let mut v = app.edit_ext.windows();
    v.extend(app.nav_ext.windows());
    v.extend(app.debug_ext.windows());
    v.extend(app.asm_ext.windows());
    v.extend(welcome::windows(app));
    v.extend(customize::windows(app));
    v
}

/// A key press in the editor, before the keymap. The app is not borrowed. True = handled.
pub unsafe fn key_press(ev: *mut GdkEventKey) -> bool {
    nav_ext::key_press(ev) || edit_ext::key_press(ev) || asm_ext::key_press(ev)
}

/// The user or a command changed the text of the active tab.
pub unsafe fn text_changed(app: &mut NativeGuiApp) {
    edit_ext::text_changed(app);
    nav_ext::text_changed(app);
    debug_ext::text_changed(app);
    asm_ext::text_changed(app);
}

/// The live check ran: all text tags were removed and the syntax colours put back, so modules
/// apply their own tags again here.
pub unsafe fn after_check(app: &mut NativeGuiApp, src: &str, asm: &AssemblerResult) {
    edit_ext::after_check(app, src, asm);
    nav_ext::after_check(app, src, asm);
    debug_ext::after_check(app, src, asm);
    asm_ext::after_check(app, src, asm);
    tutorial::after_check(app, asm);
}

pub unsafe fn cursor_moved(app: &mut NativeGuiApp) {
    edit_ext::cursor_moved(app);
    nav_ext::cursor_moved(app);
    asm_ext::cursor_moved(app);
}

/// Another tab, or other text, is now in the editor.
pub unsafe fn tab_shown(app: &mut NativeGuiApp) {
    edit_ext::tab_shown(app);
    nav_ext::tab_shown(app);
    debug_ext::tab_shown(app);
    asm_ext::tab_shown(app);
    welcome::tab_shown(app);
    crate::gui::disk_watch::queue_check();
}

/// The CPU state may have changed (step, run tick, compile, reset).
pub unsafe fn cpu_refreshed(app: &mut NativeGuiApp) {
    debug_ext::cpu_refreshed(app);
    asm_ext::cpu_refreshed(app);
    tutorial::check(app);
}

/// Extra parts of the editor status bar.
pub unsafe fn status_parts(mw: &crate::gui::frm_main::MainWindow) -> String {
    edit_ext::status_parts(mw)
}

// ---- Layout file: breakpoints, folds, bookmarks and panels, kept across restarts and crashes ----

thread_local! {
    static LAYOUT_READY: Cell<bool> = const { Cell::new(false) };
    static LAST_LAYOUT: RefCell<String> = const { RefCell::new(String::new()) };
}

fn layout_path() -> std::path::PathBuf {
    crate::platform::config_dir().join("layout.json")
}

pub unsafe fn load_layout() {
    let v: Value = read_capped(&layout_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    with_app_mut(|app| {
        edit_ext::load(app, &v["edit"]);
        nav_ext::load(app, &v["nav"]);
        debug_ext::load(app, &v["debug"]);
        asm_ext::load(app, &v["asm"]);
    });
    LAYOUT_READY.with(|r| r.set(true));
}

/// Runs on quit and with the crash recovery timer; writes only when something changed.
pub unsafe fn save_layout() {
    if !LAYOUT_READY.with(|r| r.get()) {
        return;
    }
    with_app(|app| {
        let text = serde_json::json!({
            "edit": edit_ext::save(app),
            "nav": nav_ext::save(app),
            "debug": debug_ext::save(app),
            "asm": asm_ext::save(app),
        })
        .to_string();
        LAST_LAYOUT.with(|last| {
            if *last.borrow() != text {
                let _ = std::fs::create_dir_all(crate::platform::config_dir());
                if write_atomic(&layout_path(), text.as_bytes()).is_ok() {
                    *last.borrow_mut() = text;
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shortcuts() {
        assert_eq!(parse_keys("ctrl+shift+f"), Some(KeyStroke::new("f", true, true, false)));
        assert_eq!(parse_keys("ctrl++"), Some(KeyStroke::new("+", true, false, false)));
        assert_eq!(parse_keys(""), None);
        assert_eq!(keys_label("ctrl++"), "Ctrl++");
        assert_eq!(keys_label("ctrl+shift+f"), "Ctrl+Shift+F");
    }

    #[test]
    fn module_commands_and_shortcuts_are_unique() {
        let mut registry = CommandRegistry::default_ide_registry();
        let mut seen: std::collections::HashSet<&str> = registry.list().iter().map(|m| m.id).collect();
        let mut keymap = KeyTrie::default_ide_keymap();
        for c in commands() {
            assert!(seen.insert(c.id), "duplicate command {}", c.id);
            if let Some(ks) = parse_keys(c.keys) {
                let hit = keymap.resolve(&[ks.clone()], &Default::default());
                assert_eq!(hit, retroproc_editor::commands::KeyResolveResult::NoMatch, "{} is taken", c.keys);
                keymap.bind(&[ks], c.id, retroproc_editor::commands::WhenExpr::Always);
            }
        }
        register(&mut registry, &mut keymap);
        let mut keys = std::collections::HashSet::new();
        for t in toggles() {
            assert!(keys.insert(t.key), "duplicate setting {}", t.key);
        }
    }
}

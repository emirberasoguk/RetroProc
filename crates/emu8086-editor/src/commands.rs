use std::collections::HashMap;

pub type CommandId = &'static str;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WhenContext {
    pub debug_active: bool,
    pub has_selection: bool,
    pub find_open: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhenExpr {
    Always,
    DebugActive,
    NotDebugActive,
    HasSelection,
}

impl WhenExpr {
    pub fn matches(self, ctx: &WhenContext) -> bool {
        match self {
            WhenExpr::Always => true,
            WhenExpr::DebugActive => ctx.debug_active,
            WhenExpr::NotDebugActive => !ctx.debug_active,
            WhenExpr::HasSelection => ctx.has_selection,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CommandMeta {
    pub id: CommandId,
    pub title: String,
    pub category: String,
    pub shortcut_label: String,
}

#[derive(Debug, Default)]
pub struct CommandRegistry {
    order: Vec<CommandId>,
    commands: HashMap<CommandId, CommandMeta>,
}

impl CommandRegistry {
    pub fn register(&mut self, meta: CommandMeta) {
        if !self.commands.contains_key(meta.id) {
            self.order.push(meta.id);
        }
        self.commands.insert(meta.id, meta);
    }

    pub fn get(&self, id: CommandId) -> Option<&CommandMeta> {
        self.commands.get(id)
    }

    pub fn list(&self) -> Vec<&CommandMeta> {
        self.order
            .iter()
            .filter_map(|id| self.commands.get(id))
            .collect()
    }

    pub fn fuzzy_search(&self, query: &str) -> Vec<&CommandMeta> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.list();
        }
        self.list()
            .into_iter()
            .filter(|m| {
                m.title.to_ascii_lowercase().contains(&q)
                    || m.category.to_ascii_lowercase().contains(&q)
                    || m.id.to_ascii_lowercase().contains(&q)
            })
            .collect()
    }

    pub fn default_ide_registry() -> Self {
        let mut r = Self::default();
        let defs = [
            ("file.new", "File: New (Choose Template)", "File", "Ctrl+N"),
            ("file.open", "File: Open...", "File", "Ctrl+O"),
            ("file.save", "File: Save", "File", "Ctrl+S"),
            ("tab.new", "Tab: New Tab", "File", "Ctrl+T"),
            ("tab.next", "Tab: Next Tab", "File", "Ctrl+Tab"),
            ("edit.undo", "Edit: Undo", "Edit", "Ctrl+Z"),
            ("edit.redo", "Edit: Redo", "Edit", "Ctrl+Y"),
            ("edit.duplicateLine", "Edit: Duplicate Line", "Edit", "Ctrl+Shift+D"),
            ("edit.moveLineUp", "Edit: Move Line Up", "Edit", "Alt+Up"),
            ("edit.moveLineDown", "Edit: Move Line Down", "Edit", "Alt+Down"),
            ("edit.deleteLine", "Edit: Delete Line", "Edit", "Ctrl+Shift+K"),
            ("edit.joinLines", "Edit: Join Lines", "Edit", "Ctrl+J"),
            ("edit.toggleComment", "Edit: Toggle Line Comment", "Edit", "Ctrl+K"),
            ("edit.indentLines", "Edit: Indent Selected Lines", "Edit", "Tab"),
            ("edit.outdentLines", "Edit: Outdent Lines", "Edit", "Shift+Tab"),
            ("edit.find", "Edit: Find / Replace", "Edit", "Ctrl+F"),
            ("edit.findNext", "Edit: Find Next", "Edit", "F3"),
            ("edit.gotoLine", "Edit: Go to Line", "Edit", "Ctrl+G"),
            ("view.zoomIn", "View: Zoom In", "View", "Ctrl++"),
            ("view.zoomOut", "View: Zoom Out", "View", "Ctrl+-"),
            ("view.zoomReset", "View: Reset Zoom", "View", "Ctrl+0"),
            ("view.toggleWrap", "View: Toggle Word Wrap", "View", "Alt+Z"),
            ("view.commandPalette", "View: Command Palette", "View", "Ctrl+Shift+P"),
            ("view.outline", "View: Symbol Outline", "View", "Ctrl+Shift+O"),
            ("view.codeHistory", "View: Code History", "View", "F4"),
            ("lsp.completion", "LSP: Trigger Completion", "LSP", "Ctrl+Space"),
            ("lsp.gotoDefinition", "LSP: Go to Definition", "LSP", "F12"),
            ("lsp.rename", "LSP: Rename Symbol", "LSP", "F2"),
            ("build.compileAndEmulate", "Build: Compile & Emulate", "Build", "F5"),
            ("debug.continue", "Debug: Continue", "Debug", "F5"),
            ("help.context", "Help: 8086 Context Help", "Help", "F1"),
        ];
        for (id, title, cat, key) in defs {
            r.register(CommandMeta {
                id,
                title: title.into(),
                category: cat.into(),
                shortcut_label: key.into(),
            });
        }
        r
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyStroke {
    pub key: String,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl KeyStroke {
    pub fn new(key: &str, ctrl: bool, shift: bool, alt: bool) -> Self {
        Self {
            key: key.to_ascii_lowercase(),
            ctrl,
            shift,
            alt,
        }
    }
}

impl std::fmt::Display for KeyStroke {
    /// `"ctrl+shift+f"`; the key may be `+`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (on, name) in [(self.ctrl, "ctrl+"), (self.shift, "shift+"), (self.alt, "alt+")] {
            if on {
                f.write_str(name)?;
            }
        }
        f.write_str(&self.key)
    }
}

#[derive(Debug, Clone)]
struct Binding {
    command: CommandId,
    when: WhenExpr,
}

#[derive(Debug, Default)]
pub struct KeyTrieNode {
    bindings: Vec<Binding>,
    children: HashMap<KeyStroke, KeyTrieNode>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum KeyResolveResult {
    NoMatch,
    NeedMoreChords,
    Matched(CommandId),
}

#[derive(Debug, Default)]
pub struct KeyTrie {
    root: KeyTrieNode,
}

impl KeyTrie {
    pub fn bind(&mut self, chord: &[KeyStroke], command: CommandId, when: WhenExpr) {
        let mut node = &mut self.root;
        for ks in chord {
            node = node.children.entry(ks.clone()).or_default();
        }
        node.bindings.push(Binding { command, when });
    }

    pub fn resolve(&self, chord: &[KeyStroke], ctx: &WhenContext) -> KeyResolveResult {
        let mut node = &self.root;
        for ks in chord {
            let Some(next) = node.children.get(ks) else {
                return KeyResolveResult::NoMatch;
            };
            node = next;
        }
        for b in &node.bindings {
            if b.when.matches(ctx) {
                return KeyResolveResult::Matched(b.command);
            }
        }
        if !node.children.is_empty() {
            return KeyResolveResult::NeedMoreChords;
        }
        KeyResolveResult::NoMatch
    }

    /// All single-chord bindings, in a fixed order.
    pub fn entries(&self) -> Vec<(KeyStroke, CommandId, WhenExpr)> {
        let mut out: Vec<_> = self
            .root
            .children
            .iter()
            .flat_map(|(ks, node)| node.bindings.iter().map(move |b| (ks.clone(), b.command, b.when)))
            .collect();
        out.sort_by_key(|(ks, id, _)| (ks.to_string(), *id));
        out
    }

    pub fn default_ide_keymap() -> Self {
        let mut km = Self::default();
        let k = |name: &str, ctrl: bool, shift: bool, alt: bool| [KeyStroke::new(name, ctrl, shift, alt)];
        km.bind(&k("n", true, false, false), "file.new", WhenExpr::Always);
        km.bind(&k("o", true, false, false), "file.open", WhenExpr::Always);
        km.bind(&k("s", true, false, false), "file.save", WhenExpr::Always);
        km.bind(&k("t", true, false, false), "tab.new", WhenExpr::Always);
        km.bind(&k("tab", true, false, false), "tab.next", WhenExpr::Always);
        km.bind(&k("z", true, false, false), "edit.undo", WhenExpr::Always);
        km.bind(&k("y", true, false, false), "edit.redo", WhenExpr::Always);
        km.bind(&k("z", true, true, false), "edit.redo", WhenExpr::Always);
        km.bind(&k("d", true, true, false), "edit.duplicateLine", WhenExpr::Always);
        km.bind(&k("up", false, false, true), "edit.moveLineUp", WhenExpr::Always);
        km.bind(&k("down", false, false, true), "edit.moveLineDown", WhenExpr::Always);
        km.bind(&k("k", true, true, false), "edit.deleteLine", WhenExpr::Always);
        km.bind(&k("j", true, false, false), "edit.joinLines", WhenExpr::Always);
        // Turkish keyboards type "/" as Shift+7, so Ctrl+"/" cannot be pressed there.
        km.bind(&k("k", true, false, false), "edit.toggleComment", WhenExpr::Always);
        km.bind(&k("/", true, false, false), "edit.toggleComment", WhenExpr::Always);
        km.bind(&k("tab", false, false, false), "edit.indentLines", WhenExpr::Always);
        km.bind(&k("tab", false, true, false), "edit.outdentLines", WhenExpr::Always);
        km.bind(&k("f", true, false, false), "edit.find", WhenExpr::Always);
        km.bind(&k("h", true, false, false), "edit.find", WhenExpr::Always);
        km.bind(&k("f3", false, false, false), "edit.findNext", WhenExpr::Always);
        km.bind(&k("g", true, false, false), "edit.gotoLine", WhenExpr::Always);
        km.bind(&k("+", true, false, false), "view.zoomIn", WhenExpr::Always);
        km.bind(&k("=", true, false, false), "view.zoomIn", WhenExpr::Always);
        // Turkish keyboards type "+" as Shift+4, so Ctrl+"+" arrives with Shift held.
        km.bind(&k("+", true, true, false), "view.zoomIn", WhenExpr::Always);
        km.bind(&k("-", true, true, false), "view.zoomOut", WhenExpr::Always);
        km.bind(&k("-", true, false, false), "view.zoomOut", WhenExpr::Always);
        km.bind(&k("0", true, false, false), "view.zoomReset", WhenExpr::Always);
        km.bind(&k("z", false, false, true), "view.toggleWrap", WhenExpr::Always);
        km.bind(&k("p", true, true, false), "view.commandPalette", WhenExpr::Always);
        km.bind(&k("o", true, true, false), "view.outline", WhenExpr::Always);
        km.bind(&k("f4", false, false, false), "view.codeHistory", WhenExpr::Always);
        km.bind(&k("space", true, false, false), "lsp.completion", WhenExpr::Always);
        km.bind(&k("f12", false, false, false), "lsp.gotoDefinition", WhenExpr::Always);
        km.bind(&k("f2", false, false, false), "lsp.rename", WhenExpr::Always);
        km.bind(&k("f5", false, false, false), "debug.continue", WhenExpr::DebugActive);
        km.bind(&k("f5", false, false, false), "build.compileAndEmulate", WhenExpr::NotDebugActive);
        km.bind(&k("f1", false, false, false), "help.context", WhenExpr::Always);
        km
    }
}

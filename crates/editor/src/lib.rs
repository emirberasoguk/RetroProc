#![forbid(unsafe_code)]

pub mod commands;
pub mod editing;
pub mod encoding;
pub mod history;
pub mod keymap;
pub mod lsp_client;
pub mod nav;
pub mod ops;
pub mod recording;
pub mod search;
pub mod selection;
pub mod session;
pub mod settings;
pub mod tabs;
pub mod transaction;

pub use commands::{CommandId, CommandMeta, CommandRegistry, KeyStroke, KeyTrie, WhenContext};
pub use encoding::{Encoding, Eol, FileMeta};
pub use history::History;
pub use lsp_client::LspClient;
pub use recording::{EditKind, EditSource, Origin, Recording, Replay};
pub use selection::{Range, Selection};
pub use session::{Session, SessionTab};
pub use settings::{CursorStyle, EditorSettings};
pub use tabs::{EditorTab, TabManager};
pub use transaction::{ChangeSet, Operation, Transaction};

//! Debugging inside the editor: breakpoints, the current line, watches and live values.
//! The functions here are called from `gui/ext.rs`.

use crate::gui::ext::{Cmd, Toggle};
use crate::gui::gtk_ffi::*;
use crate::gui::win95_theme::Win95Window;
use crate::gui::NativeGuiApp;
use crate::types::AssemblerResult;
use serde_json::Value;

pub const COMMANDS: &[Cmd] = &[];
pub const TOGGLES: &[Toggle] = &[];

#[derive(Default)]
pub struct State {}

impl State {
    pub fn windows(&self) -> Vec<&Win95Window> {
        Vec::new()
    }
}

pub unsafe fn init(_app: &mut NativeGuiApp) {}

pub unsafe fn run(_id: &str) -> bool {
    false
}

pub unsafe fn key_press(_ev: *mut GdkEventKey) -> bool {
    false
}

pub unsafe fn text_changed(_app: &mut NativeGuiApp) {}
pub unsafe fn after_check(_app: &mut NativeGuiApp, _src: &str, _asm: &AssemblerResult) {}
pub unsafe fn cursor_moved(_app: &mut NativeGuiApp) {}
pub unsafe fn tab_shown(_app: &mut NativeGuiApp) {}
pub unsafe fn cpu_refreshed(_app: &mut NativeGuiApp) {}

pub fn save(_app: &NativeGuiApp) -> Value {
    Value::Null
}

pub unsafe fn load(_app: &mut NativeGuiApp, _v: &Value) {}

/// Live value of a register, flag or variable for the editor tooltip, while a program is loaded.
/// `nav_ext` owns the tooltip and shows this above the documentation.
pub fn hover_value(_app: &NativeGuiApp, _word: &str) -> Option<String> {
    None
}

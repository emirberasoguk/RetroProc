//! Uses of a name, marked in the editor itself: Shift+F12 shows them for a few seconds, F2 renames
//! them all while the user types.

use crate::asm_scan;
use crate::gui::frm_main;
use crate::gui::gtk_ffi::*;
use crate::gui::nav_gtk::*;
use crate::gui::{nav_complete, with_app_mut, NativeGuiApp};
use std::cell::Cell;

pub const TAG: &str = "name_use";
pub const COLOUR: &str = "#9CCBFF";
const FLASH_MS: u32 = 3000;

const ENTER: u32 = 0xFF0D;
const KP_ENTER: u32 = 0xFF8D;
const TAB: u32 = 0xFF09;
const ESC: u32 = 0xFF1B;

type Spots = Vec<(usize, usize)>;

#[derive(Default)]
pub struct State {
    live: Option<Rename>,
    /// Marked by Shift+F12: the text it was for, the name and its uses.
    flash: Option<(String, String, Spots)>,
}

struct Rename {
    tab: usize,
    word: String,
    /// The text before the rename, and the uses of the name in it.
    base: String,
    spots: Spots,
    /// The use the cursor is in.
    at: usize,
    name: Vec<char>,
    /// Selection inside the name: (anchor, cursor).
    sel: (usize, usize),
    /// The text in the editor now; anything else means something else changed it.
    now: String,
    /// The undo step that holds the rename.
    revision: Option<usize>,
}

thread_local! {
    /// Number of the last flash, so an older timer does not end a newer one.
    static FLASH: Cell<usize> = const { Cell::new(0) };
}

/// `text` with every spot replaced by `name`, and where the spots are then.
fn replaced(text: &str, spots: &[(usize, usize)], name: &str) -> (String, Spots) {
    let chars: Vec<char> = text.chars().collect();
    let (mut out, mut len, mut from) = (String::new(), 0, 0);
    let n = name.chars().count();
    let mut now = Vec::new();
    for &(a, b) in spots {
        out.extend(&chars[from..a]);
        len += a - from;
        out.push_str(name);
        now.push((len, len + n));
        len += n;
        from = b;
    }
    out.extend(&chars[from..]);
    (out, now)
}

fn spots(text: &str, word: &str) -> Spots {
    asm_scan::occurrences(text, word)
        .iter()
        .map(|(l, a, b)| (offset_of(text, *l, *a), offset_of(text, *l, *b)))
        .collect()
}

/// Why `name` cannot be a name, as a message for the user.
fn refusal(name: &str) -> Option<&'static str> {
    if !name.starts_with(asm_scan::is_ident_start) || !name.chars().all(asm_scan::is_ident) {
        Some("A name starts with a letter or _ and holds only letters, digits and _ . @ $")
    } else if frm_main::highlighted_words().any(|w| w.eq_ignore_ascii_case(name)) {
        Some("That name is an instruction, a register or a directive")
    } else {
        None
    }
}

unsafe fn say(app: &NativeGuiApp, text: &str) {
    set_label_text(app.main_win.status_lbl, text);
}

unsafe fn mark(app: &NativeGuiApp, spots: &[(usize, usize)]) {
    let buf = gtk_text_view_get_buffer(app.main_win.editor_tv);
    let (mut s, mut e) = (GtkTextIter::default(), GtkTextIter::default());
    gtk_text_buffer_get_start_iter(buf, &mut s);
    gtk_text_buffer_get_end_iter(buf, &mut e);
    gtk_text_buffer_remove_tag_by_name(buf, cstr(TAG).as_ptr(), &s, &e);
    for (a, b) in spots {
        gtk_text_buffer_apply_tag_by_name(buf, cstr(TAG).as_ptr(), &iter_at(buf, *a), &iter_at(buf, *b));
    }
}

/// Marks the uses again after the live check removed the tags, or drops them when the text changed.
pub unsafe fn after_check(app: &mut NativeGuiApp) {
    let tab = app.main_win.tabs.active();
    let (id, text) = (tab.id, tab.text());
    let st = &mut app.nav_ext.names;
    if st.live.as_ref().is_some_and(|r| r.tab != id || r.now != text) {
        st.live = None;
    }
    if st.flash.as_ref().is_some_and(|f| f.0 != text) {
        st.flash = None;
    }
    let spots = match (&st.live, &st.flash) {
        (Some(r), _) => replaced(&r.base, &r.spots, &r.name.iter().collect::<String>()).1,
        (None, Some(f)) => f.2.clone(),
        _ => Vec::new(),
    };
    mark(app, &spots);
}

// ---- Shift+F12 ----

/// Marks the uses of `word` for a few seconds. False when they are marked already.
pub unsafe fn flash(app: &mut NativeGuiApp, word: &str) -> bool {
    let text = app.main_win.tabs.active().text();
    if app.nav_ext.names.flash.as_ref().is_some_and(|f| f.0 == text && f.1.eq_ignore_ascii_case(word)) {
        return false;
    }
    let spots = spots(&text, word);
    mark(app, &spots);
    app.nav_ext.names.flash = Some((text, word.to_string(), spots));
    let n = FLASH.with(|f| {
        f.set(f.get() + 1);
        f.get()
    });
    g_timeout_add(FLASH_MS, on_flash_end, n as gpointer);
    true
}

unsafe extern "C" fn on_flash_end(n: gpointer) -> gboolean {
    if FLASH.with(|f| f.get()) == n as usize {
        with_app_mut(|app| {
            app.nav_ext.names.flash = None;
            after_check(app);
        });
    }
    GFALSE
}

// ---- F2 ----

/// Starts renaming the name at the cursor, with the whole name selected.
pub unsafe fn start(app: &mut NativeGuiApp) {
    finish(app, false);
    let tab = app.main_win.tabs.active();
    let (id, base) = (tab.id, tab.text());
    let cursor = cursor_offset(app);
    let word = super::nav_actions::cursor_word(app).unwrap_or_default();
    let spots = spots(&base, &word);
    let at = spots.iter().position(|s| s.0 <= cursor && cursor <= s.1);
    let (Some(at), None) = (at, refusal(&word)) else {
        say(app, "Put the cursor on a name first");
        return;
    };
    nav_complete::hide(app);
    // Undo puts the cursor back here.
    app.main_win.tabs.active_mut().selection = retroproc_editor::Selection::point(cursor);
    let name: Vec<char> = word.chars().collect();
    app.nav_ext.names.flash = None;
    app.nav_ext.names.live =
        Some(Rename { tab: id, word, now: base.clone(), base, spots, at, sel: (0, name.len()), name, revision: None });
    show(app);
}

/// Puts the marks, the selection and the hint on screen.
unsafe fn show(app: &mut NativeGuiApp) {
    after_check(app);
    let Some(r) = &app.nav_ext.names.live else { return };
    let name: String = r.name.iter().collect();
    let from = replaced(&r.base, &r.spots, &name).1[r.at].0;
    let hint = crate::i18n::tf("Renaming {} uses of \"{}\": Enter accepts, Esc cancels", &[&r.spots.len().to_string(), &r.word]);
    let (a, b) = (from + r.sel.0, from + r.sel.1);
    let buf = gtk_text_view_get_buffer(app.main_win.editor_tv);
    gtk_text_buffer_select_range(buf, &iter_at(buf, b), &iter_at(buf, a));
    say(app, &hint);
}

/// Writes the name at every use; all of it stays one undo step.
unsafe fn write(app: &mut NativeGuiApp) {
    let Some(r) = &mut app.nav_ext.names.live else { return };
    let (text, spots) = replaced(&r.base, &r.spots, &r.name.iter().collect::<String>());
    let cursor = spots[r.at].0 + r.sel.1;
    r.now = text.clone();
    let tab = app.main_win.tabs.active_mut();
    if r.revision == Some(tab.history.current_revision()) {
        tab.amend_text_replace(&text, cursor);
    } else {
        tab.apply_text_replace(&text, cursor, false);
    }
    // Back at the old text there is no step of ours to add to.
    r.revision = (text != r.base).then(|| tab.history.current_revision());
    frm_main::load_active_tab_into_view(app);
    frm_main::lsp_notify_change(app);
}

/// Ends the rename. A name that cannot be used is refused: the rename goes on when `ask` is set,
/// else the old name comes back.
unsafe fn finish(app: &mut NativeGuiApp, ask: bool) {
    after_check(app); // drops a rename whose text is gone
    let Some(r) = &mut app.nav_ext.names.live else { return };
    let name: String = r.name.iter().collect();
    let bad = refusal(&name);
    if let (Some(why), true) = (bad, ask) {
        say(app, why);
        return;
    }
    let taken = !name.eq_ignore_ascii_case(&r.word) && !asm_scan::occurrences(&r.base, &name).is_empty();
    if bad.is_some() {
        r.name = r.word.chars().collect();
        r.sel = (r.name.len(), r.name.len());
        write(app);
    }
    app.nav_ext.names.live = None;
    after_check(app);
    app.main_win.update_editor_status();
    if let Some(why) = bad {
        say(app, why);
    } else if taken {
        say(app, &crate::i18n::tf("Careful: \"{}\" is already used in this file.", &[&name]));
    }
}

/// The editor lost the keyboard or was clicked.
pub unsafe fn leave(app: &mut NativeGuiApp) {
    if app.nav_ext.names.live.is_some() {
        finish(app, false);
    }
}

pub unsafe fn key_press(ev: *mut GdkEventKey) -> bool {
    let (kv, st) = ((*ev).keyval, (*ev).state);
    // Ctrl+Alt is AltGr on Windows; it types.
    let shortcut = (st & CTRL != 0) != (st & ALT != 0);
    let typed = crate::gui::edit_gtk::typed_char(ev).filter(|_| !shortcut);
    press(kv, st & SHIFT != 0, shortcut, typed)
}

/// A key while a rename runs. False: not ours, the editor handles it (the rename is over then).
pub unsafe fn press(kv: u32, shift: bool, shortcut: bool, typed: Option<char>) -> bool {
    if matches!(kv, 0xFFE1..=0xFFEE | 0xFE03 | 0xFF7E) {
        return false; // Shift, Ctrl, AltGr... on their own
    }
    let mut handled = false;
    with_app_mut(|app| {
        if app.nav_ext.names.live.is_none() {
            return;
        }
        after_check(app);
        let Some(r) = &mut app.nav_ext.names.live else { return };
        let (from, to) = (r.sel.0.min(r.sel.1), r.sel.0.max(r.sel.1));
        let len = r.name.len();
        let mut cut = None;
        match kv {
            _ if shortcut => {}
            ENTER | KP_ENTER | TAB => {
                handled = true;
                return finish(app, true);
            }
            ESC => {
                handled = true;
                r.name = r.word.chars().collect();
                r.sel = (r.name.len(), r.name.len());
                write(app);
                return finish(app, false);
            }
            // Left, Right, Home, End
            0xFF51 | 0xFF53 | 0xFF50 | 0xFF57 => {
                let to = match kv {
                    0xFF51 if from != to && !shift => from,
                    0xFF53 if from != to && !shift => to,
                    0xFF51 => r.sel.1.saturating_sub(1),
                    0xFF53 => (r.sel.1 + 1).min(len),
                    0xFF50 => 0,
                    _ => len,
                };
                r.sel = (if shift { r.sel.0 } else { to }, to);
                handled = true;
                return show(app);
            }
            // Backspace, Delete
            0xFF08 if from == to => cut = Some((from.saturating_sub(1), to)),
            0xFFFF if from == to => cut = Some((from, (to + 1).min(len))),
            0xFF08 | 0xFFFF => cut = Some((from, to)),
            _ if typed.is_some_and(asm_scan::is_ident) => cut = Some((from, to)),
            _ => {}
        }
        let Some((a, b)) = cut else { return finish(app, false) };
        let new = typed.filter(|c| asm_scan::is_ident(*c));
        r.name.splice(a..b, new);
        let end = a + new.is_some() as usize;
        r.sel = (end, end);
        handled = true;
        write(app);
        show(app);
    });
    handled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_use_gets_the_name_and_its_place() {
        let text = "call topla\ntopla proc ; topla\nret\ntopla endp";
        let at = spots(text, "TOPLA");
        assert_eq!(at.len(), 3, "not the one in the comment");
        let (new, now) = replaced(text, &at, "ekle2");
        assert_eq!(new, "call ekle2\nekle2 proc ; topla\nret\nekle2 endp");
        assert_eq!(now, at);
        let (new, now) = replaced(text, &at, "");
        assert_eq!(new, "call \n proc ; topla\nret\n endp");
        assert_eq!(now[1], (6, 6));
    }

    #[test]
    fn instructions_and_numbers_are_no_names() {
        assert!(refusal("topla").is_none());
        for bad in ["", "1a", "mov", "AX"] {
            assert!(refusal(bad).is_some(), "{bad}");
        }
    }
}

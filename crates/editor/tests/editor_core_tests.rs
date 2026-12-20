use std::time::{Duration, Instant};

use retroproc_editor::commands::{KeyResolveResult, WhenExpr};
use retroproc_editor::ops::{
    delete_line, duplicate_line, find_all_matches, find_matching_bracket, indent_lines,
    join_lines, line_col_from_char_offset, move_lines_down, move_lines_up, outdent_lines,
    replace_all_matches, toggle_comment_lines,
};
use retroproc_editor::{
    CommandRegistry, EditorSettings, History, KeyStroke, KeyTrie, Selection, TabManager,
    Transaction, WhenContext,
};
use ropey::Rope;

#[test]
fn transaction_history_undo_redo_branching_and_grouping() {
    let mut doc = Rope::from_str("hello");
    let mut hist = History::default();
    let t0 = Instant::now();

    // Grouped edits within 500ms merge into one revision
    let tx1 = Transaction::from_change(&doc, 5, 5, " ");
    let before1 = doc.clone();
    tx1.apply(&mut doc);
    hist.commit_grouped(
        tx1,
        &before1,
        Selection::point(5),
        Selection::point(6),
        t0,
        Duration::from_millis(500),
    );

    let tx2 = Transaction::from_change(&doc, 6, 6, "world");
    let before2 = doc.clone();
    tx2.apply(&mut doc);
    hist.commit_grouped(
        tx2,
        &before2,
        Selection::point(6),
        Selection::point(11),
        t0 + Duration::from_millis(200),
        Duration::from_millis(500),
    );
    assert_eq!(doc.to_string(), "hello world");
    assert_eq!(hist.current_revision(), 1);

    // Undo restores "hello" and selection 5
    let sel = hist.undo(&mut doc).unwrap();
    assert_eq!(doc.to_string(), "hello");
    assert_eq!(sel.primary().head, 5);
    assert!(hist.can_redo());

    // Redo restores "hello world"
    let sel2 = hist.redo(&mut doc).unwrap();
    assert_eq!(doc.to_string(), "hello world");
    assert_eq!(sel2.primary().head, 11);

    // Branching: undo then commit a new edit after >500ms
    hist.undo(&mut doc);
    let tx3 = Transaction::from_change(&doc, 5, 5, "!");
    let before3 = doc.clone();
    tx3.apply(&mut doc);
    hist.commit_at(
        tx3,
        &before3,
        Selection::point(5),
        Selection::point(6),
        t0 + Duration::from_secs(2),
    );
    assert_eq!(doc.to_string(), "hello!");
    assert!(!hist.can_redo());
}

#[test]
fn command_registry_and_keytrie_when_context_and_chords() {
    let reg = CommandRegistry::default_ide_registry();
    assert!(!reg.fuzzy_search("palette").is_empty());

    let mut km = KeyTrie::default_ide_keymap();
    // F5 depends on debug_active
    let f5 = [KeyStroke::new("f5", false, false, false)];
    assert_eq!(
        km.resolve(&f5, &WhenContext { debug_active: false, ..Default::default() }),
        KeyResolveResult::Matched("build.compileAndEmulate")
    );
    assert_eq!(
        km.resolve(&f5, &WhenContext { debug_active: true, ..Default::default() }),
        KeyResolveResult::Matched("debug.continue")
    );

    // Multi-chord binding
    km.bind(
        &[
            KeyStroke::new("m", true, false, false),
            KeyStroke::new("c", true, false, false),
        ],
        "edit.toggleComment",
        WhenExpr::Always,
    );
    assert_eq!(
        km.resolve(&[KeyStroke::new("m", true, false, false)], &WhenContext::default()),
        KeyResolveResult::NeedMoreChords
    );
    assert_eq!(
        km.resolve(
            &[
                KeyStroke::new("m", true, false, false),
                KeyStroke::new("c", true, false, false),
            ],
            &WhenContext::default()
        ),
        KeyResolveResult::Matched("edit.toggleComment")
    );
}

#[test]
fn ops_lines_brackets_regex_and_whole_word() {
    let src = "mov ax, 1\nmov bx, 2\nmov cx, 3";
    assert_eq!(duplicate_line(src, 2), "mov ax, 1\nmov bx, 2\nmov bx, 2\nmov cx, 3");
    assert_eq!(delete_line(src, 2), "mov ax, 1\nmov cx, 3");
    assert_eq!(join_lines("mov ax,\n  1", 1), "mov ax, 1");

    let (up, s1, e1) = move_lines_up(src, 2, 2).unwrap();
    assert_eq!((s1, e1), (1, 1));
    assert_eq!(up, "mov bx, 2\nmov ax, 1\nmov cx, 3");
    let (down, s2, e2) = move_lines_down(&up, 1, 1).unwrap();
    assert_eq!((s2, e2), (2, 2));
    assert_eq!(down, src);

    let ind = indent_lines("a\nb", 1, 2, 2);
    assert_eq!(ind, "  a\n  b");
    assert_eq!(outdent_lines(&ind, 1, 2, 2), "a\nb");

    let cmt = toggle_comment_lines("mov ax, 1\nmov bx, 2", 1, 2);
    assert_eq!(cmt, "; mov ax, 1\n; mov bx, 2");
    assert_eq!(toggle_comment_lines(&cmt, 1, 2), "mov ax, 1\nmov bx, 2");
    // Lines that are comments already do not get a second `;`.
    assert_eq!(toggle_comment_lines("; note\nret\n  ;x", 1, 3), "; note\n; ret\n  ;x");

    assert_eq!(find_matching_bracket("mov ax, [bx+si]", 8), Some(14));
    assert_eq!(find_matching_bracket("mov ax, [bx+si]", 14), Some(8));
    assert_eq!(line_col_from_char_offset("ab\ncd", 4), (2, 2));

    let m = find_all_matches("ax eax bx ax", "ax", false, false, true).unwrap();
    assert_eq!(m, vec![(0, 2), (10, 12)]);

    let (rep, cnt) = replace_all_matches("r1 r2 r3", r"r(\d)", "reg$1", true, true, false).unwrap();
    assert_eq!(cnt, 3);
    assert_eq!(rep, "reg1 reg2 reg3");
}

#[test]
fn settings_and_tabs_lifecycle() {
    let mut s = EditorSettings::load_from_str(r#"{"font_size": 14, "zoom_percent": 100}"#);
    assert_eq!(s.effective_font_px(), 14);
    s.zoom_in();
    assert_eq!(s.zoom_percent, 110);
    s.zoom_reset();
    assert_eq!(s.zoom_percent, 100);

    let mut tm = TabManager::with_initial("hello.asm", "org 100h");
    assert!(!tm.active().is_dirty());
    tm.active_mut().apply_text_replace("org 100h\nhlt", 12, false);
    assert!(tm.active().is_dirty());
    tm.active_mut().undo();
    assert_eq!(tm.active().text(), "org 100h");
    tm.new_tab("second.asm", None, "ret");
    assert_eq!(tm.tabs.len(), 2);
    assert_eq!(tm.active().title, "second.asm");
    tm.switch_next();
    assert_eq!(tm.active().title, "hello.asm");
    assert!(tm.close_tab(1));
}

/// Fast typing joins the step before it, but never a saved one or an editor command.
#[test]
fn typing_right_after_save_or_a_command_is_its_own_step() {
    let mut tabs = TabManager::with_initial("a.asm", "");
    let tab = tabs.active_mut();
    tab.apply_text_replace("a", 1, true);
    tab.apply_text_replace("ab", 2, true);
    tab.mark_saved(None, None);
    tab.apply_text_replace("abc", 3, true);
    assert!(tab.is_dirty(), "text typed right after saving is not saved");
    tab.undo();
    assert!(tab.text() == "ab" && !tab.is_dirty());

    tab.apply_text_replace("AB", 2, false);
    tab.apply_text_replace("ABc", 3, true);
    tab.apply_text_replace("ABcd", 4, true);
    tab.undo();
    assert_eq!(tab.text(), "AB");
    tab.undo();
    assert_eq!(tab.text(), "ab");
}

use retroproc_editor::{EditKind, EditSource, EditorTab, Origin, Recording, Replay};

/// Types `text` at the end of the recording, one character every `gap_ms`.
fn type_text(rec: &mut Recording, text: &str, start_ms: u64, gap_ms: u64) {
    let mut cur = rec.text_at(rec.events.len());
    for (i, c) in text.chars().enumerate() {
        let before = cur.clone();
        cur.push(c);
        rec.begin_action();
        let at = Some(cur.chars().count());
        rec.record_at(start_ms + i as u64 * gap_ms, &before, &cur, at, EditSource::User);
    }
}

fn paste_at_end(rec: &mut Recording, text: &str, t_ms: u64) {
    let before = rec.text_at(rec.events.len());
    let after = format!("{before}{text}");
    rec.begin_action();
    rec.record_at(t_ms, &before, &after, Some(after.chars().count()), EditSource::User);
    rec.relabel_action(EditSource::Paste);
}

fn replay(rec: &Recording) -> Replay {
    let mut r = Replay::default();
    r.seek(rec, rec.events.len());
    r
}

fn origin_of(r: &Replay, needle: &str) -> Origin {
    let text = r.text();
    let at = text[..text.find(needle).unwrap()].chars().count();
    r.origins[at]
}

#[test]
fn caret_decides_which_duplicate_was_inserted() {
    let mut rec = Recording::new("mov ax, 2\n");
    rec.record_at(0, "mov ax, 2\n", "mov ax, 1\nmov ax, 2\n", Some(10), EditSource::Paste);
    assert_eq!(rec.events[0].pos, 0);
    assert_eq!(rec.events[0].inserted, "mov ax, 1\n");
}

#[test]
fn paste_in_pieces_over_a_selection_becomes_one_event() {
    let mut rec = Recording::new("org 100h\nret\n");
    rec.begin_action();
    rec.record_at(5, "org 100h\nret\n", "org 100h\n\n", Some(9), EditSource::User);
    rec.record_at(5, "org 100h\n\n", "org 100h\nmov \n", Some(13), EditSource::User);
    rec.record_at(5, "org 100h\nmov \n", "org 100h\nmov şi\n", Some(15), EditSource::User);
    rec.relabel_action(EditSource::Paste);
    assert_eq!(rec.events.len(), 1);
    assert_eq!(rec.events[0].removed, "ret");
    assert_eq!(rec.events[0].inserted, "mov şi");
    assert_eq!(rec.text_at(1), "org 100h\nmov şi\n");
    assert_eq!(replay(&rec).kinds, [EditKind::Pasted]);
}

#[test]
fn human_typing_and_held_keys_are_not_flagged() {
    let mut rec = Recording::new("");
    type_text(&mut rec, "mov ah, 09h\nmov dx, offset msg\nint 21h\nmov ah, 4Ch\n", 0, 70);
    type_text(&mut rec, &"-".repeat(80), 60_000, 20);
    assert!(replay(&rec).kinds.iter().all(|k| *k == EditKind::Typed));
}

#[test]
fn large_drop_and_inhuman_burst_are_likely_pastes() {
    let mut rec = Recording::new("");
    rec.record_at(0, "", "mov ax, 1\nmov bx, 2\n", Some(20), EditSource::User);
    type_text(&mut rec, "mov cx, 3\nmov dx, 4\nadd ax, bx\nsub cx, dx\nint 21h\n", 5_000, 5);
    let r = replay(&rec);
    assert!(r.kinds.iter().all(|k| *k == EditKind::LikelyPasted));
    assert_eq!(origin_of(&r, "int 21h"), Origin::LikelyPasted);
}

#[test]
fn pasted_code_stays_pasted_through_undo_cut_and_commands() {
    let mut tab = EditorTab::new(1, "t.asm".into(), None, "org 100h\n");
    let pasted = "org 100h\nmov ax, 1\nmov bx, 2\n";
    tab.recording.begin_action();
    tab.apply_text_replace(pasted, pasted.len(), true);
    tab.recording.relabel_action(EditSource::Paste);
    assert_eq!(origin_of(&replay(&tab.recording), "mov ax"), Origin::Pasted);

    tab.undo();
    tab.redo();
    assert_eq!(origin_of(&replay(&tab.recording), "mov ax"), Origin::Pasted);

    tab.apply_text_replace("org 100h\n; mov ax, 1\n; mov bx, 2\n", 0, false);
    assert_eq!(origin_of(&replay(&tab.recording), "mov bx"), Origin::Pasted);

    // Cut the line, paste it at the top: still somebody else's code, but not a new paste.
    tab.recording.begin_action();
    tab.apply_text_replace("org 100h\n; mov bx, 2\n", 9, true);
    tab.recording.begin_action();
    tab.apply_text_replace("; mov ax, 1\norg 100h\n; mov bx, 2\n", 12, true);
    tab.recording.relabel_action(EditSource::Paste);
    let r = replay(&tab.recording);
    assert_eq!(r.kinds.last(), Some(&EditKind::OwnPaste));
    assert_eq!(origin_of(&r, "mov ax"), Origin::Pasted);
    assert_eq!(r.text(), tab.text());
}

#[test]
fn undoing_backspaces_restores_the_original_origin() {
    let mut rec = Recording::new("");
    paste_at_end(&mut rec, "hlt", 0);
    for (i, (b, a)) in [("hlt", "hl"), ("hl", "h"), ("h", "")].iter().enumerate() {
        rec.record_at(100 * i as u64, b, a, Some(a.len()), EditSource::User);
    }
    rec.record_at(900, "", "hlt", None, EditSource::Undo);
    assert_eq!(origin_of(&replay(&rec), "hlt"), Origin::Pasted);
}

#[test]
fn seeking_back_and_forth_matches_a_fresh_replay() {
    let mut rec = Recording::new("org 100h\n");
    type_text(&mut rec, "mov ax, 1\n", 0, 100);
    paste_at_end(&mut rec, "int 21h\nret\n", 9_000);
    let mut r = Replay::default();
    for n in [4, 11, 2, 0, 7, 11] {
        r.seek(&rec, n);
        assert_eq!(r.text(), rec.text_at(n));
        assert_eq!(r.origins.len(), r.chars.len());
    }
    // The 8.1 s pause is shortened to 2 s.
    assert_eq!(rec.playback_times().last(), Some(&2_900));
}

#[test]
fn json_export_is_complete() {
    let mut rec = Recording::new("org 100h\n");
    type_text(&mut rec, "ret\n", 0, 100);
    paste_at_end(&mut rec, "msg db 'çok'\n", 1_000);
    let v: serde_json::Value = serde_json::from_str(&rec.to_json("lab1.asm")).unwrap();
    assert_eq!(v["title"], "lab1.asm");
    assert_eq!(v["events"].as_array().unwrap().len(), 5);
    assert_eq!(v["events"][4]["kind"], "pasted");
    assert_eq!(v["events"][4]["inserted"], "msg db 'çok'\n");
    assert_eq!(v["final_text"], "org 100h\nret\nmsg db 'çok'\n");
    assert_eq!(v["final_chars_by_origin"]["typed"], 3);
    assert_eq!(v["final_chars_by_origin"]["pasted"], 10);
}

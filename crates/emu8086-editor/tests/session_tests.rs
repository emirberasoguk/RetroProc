use std::collections::BTreeMap;

use emu8086_editor::session::{matching_recording, recovery_snapshot};
use emu8086_editor::{EditSource, EditorSettings, Recording, Session, TabManager};

#[test]
fn recording_json_round_trip() {
    let mut rec = Recording::new("org 100h\n");
    rec.record_at(100, "org 100h\n", "org 100h\nr", Some(10), EditSource::User);
    rec.record_at(200, "org 100h\nr", "org 100h\nret\n", Some(13), EditSource::Paste);
    rec.record_at(300, "org 100h\nret\n", "org 100h\n", None, EditSource::Undo);
    let json = rec.to_json("lab.asm");
    let (title, back) = Recording::from_json(&json).unwrap();
    assert_eq!(title, "lab.asm");
    assert_eq!(back.initial, rec.initial);
    assert_eq!(back.events, rec.events);
    assert_eq!(back.started_unix_ms, rec.started_unix_ms);
    assert_eq!(back.to_json("lab.asm"), json);
}

#[test]
fn recording_from_json_rejects_bad_files() {
    assert!(Recording::from_json("{}").is_err());
    assert!(Recording::from_json("not json").is_err());
    let bad = r#"{"format":"emu8086-code-history","initial_text":"ab","events":[
        {"t_ms":0,"kind":"deleted","pos":5,"removed":"x","inserted":""}]}"#;
    assert!(Recording::from_json(bad).is_err());
}

#[test]
fn session_round_trip_restores_tabs_cursor_and_settings() {
    let mut tabs = TabManager::with_initial("scratch.asm", "mov ax, 1\n");
    tabs.active_mut().apply_text_replace("mov ax, 12\n", 9, true);
    tabs.active_mut().mark_saved(None, None);
    tabs.new_tab("lab.asm", Some("/lab.asm".into()), "hlt\n");
    tabs.active_mut().selection = emu8086_editor::Selection::point(2);
    let mut settings = EditorSettings::default();
    settings.zoom_percent = 150;
    settings.word_wrap = true;

    let json = Session::capture(&tabs, &settings, BTreeMap::new()).to_json();
    let session = Session::from_json(&json).unwrap();
    assert_eq!(session.settings, settings);
    let back = session
        .restore_tabs(|p| (p == "/lab.asm").then(|| "hlt\n".to_string()))
        .unwrap();
    assert_eq!(back.tabs.len(), 2);
    assert_eq!(back.active_idx, 1);
    assert_eq!(back.tabs[0].text(), "mov ax, 12\n");
    assert_eq!(back.tabs[0].recording.events.len(), 1, "untitled history kept");
    assert_eq!(back.tabs[1].path.as_deref(), Some("/lab.asm"));
    assert_eq!(back.tabs[1].selection.primary().head, 2);
    assert!(back.tabs.iter().all(|t| !t.is_dirty()));
    assert!(session.histories.contains_key("/lab.asm"));
}

#[test]
fn declined_tabs_lose_unsaved_text_and_missing_files_are_skipped() {
    let mut tabs = TabManager::with_initial("untitled1.asm", "");
    tabs.active_mut().apply_text_replace("secret", 6, true);
    tabs.new_tab("a.asm", Some("/a.asm".into()), "nop\n");
    tabs.active_mut().apply_text_replace("nop\nunsaved\n", 12, true);
    tabs.new_tab("gone.asm", Some("/gone.asm".into()), "x");
    let session = Session::capture(&tabs, &EditorSettings::default(), BTreeMap::new());
    assert_eq!(session.tabs.len(), 2, "dirty untitled tab dropped");
    assert!(!session.to_json().contains("secret"));
    assert!(!session.to_json().contains("unsaved"));
    let back = session
        .restore_tabs(|p| (p == "/a.asm").then(|| "nop\n".to_string()))
        .unwrap();
    assert_eq!(back.tabs.len(), 1);
    assert_eq!(back.tabs[0].text(), "nop\n");
    assert!(session.restore_tabs(|_| None).is_none());
}

#[test]
fn history_is_reused_only_when_the_file_is_unchanged() {
    let mut rec = Recording::new("");
    rec.record_at(0, "", "hlt", Some(3), EditSource::User);
    let v = rec.to_value("a.asm");
    assert!(matching_recording(&v, "hlt").is_some());
    assert!(matching_recording(&v, "hlt\nnop").is_none());
}

#[test]
fn recovery_snapshot_has_only_dirty_tabs() {
    let mut tabs = TabManager::with_initial("a.asm", "x");
    tabs.new_tab("b.asm", None, "");
    tabs.active_mut().apply_text_replace("draft", 5, true);
    let snap = recovery_snapshot(&tabs);
    assert_eq!(snap.len(), 1);
    assert_eq!(snap[0].text.as_deref(), Some("draft"));
}

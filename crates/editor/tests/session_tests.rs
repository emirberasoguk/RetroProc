use std::collections::BTreeMap;

use retroproc_editor::session::{matching_recording, recovery_snapshot};
use retroproc_editor::{EditSource, EditorSettings, Recording, Session, TabManager};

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
    tabs.active_mut().selection = retroproc_editor::Selection::point(2);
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

#[test]
fn recording_folds_oldest_events_when_over_the_event_cap() {
    use retroproc_editor::recording::MAX_EVENTS;
    let mut rec = Recording::new("");
    let mut text = String::new();
    for i in 0..MAX_EVENTS + 5 {
        let before = text.clone();
        text.push('a');
        rec.record_at(i as u64, &before, &text, Some(text.len()), EditSource::User);
    }
    assert!(rec.events.len() <= MAX_EVENTS);
    assert!(rec.events.len() > MAX_EVENTS / 2);
    // The folded start plus the kept events still replays to the current text.
    assert_eq!(rec.text_at(rec.events.len()), text);
    assert_eq!(rec.initial.len() + rec.events.len(), text.len());
}

#[test]
fn recording_folds_when_over_the_byte_cap() {
    use retroproc_editor::recording::MAX_INSERTED_BYTES;
    let mut rec = Recording::new("");
    let mut text = String::new();
    let chunk = "x".repeat(MAX_INSERTED_BYTES / 4);
    for i in 0..6 {
        let before = text.clone();
        text.push_str(&chunk);
        rec.record_at(i, &before, &text, Some(text.len()), EditSource::Paste);
    }
    assert!(rec.events.len() < 6);
    assert_eq!(rec.text_at(rec.events.len()), text);
}

#[test]
fn oversized_recordings_are_refused_on_load() {
    use retroproc_editor::recording::MAX_EVENTS;
    let ev = serde_json::json!({"t_ms":0,"kind":"typed","pos":0,"removed":"","inserted":""});
    let doc = serde_json::json!({
        "format": "emu8086-code-history", "initial_text": "",
        "events": vec![ev; MAX_EVENTS + 1],
    });
    assert!(Recording::from_json(&doc.to_string()).is_err());
}

#[test]
fn stored_histories_keep_the_most_recent_and_drop_oversized() {
    use retroproc_editor::session::{insert_history, MAX_STORED_HISTORIES};
    let mut map = BTreeMap::new();
    for i in 0..MAX_STORED_HISTORIES + 3 {
        let v = Recording::new("x").to_value("t");
        insert_history(&mut map, &format!("f{i:03}"), v);
        // Distinct stamps so eviction order is deterministic.
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(map.len(), MAX_STORED_HISTORIES);
    assert!(!map.contains_key("f000") && !map.contains_key("f002") && map.contains_key("f003"));
    map.insert("bad".into(), serde_json::json!({"format": "emu8086-code-history"}));
    retroproc_editor::session::trim_histories(&mut map);
    assert!(!map.contains_key("bad"));
}

#[test]
fn oversized_files_are_refused_before_reading() {
    use retroproc_editor::recording::MAX_FILE_BYTES;
    let path = std::env::temp_dir().join(format!("emu8086_big_{}.json", std::process::id()));
    let f = std::fs::File::create(&path).unwrap();
    f.set_len(MAX_FILE_BYTES + 1).unwrap(); // sparse, nothing is really written
    let err = retroproc_editor::session::read_capped(&path).unwrap_err();
    std::fs::remove_file(&path).ok();
    assert!(err.contains("too large"));
    assert!(Session::from_json(&" ".repeat(MAX_FILE_BYTES as usize + 1)).is_none());
}

#[test]
fn write_atomic_replaces_and_leaves_no_temp_file() {
    let dir = std::env::temp_dir().join(format!("emu8086-atomic-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.asm");
    retroproc_editor::session::write_atomic(&file, b"old").unwrap();
    retroproc_editor::session::write_atomic(&file, b"new").unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"new");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
        let link = dir.join("link.asm");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        retroproc_editor::session::write_atomic(&link, b"via link").unwrap();
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read(&file).unwrap(), b"via link");
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o640);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

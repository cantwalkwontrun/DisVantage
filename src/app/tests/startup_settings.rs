//! Startup settings with a simulated registry.
use super::*;

fn assert_unrelated_settings_save_ignores_startup(entry: AppResult<Option<String>>) {
    let directory = crate::test_dir::TestDir::new();
    let mut app = application();
    app.dir = directory.path().to_owned();
    store::save(&app.dir, &app.settings).unwrap();
    app.startup_registered = None;
    app.startup_choice_dirty = false;
    let original_startup = app.settings.preferences.start_with_windows;
    let original_dark = app.settings.preferences.dark;
    let path = app.monitors[0].path.clone();
    app.settings_draft.preferences.dark = !original_dark;
    app.settings_draft
        .aliases
        .insert(path.clone(), "Example monitor".into());
    app.settings_draft.fallback = Some(path.clone());
    let (saved, reads, writes) = startup::with_test_registry(entry, || app.save_settings_page());
    assert!(saved);
    assert_eq!(
        (reads, writes),
        (0, 0),
        "Unrelated settings must not access the startup registry"
    );
    let (persisted, _) = store::load(&app.dir).unwrap();
    assert_eq!(persisted.preferences.dark, !original_dark);
    assert_eq!(persisted.preferences.start_with_windows, original_startup);
    assert_eq!(
        persisted.aliases.get(&path).map(String::as_str),
        Some("Example monitor")
    );
    assert_eq!(persisted.fallback.as_deref(), Some(path.as_str()));
    assert_eq!(app.startup_registered, None);
}

fn assert_requested_startup_save_preserves_unusable_entry(entry: AppResult<Option<String>>) {
    let directory = crate::test_dir::TestDir::new();
    let mut app = application();
    app.dir = directory.path().to_owned();
    store::save(&app.dir, &app.settings).unwrap();
    let before = std::fs::read(app.dir.join("settings.json")).unwrap();
    let original = !app.settings.preferences.start_with_windows;
    app.startup_registered = Some(original);
    app.startup_choice = original;
    app.set_startup_choice(!original);
    let new_dark = !app.settings.preferences.dark;
    app.settings_draft.preferences.dark = new_dark;
    let (saved, reads, writes) = startup::with_test_registry(entry, || app.save_settings_page());
    assert!(!saved);
    assert_eq!((reads, writes), (2, 0), "Save and refresh both read");
    assert_eq!(app.startup_registered, None);
    assert_eq!(
        std::fs::read(app.dir.join("settings.json")).unwrap(),
        before
    );
    assert!(
        app.startup_choice_dirty,
        "Failed explicit startup change must remain unsaved"
    );
    app.set_startup_choice(original);
    assert!(!app.startup_choice_dirty);
    let (saved, reads, writes) =
        startup::with_test_registry(Err("Still unavailable".into()), || app.save_settings_page());
    assert!(saved);
    assert_eq!((reads, writes), (0, 0));
    let (persisted, _) = store::load(&app.dir).unwrap();
    assert_eq!(persisted.preferences.dark, new_dark);
    assert_eq!(persisted.preferences.start_with_windows, !original);
}

#[test]
fn tray_startup_click_respects_displayed_state_after_external_change() {
    let directory = crate::test_dir::TestDir::new();
    let mut app = application();
    app.dir = directory.path().to_owned();
    let command = startup::command(&std::env::current_exe().unwrap()).unwrap();
    for displayed in [false, true] {
        app.startup_registered = Some(displayed);
        app.startup_choice = displayed;
        let entry = (!displayed).then(|| command.clone());
        let (_, reads, writes) = startup::with_test_registry(Ok(entry), || {
            app.toggle_preference(tray_menu::Preference::StartWithWindows);
        });
        assert_eq!((reads, writes), (1, 0));
        assert_eq!(app.startup_registered, Some(!displayed));
        assert_eq!(app.startup_choice, !displayed);
        assert!(!app.startup_choice_dirty);
        let (persisted, _) = store::load(&app.dir).unwrap();
        assert_eq!(persisted.preferences.start_with_windows, !displayed);
    }
}

#[test]
fn unrelated_settings_save_succeeds_with_foreign_startup_entry() {
    assert_unrelated_settings_save_ignores_startup(Ok(Some(
        r#""C:\SyntheticOther\DisVantage.exe""#.into(),
    )));
}

#[test]
fn unrelated_settings_save_succeeds_with_unreadable_startup_entry() {
    assert_unrelated_settings_save_ignores_startup(Err(
        "Synthetic unreadable startup entry.".into()
    ));
}

#[test]
fn requested_startup_save_preserves_foreign_entry_and_settings() {
    assert_requested_startup_save_preserves_unusable_entry(Ok(Some(
        r#""C:\SyntheticOther\DisVantage.exe""#.into(),
    )));
}

#[test]
fn requested_startup_save_preserves_unreadable_entry_and_settings() {
    assert_requested_startup_save_preserves_unusable_entry(Err(
        "Synthetic unreadable startup entry.".into(),
    ));
}

#[test]
fn undo_after_registry_change_compares_the_refreshed_value() {
    let mut app = application();
    app.startup_choice = true;
    app.startup_choice_dirty = true;
    app.startup_registered = Some(true);
    app.set_startup_choice(false);
    assert!(app.startup_choice_dirty);
}

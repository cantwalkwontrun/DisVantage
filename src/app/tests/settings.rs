use super::*;

#[test]
fn monitor_alias_focus_stays_with_the_physical_identity_after_hotplug() {
    let ctx = egui::Context::default();
    let mut aliases = std::collections::BTreeMap::from([
        ("A", "Left".to_owned()),
        ("B", "Middle".to_owned()),
        ("C", "Right".to_owned()),
    ]);
    let render = |rows: &[&'static str],
                  aliases: &mut std::collections::BTreeMap<&'static str, String>,
                  input| {
        let mut ids = std::collections::BTreeMap::new();
        let output = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                egui::Grid::new("monitor-name-fields").show(ui, |ui| {
                    for path in rows {
                        ui.label(*path);
                        let response =
                            monitor_alias_editor(ui, path, aliases.get_mut(path).unwrap(), 300.0);
                        ids.insert(*path, response.id);
                        ui.end_row();
                    }
                });
            });
        });
        output.drop_without_applying_deltas();
        ids
    };
    let initial = render(&["A", "B", "C"], &mut aliases, Default::default());
    ctx.memory_mut(|memory| memory.request_focus(initial["B"]));
    let removed = render(&["B", "C"], &mut aliases, Default::default());
    assert_eq!(initial["B"], removed["B"]);
    assert_eq!(initial["C"], removed["C"]);
    let mut input = egui::RawInput::default();
    input.events.push(egui::Event::Text("!".into()));
    render(&["B", "C"], &mut aliases, input);
    assert!(aliases["B"].contains('!'));
    assert_eq!(aliases["C"], "Right");
    let reordered = render(&["C", "B"], &mut aliases, Default::default());
    assert_eq!(initial["B"], reordered["B"]);
    assert_eq!(initial["C"], reordered["C"]);
}
#[test]
fn saving_a_profile_selection_does_not_save_unconfirmed_settings() {
    let mut app = application();
    app.tab = Tab::Settings;
    app.settings_draft.preferences.background = 30;
    assert_eq!(app.live_background(), 30);
    app.tab = Tab::Monitors;
    assert_eq!(app.live_background(), 0);
    app.settings_draft.preferences.confirm_disabling = false;
    app.settings_draft.preferences.apply_on_start = true;
    let directory = crate::test_dir::TestDir::new();
    app.dir = directory.path().to_owned();
    let mut next = app.settings.clone();
    next.selected = "Default".into();
    assert!(app.save_settings(next));
    let (saved, _) = store::load(&app.dir).unwrap();
    assert!(saved.preferences.confirm_disabling);
    assert!(!saved.preferences.apply_on_start);
    assert_eq!(saved.preferences.background, 0);
}
#[test]
fn settings_groups_stack_on_narrow_windows() {
    for width in [448., 540., 608.] {
        let mut app = application();
        let ctx = egui::Context::default();
        Application::configure_egui(&ctx);
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(width, 900.),
                )),
                ..Default::default()
            },
            |ui| app.settings_ui(ui, &ctx),
        );
        let rect = |label| {
            output
                .shapes
                .iter()
                .find_map(|s| label_rect(&s.shape, label))
                .unwrap()
        };
        let window = rect("Window");
        let behaviour = rect("Behaviour");
        if width >= 540. {
            assert_eq!(behaviour.top(), window.top());
            assert!(behaviour.left() > window.right());
        } else {
            assert!(behaviour.top() > rect("Close to notification area").bottom());
        }
        assert!(rect("Confirm before disabling monitors").right() <= width);
        assert!(rect("Save settings").bottom() < rect("Source repository").top());
        output.drop_without_applying_deltas();
    }
}

#[test]
fn opening_settings_leaves_unnamed_monitors_out_of_the_alias_map() {
    let mut app = application();
    let ctx = egui::Context::default();
    Application::configure_egui(&ctx);
    ctx.run_ui(Default::default(), |ui| app.settings_ui(ui, &ctx))
        .drop_without_applying_deltas();
    assert!(app.settings_draft.aliases.is_empty());
}

#[test]
fn diagnostics_renders_empty_loaded_and_error_states_in_both_themes() {
    fn collect_labels(shape: &egui::epaint::Shape, labels: &mut Vec<String>) {
        match shape {
            egui::epaint::Shape::Text(text) => labels.push(text.galley.text().to_owned()),
            egui::epaint::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_labels(shape, labels);
                }
            }
            _ => {}
        }
    }

    for dark in [false, true] {
        for (snapshot, expected) in [
            (Ok(String::new()), "No activity recorded yet."),
            (Ok("Synthetic diagnostic".into()), "Synthetic diagnostic"),
            (Err("Synthetic read error".into()), "Log unavailable"),
        ] {
            let mut app = application();
            app.diagnostics = Some(snapshot);
            let ctx = egui::Context::default();
            Application::set_theme(&ctx, dark);
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(480.0, 320.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| app.diagnostics_ui(ui));
                },
            );
            let mut labels = Vec::new();
            for shape in &output.shapes {
                collect_labels(&shape.shape, &mut labels);
            }
            for label in ["ACTIVITY LOG", "Refresh", "Copy log", "Clear log", expected] {
                assert!(labels.iter().any(|text| text == label), "missing {label}");
            }
            output.drop_without_applying_deltas();
        }
    }
}

#[test]
fn diagnostics_snapshot_stays_cached_until_the_app_logs_a_change() {
    let mut app = application();
    let directory = crate::test_dir::TestDir::new();
    app.dir = directory.path().to_owned();
    let path = app.dir.join("diagnostics.log");
    app.load_diagnostics_if_needed();
    assert_eq!(app.diagnostics.as_ref().unwrap().as_ref().unwrap(), "");
    std::fs::write(&path, "External diagnostic").unwrap();
    app.load_diagnostics_if_needed();
    assert_eq!(app.diagnostics.as_ref().unwrap().as_ref().unwrap(), "");
    app.report("App diagnostic", false);
    app.load_diagnostics_if_needed();
    let contents = app.diagnostics.as_ref().unwrap().as_ref().unwrap();
    assert!(contents.contains("External diagnostic") && contents.contains("App diagnostic"));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn tray_preferences_persist_only_the_requested_setting() {
    let mut app = application();
    let directory = crate::test_dir::TestDir::new();
    app.dir = directory.path().to_owned();
    app.settings_draft.preferences.apply_on_start = true;
    app.settings_draft
        .aliases
        .insert("unsaved".into(), "Unsaved alias".into());
    app.toggle_preference(tray_menu::Preference::Dark);
    let (saved, _) = store::load(&app.dir).unwrap();
    assert!(!saved.preferences.dark);
    assert!(!saved.preferences.apply_on_start);
    assert!(saved.aliases.is_empty());
    assert!(!app.settings_draft.preferences.dark);
    assert!(app.settings_draft.preferences.apply_on_start);
    assert!(app.settings_draft.aliases.contains_key("unsaved"));
    app.settings.preferences.apply_on_start = true;
    app.startup_pending = true;
    app.toggle_preference(tray_menu::Preference::ApplyOnStart);
    assert!(!app.startup_pending);
    app.startup_pending = true;
    app.busy = true; // Don't start a real hardware scan in this test.
    app.manual_refresh(&egui::Context::default());
    assert!(!app.startup_pending);
}
#[test]
fn tray_theme_and_window_settings_apply_immediately_during_a_scan() {
    let mut app = application();
    let directory = crate::test_dir::TestDir::new();
    app.dir = directory.path().to_owned();
    app.tab = Tab::Settings;
    app.busy = true;
    app.settings_draft
        .aliases
        .insert("pending".into(), "Unsaved".into());
    let ctx = egui::Context::default();
    let output = ctx.run_ui(Default::default(), |_ui| {
        for preference in [
            tray_menu::Preference::Dark,
            tray_menu::Preference::AlwaysOnTop,
            tray_menu::Preference::ConfirmDisabling,
        ] {
            app.handle_tray_event(tray::TrayEvent::Toggle(preference), &ctx);
        }
    });
    assert!(!app.settings.preferences.dark);
    assert!(!app.settings_draft.preferences.dark);
    assert!(!ctx.global_style().visuals.dark_mode);
    assert!(app.settings.preferences.always_on_top);
    assert!(app.settings_draft.preferences.always_on_top);
    assert!(!app.settings.preferences.confirm_disabling);
    assert!(!app.settings_draft.preferences.confirm_disabling);
    assert_eq!(app.live_preferences, Some((false, true)));
    let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
    assert!(commands.iter().any(|command| matches!(
        command,
        egui::ViewportCommand::SetTheme(egui::SystemTheme::Light)
    )));
    assert!(commands.iter().any(|command| matches!(
        command,
        egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop)
    )));
    output.drop_without_applying_deltas();
    let (saved, _) = store::load(&app.dir).unwrap();
    assert!(!saved.preferences.dark);
    assert!(saved.preferences.always_on_top);
    assert!(saved.aliases.is_empty());
    assert!(app.settings_draft.aliases.contains_key("pending"));
    assert!(app.busy);
}

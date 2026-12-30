use super::*;

#[test]
fn quarantine_blocks_apply_but_not_read_only_save_preflight() {
    let mut app = application();
    let save = PreflightAction::Save {
        name: "Example".into(),
        primary: None,
        baseline: Default::default(),
    };
    let apply = PreflightAction::Apply {
        name: "Example".into(),
        targets: Default::default(),
        primary: None,
        baseline: Default::default(),
    };
    app.quarantined = true;
    assert!(app.preflight_allowed(&save));
    assert!(!app.preflight_allowed(&apply));
    app.quarantined = false;
    app.busy = true;
    assert!(!app.preflight_allowed(&save));
    app.busy = false;
    app.reliable = false;
    assert!(!app.preflight_allowed(&save));
}

#[test]
fn preflight_preserves_disabled_names_but_drops_disconnected_devices() {
    let mut app = application();
    app.monitors[0].geometry = Some(Geometry {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
        rotation: 1,
    });
    connect_disabled_display(&mut app);
    app.monitors[1].name = "Studio panel".into();
    let mut fresh = app.monitors.clone();
    fresh[1].name = "Connected monitor".into();
    fresh[1].device.clear();
    fresh[1].geometry = None;
    let path = fresh[1].path.clone();
    app.settings.order = vec![path.clone()];
    // The dialog was cancelled while the query ran: only update inventory.
    let action = PreflightAction::Save {
        name: "Draft".into(),
        primary: None,
        baseline: active_geometry(&fresh).unwrap(),
    };
    app.tx
        .send(WorkerEvent::Checked(action, Ok(fresh)))
        .unwrap();
    let ctx = egui::Context::default();
    app.events(&ctx);
    assert_eq!(app.monitors[0].path, path);
    assert_eq!(app.monitors[0].name, "Studio panel");
    let remaining = vec![app.monitors[1].clone()];
    app.tx.send(WorkerEvent::Detected(Ok(remaining))).unwrap();
    app.events(&ctx);
    assert_eq!(app.monitors.len(), 1);
    assert_ne!(app.monitors[0].path, path);
}

#[test]
fn profile_dialog_controls_stay_visible_on_small_desktops() {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(480., 300.));
    for action in ["Apply", "Save profile", "Delete profile"] {
        let ctx = egui::Context::default();
        Application::configure_egui(&ctx);
        let mut app = application();
        let base = app.monitors[0].clone();
        app.monitors = (0..40)
            .map(|i| Monitor {
                path: format!("SCREEN-{i}"),
                name: format!("{} {i}", "Panel".repeat(20)),
                active: true,
                ..base.clone()
            })
            .collect();
        match action {
            "Apply" => app.pending = Some(BTreeSet::from([app.monitors[0].path.clone()])),
            "Save profile" => {
                app.save_dialog = true;
                app.save_name = "W".repeat(100);
                app.save_primary = Some(app.monitors[0].path.clone());
                app.reliable = false;
            }
            _ => app.delete_profile = Some("W".repeat(100)),
        }
        let render = |app: &mut Application| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |_| app.dialogs(&ctx),
            )
        };
        for _ in 0..3 {
            render(&mut app).drop_without_applying_deltas();
        }
        let mut out = render(&mut app);
        out.textures_delta.clear();
        for label in [action, "Cancel"] {
            let rect = out
                .shapes
                .iter()
                .find_map(|s| label_rect(&s.shape, label))
                .unwrap_or_else(|| panic!("missing {label} for {action}"));
            assert!(screen.contains_rect(rect), "{action} {label}: {rect:?}");
        }
    }
}

#[test]
fn failed_checks_retain_choices_and_retry_only_detects() {
    for saving in [true, false] {
        let mut app = application();
        app.dir = PathBuf::from("NUL");
        app.monitors[0].geometry = Some(Geometry {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            rotation: 1,
        });
        let ctx = egui::Context::default();
        let baseline = active_geometry(&app.monitors).unwrap();
        let targets = active_set(&app.monitors);
        let profiles = app.settings.profiles.clone();
        let action = if saving {
            app.save_dialog = true;
            app.save_name = "Draft".into();
            app.save_primary = Some(app.monitors[0].path.clone());
            PreflightAction::Save {
                name: app.save_name.clone(),
                primary: app.save_primary.clone(),
                baseline,
            }
        } else {
            app.pending = Some(targets.clone());
            app.pending_name = "Work".into();
            PreflightAction::Apply {
                targets: targets.clone(),
                name: app.pending_name.clone(),
                primary: None,
                baseline,
            }
        };
        app.busy = true;
        app.tx
            .send(WorkerEvent::Checked(action, Err("temporary error".into())))
            .unwrap();
        app.events(&ctx);
        assert!(!app.reliable && !app.busy);
        let retry_visible = |app: &mut Application| {
            let render = |app: &mut Application| {
                let mut output = ctx.run_ui(Default::default(), |_| app.dialogs(&ctx));
                output.textures_delta.clear();
                output
            };
            let _ = render(app);
            render(app)
                .shapes
                .iter()
                .any(|s| label_rect(&s.shape, "Retry detection").is_some())
        };
        assert!(retry_visible(&mut app));
        app.tx
            .send(WorkerEvent::Detected(Ok(app.monitors.clone())))
            .unwrap();
        app.events(&ctx);
        assert!(app.reliable && !app.busy && !retry_visible(&mut app));
        assert_eq!(app.settings.profiles, profiles);
        if saving {
            assert!(app.save_dialog);
            assert_eq!(app.save_name, "Draft");
            assert_eq!(app.save_primary.as_ref(), Some(&app.monitors[0].path));
        } else {
            assert_eq!(app.pending, Some(targets));
            assert_eq!(app.pending_name, "Work");
        }
    }
}

#[test]
fn save_preflight_rejects_changed_display_geometry() {
    let mut app = application();
    app.dir = PathBuf::from("NUL");
    app.monitors[0].geometry = Some(Geometry {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
        rotation: 1,
    });
    app.save_dialog = true;
    app.save_name = "Work".into();
    app.save_primary = Some(app.monitors[0].path.clone());
    let baseline = active_geometry(&app.monitors).unwrap();
    let mut changed = app.monitors.clone();
    changed[0].geometry.as_mut().unwrap().rotation = 2;
    app.busy = true;
    app.tx
        .send(WorkerEvent::Checked(
            PreflightAction::Save {
                name: app.save_name.clone(),
                primary: app.save_primary.clone(),
                baseline,
            },
            Ok(changed),
        ))
        .unwrap();
    app.events(&egui::Context::default());
    assert!(app.save_dialog);
    assert!(app.status.contains("changed"));
    assert!(app.settings.profiles[0].primary.is_none());
    assert!(!app.busy);
}

#[test]
fn apply_preflight_rejects_unapproved_display() {
    let mut app = application();
    app.dir = PathBuf::from("NUL");
    app.monitors[0].geometry = Some(Geometry {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
        rotation: 1,
    });
    let baseline = active_geometry(&app.monitors).unwrap();
    let targets = active_set(&app.monitors);
    app.pending = Some(targets.clone());
    app.pending_name = "Work".into();
    let mut changed = app.monitors.clone();
    let mut extra = changed[0].clone();
    extra.path = r"\\?\DISPLAY#MODEL#B#{GUID}".into();
    extra.geometry.as_mut().unwrap().x = 1920;
    changed.push(extra);
    app.busy = true;
    app.tx
        .send(WorkerEvent::Checked(
            PreflightAction::Apply {
                targets,
                name: "Work".into(),
                primary: None,
                baseline,
            },
            Ok(changed),
        ))
        .unwrap();
    app.events(&egui::Context::default());
    assert!(app.pending.is_none());
    assert!(!app.busy);
    assert!(app.status.contains("changed"));
    assert_eq!(app.monitors.len(), 2);
}

#[test]
fn confirmation_captures_profile_primary_with_target_set() {
    let mut app = application();
    app.settings.preferences.confirm_disabling = true;
    let selected = app.monitors[0].path.clone();
    let other = r"\\?\DISPLAY#MODEL#B#{GUID}".to_owned();
    app.monitors.push(Monitor {
        path: other,
        name: String::new(),
        device: String::new(),
        active: true,
        geometry: None,
    });
    let targets = BTreeSet::from([selected.clone()]);
    app.request(
        targets.clone(),
        "Work".into(),
        Some(selected.clone()),
        &egui::Context::default(),
    );
    assert_eq!(app.pending, Some(targets));
    assert_eq!(app.pending_primary, Some(selected));
    assert!(!app.busy);
}

#[test]
fn primary_only_mismatch_enables_apply() {
    let mut app = application();
    let primary = app.monitors[0].path.clone();
    let other = r"\\?\DISPLAY#MODEL#B#{GUID}".to_owned();
    app.monitors[0].geometry = Some(Geometry {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
        rotation: 1,
    });
    app.monitors.push(Monitor {
        path: other.clone(),
        name: String::new(),
        device: String::new(),
        active: true,
        geometry: Some(Geometry {
            x: 1920,
            y: 0,
            width: 1920,
            height: 1080,
            rotation: 1,
        }),
    });
    app.settings.profiles[0].targets.insert(other.clone());
    app.settings.profiles[0].primary = Some(other);
    assert!(app.can_apply());
    app.settings.profiles[0].primary = Some(primary);
    assert!(!app.can_apply());
    app.settings.profiles[0].primary = None;
    assert!(!app.can_apply());
}

#[test]
fn profile_preview_describes_changes_and_never_shows_hardware_ids() {
    let mut app = application();
    let first = app.monitors[0].path.clone();
    app.monitors[0].geometry = Some(Geometry {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
        rotation: 1,
    });
    app.settings.aliases.insert(first.clone(), "Desk".into());
    let path = app.settings.profiles[1]
        .targets
        .iter()
        .find(|p| **p != first)
        .unwrap()
        .clone();
    let targets = BTreeSet::from([path.clone()]);
    assert_eq!(
        app.profile_changes(&targets, Some(&path)),
        ["Reconnect: Unavailable display"]
    );
    app.settings.aliases.insert(path.clone(), "TV".into());
    assert_eq!(
        app.profile_changes(&targets, Some(&path)),
        ["Reconnect: TV"]
    );
    connect_disabled_display(&mut app);
    assert_eq!(
        app.profile_changes(&targets, Some(&path)),
        ["Disable: Desk", "Enable: TV", "Main display: TV"]
    );
    assert!(
        app.profile_changes(&BTreeSet::from([first.clone()]), Some(&first))
            .is_empty()
    );
    app.monitors[1].active = true;
    assert_eq!(
        app.profile_changes(&active_set(&app.monitors), Some(&path)),
        ["Main display: TV"]
    );
}

#[test]
fn preview_uses_fallback_only_when_the_current_main_is_disabled() {
    let mut app = application();
    app.monitors[0].geometry = Some(Geometry {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
        rotation: 1,
    });
    connect_disabled_display(&mut app);
    let tv = app.monitors[1].path.clone();
    let projector = r"\\?\DISPLAY#MODEL#C#{GUID}".to_owned();
    app.monitors.push(Monitor {
        path: projector.clone(),
        name: "Projector".into(),
        ..app.monitors[1].clone()
    });
    app.monitors[1].name = "TV".into();
    app.settings.fallback = Some(tv.clone());
    let mut targets = BTreeSet::from([tv, projector.clone()]);
    assert_eq!(app.profile_changes(&targets, None)[3], "Main display: TV");
    assert_eq!(
        app.profile_changes(&targets, Some(&projector))[3],
        "Main display: Projector"
    );
    let desk = app.monitors[0].path.clone();
    targets.insert(desk.clone());
    assert_eq!(app.profile_changes(&targets, None).len(), 2);
    targets.remove(&desk);
    app.settings.fallback = Some(desk);
    assert_eq!(
        app.profile_changes(&targets, None)[3],
        "Main display: Windows chooses"
    );
    targets.remove(&projector);
    assert_eq!(app.profile_changes(&targets, None)[2], "Main display: TV");
}

#[test]
fn profile_hint_never_prompts_for_a_disabled_apply_button() {
    let mut app = application();
    let palette = theme::Palette::new(true);
    assert_eq!(app.profile_hint(palette).0, "Current profile");
    app.settings.selected = "Default".into();
    assert!(!app.can_apply());
    assert_eq!(app.profile_hint(palette).0, "Reconnect missing displays");
    connect_disabled_display(&mut app);
    assert!(app.can_apply());
    assert!(app.profile_hint(palette).0.contains("Click Apply"));
    app.quarantined = true;
    assert_eq!(app.profile_hint(palette).0, "Display changes locked");
    app.quarantined = false;
    app.settings.profiles.clear();
    assert!(app.profile_hint(palette).0.contains("Save current set"));
    app.storage_ok = false;
    assert_eq!(app.profile_hint(palette).0, "Settings unavailable");
}

#[test]
fn profile_strip_keeps_apply_visible_with_long_names() {
    for width in [448.0, 608.0] {
        let ctx = egui::Context::default();
        Application::configure_egui(&ctx);
        let mut app = application();
        app.settings.selected = "W".repeat(100);
        app.settings.profiles[0].name = app.settings.selected.clone();
        let output = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(width);
            let right = ui.max_rect().right();
            app.profile_strip(ui, &ctx);
            assert!(ui.min_rect().right() <= right + 1.0);
        });
        let centre = |label: &str| {
            output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::epaint::Shape::Text(text) if text.galley.text() == label => {
                        Some(text.pos.y + text.galley.size().y / 2.0)
                    }
                    _ => None,
                })
                .unwrap()
        };
        let offset = centre("Current profile") - centre("Apply profile");
        if width > 600.0 {
            assert!(offset.abs() < 2.0);
        } else {
            assert!(offset > 12.0);
        }
        output.drop_without_applying_deltas();
    }
}

#[test]
fn apply_availability_tracks_membership_busy_state_and_detection_failures() {
    let mut app = application();
    connect_disabled_display(&mut app);
    assert!(!app.can_apply());
    app.settings.selected = "Default".into();
    assert!(app.can_apply());
    app.busy = true;
    assert!(!app.can_apply());
    app.busy = false;
    assert!(app.can_apply());
    app.reliable = false;
    assert!(!app.can_apply());
    app.reliable = true;
    assert!(app.can_apply());
    app.quarantined = true;
    assert!(!app.can_apply());
}
#[test]
fn profile_deletion_uses_the_captured_name_not_the_current_selection() {
    let mut app = application();
    let directory = crate::test_dir::TestDir::new();
    app.dir = directory.path().to_owned();
    app.delete_profile = Some("Work".into());
    app.settings.selected = "Default".into();
    let captured_name = app.delete_profile.clone().unwrap();
    assert!(app.delete_saved_profile(&captured_name));
    assert_eq!(app.settings.selected, "Default");
    assert_eq!(app.settings.profiles.len(), 1);
    assert_eq!(app.settings.profiles[0].name, "Default");
    let (saved, _) = store::load(&app.dir).unwrap();
    assert_eq!(saved.profiles[0].name, "Default");
}
#[test]
fn failed_saves_do_not_change_the_selected_or_stored_profiles() {
    let mut app = application();
    // A regular file cannot be used as the settings directory.
    app.dir = std::env::current_exe().unwrap();
    let previous = serde_json::to_string(&app.settings).unwrap();
    let mut next = app.settings.clone();
    next.profiles.clear();
    next.selected = "Default".into();
    assert!(!app.save_settings(next));
    assert_eq!(serde_json::to_string(&app.settings).unwrap(), previous);
    assert!(app.error);
}

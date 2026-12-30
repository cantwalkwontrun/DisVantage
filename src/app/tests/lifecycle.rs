use super::*;

#[test]
fn display_changes_are_debounced_and_deferred_without_idle_polling() {
    let mut app = application();
    app.display_notifications = true;
    app.last_scan = Instant::now() - MONITOR_SCAN_INTERVAL;
    assert_eq!(app.monitor_scan_delay(Instant::now()), None);
    assert_eq!(app.background_wake_delay(), None);
    let now = Instant::now();
    app.note_display_change(now);
    assert_eq!(app.monitor_scan_delay(now), Some(DISPLAY_CHANGE_SETTLE));
    app.note_display_change(now + Duration::from_millis(100));
    let due = now + Duration::from_millis(100) + DISPLAY_CHANGE_SETTLE;
    assert_eq!(app.monitor_scan_delay(due), Some(Duration::ZERO));
    app.busy = true;
    assert_eq!(app.monitor_scan_delay(due), None);
    app.tx
        .send(WorkerEvent::Detected(Ok(app.monitors.clone())))
        .unwrap();
    app.events(&egui::Context::default());
    assert!(!app.busy);
    assert_eq!(app.display_change_due, Some(due));
    app.save_dialog = true;
    assert_eq!(app.monitor_scan_delay(due), None);
    app.save_dialog = false;
    app.display_off_due = Some(due);
    assert_eq!(app.monitor_scan_delay(due), None);
    app.display_off_due = None;
    assert_eq!(app.monitor_scan_delay(due), Some(Duration::ZERO));
    assert_eq!(app.display_change_due, Some(due));
    app.close_when_done = true;
    app.note_display_change(due);
    assert_eq!(app.display_change_due, Some(due));
    assert_eq!(app.monitor_scan_delay(due), None);
}

#[test]
fn detection_failures_retry_a_bounded_number_of_times() {
    let mut app = application();
    app.startup_pending = true;
    app.dir = PathBuf::from("NUL");
    app.display_notifications = true;
    let ctx = egui::Context::default();
    for failure in 1..=5 {
        app.busy = true;
        app.display_change_due = None;
        app.tx
            .send(WorkerEvent::Detected(Err(
                "Synthetic detection failure".into()
            )))
            .unwrap();
        app.events(&ctx);
        assert_eq!(app.detection_failures, failure);
        assert_eq!(app.startup_pending, failure <= 3);
        assert_eq!(app.display_change_due.is_some(), failure <= 3);
        assert!(!app.reliable);
    }
    app.note_display_change(Instant::now());
    assert_eq!(app.detection_failures, 0);
    app.display_change_due = None;
    app.tx
        .send(WorkerEvent::Detected(Ok(app.monitors.clone())))
        .unwrap();
    app.events(&ctx);
    assert!(app.reliable);
    assert_eq!(app.detection_failures, 0);
    assert_eq!(app.monitor_scan_delay(Instant::now()), None);
}

#[test]
fn display_sleep_deadline_wins_over_periodic_scan_and_runs_once() {
    let mut app = application();
    let ctx = egui::Context::default();
    app.last_scan = Instant::now() - Duration::from_secs(30);
    app.turn_off_displays(&ctx);
    let deadline = app.display_off_due.unwrap();
    assert!(app.background_wake_delay().unwrap() > Duration::from_millis(500));
    app.background_logic(&ctx);
    assert!(
        !app.busy,
        "Periodic detection must not interrupt the countdown"
    );
    app.process_display_off(deadline - Duration::from_millis(1), &ctx, || {
        panic!("Sleep ran before its deadline")
    });
    assert_eq!(app.display_off_due, Some(deadline));
    app.display_off_due = Some(Instant::now() - Duration::from_millis(1));
    app.background_logic(&ctx);
    assert!(!app.busy, "A due scan must not consume a due sleep request");
    let mut calls = 0;
    app.process_display_off(Instant::now(), &ctx, || {
        calls += 1;
        Ok(())
    });
    assert_eq!(calls, 1);
    assert!(app.display_off_due.is_none());
    app.process_display_off(Instant::now(), &ctx, || panic!("Sleep ran twice"));
}

#[test]
fn display_sleep_cancellation_and_failure_are_explicit() {
    let ctx = egui::Context::default();
    for state in 0..3 {
        let mut app = application();
        app.dir = PathBuf::from("NUL");
        app.display_off_due = Some(Instant::now() - Duration::from_millis(1));
        app.busy = state == 0;
        app.save_dialog = state == 1;
        app.close_when_done = state == 2;
        app.process_display_off(Instant::now(), &ctx, || {
            panic!("Sleep must not interrupt another action or shutdown")
        });
        assert!(app.display_off_due.is_none());
        if state < 2 {
            assert!(app.status.contains("cancelled"));
        }
    }
    let mut app = application();
    app.dir = PathBuf::from("NUL");
    app.display_off_due = Some(Instant::now());
    app.process_display_off(Instant::now(), &ctx, || {
        Err("Synthetic power request failure".into())
    });
    assert!(app.error);
    assert_eq!(app.status, "Synthetic power request failure");
}

#[test]
fn tray_display_sleep_uses_the_same_delayed_guarded_action() {
    let mut app = application();
    let before = active_set(&app.monitors);
    let ctx = egui::Context::default();
    app.handle_tray_event(tray::TrayEvent::TurnOffDisplays, &ctx);
    let deadline = app.display_off_due.unwrap();
    let remaining = deadline.saturating_duration_since(Instant::now());
    assert!(remaining > Duration::from_secs(1));
    assert!(remaining <= Duration::from_secs(2));
    assert_eq!(active_set(&app.monitors), before);
    app.handle_tray_event(tray::TrayEvent::TurnOffDisplays, &ctx);
    assert_eq!(app.display_off_due, Some(deadline));
    for blocked in 0..3 {
        app.display_off_due = None;
        app.busy = blocked == 0;
        app.save_dialog = blocked == 1;
        app.exit = blocked == 2;
        app.handle_tray_event(tray::TrayEvent::TurnOffDisplays, &ctx);
        assert!(app.display_off_due.is_none());
    }
}

#[test]
fn slow_scan_schedules_next_scan_from_completion() {
    let mut app = application();
    app.busy = true;
    app.last_scan = Instant::now() - Duration::from_secs(30);
    app.tx
        .send(WorkerEvent::Detected(Ok(app.monitors.clone())))
        .unwrap();
    let ctx = egui::Context::default();
    let _ = ctx.run_logic(&hidden_input(), |ctx| app.background_logic(ctx));
    assert!(!app.busy);
    assert!(app.last_scan.elapsed() < Duration::from_secs(1));
}

#[test]
fn close_to_tray_does_not_exit_during_a_background_scan() {
    assert_eq!(close_action(true, true), CloseAction::Hide);
    assert_eq!(close_action(true, false), CloseAction::Hide);
    assert_eq!(close_action(false, true), CloseAction::Wait);
    assert_eq!(close_action(false, false), CloseAction::Exit);
}

#[test]
fn daily_checks_are_opt_in_and_use_a_deadline() {
    let mut app = application();
    app.display_notifications = true;
    app.status_expires = None;
    app.updates.next = Some(Instant::now() + Duration::from_secs(3600));
    assert!(!app.settings.preferences.check_updates_daily);
    assert_eq!(app.background_wake_delay(), None);
    app.settings.preferences.check_updates_daily = true;
    let delay = app.background_wake_delay().unwrap().as_secs();
    assert!((3598..=3600).contains(&delay));
}

#[test]
fn automatic_install_requires_explicit_opt_in_and_idle_state() {
    let mut app = application();
    assert!(!app.settings.preferences.install_updates_in_tray);
    app.settings.preferences.check_updates_daily = true;
    app.settings_draft = app.settings.clone();
    assert!(!app.auto_install_allowed());
    app.settings.preferences.install_updates_in_tray = true;
    app.settings_draft = app.settings.clone();
    assert!(app.auto_install_allowed());
    let blocks: [fn(&mut Application); 13] = [
        |a| a.busy = true,
        |a| a.quarantined = true,
        |a| a.storage_ok = false,
        |a| a.startup_pending = true,
        |a| a.display_off_due = Some(Instant::now()),
        |a| a.display_change_due = Some(Instant::now()),
        |a| a.updates.manual = true,
        |a| a.updates.error = Some("failed"),
        |a| a.settings_draft.preferences.dark = !a.settings.preferences.dark,
        |a| a.save_dialog = true,
        |a| a.reliable = false,
        |a| a.close_when_done = true,
        |a| a.startup_choice_dirty = true,
    ];
    for block in blocks {
        let mut candidate = application();
        candidate.settings = app.settings.clone();
        candidate.settings_draft = app.settings.clone();
        block(&mut candidate);
        assert!(!candidate.auto_install_allowed());
    }
}

#[test]
fn update_preview_allows_passive_detection_but_blocks_display_changes() {
    let mut app = application();
    app.updates.open = true;
    app.display_change_due = Some(Instant::now());
    assert_eq!(app.monitor_scan_delay(Instant::now()), Some(Duration::ZERO));
    assert!(!app.can_apply());
    let (_tx, rx) = mpsc::channel();
    app.updates.installing = Some(rx);
    assert_eq!(app.monitor_scan_delay(Instant::now()), None);
}

#[test]
fn reopening_during_background_install_shows_progress() {
    let mut app = application();
    let ctx = egui::Context::default();
    let (_tx, rx) = mpsc::channel();
    app.updates.installing = Some(rx);
    app.updates.ready = Some(updates::test_release());
    assert!(app.modal_active());
    assert!(!app.updates.open);
    let output = ctx.run_ui(Default::default(), |_| app.update_dialog(&ctx));
    output.drop_without_applying_deltas();
    assert!(app.updates.open);
}

#[test]
fn install_blocks_exit_and_display_changes_until_completion() {
    let mut app = application();
    let ctx = egui::Context::default();
    let (tx, rx) = mpsc::channel();
    app.updates.installing = Some(rx);
    app.updates.open = true;
    app.handle_tray_event(tray::TrayEvent::Exit, &ctx);
    app.handle_tray_event(tray::TrayEvent::TurnOffDisplays, &ctx);
    assert!(!app.exit && app.display_off_due.is_none());
    assert!(!app.can_apply());
    tx.send(Ok(())).unwrap();
    app.update_events(&ctx);
    assert!(app.exit);
}

#[test]
fn hidden_logic_drains_worker_results_without_building_a_ui_pass() {
    let mut app = application();
    app.busy = true;
    app.reliable = false;
    app.tx
        .send(WorkerEvent::Detected(Ok(app.monitors.clone())))
        .unwrap();
    let ctx = egui::Context::default();
    let mut frame = eframe::Frame::_new_kittest();
    let before = ctx.cumulative_pass_nr();
    let _ = ctx.run_logic(&hidden_input(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut frame);
    });
    assert!(!app.busy);
    assert!(app.reliable);
    assert_eq!(ctx.cumulative_pass_nr(), before);
    assert_eq!(ctx.input(|input| input.viewport().visible()), Some(false));
}

#[test]
fn native_close_precedes_followup_work_in_the_completion_frame() {
    for completed_apply in [false, true] {
        let mut app = application();
        app.dir = PathBuf::from("NUL");
        app.settings.preferences.minimise_to_tray = false;
        app.busy = completed_apply;
        app.last_scan = Instant::now() - Duration::from_secs(30);
        if completed_apply {
            app.tx
                .send(WorkerEvent::Applied(display::ApplyOutcome {
                    message: "Synthetic transaction result".into(),
                    quarantined: false,
                    success: true,
                }))
                .unwrap();
        }
        let mut input = hidden_input();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        let ctx = egui::Context::default();
        let mut frame = eframe::Frame::_new_kittest();
        let _ = ctx.run_logic(&input, |ctx| {
            eframe::App::logic(&mut app, ctx, &mut frame);
        });
        assert!(app.exit);
        assert!(!app.busy);
        assert!(!app.can_apply());
    }
}

#[test]
fn exit_after_apply_waits_for_result_without_starting_a_scan() {
    for (success, quarantined) in [(true, false), (false, false), (false, true)] {
        let mut app = application();
        app.dir = PathBuf::from("NUL");
        app.busy = true;
        app.last_scan = Instant::now() - Duration::from_secs(30);
        let ctx = egui::Context::default();
        app.handle_tray_event(tray::TrayEvent::Exit, &ctx);
        assert!(app.close_when_done);
        assert!(!app.exit);
        assert!(app.busy);
        app.tx
            .send(WorkerEvent::Applied(display::ApplyOutcome {
                message: "Synthetic transaction result".into(),
                quarantined,
                success,
            }))
            .unwrap();
        app.events(&ctx);
        assert!(app.exit);
        assert!(!app.busy);
        assert_eq!(app.quarantined, quarantined);
        assert_eq!(app.error, !success);
        assert_eq!(app.background_wake_delay(), None);
    }
}

#[test]
fn queued_commands_are_ignored_after_shutdown_begins() {
    for waiting in [false, true] {
        let mut app = application();
        connect_disabled_display(&mut app);
        app.dir = PathBuf::from("NUL");
        app.settings.selected = "Default".into();
        assert!(app.can_apply());
        if waiting {
            app.close_when_done = true;
        } else {
            app.handle_tray_event(tray::TrayEvent::Exit, &egui::Context::default());
        }
        assert!(app.shutting_down());
        assert!(!app.can_apply());
        let dark = app.settings.preferences.dark;
        let status = app.status.clone();
        let ctx = egui::Context::default();
        for event in [
            tray::TrayEvent::Apply,
            tray::TrayEvent::Refresh,
            tray::TrayEvent::SaveProfile,
            tray::TrayEvent::SelectProfile("Work".into()),
            tray::TrayEvent::Settings,
            tray::TrayEvent::Diagnostics,
            tray::TrayEvent::Toggle(tray_menu::Preference::Dark),
        ] {
            app.handle_tray_event(event, &ctx);
        }
        // Incomplete synthetic geometry guarantees this test cannot reach
        // a native apply, even if a future change drops the request guard.
        let profile = app.settings.profile().unwrap().clone();
        app.request(profile.targets, profile.name, profile.primary, &ctx);
        assert!(!app.busy);
        assert!(!app.save_dialog);
        assert!(app.pending.is_none());
        assert_eq!(app.settings.selected, "Default");
        assert_eq!(app.settings.preferences.dark, dark);
        assert_eq!(app.tab, Tab::Monitors);
        assert_eq!(app.status, status);
    }
}

#[test]
fn hidden_exit_waits_for_the_worker_and_does_not_start_another_scan() {
    let mut app = application();
    app.busy = true;
    app.close_when_done = true;
    app.last_scan = Instant::now() - Duration::from_secs(30);
    let ctx = egui::Context::default();
    let mut frame = eframe::Frame::_new_kittest();
    let _ = ctx.run_logic(&hidden_input(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut frame);
    });
    assert!(!app.exit);
    app.tx
        .send(WorkerEvent::Detected(Ok(app.monitors.clone())))
        .unwrap();
    let output = ctx.run_logic(&hidden_input(), |ctx| {
        eframe::App::logic(&mut app, ctx, &mut frame);
    });
    assert!(app.exit);
    assert!(!app.busy);
    assert_eq!(app.background_wake_delay(), None);
    assert!(
        output.viewport_commands[&egui::ViewportId::ROOT]
            .iter()
            .any(|command| { matches!(command, egui::ViewportCommand::Close) })
    );
}

#[test]
fn status_expiry_does_not_clear_newer_messages() {
    let mut app = application();
    let ctx = egui::Context::default();
    app.status = "Old message".into();
    app.status_expires = Some(Instant::now() - Duration::from_millis(1));
    app.background_logic(&ctx);
    assert!(app.status.is_empty());
    assert!(app.status_expires.is_none());
    app.status = "New error".into();
    app.error = true;
    app.status_expires = Some(Instant::now() + Duration::from_secs(15));
    app.background_logic(&ctx);
    assert_eq!(app.status, "New error");
    assert!(app.error);
}

#[test]
fn pressing_cancel_on_the_deadline_prevents_sleep() {
    let mut app = application();
    let ctx = egui::Context::default();
    app.turn_off_displays(&ctx);
    let due = app.display_off_due.unwrap();
    let pos = egui::pos2(120., 80.);
    app.footer_runner.cancel_rect = Some(egui::Rect::from_center_size(pos, Vec2::splat(30.)));
    let raw = egui::RawInput {
        events: vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        }],
        ..Default::default()
    };
    ctx.run_ui(raw, |_| {
        app.process_display_off(due, &ctx, || panic!("cancelled"))
    })
    .drop_without_applying_deltas();
    assert!(app.display_off_due.is_none());
}
#[test]
fn escape_cancels_sleep_even_on_the_deadline_frame() {
    let mut app = application();
    let ctx = egui::Context::default();
    app.turn_off_displays(&ctx);
    let due = app.display_off_due.unwrap();
    let raw = egui::RawInput {
        events: vec![key_press(egui::Key::Escape)],
        ..Default::default()
    };
    ctx.run_ui(raw, |_| {
        app.process_display_off(due, &ctx, || panic!("Escape must prevent display sleep"));
    })
    .drop_without_applying_deltas();
    assert!(app.display_off_due.is_none());
    assert!(app.status.contains("cancelled"));
    assert!(app.status_expires.is_some());
}

#[test]
fn display_countdown_schedules_an_intermediate_wake() {
    let mut app = application();
    app.busy = true;
    app.display_off_due = Some(Instant::now() + Duration::from_secs(2));
    let delay = app.background_wake_delay().unwrap();
    assert!(delay <= Duration::from_secs(1));
    assert!(delay > Duration::from_millis(500));
    app.display_off_due = Some(Instant::now() + Duration::from_millis(300));
    let delay = app.background_wake_delay().unwrap();
    assert!(delay <= Duration::from_millis(300));
    assert!(delay >= MIN_BACKGROUND_WAKE);
}

#[test]
fn idle_background_wakes_follow_deadlines_not_continuous_repainting() {
    let mut app = application();
    let delay = app.background_wake_delay().unwrap();
    assert!(delay > Duration::from_secs(2));
    assert!(delay <= MONITOR_SCAN_INTERVAL);
    app.busy = true;
    assert_eq!(app.background_wake_delay(), None);
    app.busy = false;
    app.save_dialog = true;
    assert_eq!(app.background_wake_delay(), None);
    app.save_dialog = false;
    app.last_scan = Instant::now() - MONITOR_SCAN_INTERVAL;
    assert_eq!(app.background_wake_delay(), Some(MIN_BACKGROUND_WAKE));
}
#[test]
fn missing_tray_keeps_the_window_from_being_hidden() {
    let app = application();
    assert!(app.settings.preferences.minimise_to_tray);
    assert!(!app.tray_available());
    assert_eq!(
        close_action(
            app.settings.preferences.minimise_to_tray && app.tray_available(),
            false,
        ),
        CloseAction::Exit,
    );
}
#[test]
fn tray_actions_cannot_replace_a_pending_modal_operation() {
    let mut app = application();
    let ctx = egui::Context::default();
    for modal in 0..3 {
        app.save_dialog = modal == 0;
        app.pending = (modal == 1).then(BTreeSet::new);
        app.delete_profile = (modal == 2).then(|| "Work".into());
        for event in [
            tray::TrayEvent::SelectProfile("Default".into()),
            tray::TrayEvent::Apply,
            tray::TrayEvent::SaveProfile,
            tray::TrayEvent::Refresh,
        ] {
            app.handle_tray_event(event, &ctx);
        }
        assert_eq!(app.settings.selected, "Work");
        assert!(!app.busy);
        assert_eq!(app.save_dialog, modal == 0);
        assert_eq!(app.pending.is_some(), modal == 1);
        assert_eq!(
            app.delete_profile.as_deref(),
            (modal == 2).then_some("Work")
        );
    }
}

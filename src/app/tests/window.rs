use super::*;

#[test]
fn hidden_sleep_completion_rearms_the_scan_instead_of_the_elapsed_countdown() {
    let ctx = egui::Context::default();
    let mut app = application();
    let input = hidden_input();
    // Flush startup repaints before observing the next scheduled wake.
    for _ in 0..4 {
        let _ = ctx.run_logic(&input, |ctx| app.frame_logic(ctx, || unreachable!()));
    }
    let (tx, rx) = mpsc::channel();
    ctx.set_request_repaint_callback(move |request| tx.send(request.delay).unwrap());
    app.last_scan = Instant::now();
    app.display_off_due = Some(Instant::now());
    let _ = ctx.run_logic(&input, |ctx| app.frame_logic(ctx, || Ok(())));
    assert!(app.can_turn_off_displays());
    let delay = rx.try_recv().expect("fallback scan should resume");
    assert!(delay > MONITOR_SCAN_INTERVAL / 2 && delay <= MONITOR_SCAN_INTERVAL);
}

#[test]
fn compact_style_reduces_button_and_dropdown_heights_without_shrinking_text() {
    fn sizes(old: bool) -> (f32, f32, f32) {
        let ctx = egui::Context::default();
        Application::configure_egui(&ctx);
        let mut sizes = (0.0, 0.0, 0.0);
        let output = ctx.run_ui(Default::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                if old {
                    ui.spacing_mut().button_padding.y = 8.0;
                }
                sizes = (
                    ui.button("Refresh").rect.height(),
                    egui::ComboBox::from_id_salt("compact-profile-test")
                        .selected_text("Default")
                        .show_ui(ui, |_| {})
                        .response
                        .rect
                        .height(),
                    egui::TextStyle::Button.resolve(ui.style()).size,
                );
            });
        });
        output.drop_without_applying_deltas();
        sizes
    }
    let old = sizes(true);
    let compact = sizes(false);
    assert!(
        compact.0 <= old.0 - 6.0,
        "Button height: {old:?} -> {compact:?}"
    );
    assert!(
        compact.1 <= old.1 - 6.0,
        "Dropdown height: {old:?} -> {compact:?}"
    );
    assert_eq!(compact.2, old.2);
}

#[test]
fn flat_navigation_fits_the_compact_window_and_switches_tabs() {
    let ctx = egui::Context::default();
    Application::configure_egui(&ctx);
    let mut selected = Tab::Monitors;
    let mut draw = |events| {
        let mut change = None;
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(480.0, 200.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        change = navigation_tabs(ui, selected);
                        ui.label(concat!("v", env!("CARGO_PKG_VERSION")));
                    });
                });
            },
        );
        let palette = theme::Palette::new(true);
        let active = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::epaint::Shape::LineSegment { points, stroke }
                    if stroke.color == palette.accent =>
                {
                    Some(*points)
                }
                _ => None,
            })
            .unwrap();
        assert!(!output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::epaint::Shape::Rect(rect)
                if rect.fill == palette.surface || rect.fill == palette.selected_card
        )));
        let centres = Tab::ALL.map(|tab| {
            output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::epaint::Shape::Text(text) if text.galley.text() == tab.label() => {
                        Some(text.pos + text.galley.size() / 2.0)
                    }
                    _ => None,
                })
                .unwrap()
        });
        let selected_centre = centres[Tab::ALL.iter().position(|tab| *tab == selected).unwrap()];
        assert!((selected_centre.x - active[0].lerp(active[1], 0.5).x).abs() <= 1.0);
        assert!(active[0].y > selected_centre.y);
        for pair in centres.windows(2) {
            assert!((pair[1].x - pair[0].x - 87.0).abs() <= 1.0);
            assert!((pair[1].y - pair[0].y).abs() <= 1.0);
        }
        let diagnostics = centres[3];
        assert!(diagnostics.x < 420.0);
        output.drop_without_applying_deltas();
        if let Some(tab) = change {
            selected = tab;
        }
        (diagnostics, change, selected)
    };
    let (diagnostics, _, _) = draw(vec![]);
    for pressed in [true, false] {
        let (_, change, value) = draw(vec![
            egui::Event::PointerMoved(diagnostics),
            egui::Event::PointerButton {
                pos: diagnostics,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]);
        if !pressed {
            assert_eq!(change, Some(Tab::Diagnostics));
            assert_eq!(value, Tab::Diagnostics);
        }
    }
    let (_, change, selected) = draw(vec![]);
    assert_eq!((change, selected), (None, Tab::Diagnostics));
}

#[test]
fn fixed_window_fits_content_and_tab_changes_without_retrying_unchanged_sizes() {
    fn pass(app: &mut Application, ctx: &egui::Context, size: Vec2, body: f32) -> Vec<Vec2> {
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let mut input = egui::RawInput {
            screen_rect: Some(rect),
            ..Default::default()
        };
        let viewport = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
        viewport.inner_rect = Some(rect);
        viewport.monitor_size = Some(Vec2::new(1920.0, 1080.0));
        let output = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let scroll = egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.allocate_space(Vec2::new(180.0, body));
                    });
                app.fit_monitor_window(ctx, &scroll);
            });
        });
        let sizes = output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .filter_map(|command| {
                if let egui::ViewportCommand::InnerSize(size) = command {
                    Some(*size)
                } else {
                    None
                }
            })
            .collect();
        output.drop_without_applying_deltas();
        sizes
    }
    let mut app = application();
    app.monitors = vec![app.monitors[0].clone(); 4];
    let ctx = egui::Context::default();
    assert_eq!(
        pass(&mut app, &ctx, Vec2::new(640.0, 600.0), 180.0),
        vec![Vec2::new(880.0, 600.0)]
    );
    // Windows kept the original width. Fit the measured height once,
    // then stop issuing requests until the content or viewport changes.
    assert_eq!(
        pass(&mut app, &ctx, Vec2::new(640.0, 600.0), 180.0),
        vec![Vec2::new(880.0, 300.0)]
    );
    assert!(pass(&mut app, &ctx, Vec2::new(640.0, 600.0), 180.0).is_empty());
    assert!(pass(&mut app, &ctx, Vec2::new(640.0, 300.0), 180.0).is_empty());
    let constrained = pass(&mut app, &ctx, Vec2::new(640.0, 300.0), 450.0);
    assert_eq!(constrained.len(), 1);
    assert!((450.0..=500.0).contains(&constrained[0].y));
    assert_eq!(
        pass(&mut app, &ctx, Vec2::new(880.0, 600.0), 1200.0),
        vec![Vec2::new(880.0, 1000.0)]
    );
    assert_eq!(
        pass(&mut app, &ctx, Vec2::new(880.0, 1000.0), 180.0),
        vec![Vec2::new(880.0, 300.0)]
    );
    app.tab = Tab::Settings;
    assert_eq!(
        pass(&mut app, &ctx, Vec2::new(880.0, 300.0), 600.0),
        vec![Vec2::new(640.0, 300.0)]
    );
    let grown = pass(&mut app, &ctx, Vec2::new(640.0, 300.0), 600.0)[0];
    assert!((600.0..=650.0).contains(&grown.y));
    assert!(pass(&mut app, &ctx, grown, 600.0).is_empty());
}

#[test]
fn window_follows_intermediate_frames_of_a_details_reveal_in_both_directions() {
    let ctx = egui::Context::default();
    let mut app = application();
    let mut height = 450.0;
    let mut time = 0.0;
    let mut frame = |height: &mut f32| {
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(640.0, *height));
        let mut input = egui::RawInput {
            screen_rect: Some(rect),
            time: Some(time),
            ..Default::default()
        };
        time += 1.0 / 60.0;
        let viewport = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
        viewport.inner_rect = Some(rect);
        viewport.monitor_size = Some(Vec2::new(1920.0, 1080.0));
        let mut header = None;
        let output = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let scroll = egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.allocate_space(Vec2::new(100.0, 380.0));
                        header = Some(
                            egui::CollapsingHeader::new("Monitor details")
                                .show(ui, |ui| {
                                    ui.allocate_space(Vec2::new(100.0, 180.0));
                                })
                                .header_response
                                .id,
                        );
                    });
                app.fit_monitor_window(&ctx, &scroll);
            });
        });
        for command in &output.viewport_output[&egui::ViewportId::ROOT].commands {
            if let egui::ViewportCommand::InnerSize(size) = command {
                *height = size.y;
            }
        }
        output.drop_without_applying_deltas();
        header.unwrap()
    };
    let id = frame(&mut height);
    frame(&mut height);
    let closed_height = height;
    for opening in [true, false] {
        let initial = height;
        let mut state =
            egui::collapsing_header::CollapsingState::load_with_default_open(&ctx, id, false);
        state.set_open(opening);
        state.store(&ctx);
        let mut heights = vec![height];
        for _ in 0..24 {
            frame(&mut height);
            if Some(&height) != heights.last() {
                heights.push(height);
            }
        }
        assert!(
            heights.len() >= 5,
            "Expected intermediate heights: {heights:?}"
        );
        assert!(
            heights
                .windows(2)
                .all(|pair| (pair[1] > pair[0]) == opening),
            "{heights:?}"
        );
        assert!((height - initial).abs() >= 175.0);
    }
    assert!((height - closed_height).abs() <= 1.0);
}

#[test]
fn footer_hippo_follows_action_state_and_remains_present_without_status_on_every_tab() {
    use pixel_runner::Mood;
    let mut app = application();
    assert_eq!(app.footer_mood(), Mood::Content);
    app.save_dialog = true;
    assert_eq!(app.footer_mood(), Mood::Curious);
    app.busy = true;
    assert_eq!(app.footer_mood(), Mood::Thinking);
    app.error = true;
    app.status = "Synthetic error".into();
    assert_eq!(app.footer_mood(), Mood::Worried);
    app.display_off_due = Some(Instant::now() + Duration::from_secs(2));
    assert_eq!(app.footer_mood(), Mood::Surprised);
    app.display_off_due = None;
    app.error = false;
    app.status.clear();
    app.busy = false;
    app.save_dialog = false;
    for dark in [true, false] {
        for tab in Tab::ALL {
            app.tab = tab;
            let ctx = egui::Context::default();
            Application::set_theme(&ctx, dark);
            let output = ctx.run_ui(Default::default(), |ui| app.status_bar(ui));
            let body_pixels = output.shapes.iter().filter(|shape| {
                matches!(&shape.shape, egui::epaint::Shape::Rect(rect) if rect.fill == pixel_runner::HIPPO_BODY)
            }).count();
            assert!(
                body_pixels >= 8,
                "Hippo missing from tab {tab:?}, dark={dark}"
            );
            output.drop_without_applying_deltas();
        }
    }
}
#[test]
fn status_bar_and_renderer_background_follow_light_mode() {
    let mut app = application();
    app.settings.preferences.dark = false;
    app.status = "Settings saved.".into();
    let ctx = egui::Context::default();
    Application::set_theme(&ctx, false);
    let output = ctx.run_ui(Default::default(), |ui| app.status_bar(ui));
    let expected = theme::Palette::new(false).background;
    assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::epaint::Shape::Rect(rect) if rect.fill == expected && rect.fill.a() == 255)));
    assert_eq!(
        eframe::App::clear_color(&app, &ctx.global_style().visuals),
        expected.to_normalized_gamma_f32()
    );
    output.drop_without_applying_deltas();
}
#[test]
fn speech_counts_down_inside_the_bank_and_click_cancels() {
    let ctx = egui::Context::default();
    let mut app = application();
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(480., 600.));
    let draw = |app: &mut Application, events| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(window),
                events,
                ..Default::default()
            },
            |ui| app.status_bar(ui),
        );
        out.textures_delta.clear();
        out.shapes
    };
    draw(&mut app, vec![]);
    app.turn_off_displays(&ctx);
    for (ms, label) in [(1900, "Displays off in 2s"), (850, "Displays off in 1s")] {
        app.display_off_due = Some(Instant::now() + Duration::from_millis(ms));
        let shapes = draw(&mut app, vec![]);
        let rect = shapes
            .iter()
            .find_map(|s| label_rect(&s.shape, label))
            .unwrap();
        assert!(window.contains_rect(rect));
        assert!(rect.top() >= window.bottom() - pixel_runner::FOOTER_LANE_HEIGHT as f32);
        if ms == 850 {
            let pos = rect.center();
            for pressed in [true, false] {
                draw(
                    &mut app,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
        }
    }
    assert!(app.display_off_due.is_none());
    assert!(app.status.contains("cancelled"));
}

#[test]
fn riverbank_meets_workspace_even_when_a_status_is_visible() {
    for dark in [false, true] {
        for status in ["", "Settings saved."] {
            let ctx = egui::Context::default();
            Application::set_theme(&ctx, dark);
            let mut app = application();
            app.status = status.into();
            let window = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(640.0, 760.0));
            let mut workspace_bottom = 0.0;
            // A bottom panel measures its content on the first pass.
            for _ in 0..2 {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(window),
                        ..Default::default()
                    },
                    |ui| app.status_bar(ui),
                )
                .drop_without_applying_deltas();
            }
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(window),
                    ..Default::default()
                },
                |ui| {
                    app.status_bar(ui);
                    workspace_bottom = ui.available_rect_before_wrap().bottom();
                },
            );
            let bank = output
                .shapes
                .iter()
                .find_map(|shape| {
                    if let egui::Shape::Mesh(mesh) = &shape.shape {
                        Some((mesh.vertices[0].pos, mesh.vertices[3].pos, shape.clip_rect))
                    } else {
                        None
                    }
                })
                .expect("riverbank mesh");
            let text_bottom = output.shapes.iter().find_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    Some(text.pos.y + text.galley.rect.bottom())
                } else {
                    None
                }
            });
            output.drop_without_applying_deltas();
            assert_eq!(bank.0.x, window.left());
            assert_eq!(bank.1.x, window.right());
            assert_eq!(bank.1.y, window.bottom());
            assert_eq!(bank.1.y - bank.0.y, pixel_runner::FOOTER_LANE_HEIGHT as f32);
            assert!(bank.2.contains(bank.0) && bank.2.contains(bank.1));
            assert_eq!(bank.0.y, workspace_bottom);
            if !status.is_empty() {
                assert!(text_bottom.expect("visible status text") > workspace_bottom);
            }
        }
    }
}

use super::*;

#[test]
fn monitor_count_shares_the_action_row_at_minimum_width() {
    fn collect(shape: &egui::epaint::Shape, labels: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::epaint::Shape::Text(text) => labels.push((
                text.galley.text().into(),
                text.galley.rect.translate(text.pos.to_vec2()),
            )),
            egui::epaint::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, labels);
                }
            }
            _ => {}
        }
    }
    let ctx = egui::Context::default();
    Application::configure_egui(&ctx);
    let mut app = application();
    let mut frame = eframe::Frame::_new_kittest();
    let output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(480.0, 700.0),
            )),
            ..Default::default()
        },
        |ui| eframe::App::ui(&mut app, ui, &mut frame),
    );
    let mut labels = Vec::new();
    for shape in &output.shapes {
        collect(&shape.shape, &mut labels);
    }
    let row: Vec<_> = ["Refresh", "Save current set", "Turn off displays"]
        .into_iter()
        .map(|label| labels.iter().find(|(text, _)| text == label).unwrap().1)
        .collect();
    let badge = labels
        .iter()
        .find(|(text, _)| text.ends_with(" of 1 active"))
        .unwrap()
        .1;
    assert!(
        row.iter()
            .all(|rect| (rect.center().y - badge.center().y).abs() < 2.0)
    );
    assert!(badge.left() > row[2].right());
    assert!(badge.right() < 480.0);
    assert!(!labels.iter().any(|(label, _)| label == "Your monitors:"));
    output.drop_without_applying_deltas();
}

#[test]
fn monitor_grid_thresholds_and_screen_limits_are_predictable() {
    for (count, columns) in [
        (0, 1),
        (1, 1),
        (3, 1),
        (4, 2),
        (6, 2),
        (7, 3),
        (9, 3),
        (40, 3),
    ] {
        assert_eq!(monitor_columns(count), columns);
        assert_eq!(monitor_columns_at_width(count, 1400.0), columns);
    }
    assert_eq!(monitor_columns_at_width(8, 480.0), 1);
    assert_eq!(monitor_columns_at_width(8, 850.0), 2);
    assert_eq!(monitor_window_width(3, 1920.0), 640.0);
    assert_eq!(monitor_window_width(6, 1920.0), 880.0);
    assert_eq!(monitor_window_width(7, 1920.0), 1240.0);
    assert!(monitor_window_width(7, 1080.0) < 1080.0);
}

#[test]
fn disabled_caption_is_centred_with_its_monitor_buttons() {
    fn labels(shape: &egui::epaint::Shape, output: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::epaint::Shape::Text(shape) => output.push((
                shape.galley.text().into(),
                shape.galley.rect.translate(shape.pos.to_vec2()),
            )),
            egui::epaint::Shape::Vec(shapes) => {
                for shape in shapes {
                    labels(shape, output);
                }
            }
            _ => {}
        }
    }
    let mut app = application();
    app.monitors[0].geometry = Some(Geometry {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
        rotation: 1,
    });
    let mut disabled = app.monitors[0].clone();
    disabled.path = r"\\?\DISPLAY#MODEL#DISABLED#{GUID}".into();
    disabled.active = false;
    disabled.geometry = None;
    app.settings
        .aliases
        .insert(disabled.path.clone(), "Left".into());
    app.monitors.push(disabled);
    let ctx = egui::Context::default();
    ctx.global_style_mut(|style| {
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(15.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
        style.spacing.button_padding = Vec2::new(13.0, 8.0);
    });
    let output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(800.0, 500.0),
            )),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                app.topology(ui);
            });
        },
    );
    let mut text = Vec::new();
    for shape in &output.shapes {
        labels(&shape.shape, &mut text);
    }
    let caption = text
        .iter()
        .find(|(label, _)| label == "Disabled displays")
        .unwrap()
        .1;
    let button = text.iter().find(|(label, _)| label == "Left").unwrap().1;
    assert!((caption.center().y - button.center().y).abs() <= 1.0);
    assert!(((caption.left() + button.right() + 28.0) / 2.0 - 400.0).abs() <= 1.0);
    output.drop_without_applying_deltas();
}

#[test]
fn monitor_titles_align_left_and_the_old_help_paragraph_is_gone() {
    fn collect(
        shape: &egui::epaint::Shape,
        text: &mut Vec<(String, egui::Rect, Vec<f32>)>,
        cards: &mut Vec<egui::Rect>,
    ) {
        match shape {
            egui::epaint::Shape::Text(shape) => text.push((
                shape.galley.text().into(),
                shape.galley.rect.translate(shape.pos.to_vec2()),
                shape
                    .galley
                    .rows
                    .iter()
                    .map(|row| row.rect().left() + shape.pos.x)
                    .collect(),
            )),
            egui::epaint::Shape::Rect(shape)
                if shape.fill == theme::Palette::new(true).surface
                    && shape.rect.height() >= MONITOR_CARD_HEIGHT - 1.0 =>
            {
                cards.push(shape.rect)
            }
            egui::epaint::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, text, cards);
                }
            }
            _ => {}
        }
    }
    for count in [1, 3, 4, 7] {
        let mut app = application();
        let template = app.monitors[0].clone();
        app.monitors = (0..count)
            .map(|index| {
                let path = format!(r"\\?\DISPLAY#MODEL#LEFTALIGNED{index}#{{GUID}}");
                app.settings
                    .aliases
                    .insert(path.clone(), format!("Monitor card {index}"));
                Monitor {
                    path,
                    geometry: None,
                    ..template.clone()
                }
            })
            .collect();
        let ctx = egui::Context::default();
        let mut labels = Vec::new();
        let mut cards = Vec::new();
        for _ in 0..4 {
            labels.clear();
            cards.clear();
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(monitor_window_width(count, 1920.0), 2000.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| app.monitors(ui, &ctx));
                },
            );
            for shape in &output.shapes {
                collect(&shape.shape, &mut labels, &mut cards);
            }
            output.drop_without_applying_deltas();
        }
        assert_eq!(cards.len(), count);
        assert!(!labels.iter().any(|(text, _, _)| text == "Your monitors:"));
        assert!(
            !labels
                .iter()
                .any(|(text, _, _)| text.starts_with("Drag the handle"))
        );
        for (index, card) in cards.iter().enumerate() {
            let title = labels
                .iter()
                .find(|(text, _, _)| text == &format!("Monitor card {index}"))
                .unwrap();
            let offset = title.1.left() - card.left();
            assert!(
                (20.0..60.0).contains(&offset),
                "Centred title at count={count}, index={index}, offset={offset}"
            );
        }
    }
}

#[test]
fn monitor_details_are_labelled_wrap_inside_the_card_and_never_repeat_the_model() {
    fn labels(shape: &egui::epaint::Shape, output: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::epaint::Shape::Text(shape) => output.push((
                shape.galley.text().into(),
                shape.galley.rect.translate(shape.pos.to_vec2()),
            )),
            egui::epaint::Shape::Vec(shapes) => {
                for shape in shapes {
                    labels(shape, output);
                }
            }
            _ => {}
        }
    }
    fn draw(
        app: &mut Application,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> (egui::Rect, Vec<(String, egui::Rect)>) {
        let mut card = egui::Rect::NOTHING;
        let monitor = app.monitors[0].clone();
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(360.0, 1600.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let (response, height, _) =
                        app.monitor_card(ui, ctx, &monitor, ui.available_width());
                    app.monitor_card_height = height.max(MONITOR_CARD_HEIGHT);
                    card = response.rect;
                });
            },
        );
        let mut text = Vec::new();
        for shape in &output.shapes {
            labels(&shape.shape, &mut text);
        }
        output.drop_without_applying_deltas();
        (card, text)
    }
    for dark in [true, false] {
        for alias in [None, Some("Left")] {
            let mut app = application();
            app.monitors[0].name = "Example model".into();
            app.monitors[0].path =
                format!(r"\\?\DISPLAY#MODEL#{}#{{GUID}}", "SYNTHETIC".repeat(35));
            app.monitors[0].device = r"\\.\DISPLAY12".into();
            app.monitors[0].geometry = Some(Geometry {
                x: -2560,
                y: 120,
                width: 2560,
                height: 1440,
                rotation: 1,
            });
            if let Some(alias) = alias {
                app.settings
                    .aliases
                    .insert(key(&app.monitors[0].path), alias.into());
            }
            let ctx = egui::Context::default();
            ctx.set_visuals(theme::visuals(dark));
            ctx.global_style_mut(|style| style.animation_time = 0.0);
            let (_, collapsed) = draw(&mut app, &ctx, vec![]);
            assert_eq!(
                collapsed
                    .iter()
                    .filter(|(text, _)| text.starts_with("Example model"))
                    .count(),
                1
            );
            let position = collapsed
                .iter()
                .find(|(text, _)| text == "Monitor information")
                .unwrap()
                .1
                .center();
            for pressed in [true, false] {
                draw(
                    &mut app,
                    &ctx,
                    vec![
                        egui::Event::PointerMoved(position),
                        egui::Event::PointerButton {
                            pos: position,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
            let mut expanded = draw(&mut app, &ctx, vec![]);
            for _ in 0..3 {
                expanded = draw(&mut app, &ctx, vec![]);
            }
            assert_eq!(
                expanded
                    .1
                    .iter()
                    .filter(|(text, _)| text.starts_with("Example model"))
                    .count(),
                1
            );
            for expected in [
                "Windows source",
                "Position",
                "Physical identifier",
                r"\\.\DISPLAY12",
                "X -2560 · Y 120",
            ] {
                assert!(
                    expanded.1.iter().any(|(text, _)| text == expected),
                    "Missing detail: {expected}"
                );
            }
            for (_, rect) in &expanded.1 {
                assert!(
                    expanded.0.expand(1.0).contains_rect(*rect),
                    "Monitor detail escaped its card: {rect:?}, card={:?}",
                    expanded.0
                );
            }
            let action = expanded
                .1
                .iter()
                .find(|(text, _)| text == "Disable")
                .unwrap()
                .1;
            assert!((10.0..30.0).contains(&(expanded.0.bottom() - action.bottom())));
        }
    }
}

#[test]
fn drawn_drag_grip_has_six_dots_stable_identity_and_no_busy_drag() {
    fn draw(
        ctx: &egui::Context,
        paths: &[&str],
        enabled: bool,
        events: Vec<egui::Event>,
    ) -> (Vec<egui::Response>, usize) {
        let mut responses = Vec::new();
        let output = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for path in paths {
                            responses.push(monitor_drag_grip(ui, path, enabled));
                        }
                    });
                });
            },
        );
        let dots = output.shapes.iter().filter(|shape| matches!(&shape.shape, egui::epaint::Shape::Circle(circle) if circle.radius == 1.5)).count();
        output.drop_without_applying_deltas();
        (responses, dots)
    }
    let ctx = egui::Context::default();
    let (original, dots) = draw(&ctx, &["A", "B"], true, vec![]);
    assert_eq!(dots, 12);
    let (reordered, dots) = draw(&ctx, &["B", "A"], true, vec![]);
    assert_eq!(dots, 12);
    assert_eq!(original[0].id, reordered[1].id);
    assert_eq!(original[1].id, reordered[0].id);
    for enabled in [true, false] {
        let ctx = egui::Context::default();
        let (responses, _) = draw(&ctx, &["A"], enabled, vec![]);
        let position = responses[0].rect.center();
        draw(
            &ctx,
            &["A"],
            enabled,
            vec![
                egui::Event::PointerMoved(position),
                egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ],
        );
        let (responses, _) = draw(
            &ctx,
            &["A"],
            enabled,
            vec![egui::Event::PointerMoved(position + Vec2::new(12.0, 0.0))],
        );
        assert_eq!(responses[0].dragged(), enabled);
    }
}

#[test]
fn monitor_cards_form_equal_sized_columns_and_only_expand_the_requested_card() {
    fn collect(
        shape: &egui::epaint::Shape,
        cards: &mut Vec<egui::Rect>,
        information: &mut Vec<egui::Rect>,
        actions: &mut Vec<egui::Rect>,
    ) {
        match shape {
            egui::epaint::Shape::Rect(shape)
                if shape.fill == theme::Palette::new(true).surface
                    && shape.rect.height() >= MONITOR_CARD_HEIGHT - 1.0 =>
            {
                cards.push(shape.rect)
            }
            egui::epaint::Shape::Text(shape) if shape.galley.text() == "Monitor information" => {
                information.push(shape.galley.rect.translate(shape.pos.to_vec2()))
            }
            egui::epaint::Shape::Text(shape)
                if matches!(shape.galley.text(), "Enable" | "Disable") =>
            {
                actions.push(shape.galley.rect.translate(shape.pos.to_vec2()))
            }
            egui::epaint::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, cards, information, actions);
                }
            }
            _ => {}
        }
    }
    fn draw(
        app: &mut Application,
        ctx: &egui::Context,
        width: f32,
        events: Vec<egui::Event>,
    ) -> (Vec<egui::Rect>, Vec<egui::Rect>) {
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(width, 4000.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| app.monitors(ui, ctx));
            },
        );
        let (mut cards, mut information) = (Vec::new(), Vec::new());
        let mut actions = Vec::new();
        for shape in &output.shapes {
            collect(&shape.shape, &mut cards, &mut information, &mut actions);
        }
        assert_eq!(cards.len(), actions.len());
        for (card, action) in cards.iter().zip(&actions) {
            assert!(
                (action.center().x - (card.right() - 11.0 - 42.0)).abs() < 1.0,
                "The action column moved when information expanded: card={card:?}, action={action:?}"
            );
            let bottom_margin = card.bottom() - action.bottom();
            assert!(
                (10.0..30.0).contains(&bottom_margin),
                "Action is not at the bottom of its card: margin={bottom_margin}, card={card:?}, action={action:?}"
            );
        }
        output.drop_without_applying_deltas();
        (cards, information)
    }
    for count in [1, 3, 4, 6, 7, 9, 12, 40] {
        let mut app = application();
        app.monitors = (0..count)
            .map(|index| Monitor {
                path: format!(
                    r"\\?\DISPLAY#MODEL#{index}{}#{{GUID}}",
                    if count == 4 {
                        "X".repeat(160)
                    } else {
                        String::new()
                    }
                ),
                name: "Example model".into(),
                active: index % 2 == 0,
                device: format!(r"\\.\DISPLAY{}", index + 1),
                geometry: (index % 2 == 0).then_some(Geometry {
                    x: index as i32 * 1920,
                    y: 0,
                    width: 1920,
                    height: 1080,
                    rotation: 1,
                }),
            })
            .collect();
        let ctx = egui::Context::default();
        ctx.global_style_mut(|style| style.animation_time = 0.0);
        let width = monitor_window_width(count, 1920.0);
        let mut result = (Vec::new(), Vec::new());
        for _ in 0..4 {
            result = draw(&mut app, &ctx, width, vec![]);
        }
        assert_eq!(
            result.0.len(),
            count,
            "Unexpected card count for {count} monitors"
        );
        let columns = monitor_columns(count);
        let size = result.0[0].size();
        for (index, rect) in result.0.iter().enumerate() {
            assert!((rect.width() - size.x).abs() < 1.0);
            assert!(
                (rect.height() - size.y).abs() < 1.0,
                "Unequal card heights for {count} monitors"
            );
            assert!(
                rect.right() <= width && rect.left() >= 0.0,
                "Card overflow at count {count}, width {width}: {rect:?}, all {:?}",
                result.0
            );
            assert!((rect.top() - result.0[index / columns * columns].top()).abs() < 1.0);
            if index >= columns {
                assert!(rect.top() > result.0[index - columns].bottom());
            }
        }
        let position = result.1[0].center();
        for pressed in [true, false] {
            draw(
                &mut app,
                &ctx,
                width,
                vec![
                    egui::Event::PointerMoved(position),
                    egui::Event::PointerButton {
                        pos: position,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        for _ in 0..4 {
            result = draw(&mut app, &ctx, width, vec![]);
        }
        assert_eq!(result.0.len(), count);
        assert!(
            result.0[0].height() > size.y,
            "Monitor information did not expand"
        );
        assert!(
            result
                .0
                .iter()
                .skip(1)
                .all(|rect| (rect.height() - size.y).abs() < 1.0)
        );
    }
}

#[test]
fn diagram_scales_monitors_proportionally_within_available_space() {
    let landscape = Geometry {
        x: -2560,
        y: 1120,
        width: 2560,
        height: 1440,
        rotation: 1,
    };
    let primary = Geometry {
        x: 0,
        y: 1120,
        width: 2560,
        height: 1440,
        rotation: 1,
    };
    let portrait = Geometry {
        x: 2560,
        y: 0,
        width: 2560,
        height: 1440,
        rotation: 4,
    };
    let (height, rects) = diagram_layout(&[&landscape, &primary, &portrait], 608.0).unwrap();
    assert!(height > 80.0 && height <= 200.0);
    let scale = rects[0].width() / 2560.0;
    assert!((rects[0].height() / 1440.0 - scale).abs() < 0.0001);
    assert!((rects[1].width() / 2560.0 - scale).abs() < 0.0001);
    assert!((rects[2].width() / 1440.0 - scale).abs() < 0.0001);
    assert!((rects[2].height() / 2560.0 - scale).abs() < 0.0001);
    assert!((rects[0].right() - rects[1].left()).abs() < 0.001);
    assert!((rects[1].right() - rects[2].left()).abs() < 0.001);
    for r in &rects {
        assert!(r.left() >= 0.0 && r.top() >= 0.0 && r.right() <= 608.0 && r.bottom() <= height);
    }
    let (_, narrow) = diagram_layout(&[&landscape, &primary, &portrait], 180.0).unwrap();
    assert!(narrow.iter().all(|r| r.is_positive() && r.right() <= 180.0));
    assert!(diagram_layout(&[], 608.0).is_none());
    assert!(diagram_layout(&[&primary], 0.0).is_none());
    let many: Vec<_> = (0..40)
        .map(|i| Geometry {
            x: i * 1920,
            y: 0,
            width: 1920,
            height: 1080,
            rotation: 1,
        })
        .collect();
    let refs: Vec<_> = many.iter().collect();
    let (height, rects) = diagram_layout(&refs, 608.0).unwrap();
    assert_eq!(rects.len(), 40);
    assert!(
        rects.iter().all(|r| r.is_positive()
            && r.left() >= 0.0
            && r.right() <= 608.0
            && r.bottom() <= height)
    );
}

#[test]
fn diagram_labels_survive_windows_gdi_renumbering() {
    fn draw(app: &Application) -> Vec<String> {
        fn text(shape: &egui::epaint::Shape, labels: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(shape) => labels.push(shape.galley.text().to_owned()),
                egui::epaint::Shape::Vec(shapes) => {
                    for shape in shapes {
                        text(shape, labels);
                    }
                }
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(800.0, 400.0),
                )),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    app.topology(ui);
                });
            },
        );
        let mut labels = Vec::new();
        for shape in &output.shapes {
            text(&shape.shape, &mut labels);
        }
        output.drop_without_applying_deltas();
        labels
    }
    let mut app = application();
    let template = app.monitors[0].clone();
    app.monitors.clear();
    for (index, alias) in ["Left", "Middle", "Right"].into_iter().enumerate() {
        let path = format!(r"\\?\DISPLAY#MODEL#{index}#{{GUID}}");
        app.settings.aliases.insert(path.clone(), alias.into());
        app.monitors.push(Monitor {
            path,
            device: format!(r"\\.\DISPLAY{}", index + 1),
            geometry: Some(Geometry {
                x: index as i32 * 1920,
                y: 0,
                width: 1920,
                height: 1080,
                rotation: 1,
            }),
            ..template.clone()
        });
    }
    let before = draw(&app);
    assert!(before.iter().any(|label| label == "Left"));
    for (monitor, number) in app.monitors.iter_mut().zip([12, 11, 13]) {
        monitor.device = format!(r"\\.\DISPLAY{number}");
    }
    assert_eq!(draw(&app), before);
    assert!(
        !before
            .iter()
            .any(|label| ["11", "12", "13"].contains(&label.as_str()))
    );
}

#[test]
fn card_arrows_persist_order_without_changing_geometry() {
    fn draw(
        app: &mut Application,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> Vec<egui::Pos2> {
        let output = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| app.monitors(ui, ctx));
            },
        );
        let positions = output
            .shapes
            .iter()
            .filter_map(|item| match &item.shape {
                egui::epaint::Shape::Text(text) if text.galley.text() == "↓" => {
                    Some(text.pos + text.galley.size() / 2.0)
                }
                _ => None,
            })
            .collect();
        output.drop_without_applying_deltas();
        positions
    }
    let mut app = application();
    let second = Monitor {
        path: r"\\?\DISPLAY#MODEL#ARROWSECOND#{GUID}".into(),
        ..app.monitors[0].clone()
    };
    app.monitors.push(second);
    let [first, second] = [app.monitors[0].path.clone(), app.monitors[1].path.clone()];
    let unplugged = r"\\?\DISPLAY#MODEL#UNPLUGGED#{GUID}".to_owned();
    // The second display has no saved slot yet.
    app.settings.order = vec![first.clone(), unplugged.clone()];
    let directory = crate::test_dir::TestDir::new();
    app.dir = directory.path().to_owned();
    let ctx = egui::Context::default();
    Application::configure_egui(&ctx);
    let original = active_set(&app.monitors);
    let _ = draw(&mut app, &ctx, vec![]);
    let down = draw(&mut app, &ctx, vec![])[0];
    for pressed in [true, false] {
        draw(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(down),
                egui::Event::PointerButton {
                    pos: down,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
    assert_eq!(app.monitors[0].path, second);
    assert_eq!(app.monitors[1].path, first);
    assert_eq!(
        store::load(&app.dir).unwrap().0.order,
        vec![second, unplugged.clone(), first]
    );
    assert_eq!(active_set(&app.monitors), original);
    let mut reconnected = app.monitors.clone();
    reconnected.push(Monitor {
        path: unplugged.clone(),
        ..app.monitors[0].clone()
    });
    app.replace_monitors(reconnected);
    assert_eq!(app.monitors[1].path, unplugged);
    assert!(!app.busy);
}

#[test]
fn monitor_card_click_cannot_transfer_to_another_display_after_hotplug() {
    fn button_rects(shape: &egui::epaint::Shape, rectangles: &mut Vec<egui::Rect>) {
        match shape {
            egui::epaint::Shape::Text(shape)
                if matches!(shape.galley.text(), "Enable" | "Disable") =>
            {
                rectangles.push(shape.galley.rect.translate(shape.pos.to_vec2()));
            }
            egui::epaint::Shape::Vec(shapes) => {
                for shape in shapes {
                    button_rects(shape, rectangles);
                }
            }
            _ => {}
        }
    }
    fn draw(
        app: &mut Application,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> Vec<egui::Rect> {
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(800.0, 1000.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| app.monitors(ui, ctx));
            },
        );
        let mut rectangles = Vec::new();
        for shape in &output.shapes {
            button_rects(&shape.shape, &mut rectangles);
        }
        output.drop_without_applying_deltas();
        rectangles
    }
    fn pointer(pos: egui::Pos2, pressed: bool) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]
    }
    for busy_frame in [false, true] {
        for remove_target in [false, true] {
            let mut app = application();
            app.dir = PathBuf::from("NUL");
            app.settings.preferences.confirm_disabling = true;
            let paths: Vec<_> = ["A", "B", "C"]
                .into_iter()
                .map(|name| format!(r"\\?\DISPLAY#MODEL#{name}#{{GUID}}"))
                .collect();
            app.monitors = paths
                .iter()
                .map(|path| Monitor {
                    path: path.clone(),
                    name: "Same model".into(),
                    device: String::new(),
                    active: true,
                    // No native apply is possible even if a guard regresses.
                    geometry: None,
                })
                .collect();
            let ctx = egui::Context::default();
            ctx.global_style_mut(|style| style.animation_time = 0.0);
            let mut rectangles = draw(&mut app, &ctx, vec![]);
            if rectangles.is_empty() {
                rectangles = draw(&mut app, &ctx, vec![]);
            }
            assert_eq!(
                rectangles.len(),
                3,
                "Card action buttons not painted; card height {}",
                app.monitor_card_height
            );
            let original_position = rectangles[1].center();
            // Press Enable, then simulate a scan reporting this same display
            // as active. Releasing must not submit a Disable request.
            app.monitors[1].active = false;
            draw(&mut app, &ctx, vec![]);
            let enable = draw(&mut app, &ctx, vec![])[1].center();
            draw(&mut app, &ctx, pointer(enable, true));
            app.monitors[1].active = true;
            draw(&mut app, &ctx, pointer(enable, false));
            assert!(app.pending.is_none(), "Enable became Disable after refresh");
            draw(&mut app, &ctx, vec![]);
            draw(&mut app, &ctx, pointer(original_position, true));
            assert!(app.pending.is_none());
            if busy_frame {
                app.busy = true;
                draw(&mut app, &ctx, vec![]);
                app.busy = false;
            }
            app.monitors
                .retain(|monitor| monitor.path != paths[if remove_target { 1 } else { 0 }]);
            let rectangles = draw(&mut app, &ctx, pointer(original_position, false));
            if remove_target {
                assert!(
                    app.pending.is_none(),
                    "A removed monitor's click was transferred"
                );
            } else if let Some(targets) = &app.pending {
                assert!(
                    !targets.contains(&paths[1]),
                    "The original display was not targeted"
                );
                assert!(
                    targets.contains(&paths[2]),
                    "The click was transferred to another display"
                );
            }
            assert!(!app.busy, "This test must not start a display worker");
            app.pending = None;
            let target_index = if remove_target { 1 } else { 0 };
            let target_path = &paths[if remove_target { 2 } else { 1 }];
            let position = rectangles[target_index].center();
            draw(&mut app, &ctx, pointer(position, true));
            draw(&mut app, &ctx, pointer(position, false));
            let targets = app
                .pending
                .as_ref()
                .expect("A fresh card click should work");
            assert!(!targets.contains(target_path));
            assert_eq!(targets.len(), 1);
            assert!(!app.busy);
        }
    }
}

#[test]
fn disabled_monitor_popup_keeps_its_physical_target_when_the_list_changes() {
    type MenuGeometry = (
        Vec<(String, egui::Id, egui::Rect)>,
        Option<String>,
        Option<egui::Rect>,
    );
    fn draw(app: &Application, ctx: &egui::Context, events: Vec<egui::Event>) -> MenuGeometry {
        let mut responses = Vec::new();
        let mut selected = None;
        let output = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Disabled:");
                        for monitor in app.monitors.iter().filter(|monitor| !monitor.active) {
                            let layout = app.disabled_button_layout(ui, monitor);
                            let response = app.disabled_monitor_button(ui, monitor, layout);
                            responses.push((monitor.path.clone(), response.id, response.rect));
                            if app.diagram_monitor_menu(&response, monitor) {
                                selected = Some(monitor.path.clone());
                            }
                        }
                    });
                });
            },
        );
        let action_rect = output
            .shapes
            .iter()
            .find_map(|shape| label_rect(&shape.shape, "Enable display"));
        output.drop_without_applying_deltas();
        (responses, selected, action_rect)
    }
    fn click_events(pos: egui::Pos2, pressed: bool) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]
    }
    for remove_target in [false, true] {
        let mut app = application();
        let mut disabled = app.monitors[0].clone();
        disabled.active = false;
        disabled.geometry = None;
        let paths: Vec<_> = ["A", "B", "C"]
            .into_iter()
            .map(|name| format!(r"\\?\DISPLAY#MODEL#{name}#{{GUID}}"))
            .collect();
        app.monitors = paths
            .iter()
            .map(|path| Monitor {
                path: path.clone(),
                ..disabled.clone()
            })
            .collect();
        let ctx = egui::Context::default();
        let (before, _, _) = draw(&app, &ctx, vec![]);
        let (_, target_id, target_rect) = before
            .iter()
            .find(|(path, _, _)| path == &paths[1])
            .unwrap();
        let popup_id = target_id.with("popup");
        for pressed in [true, false] {
            assert!(
                draw(&app, &ctx, click_events(target_rect.center(), pressed))
                    .1
                    .is_none()
            );
        }
        assert!(egui::Popup::is_id_open(&ctx, popup_id));
        app.monitors.retain(|monitor| {
            monitor.path != paths[0] && (!remove_target || monitor.path != paths[1])
        });
        app.monitors.reverse();
        app.monitors.insert(
            0,
            Monitor {
                path: r"\\?\DISPLAY#MODEL#D#{GUID}".into(),
                ..disabled.clone()
            },
        );
        let (after, selected, action) = draw(
            &app,
            &ctx,
            vec![egui::Event::PointerMoved(egui::pos2(500.0, 400.0))],
        );
        assert!(selected.is_none());
        if remove_target {
            assert!(
                action.is_none(),
                "A removed monitor's menu was transferred to another display"
            );
            assert!(!egui::Popup::is_id_open(&ctx, popup_id));
            continue;
        }
        assert_eq!(
            after
                .iter()
                .find(|(path, _, _)| path == &paths[1])
                .unwrap()
                .1,
            *target_id
        );
        assert!(egui::Popup::is_id_open(&ctx, popup_id));
        let action_rect = action.expect("The selected monitor menu should remain open");
        assert!(
            draw(&app, &ctx, click_events(action_rect.center(), true))
                .1
                .is_none()
        );
        assert_eq!(
            draw(&app, &ctx, click_events(action_rect.center(), false)).1,
            Some(paths[1].clone())
        );
    }
}

#[test]
fn monitor_actions_open_on_left_and_right_click_for_active_and_disabled_displays() {
    fn draw(app: &Application, ctx: &egui::Context, input: egui::RawInput) -> (egui::Rect, bool) {
        let mut result = (egui::Rect::NOTHING, false);
        let output = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let response = ui.button("Example monitor");
                let popup = egui::Popup::default_response_id(&response);
                assert!(!app.diagram_monitor_menu(&response, &app.monitors[0]));
                result = (response.rect, egui::Popup::is_id_open(ctx, popup));
            });
        });
        output.drop_without_applying_deltas();
        result
    }
    for active in [false, true] {
        for button in [egui::PointerButton::Primary, egui::PointerButton::Secondary] {
            let mut app = application();
            app.monitors[0].active = active;
            let ctx = egui::Context::default();
            let (rect, opened) = draw(&app, &ctx, Default::default());
            assert!(!opened);
            for pressed in [true, false] {
                let input = egui::RawInput {
                    events: vec![
                        egui::Event::PointerMoved(rect.center()),
                        egui::Event::PointerButton {
                            pos: rect.center(),
                            button,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                    ..Default::default()
                };
                let (_, opened) = draw(&app, &ctx, input);
                if !pressed {
                    assert!(opened, "Monitor menu did not open");
                }
            }
        }
    }
}

#[test]
fn focused_display_opens_its_own_menu_from_the_keyboard() {
    for disabled in [false, true] {
        let mut app = application();
        app.monitors[0].geometry = Some(Geometry {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            rotation: 1,
        });
        connect_disabled_display(&mut app);
        let ctx = egui::Context::default();
        let mut target = egui::Id::NULL;
        let mut render = |events, focus| {
            let output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    target = if disabled {
                        egui::Id::new(("diagram-disabled-monitor", &app.monitors[1].path))
                    } else {
                        ui.id().with(("diagram-monitor", &app.monitors[0].path))
                    };
                    if focus {
                        ctx.memory_mut(|m| m.request_focus(target));
                    }
                    assert!(app.topology(ui).is_none());
                },
            );
            let label = if disabled {
                "Enable display"
            } else {
                "Disable display"
            };
            let visible = output
                .shapes
                .iter()
                .any(|s| label_rect(&s.shape, label).is_some());
            output.drop_without_applying_deltas();
            visible
        };
        assert!(!render(vec![], true));
        render(vec![key_press(egui::Key::Enter)], false);
        assert!(render(vec![], false));
        render(vec![key_press(egui::Key::Escape)], false);
        assert!(!render(vec![], false));
    }
}

#[test]
fn diagram_actions_keep_one_display_and_allow_reenabling() {
    let mut app = application();
    let active_path = app.monitors[0].path.clone();
    assert!(!app.can_toggle_monitor(&active_path));
    let mut disabled = app.monitors[0].clone();
    disabled.path = r"\\?\DISPLAY#MODEL#B#{GUID}".into();
    disabled.active = false;
    disabled.geometry = None;
    let disabled_path = disabled.path.clone();
    app.monitors.push(disabled);
    assert!(app.can_toggle_monitor(&disabled_path));
    let enabled = desired_for_toggle(&app.monitors, &disabled_path).unwrap();
    assert!(enabled.contains(&active_path));
    assert!(enabled.contains(&disabled_path));
    assert!(!app.can_toggle_monitor(&active_path));
    app.monitors[1].active = true;
    assert!(app.can_toggle_monitor(&active_path));
    let remaining = desired_for_toggle(&app.monitors, &active_path).unwrap();
    assert_eq!(remaining, BTreeSet::from([disabled_path]));
    app.quarantined = true;
    assert!(!app.can_toggle_monitor(&active_path));
    app.quarantined = false;
    app.close_when_done = true;
    assert!(!app.can_toggle_monitor(&active_path));
}

#[test]
fn unavailable_display_choices_are_not_mislabelled() {
    let mut app = application();
    let missing = r"\\?\DISPLAY#MODEL#MISSING#{GUID}".to_owned();
    app.settings.fallback = Some(missing.clone());
    assert_eq!(
        fallback_label(&app.settings, &app.monitors),
        "Unavailable display"
    );
    app.settings.aliases.insert(missing.clone(), "Left".into());
    assert_eq!(
        fallback_label(&app.settings, &app.monitors),
        "Left · unavailable"
    );
    assert_eq!(
        save_primary_label(Some(&missing), &app.settings, &app.monitors),
        "Unavailable display — choose again"
    );
    app.settings.fallback = None;
    assert_eq!(
        fallback_label(&app.settings, &app.monitors),
        "Windows chooses"
    );
    assert_eq!(
        save_primary_label(None, &app.settings, &app.monitors),
        "Keep current main if possible"
    );
}

#[test]
fn monitor_reordering_supports_both_directions_and_the_last_slot() {
    let original: Vec<_> = ["A", "B", "C"]
        .into_iter()
        .map(|path| Monitor {
            path: path.into(),
            name: path.into(),
            device: String::new(),
            active: true,
            geometry: None,
        })
        .collect();
    for (from, to, expected) in [
        ("A", "B", ["B", "A", "C"]),
        ("B", "C", ["A", "C", "B"]),
        ("A", "C", ["B", "C", "A"]),
        ("C", "A", ["C", "A", "B"]),
    ] {
        let mut monitors = original.clone();
        assert!(move_monitor(&mut monitors, from, to));
        assert_eq!(
            monitors
                .iter()
                .map(|monitor| monitor.path.as_str())
                .collect::<Vec<_>>(),
            expected,
        );
    }
    let mut monitors = original;
    assert!(!move_monitor(&mut monitors, "A", "missing"));
    assert!(!move_monitor(&mut monitors, "A", "A"));
    assert_eq!(monitors.len(), 3);
}
#[test]
fn monitor_information_has_independent_stable_ids_after_reordering() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|style| style.animation_time = 0.0);
    let mut monitors: Vec<_> = (0..32)
        .map(|i| Monitor {
            path: format!(r"\\?\DISPLAY#MODEL#{i}#{{GUID}}"),
            name: "Same model name".into(),
            device: String::new(),
            active: true,
            geometry: None,
        })
        .collect();
    let render = |monitors: &[Monitor]| {
        let mut headers = Vec::new();
        let output = ctx.run_ui(Default::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                for monitor in monitors {
                    let response = monitor_information(ui, monitor);
                    headers.push((
                        response.header_response.id,
                        response.body_response.is_some(),
                    ));
                }
            });
        });
        output.drop_without_applying_deltas();
        headers
    };
    let initial = render(&monitors);
    assert_eq!(
        initial
            .iter()
            .map(|(id, _)| *id)
            .collect::<std::collections::HashSet<_>>()
            .len(),
        32
    );
    let mut state =
        egui::collapsing_header::CollapsingState::load_with_default_open(&ctx, initial[0].0, false);
    state.set_open(true);
    state.store(&ctx);
    let expanded = render(&monitors);
    assert!(expanded[0].1);
    assert!(expanded[1..].iter().all(|(_, open)| !open));
    monitors.reverse();
    let reordered = render(&monitors);
    assert_eq!(reordered.last().unwrap().0, initial[0].0);
    assert!(reordered.last().unwrap().1);
    assert!(reordered[..31].iter().all(|(_, open)| !open));
}

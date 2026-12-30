use super::sprite::{GALLOP, grazing_opening, yawn_opening};
use super::*;

fn draw(runner: &mut Runner, time: f64, hidden: bool, surprised: bool) -> egui::FullOutput {
    let ctx = egui::Context::default();
    let mut input = egui::RawInput {
        time: Some(time),
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(480.0, 80.0))),
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .occluded = Some(hidden);
    ctx.run_ui(input, |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            runner.show_with_motion(
                ui,
                if surprised {
                    Mood::Surprised
                } else {
                    Mood::Content
                },
                Default::default(),
                true,
                None,
            );
        });
    })
}

#[test]
fn hippo_passes_behind_reeds_and_returns_in_front_on_landing() {
    for (elapsed, behind) in [
        (0., false),
        (1., true),
        (4., true),
        (8., true),
        (8.9, false),
    ] {
        let mut runner = Runner::default();
        runner.antics.playing = Some(Playing {
            kind: Antic::Swim,
            elapsed,
        });
        let frame = draw(&mut runner, 0., false, false);
        let body = frame
            .shapes
            .iter()
            .position(|s| matches!(&s.shape,egui::Shape::Rect(r) if r.fill==HIPPO_BODY))
            .unwrap();
        let reeds=frame.shapes.iter().position(|s|matches!(&s.shape,egui::Shape::Mesh(m) if !m.vertices.is_empty() && m.vertices.iter().all(|v|v.uv.y>=0.58))).unwrap();
        assert_eq!(body < reeds, behind);
        frame.drop_without_applying_deltas();
    }
}

#[test]
fn hidden_lane_clears_the_previous_cancel_target() {
    let mut runner = Runner {
        cancel_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(20.))),
        ..Default::default()
    };
    draw(&mut runner, 0., true, true).drop_without_applying_deltas();
    assert!(runner.cancel_rect.is_none());
}

#[test]
fn skipped_ui_passes_do_not_advance_the_first_restored_frame() {
    let mut runner = Runner::default();
    runner.antics.playing = Some(Playing {
        kind: Antic::Jump,
        elapsed: 0.25,
    });
    draw(&mut runner, 0., false, false).drop_without_applying_deltas();
    draw(&mut runner, 60., false, false).drop_without_applying_deltas();
    assert_eq!(runner.phase, 0.);
    assert_eq!(runner.river_time, 0.);
    assert_eq!(runner.antics.playing.unwrap().elapsed, 0.25);
    draw(&mut runner, 60.1, false, false).drop_without_applying_deltas();
    assert!(runner.phase > 0.);
    assert!(runner.river_time > 0.);
    assert!(runner.antics.playing.unwrap().elapsed > 0.25);
}

#[test]
fn runner_moves_only_while_visible_and_freezes_for_the_sleep_countdown() {
    let mut runner = Runner::default();
    draw(&mut runner, 0.0, false, false).drop_without_applying_deltas();
    draw(&mut runner, 0.1, false, false).drop_without_applying_deltas();
    assert!(runner.phase > 0.0);
    let before = runner.phase;
    draw(&mut runner, 0.2, true, false).drop_without_applying_deltas();
    assert_eq!(runner.phase, before);
    draw(&mut runner, 0.3, false, true).drop_without_applying_deltas();
    assert_eq!(runner.phase, before);
    runner.pause_for_display_sleep();
    draw(&mut runner, 1.0, false, false).drop_without_applying_deltas();
    draw(&mut runner, 2.0, false, false).drop_without_applying_deltas();
    assert_eq!(runner.phase, before);
    assert!(runner.sleeping);
}

#[test]
fn reduced_motion_keeps_the_hippo_visible_and_wakes_only_for_deadlines() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.0);
    let mut runner = Runner::default();
    runner.antics.playing = Some(Playing {
        kind: Antic::Jump,
        elapsed: 0.25,
    });
    let pass = |runner: &mut Runner, time| {
        let output = ctx.run_ui(
            egui::RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(480.0, 100.0))),
                ..Default::default()
            },
            |ui| {
                runner.show(ui, Mood::Content, None, None);
            },
        );
        let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        let body = output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::epaint::Shape::Rect(r) if r.fill == HIPPO_BODY));
        output.drop_without_applying_deltas();
        assert!(body);
        delay
    };
    for index in 0..5 {
        pass(&mut runner, index as f64 * 0.1);
    }
    let delay = pass(&mut runner, 3.2);
    assert!(
        (Duration::from_secs(59)..=Duration::from_secs(60)).contains(&delay),
        "{delay:?}"
    );
    assert_eq!(runner.phase, 0.0);
    assert!(runner.antics.playing.is_none());
    runner.preview_cycle();
    assert!((Duration::from_secs(3)..=Duration::from_secs(4)).contains(&pass(&mut runner, 3.3)));
    runner.react(Mood::Happy);
    assert!((Duration::from_secs(2)..=REACTION_DURATION).contains(&pass(&mut runner, 3.4)));
    runner.preview_until = Some(Instant::now());
    runner.reaction = Some((Mood::Happy, Instant::now()));
    pass(&mut runner, 3.5);
    assert!(runner.reaction.is_none() && runner.preview_until.is_none());
}

#[test]
fn animation_wakes_are_bounded_and_stop_until_real_input_after_sleep() {
    fn pass(
        runner: &mut Runner,
        ctx: &egui::Context,
        time: f64,
        hidden: bool,
        surprised: bool,
        events: Vec<egui::Event>,
    ) -> Duration {
        let mut input = egui::RawInput {
            time: Some(time),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(480.0, 80.0))),
            events,
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .occluded = Some(hidden);
        let output = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                runner.show_with_motion(
                    ui,
                    if surprised {
                        Mood::Surprised
                    } else {
                        Mood::Content
                    },
                    Default::default(),
                    true,
                    None,
                );
            });
        });
        let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        output.drop_without_applying_deltas();
        delay
    }
    let mut runner = Runner::default();
    let ctx = egui::Context::default();
    for index in 0..6 {
        let delay = pass(&mut runner, &ctx, index as f64 * 0.1, false, false, vec![]);
        if index >= 3 {
            assert!(delay >= Duration::from_millis(99) && delay <= Duration::from_millis(101));
        }
    }
    for (hidden, surprised) in [(true, false), (false, true)] {
        for index in 0..4 {
            let delay = pass(
                &mut runner,
                &ctx,
                1.0 + index as f64 * 0.1,
                hidden,
                surprised,
                vec![],
            );
            if index >= 2 {
                assert_eq!(delay, Duration::MAX);
            }
        }
    }
    runner.pause_for_display_sleep();
    for index in 0..4 {
        let delay = pass(
            &mut runner,
            &ctx,
            2.0 + index as f64 * 0.1,
            false,
            false,
            vec![],
        );
        if index >= 2 {
            assert_eq!(delay, Duration::MAX);
        }
    }
    assert!(runner.sleeping);
    pass(
        &mut runner,
        &ctx,
        3.0,
        false,
        false,
        vec![egui::Event::PointerMoved(Pos2::new(100.0, 50.0))],
    );
    assert!(!runner.sleeping);
}

#[test]
fn grazing_repeats_a_toothy_open_and_closed_bite_in_both_directions() {
    assert_eq!(
        [0.05, 0.15, 0.25, 0.35, 0.45, 0.55, 0.65, 0.75].map(grazing_opening),
        [None, Some(2), Some(3), Some(2), None, None, None, Some(2)]
    );
    for facing_right in [false, true] {
        for (elapsed, opening) in [(0.05, 0.0), (0.25, 3.0), (0.45, 0.0), (0.75, 2.0)] {
            let ctx = egui::Context::default();
            let output = ctx.run_ui(Default::default(), |ui| {
                draw_scene(
                    ui.painter(),
                    Pos2::ZERO,
                    facing_right,
                    true,
                    Mood::Content,
                    Some(Playing {
                        kind: Antic::Graze,
                        elapsed,
                    }),
                    (crate::theme::Palette::new(true), true),
                );
            });
            let rects = |colour| {
                output
                    .shapes
                    .iter()
                    .filter_map(move |shape| match &shape.shape {
                        egui::epaint::Shape::Rect(rect) if rect.fill == colour => Some(rect.rect),
                        _ => None,
                    })
            };
            assert_eq!(rects(IVORY).count(), if opening == 0.0 { 0 } else { 2 });
            let mouth = rects(MOUTH_INTERIOR).next();
            if opening == 0.0 {
                assert!(mouth.is_none());
            } else {
                let mouth = mouth.unwrap();
                assert_eq!(mouth.height(), opening * SCALE);
                assert!(rects(IVORY).all(|tooth| mouth.contains_rect(tooth)));
            }
            assert!(rects(GRASS).any(|grass| grass.top() == 21.0 * SCALE));
            output.drop_without_applying_deltas();
        }
    }
}

#[test]
fn yawn_opens_holds_and_closes_a_toothy_mouth_in_both_directions() {
    assert_eq!(
        [0.0, 0.16, 0.40, 0.60, 0.85, 1.0].map(yawn_opening),
        [0, 5, 9, 9, 4, 0]
    );
    for facing in [false, true] {
        for progress in [0.0, 0.5, 1.0] {
            let ctx = egui::Context::default();
            let output = ctx.run_ui(Default::default(), |ui| {
                draw_scene(
                    ui.painter(),
                    Pos2::ZERO,
                    facing,
                    true,
                    Mood::Content,
                    Some(Playing {
                        kind: Antic::Yawn,
                        elapsed: progress * Antic::Yawn.duration(),
                    }),
                    (crate::theme::Palette::new(true), true),
                );
            });
            let rectangles = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::epaint::Shape::Rect(rectangle) => Some(rectangle),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let teeth = rectangles
                .iter()
                .filter(|rect| rect.fill == Color32::from_rgb(255, 237, 182))
                .count();
            assert_eq!(teeth, if progress == 0.5 { 4 } else { 0 });
            if progress == 0.5 {
                assert!(
                    rectangles
                        .iter()
                        .any(|rect| rect.fill == Color32::from_rgb(93, 44, 61)
                            && rect.rect.height() >= 9.0)
                );
            }
            output.drop_without_applying_deltas();
        }
    }
}

#[test]
#[ignore = "writes a local preview image for visual review"]
fn render_hippo_preview() {
    let palette = crate::theme::Palette::new(true);
    let mut preview =
        image::RgbaImage::from_pixel(480, 72, image::Rgba(palette.background.to_array()));
    let ctx = egui::Context::default();
    let output = ctx.run_ui(Default::default(), |ui| {
        for (index, playing) in [
            None,
            Some(Playing {
                kind: Antic::Yawn,
                elapsed: 1.3,
            }),
            Some(Playing {
                kind: Antic::Wallow,
                elapsed: 0.6,
            }),
            Some(Playing {
                kind: Antic::Gallop,
                elapsed: 1.5,
            }),
            Some(Playing {
                kind: Antic::Shake,
                elapsed: 2.0,
            }),
        ]
        .into_iter()
        .enumerate()
        {
            draw_scene(
                ui.painter(),
                Pos2::new(9.0 + 94.0 * index as f32, 14.0),
                index != 4,
                true,
                Mood::Content,
                playing,
                (palette, false),
            );
        }
    });
    for shape in &output.shapes {
        if let egui::epaint::Shape::Rect(pixel) = &shape.shape {
            for y in pixel.rect.top() as u32..pixel.rect.bottom() as u32 {
                for x in pixel.rect.left() as u32..pixel.rect.right() as u32 {
                    image::Pixel::blend(
                        preview.get_pixel_mut(x, y),
                        &image::Rgba(pixel.fill.to_srgba_unmultiplied()),
                    );
                }
            }
        }
    }
    output.drop_without_applying_deltas();
    preview.save(".build/hippo-preview.png").unwrap();
    image::imageops::resize(&preview, 1920, 288, image::imageops::FilterType::Nearest)
        .save(".build/hippo-preview-4x.png")
        .unwrap();
}

#[test]
fn jump_lifts_feet_and_keeps_shadow_on_the_bank() {
    let ctx = egui::Context::default();
    for night in [false, true] {
        for right in [false, true] {
            for (progress, lift) in [(0., 0.), (0.5, 8.), (0.99, 0.)] {
                let out = ctx.run_ui(Default::default(), |ui| {
                    draw_scene(
                        ui.painter(),
                        Pos2::ZERO,
                        right,
                        true,
                        Mood::Content,
                        Some(Playing {
                            kind: Antic::Jump,
                            elapsed: progress * Antic::Jump.duration(),
                        }),
                        (crate::theme::Palette::new(true), night),
                    );
                });
                let mut foot = 0_f32;
                let mut shadow = 0_f32;
                for shape in &out.shapes {
                    if let egui::Shape::Rect(r) = &shape.shape {
                        if r.fill == HIPPO_OUTLINE {
                            foot = foot.max(r.rect.bottom());
                        } else if r.fill.a() < 255 && r.rect.top() == 24. * SCALE {
                            shadow = r.rect.width();
                        }
                    }
                }
                out.drop_without_applying_deltas();
                assert_eq!(foot, (25. - lift) * SCALE);
                assert_eq!(
                    shadow,
                    if night {
                        0.
                    } else {
                        (30. - lift * 1.5) * SCALE
                    }
                );
            }
        }
    }
}

#[test]
fn blink_closes_and_reopens_the_eye_without_changing_the_rest_pose() {
    let ctx = egui::Context::default();
    for (time, width) in [
        (3.0, 1.0),
        (3.2, 3.0),
        (3.4, 1.0),
        (7.8, 3.0),
        (7.9, 1.0),
        (8.1, 3.0),
        (8.3, 1.0),
    ] {
        let output = ctx.run_ui(
            egui::RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ui| {
                draw_scene(
                    ui.painter(),
                    Pos2::ZERO,
                    true,
                    false,
                    Mood::Content,
                    None,
                    (crate::theme::Palette::new(true), true),
                );
            },
        );
        let eye = Pos2::new(27.5 * SCALE, 8.5 * SCALE);
        assert!(output.shapes.iter().any(|s| matches!(&s.shape,
            egui::epaint::Shape::Rect(r) if r.fill == HIPPO_OUTLINE && r.rect.contains(eye) && r.rect.width() == width * SCALE)));
        output.drop_without_applying_deltas();
    }
}

#[test]
fn both_gallops_cycle_through_six_distinct_footprints() {
    let ctx = egui::Context::default();
    for right in [true, false] {
        for kind in [Antic::Gallop, Antic::SmokeFire] {
            let mut poses = Vec::new();
            for n in 0..=6 {
                let elapsed = n as f32 * 0.1
                    + if kind == Antic::SmokeFire {
                        Antic::SPARK
                    } else {
                        0.
                    };
                let output = ctx.run_ui(Default::default(), |ui| {
                    draw_scene(
                        ui.painter(),
                        Pos2::new(40., 20.),
                        right,
                        false,
                        Mood::Content,
                        Some(Playing { kind, elapsed }),
                        (crate::theme::Palette::new(true), true),
                    );
                });
                // Measure feet relative to the body, so a bouncing sprite
                // with stationary legs cannot pass this test.
                let mut feet = Vec::new();
                for shape in &output.shapes {
                    if let egui::Shape::Rect(r) = &shape.shape {
                        let y = (r.rect.top() - 20.) / SCALE + GALLOP[n % 6].0;
                        if r.fill == HIPPO_OUTLINE && y >= 22. {
                            feet.push((r.rect.left() as i32, y as i32));
                        }
                    }
                }
                assert!(!feet.is_empty());
                if n < 6 {
                    assert!(!poses.contains(&feet));
                    poses.push(feet);
                } else {
                    assert_eq!(poses[0], feet);
                }
                output.drop_without_applying_deltas();
            }
        }
    }
}

#[test]
fn four_separate_feet_remain_visible_in_both_directions_and_strides() {
    for facing in [false, true] {
        for stride in Step::WALK.into_iter().chain([Step::Still]) {
            for mood in [Mood::Content, Mood::Surprised] {
                let ctx = egui::Context::default();
                let output = ctx.run_ui(Default::default(), |ui| {
                    draw_hippo(
                        ui.painter(),
                        Pos2::ZERO,
                        facing,
                        stride,
                        mood,
                        crate::theme::Palette::new(true),
                    );
                });
                let mut feet: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::epaint::Shape::Rect(pixel)
                            if pixel.fill == HIPPO_OUTLINE
                                && pixel.rect.top() < 22.5 * SCALE
                                && pixel.rect.bottom() > 22.5 * SCALE =>
                        {
                            Some(pixel.rect)
                        }
                        _ => None,
                    })
                    .collect();
                feet.sort_by(|a, b| a.left().total_cmp(&b.left()));
                assert_eq!(feet.len(), 4);
                let edge = if facing {
                    feet[3].right() - SCALE / 2.0
                } else {
                    feet[0].left() + SCALE / 2.0
                };
                for y in 18..23 {
                    let point = Pos2::new(edge, (y as f32 + 0.5) * SCALE);
                    let ink = output
                        .shapes
                        .iter()
                        .rev()
                        .find_map(|shape| match &shape.shape {
                            egui::Shape::Rect(r) if r.rect.contains(point) => Some(r.fill),
                            _ => None,
                        });
                    assert_eq!(
                        ink,
                        Some(HIPPO_OUTLINE),
                        "Foreleg gap: {stride:?} {point:?}"
                    );
                }
                let mut heights = feet.iter().map(|r| r.bottom() / SCALE).collect::<Vec<_>>();
                if !facing {
                    heights.reverse();
                }
                let expected = match stride {
                    Step::LiftFront => [23., 25., 24., 24.],
                    Step::LiftBack => [24., 24., 23., 25.],
                    _ => [24., 25., 24., 25.],
                };
                assert_eq!(heights, expected);
                assert!(feet.windows(2).all(|pair| pair[0].right() < pair[1].left()));
                let pair_gap = feet[2].left() - feet[1].right();
                assert!(pair_gap >= 6.0 * SCALE);
                assert!(feet[1].right() < SPRITE_SIZE.x / 2.0);
                assert!(feet[2].left() > SPRITE_SIZE.x / 2.0);
                for foot in feet {
                    assert!(output.shapes.iter().any(|shape| {
                        matches!(&shape.shape, egui::epaint::Shape::Rect(pixel)
                            if pixel.fill == HIPPO_BODY
                                && pixel.rect.bottom() == foot.bottom() - SCALE
                                && pixel.rect.left() > foot.left()
                                && pixel.rect.right() < foot.right())
                    }));
                    if foot.bottom() == 25.0 * SCALE {
                        let points = [19.5, 20.5, 21.5, 22.5];
                        for y in points {
                            let point = Pos2::new(foot.center().x, y * SCALE);
                            let colour = output.shapes.iter().rev().find_map(|shape| match &shape
                                .shape
                            {
                                egui::epaint::Shape::Rect(pixel) if pixel.rect.contains(point) => {
                                    Some(pixel.fill)
                                }
                                _ => None,
                            });
                            assert_eq!(
                                colour,
                                Some(HIPPO_BODY),
                                "Seam at the near-leg joint: {point:?}"
                            );
                        }
                    }
                }
                output.drop_without_applying_deltas();
            }
        }
    }
}

#[test]
fn hippo_pixels_fit_the_footer_in_each_mood_direction_and_theme() {
    for dark in [true, false] {
        for mood in [
            Mood::Content,
            Mood::Curious,
            Mood::Thinking,
            Mood::Happy,
            Mood::Worried,
            Mood::Surprised,
        ] {
            for facing_right in [true, false] {
                for stride in Step::WALK.into_iter().chain([Step::Still]) {
                    let ctx = egui::Context::default();
                    let origin = Pos2::new(20.0, 20.0);
                    let bounds = Rect::from_min_size(origin, SPRITE_SIZE);
                    let output = ctx.run_ui(Default::default(), |ui| {
                        draw_hippo(
                            ui.painter(),
                            origin,
                            facing_right,
                            stride,
                            mood,
                            crate::theme::Palette::new(dark),
                        );
                    });
                    let mut rectangles = 0;
                    for shape in &output.shapes {
                        if let egui::epaint::Shape::Rect(shape) = &shape.shape {
                            rectangles += 1;
                            assert!(bounds.contains_rect(shape.rect));
                        }
                    }
                    assert!(rectangles >= 10);
                    output.drop_without_applying_deltas();
                }
            }
        }
    }
}

#[test]
fn reactions_expire_and_never_override_sleep_errors_or_ongoing_operations() {
    let mut runner = Runner::default();
    runner.react(Mood::Happy);
    let deadline = runner.reaction.unwrap().1;
    let before = deadline - Duration::from_millis(1);
    assert_eq!(runner.mood_at(Mood::Content, before), Mood::Happy);
    assert_eq!(runner.mood_at(Mood::Worried, before), Mood::Worried);
    assert_eq!(runner.mood_at(Mood::Thinking, before), Mood::Thinking);
    assert_eq!(runner.mood_at(Mood::Surprised, before), Mood::Surprised);
    assert_eq!(runner.mood_at(Mood::Content, deadline), Mood::Content);
    assert!(runner.reaction.is_none());
    runner.pause_for_display_sleep();
    runner.react(Mood::Curious);
    assert_eq!(runner.mood_at(Mood::Worried, before), Mood::Surprised);
}

#[test]
fn every_antic_is_clipped_to_the_footer_at_both_edges_in_both_themes() {
    for dark in [true, false] {
        for facing_right in [true, false] {
            for kind in [
                Antic::Jump,
                Antic::Graze,
                Antic::Yawn,
                Antic::Bump,
                Antic::Smoke,
                Antic::Swim,
                Antic::Shake,
                Antic::Gallop,
                Antic::Wallow,
                Antic::Splash,
                Antic::SmokeFire,
                Antic::Poop,
            ] {
                for progress in [0.0, 0.25, 0.5, 0.75, 0.99] {
                    for x in [0.0, 200.0 - SPRITE_SIZE.x] {
                        let ctx = egui::Context::default();
                        let lane = Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(200.0, FOOTER_LANE_HEIGHT as f32),
                        );
                        let output = ctx.run_ui(
                            egui::RawInput {
                                screen_rect: Some(lane),
                                ..Default::default()
                            },
                            |ui| {
                                let painter = ui.painter().with_clip_rect(lane);
                                draw_scene(
                                    &painter,
                                    Pos2::new(x, FOOTER_LANE_HEIGHT as f32 - SPRITE_SIZE.y),
                                    facing_right,
                                    true,
                                    Mood::Content,
                                    Some(Playing {
                                        kind,
                                        elapsed: progress * kind.duration(),
                                    }),
                                    (crate::theme::Palette::new(dark), dark),
                                );
                            },
                        );
                        let mut rectangles = 0;
                        for shape in &output.shapes {
                            if let egui::epaint::Shape::Rect(rectangle) = &shape.shape {
                                rectangles += 1;
                                assert!(rectangle.rect.is_finite());
                                assert!(lane.contains_rect(shape.clip_rect));
                            }
                        }
                        assert!(rectangles >= 10, "Missing hippo: {kind:?}");
                        output.drop_without_applying_deltas();
                    }
                }
            }
        }
    }
}

#[test]
fn hiding_or_sleeping_does_not_advance_idle_antics_and_reactions_cancel_them() {
    let mut runner = Runner::default();
    runner.antics.playing = Some(Playing {
        kind: Antic::Jump,
        elapsed: 0.25,
    });
    draw(&mut runner, 1.0, true, false).drop_without_applying_deltas();
    draw(&mut runner, 1000.0, true, false).drop_without_applying_deltas();
    assert_eq!(runner.antics.playing.unwrap().elapsed, 0.25);
    draw(&mut runner, 1001.0, false, true).drop_without_applying_deltas();
    assert!(runner.antics.playing.is_none());
    runner.antics.playing = Some(Playing {
        kind: Antic::SmokeFire,
        elapsed: 0.0,
    });
    runner.pause_for_display_sleep();
    assert!(runner.antics.playing.is_none());
}

#[test]
fn each_hippo_emotion_has_a_distinct_expression() {
    let mut poses = Vec::new();
    for mood in [
        Mood::Content,
        Mood::Curious,
        Mood::Thinking,
        Mood::Happy,
        Mood::Worried,
        Mood::Surprised,
    ] {
        let ctx = egui::Context::default();
        let output = ctx.run_ui(Default::default(), |ui| {
            draw_hippo(
                ui.painter(),
                Pos2::ZERO,
                true,
                Step::Still,
                mood,
                crate::theme::Palette::new(true),
            );
        });
        let rectangles: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::epaint::Shape::Rect(shape) = &shape.shape {
                    Some((shape.rect, shape.fill))
                } else {
                    None
                }
            })
            .collect();
        assert!(!rectangles.is_empty());
        assert!(
            !poses.contains(&rectangles),
            "Duplicate hippo expression: {mood:?}"
        );
        poses.push(rectangles);
        output.drop_without_applying_deltas();
    }
}

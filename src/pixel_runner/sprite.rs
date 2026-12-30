//! Hippo poses, expressions, shadows and props on the riverbank.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mouth {
    Closed,
    Chewing(u8),
    Yawning(u8),
}

pub(super) fn draw_shadow(painter: &egui::Painter, origin: Pos2, right: bool, lift: f32) {
    // The shadow stays on the bank, centred under the feet rather than the snout.
    let centre = if right { 17. } else { SPRITE_WIDTH - 17. };
    let half = 15. - (lift * 0.75).round();
    let colour = Color32::from_black_alpha((114. - 5. * lift) as u8);
    for (y, extent) in [(24., half), (25., half - 3.)] {
        painter.rect_filled(
            Rect::from_min_size(
                origin + Vec2::new(centre - extent, y) * SCALE,
                Vec2::new(2. * extent, 1.) * SCALE,
            ),
            0.,
            colour,
        );
    }
}

pub(super) fn draw_scene(
    painter: &egui::Painter,
    mut origin: Pos2,
    mut facing_right: bool,
    walking: bool,
    mut mood: Mood,
    playing: Option<Playing>,
    (palette, night): (crate::theme::Palette, bool),
) {
    let mut mouth = Mouth::Closed;
    let ground = origin.round();
    let mut lift = 0.;
    let mut stride = if walking && !matches!(mood, Mood::Thinking | Mood::Worried | Mood::Surprised)
    {
        Step::at(painter.ctx().input(|i| i.time))
    } else {
        Step::Still
    };
    if let Some(active) = playing {
        let progress = active.progress();
        match active.kind {
            Antic::Jump => {
                // One beat to crouch on take-off and landing. Keep the feet
                // tucked in flight instead of continuing to run through the air.
                let flight = ((progress - 0.12) / 0.76).clamp(0., 1.);
                lift = 32. * flight * (1. - flight);
                origin.y += SCALE * (1. - lift);
                stride = Step::Tucked;
                mood = Mood::Happy;
            }
            Antic::Graze => {
                if let Some(opening) = grazing_opening(active.elapsed) {
                    mouth = Mouth::Chewing(opening);
                }
                stride = Step::Still;
            }
            Antic::Bump => {
                stride = Step::Still;
                facing_right = !facing_right;
                origin.x += (active.elapsed * 22.).sin() * 4. * (1. - progress).powi(2);
                mood = Mood::Surprised;
            }
            Antic::SmokeFire if active.elapsed >= Antic::ROLL_START => {
                if !night {
                    draw_shadow(painter, ground, facing_right, 0.);
                }
                wildlife::roll(
                    painter,
                    ground,
                    facing_right,
                    active.elapsed - Antic::ROLL_START,
                    palette,
                );
                return;
            }
            Antic::SmokeFire if active.elapsed < Antic::SPARK => {
                stride = Step::Still;
                mood = Mood::Surprised;
            }
            Antic::Gallop | Antic::SmokeFire => {
                let elapsed = if active.kind == Antic::SmokeFire {
                    mood = Mood::Surprised;
                    active.elapsed - Antic::SPARK
                } else {
                    active.elapsed
                };
                hoof_dust(painter, ground, facing_right, elapsed);
                let frame =
                    ((elapsed / FRAME_INTERVAL.as_secs_f32()).round() as usize) % GALLOP.len();
                stride = Step::Gallop(frame);
                lift = GALLOP[frame].0;
                origin.y -= lift * SCALE;
            }
            Antic::Swim => {
                wildlife::swim(painter, ground, facing_right, active, palette, night);
                return;
            }
            Antic::Wallow => {
                wildlife::wallow(painter, ground, facing_right, active, palette);
                return;
            }
            Antic::Splash => {
                stride = Step::Tucked;
                origin.y += (active.elapsed * 9.).sin().round();
                mood = Mood::Happy;
            }
            Antic::Shake => {
                origin.x +=
                    (active.elapsed * 21.).sin() * 4. * (progress * std::f32::consts::PI).sin();
                mood = Mood::Happy;
            }
            Antic::Smoke | Antic::Poop => stride = Step::Still,
            Antic::Yawn => {
                let opening = yawn_opening(progress);
                if opening > 0 {
                    mouth = Mouth::Yawning(opening);
                }
                mood = Mood::Curious;
                stride = Step::Still;
            }
        }
    }
    // A slight rise as weight transfers onto a planted pair of feet.
    if walking && playing.is_none() && matches!(stride, Step::LiftFront | Step::LiftBack) {
        origin.y -= 1.;
    }
    origin = origin.round();
    if !night {
        draw_shadow(painter, ground, facing_right, lift);
    }
    if mouth == Mouth::Closed {
        draw_hippo(painter, origin, facing_right, stride, mood, palette);
    } else {
        draw_hippo_with_mouth(painter, origin, facing_right, stride, mood, palette, mouth);
    }
    if let Some(active) = playing {
        draw_props(painter, origin, facing_right, active, palette);
    }
}

fn hoof_dust(painter: &egui::Painter, ground: Pos2, facing_right: bool, elapsed: f32) {
    // Ground the dust at push-off, behind the raised sprite.
    let cycle = FRAME_INTERVAL.as_secs_f32() * GALLOP.len() as f32;
    let beat = (elapsed / cycle).rem_euclid(1.);
    for i in 0..5 {
        let age = (beat - i as f32 * 0.045) / 0.75;
        if !(0.0..1.).contains(&age) {
            continue;
        }
        let dx = 8. - age * (12. + i as f32 * 2.);
        let x = if facing_right {
            dx
        } else {
            SPRITE_WIDTH - dx - 2.
        };
        let y = 24. - 4. * age * (1. - age) * (2. + (i % 3) as f32);
        painter.rect_filled(
            Rect::from_min_size(
                ground + Vec2::new(x.round(), y.round()) * SCALE,
                Vec2::new(if age < 0.5 { 4. } else { 2. }, 2.),
            ),
            0.,
            Color32::from_rgb(185, 154, 111).gamma_multiply(0.85 * (1. - age)),
        );
    }
}

pub(super) fn yawn_opening(progress: f32) -> u8 {
    let open = (progress / 0.32).min((1.0 - progress) / 0.30);
    let t = open.clamp(0., 1.);
    (t * t * (3. - 2. * t) * 9.).round() as u8
}

pub(super) fn grazing_opening(elapsed: f32) -> Option<u8> {
    const CHEW: [Option<u8>; 6] = [None, Some(2), Some(3), Some(2), None, None];
    CHEW[(elapsed * 10.0) as usize % CHEW.len()]
}

fn draw_props(
    painter: &egui::Painter,
    origin: Pos2,
    facing_right: bool,
    active: Playing,
    palette: crate::theme::Palette,
) {
    let pixel = |x: f32, y: f32, width: f32, height: f32, colour: Color32| {
        let x = if facing_right {
            x
        } else {
            SPRITE_WIDTH - x - width
        };
        painter.rect_filled(
            Rect::from_min_size(
                origin + Vec2::new(x * SCALE, y * SCALE),
                Vec2::new(width * SCALE, height * SCALE),
            ),
            0.0,
            colour,
        );
    };
    let time = active.elapsed;
    match active.kind {
        Antic::Jump | Antic::Yawn | Antic::Swim | Antic::Wallow => {}
        Antic::Gallop => {}
        Antic::Splash | Antic::Shake => {
            let shaking = active.kind == Antic::Shake;
            let water = Color32::from_rgb(145, 221, 239);
            // Each splash starts at the forefeet. A shake sheds droplets
            // from the shoulders, with shorter arcs as the hippo dries.
            for i in 0..10 {
                let spread = (i / 2) as f32 / 4.;
                let period = if shaking { 0.48 } else { 0.78 };
                let age = (time - spread * 0.16) / period;
                if age < 0. || age.floor() >= 3. {
                    continue;
                }
                let t = age.fract();
                let side = if i % 2 == 0 { -1. } else { 1. };
                let x = if shaking { 18. + side * 8. } else { 29. };
                let source = if shaking { 10. } else { 24. };
                let height = if shaking { 8. - age.floor() * 2. } else { 14. };
                let dx = side * t * (10. + 14. * spread);
                let y = source + (24. - source) * t * t
                    - height * (1. - 0.45 * spread) * 4. * t * (1. - t);
                let fade = ((1. - t) * 4.).min(1.);
                pixel(
                    (x + dx).round(),
                    y.round(),
                    1.,
                    if t < 0.3 { 2. } else { 1. },
                    water.gamma_multiply(fade),
                );
                if t > 0.85 {
                    pixel(
                        (x + dx).round() - 1.,
                        24.,
                        3.,
                        1.,
                        water.gamma_multiply(fade),
                    );
                }
            }
        }
        Antic::Graze => {
            for x in [31.0, 34.0, 37.0] {
                pixel(x, 21.0, 1.0, 3.0, GRASS);
                pixel(
                    x - 1.0 + (time * 5. + x).sin().round(),
                    20.0,
                    1.0,
                    1.0,
                    GRASS,
                );
            }
            let bite_height =
                grazing_opening(active.elapsed).map_or(15.0, |jaw| 14.0 + f32::from(jaw));
            pixel(35.0, bite_height, 3.0, 1.0, GRASS);
            pixel(37.0, bite_height - 1.0, 1.0, 1.0, GRASS);
        }
        Antic::Smoke => {
            pixel(34.0, 15.0, 4.0, 1.0, Color32::from_gray(224));
            pixel(38.0, 15.0, 1.0, 1.0, Color32::from_rgb(236, 111, 57));
            for index in 0..3 {
                let phase = (time * 0.8 + index as f32 / 3.).fract();
                let drift = (phase * 7. + 2. * (time * 4. + phase * 5.).sin()).round();
                let size = 1. + (phase * 2.).round();
                pixel(
                    38. - drift,
                    13. - (phase * 16.).round(),
                    size,
                    size,
                    palette.muted.gamma_multiply(1. - phase),
                );
            }
        }
        Antic::Bump => {
            let colours = [
                palette.warning,
                palette.accent,
                Color32::from_rgb(223, 129, 190),
            ];
            for (index, colour) in colours.into_iter().enumerate() {
                let angle = time * 7. + index as f32 * std::f32::consts::TAU / 3.;
                let x = 20. + (angle.cos() * 9.).round();
                let y = -2. + (angle.sin() * 2.).round();
                pixel(x - 1., y, 3., 1., colour);
                pixel(x, y - 1., 1., 3., colour);
            }
        }
        Antic::SmokeFire => {
            // A spark blows back from the cigarette before the flames catch.
            if time <= Antic::SPARK {
                let t = time / Antic::SPARK;
                let x = (38. - 24. * t).round();
                let y = (15. - 10. * t - 64. * t * (1. - t)).round();
                pixel(x, y, 2., 2., Color32::from_rgb(239, 87, 36));
                pixel(x, y, 1., 1., Color32::from_rgb(255, 224, 95));
                return;
            }
            flames(pixel, time, ((time - Antic::SPARK) * 5.).clamp(0., 1.));
        }
        Antic::Poop => {
            for index in 0..5 {
                let t = (active.progress() * 1.7 - index as f32 * 0.12).clamp(0.0, 1.0);
                if t > 0.0 && t < 1.0 {
                    pixel(
                        (-2. - (14. + index as f32) * t).round(),
                        (15. - 26. * t * (1. - t) + 8. * t).round(),
                        2.0,
                        2.0,
                        Color32::from_rgb(133, 91, 59),
                    );
                }
            }
        }
    }
}

pub(super) fn flames(mut pixel: impl FnMut(f32, f32, f32, f32, Color32), time: f32, heat: f32) {
    let gold = Color32::from_rgb(255, 181, 40);
    // Round the lobes above the back. The shoulder and rump sit
    // one pixel lower than the centre of the sprite.
    let tongues = [(8., 7., 3.6, 0.), (14., 12., 5.1, 2.1), (19., 8., 3.5, 4.5)];
    for (inset, colour) in [
        (0., Color32::from_rgb(203, 58, 37)),
        (1., Color32::from_rgb(255, 103, 22)),
        (2., gold),
        (3., Color32::from_rgb(255, 242, 153)),
    ] {
        for (x, size, width, phase) in tongues {
            let wave = time * 9. + phase;
            let height = heat * (size + 1.5 * wave.sin() + 0.7 * (wave * 1.7).cos()) - inset * 2.;
            let centre = 14. + (x - 14.) * heat;
            for row in 0..height.ceil() as i32 {
                let t = row as f32 / height;
                let drift = row as f32 * (0.26 + 0.16 * (wave - t * 5.).sin());
                let radius = (width - inset * 0.8) * heat * (1. - t * t).sqrt() * (1. - 0.48 * t);
                let left = (centre - drift - radius).round();
                let right = (centre - drift + radius).round().max(left + 1.);
                let y = 7. - row as f32;
                if row == 0 {
                    for (lo, hi) in [(6., 9.), (19., 22.)] {
                        let start = left.max(lo);
                        let end = right.min(hi);
                        if end > start {
                            pixel(start, y, end - start, 1., colour);
                        }
                    }
                } else {
                    pixel(left, y, right - left, 1., colour);
                }
            }
        }
    }
    // Wrap the bright rim around the two lower steps of the back.
    for (x, y, width) in [
        (5., 8., 2.),
        (7., 7., 3.),
        (10., 6., 8.),
        (18., 7., 3.),
        (21., 8., 1.),
    ] {
        pixel(x, y, width, 1., gold.gamma_multiply(heat * 0.68));
    }
    // Warm reflected light falls away down the flank.
    let glow = heat * (0.56 + 0.10 * (time * 11.).sin());
    for (x, y, width, amount) in [
        (10., 7., 8., 1.),
        (7., 8., 14., 0.78),
        (6., 9., 15., 0.5),
        (8., 10., 11., 0.25),
    ] {
        pixel(x, y, width, 1., gold.gamma_multiply(glow * amount));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Frozen,
    Tucked,
    Still,
    Extended,
    LiftFront,
    Gathered,
    LiftBack,
    Gallop(usize),
}

// One pose per 100 ms. Body rise, then (reach, lift) for the far hind,
// near hind, far fore and near fore feet, in sprite pixels.
pub(super) const GALLOP: [(f32, [(i8, i8); 4]); 6] = [
    (0., [(-2, 0), (-1, 0), (-2, 2), (-1, 2)]),
    (1., [(-3, 0), (-2, 1), (0, 2), (2, 1)]),
    (2., [(-3, 1), (-1, 2), (2, 1), (4, 0)]),
    (1., [(-1, 2), (2, 2), (1, 0), (3, 0)]),
    (0., [(2, 1), (3, 1), (-1, 0), (1, 0)]),
    (0., [(1, 0), (2, 0), (-3, 1), (-2, 1)]),
];

// Keep each hip and shoulder fixed while the lower leg swings.
fn running_leg(
    pixel: &mut impl FnMut(f32, f32, f32, f32, Color32),
    x: f32,
    top: i32,
    foot: (i8, i8),
    fill: Color32,
) {
    let (reach, lift) = foot;
    let sole = 24 - i32::from(lift);
    for row in top..=sole {
        let travel = (row - top) as f32 / (sole - top) as f32;
        let left = x + (f32::from(reach) * travel).round();
        pixel(left, row as f32, 4., 1., HIPPO_OUTLINE);
        if row < sole {
            pixel(left + 1., row as f32, 2., 1., fill);
        }
    }
}

impl Step {
    pub(super) const WALK: [Self; 4] = [
        Self::Extended,
        Self::LiftFront,
        Self::Gathered,
        Self::LiftBack,
    ];

    pub(super) fn at(time: f64) -> Self {
        Self::WALK[(time * 8.0) as usize % Self::WALK.len()]
    }
}

pub(super) fn draw_hippo(
    painter: &egui::Painter,
    origin: Pos2,
    facing_right: bool,
    stride: Step,
    mood: Mood,
    palette: crate::theme::Palette,
) {
    draw_hippo_with_mouth(
        painter,
        origin,
        facing_right,
        stride,
        mood,
        palette,
        Mouth::Closed,
    );
}

fn draw_hippo_with_mouth(
    painter: &egui::Painter,
    origin: Pos2,
    facing_right: bool,
    stride: Step,
    mood: Mood,
    palette: crate::theme::Palette,
    mouth: Mouth,
) {
    draw_scaled(
        painter,
        origin,
        facing_right,
        stride,
        mood,
        (palette, mouth),
        SCALE,
    );
}
pub(super) fn draw_scaled(
    painter: &egui::Painter,
    origin: Pos2,
    facing_right: bool,
    stride: Step,
    mood: Mood,
    (palette, mouth): (crate::theme::Palette, Mouth),
    scale: f32,
) {
    let pixel = |x: f32, y: f32, width: f32, height: f32, colour: Color32| {
        let x = if facing_right {
            x
        } else {
            SPRITE_WIDTH - x - width
        };
        painter.rect_filled(
            Rect::from_min_size(
                origin + Vec2::new(x * scale, y * scale),
                Vec2::new(width * scale, height * scale),
            ),
            0.0,
            colour,
        );
    };
    let blink = matches!(mood, Mood::Content | Mood::Curious)
        && stride != Step::Frozen
        && painter.ctx().input(|input| {
            let t = input.time.rem_euclid(9.0);
            (3.1..3.28).contains(&t) || (7.7..7.86).contains(&t) || (8.0..8.16).contains(&t)
        });
    hippo_pixels(pixel, stride, mood, palette, mouth, blink);
}

pub(super) fn hippo_pixels(
    mut pixel: impl FnMut(f32, f32, f32, f32, Color32),
    stride: Step,
    mood: Mood,
    palette: crate::theme::Palette,
    mouth: Mouth,
    blink: bool,
) {
    let shade = Color32::from_rgb(126, 133, 160);
    let pink = Color32::from_rgb(207, 147, 163);
    // Each passing pose lifts a diagonal pair while the other two feet
    // stay planted. A one-pixel tail flick follows the rear leg.
    let (swing, front_lift, back_lift) = match stride {
        Step::Still | Step::Frozen => (0.0, 0.0, 0.0),
        Step::Gallop(frame) => (0., 0., f32::from(GALLOP[frame].1[1].1).min(1.)),
        Step::Tucked => (0.0, 1.0, 1.0),
        Step::Extended => (-1.0, 0.0, 0.0),
        Step::LiftFront => (0.0, 1.0, 0.0),
        Step::Gathered => (1.0, 0.0, 0.0),
        Step::LiftBack => (0.0, 0.0, 1.0),
    };

    // The far legs go behind the silhouette, so the belly naturally hides
    // their upper ends. The near pair is painted over the belly below.
    if let Step::Gallop(frame) = stride {
        let feet = GALLOP[frame].1;
        running_leg(&mut pixel, 4., 17, feet[0], shade);
        running_leg(&mut pixel, 21., 17, feet[2], shade);
    } else {
        for (x, lift) in [(4.0 + swing, front_lift), (21.0 - swing, back_lift)] {
            pixel(x, 17.0, 4.0, 7.0 - lift, HIPPO_OUTLINE);
            pixel(x + 1.0, 17.0, 2.0, 6.0 - lift, HIPPO_BODY);
        }
    }
    // A short, fine tail hangs from the rump and flicks on the back step.
    pixel(3., 10., 2., 1., HIPPO_OUTLINE);
    pixel(2., 11., 1., 1., HIPPO_OUTLINE);
    pixel(1., 12., 1., 3. - back_lift, HIPPO_OUTLINE);
    pixel(1. - back_lift, 15. - back_lift, 1., 1., HIPPO_OUTLINE);
    for (x, y, w, h) in [
        (3.0, 11.0, 4.0, 7.0),
        (4.0, 9.0, 5.0, 11.0),
        (6.0, 7.0, 16.0, 14.0),
        (9.0, 6.0, 10.0, 16.0),
        (18.0, 8.0, 8.0, 13.0),
        (22.0, 7.0, 7.0, 13.0), // neck
        (24.0, 5.0, 9.0, 11.0),
        (27.0, 4.0, 4.0, 2.0), // crown
    ] {
        pixel(x, y, w, h, HIPPO_OUTLINE);
    }
    for (x, y, w, h) in [
        (4.0, 12.0, 3.0, 5.0),
        (5.0, 10.0, 4.0, 9.0),
        (7.0, 8.0, 14.0, 12.0),
        (10.0, 7.0, 8.0, 14.0),
        (19.0, 9.0, 6.0, 11.0),
        (23.0, 8.0, 5.0, 11.0),
        (25.0, 6.0, 7.0, 9.0),
    ] {
        pixel(x, y, w, h, HIPPO_BODY);
    }
    pixel(7.0, 18.0, 2.0, 2.0, shade);
    pixel(9.0, 19.0, 14.0, 1.0, shade);
    pixel(11.0, 8.0, 6.0, 1.0, HIPPO_HIGHLIGHT);
    // Only the near ear is visible in profile. A single muted inner pixel
    // leaves the outer cup the same colour as the head.
    pixel(24., 4., 2., 4., HIPPO_OUTLINE);
    pixel(23., 5., 4., 2., HIPPO_OUTLINE);
    pixel(24., 5., 2., 1., HIPPO_BODY);
    pixel(25., 6., 1., 1., Color32::from_rgb(167, 141, 152));

    if let Step::Gallop(frame) = stride {
        let feet = GALLOP[frame].1;
        running_leg(&mut pixel, 9., 19, feet[1], HIPPO_BODY);
        running_leg(&mut pixel, 26., 18, feet[3], HIPPO_BODY);
        pixel(10., 18., 2., 2., HIPPO_BODY);
        pixel(27., 17., 2., 2., HIPPO_BODY);
    } else {
        for (x, joint, sides, lift) in [
            (9.0 + swing, 18.0, 21.0, back_lift),
            (26.0 - swing, 17.0, 20.0, front_lift),
        ] {
            // Start the outline below the joint. Extend the uninterrupted fill
            // upwards through the belly contour so there's no crosswise seam.
            pixel(x, sides, 4.0, 25.0 - sides - lift, HIPPO_OUTLINE);
            pixel(x + 1.0, joint, 2.0, 24.0 - joint - lift, HIPPO_BODY);
        }
    }
    // Continue the outside of the near foreleg up to the muzzle, without
    // drawing a horizontal seam through the shoulder.
    pixel(29.0 - swing, 17.0, 1.0, 3.0, HIPPO_OUTLINE);

    if let Mouth::Yawning(jaw) = mouth {
        let top = 13.0 - f32::from(jaw);
        let tongue = Color32::from_rgb(193, 102, 125);
        pixel(27.0, top + 3.0, 10.0, 17.0 - top, HIPPO_OUTLINE);
        pixel(28.0, top + 4.0, 8.0, 15.0 - top, MOUTH_INTERIOR);
        pixel(30.0, 16.0, 5.0, 2.0, tongue);
        pixel(29.0, 18.0, 8.0, 3.0, HIPPO_OUTLINE);
        pixel(30.0, 19.0, 6.0, 1.0, HIPPO_MUZZLE);
        pixel(28.0, top, 8.0, 5.0, HIPPO_OUTLINE);
        pixel(29.0, top + 1.0, 6.0, 3.0, HIPPO_MUZZLE);
        pixel(33.0, top + 2.0, 1.0, 1.0, HIPPO_OUTLINE);
        pixel(29.0, top + 4.0, 2.0, 2.0, IVORY);
        pixel(33.0, top + 4.0, 2.0, 2.0, IVORY);
        pixel(30.0, 15.0, 2.0, 3.0, IVORY);
        pixel(34.0, 14.0, 2.0, 4.0, IVORY);
        pixel(25.0, 8.0, 2.0, 1.0, HIPPO_OUTLINE);
        return;
    }

    // Distinct blunt muzzle and cheek, extending beyond the forehead.
    pixel(29.0, 9.0, 8.0, 8.0, HIPPO_OUTLINE);
    pixel(27.0, 11.0, 9.0, 7.0, HIPPO_OUTLINE);
    pixel(36.0, 10.0, 2.0, 5.0, HIPPO_OUTLINE);
    pixel(30.0, 10.0, 6.0, 6.0, HIPPO_MUZZLE);
    pixel(28.0, 12.0, 7.0, 5.0, HIPPO_MUZZLE);
    pixel(36.0, 11.0, 1.0, 3.0, HIPPO_MUZZLE);
    pixel(33.0, 11.0, 1.0, 1.0, HIPPO_OUTLINE);
    pixel(35.0, 12.0, 1.0, 1.0, HIPPO_OUTLINE);
    pixel(29.0, 12.0, 1.0, 2.0, pink);
    match mood {
        Mood::Surprised => {
            pixel(26.0, 7.0, 3.0, 3.0, HIPPO_HIGHLIGHT);
            pixel(27.0, 8.0, 1.0, 2.0, HIPPO_OUTLINE);
            pixel(31.0, 14.0, 3.0, 2.0, HIPPO_OUTLINE);
            pixel(35.0, 1.0, 1.0, 4.0, palette.warning);
            pixel(35.0, 6.0, 1.0, 1.0, palette.warning);
        }
        Mood::Happy => {
            pixel(26.0, 7.0, 3.0, 1.0, HIPPO_OUTLINE);
            pixel(26.0, 8.0, 1.0, 1.0, HIPPO_OUTLINE);
            pixel(28.0, 8.0, 1.0, 1.0, HIPPO_OUTLINE);
            pixel(30.0, 14.0, 5.0, 1.0, HIPPO_OUTLINE);
            pixel(31.0, 15.0, 3.0, 1.0, pink);
        }
        Mood::Worried => {
            pixel(26.0, 6.0, 1.0, 1.0, HIPPO_OUTLINE);
            pixel(27.0, 7.0, 2.0, 1.0, HIPPO_OUTLINE);
            pixel(27.0, 9.0, 1.0, 1.0, HIPPO_OUTLINE);
            pixel(31.0, 14.0, 3.0, 1.0, HIPPO_OUTLINE);
            pixel(30.0, 15.0, 1.0, 1.0, HIPPO_OUTLINE);
        }
        Mood::Thinking => {
            pixel(26.0, 8.0, 3.0, 1.0, HIPPO_OUTLINE);
            pixel(32.0, 15.0, 3.0, 1.0, HIPPO_OUTLINE);
            for (x, y) in [(32.0, 5.0), (34.0, 3.0), (36.0, 1.0)] {
                pixel(x, y, 1.0, 1.0, palette.accent);
            }
        }
        Mood::Content | Mood::Curious => {
            if blink {
                pixel(26.0, 8.0, 3.0, 1.0, HIPPO_OUTLINE);
            } else {
                pixel(27.0, 7.0, 1.0, 2.0, HIPPO_OUTLINE);
            }
            if mood == Mood::Curious {
                pixel(26.0, 6.0, 2.0, 1.0, HIPPO_OUTLINE);
            } else {
                pixel(29.0, 14.0, 1.0, 1.0, HIPPO_OUTLINE);
            }
            pixel(30.0, 15.0, 6.0, 1.0, HIPPO_OUTLINE);
        }
    }
    if let Mouth::Chewing(opening) = mouth {
        let gap = f32::from(opening);
        pixel(29.0, 14.0, 9.0, gap + 3.0, HIPPO_OUTLINE);
        pixel(30.0, 15.0, 7.0, gap, MOUTH_INTERIOR);
        pixel(31.0, 15.0, 2.0, 1.0, IVORY);
        pixel(34.0, 15.0, 2.0, 1.0, IVORY);
        pixel(31.0, 15.0 + gap, 6.0, 1.0, HIPPO_MUZZLE);
    }
}

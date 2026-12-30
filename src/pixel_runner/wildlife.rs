//! Riverbank poses share the existing idle clock and painter.
use super::sprite::{Mouth, draw_scaled, flames, hippo_pixels};
use super::*;

const LOOK_START: f32 = 3.9;
const LOOK_END: f32 = 5.1;
pub(super) const CYCLE: f32 = 84.;

// Remove the stationary interval from the travel clock, even for frames
// spanning the start or end of a look.
fn travel_time(t: f32, start: f32, end: f32) -> f32 {
    t - (t - start).clamp(0., end - start)
}

// Ease the last few pixels of a dash into the turn. The travel clock
// stays linear so dropped frames cannot accumulate positional drift.
pub(super) fn bank_position(phase: f32, playing: Option<Playing>) -> f32 {
    let x = phase.min(2. - phase);
    let Some(a) = playing.filter(|a| a.kind == Antic::SmokeFire) else {
        return x;
    };
    let weight = smooth((a.elapsed - Antic::SPARK).min(Antic::ROLL_START - a.elapsed) / 0.25);
    let edge = x.min(1. - x);
    let offset = edge * (1. - edge / 0.13).max(0.).powi(2) * weight;
    if x < 0.5 { x - offset } else { x + offset }
}

// Phase 0..1 travels right, 1..2 travels left. Pick the farther bank
// once, then interpolate over the remaining time, independent of frame rate.
pub(super) fn cross(mut phase: f32, a: Playing, dt: f32) -> f32 {
    if a.kind == Antic::SmokeFire {
        // Two lane lengths, then a short forward tumble. Integrate only
        // the portion inside each stage, even if a frame straddles a turn.
        let distance = |t: f32| {
            let dash = ((t - Antic::SPARK) / (Antic::ROLL_START - Antic::SPARK)).clamp(0., 1.);
            2. * dash
        };
        let mut next = (phase + (distance(a.elapsed + dt) - distance(a.elapsed))).rem_euclid(2.);
        if a.elapsed < Antic::ROLL_START
            && a.elapsed + dt >= Antic::ROLL_START
            && next.fract() > 0.8
        {
            next = 2. - next;
        }
        let tumble = |t: f32| smooth((t - Antic::ROLL_START) / Antic::ROLL_TIME);
        return (next + 0.18 * (tumble(a.elapsed + dt) - tumble(a.elapsed))).rem_euclid(2.);
    }
    let (start, end) = match a.kind {
        Antic::Gallop => (0., a.kind.duration()),
        Antic::Swim => (2., 7.),
        _ => return phase,
    };
    if a.elapsed == 0. && phase.fract() > 0.5 {
        phase = 2. - phase;
    }
    let clock = |t: f32| {
        if a.kind == Antic::Swim {
            // Ease into the look-around pause and the steps out of the river.
            if t <= LOOK_START {
                smooth((t - start) / (LOOK_START - start)) * (LOOK_START - start)
            } else {
                LOOK_START - start + smooth((t - LOOK_END) / (end - LOOK_END)) * (end - LOOK_END)
            }
        } else {
            let u = (t / end).clamp(0., 1.);
            end * (0.65 * u + 0.35 * smooth(u))
        }
    };
    let now = clock(a.elapsed.max(start));
    let remaining = clock(end) - now;
    if remaining <= 0.0001 {
        return phase;
    }
    let step = (clock(a.elapsed + dt) - now).clamp(0., remaining);
    let edge = phase.floor() + 1.;
    if remaining - step < 0.0001 {
        return edge % 2.;
    }
    phase + (edge - phase) * step / remaining
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn block(p: &egui::Painter, at: Pos2, w: f32, h: f32, c: Color32) {
    p.rect_filled(Rect::from_min_size(at.round(), Vec2::new(w, h)), 0., c);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum View {
    Side(bool),
    Turning(bool),
    Front,
}

fn look(t: f32, start: f32, end: f32, right: bool) -> View {
    let inside = (t - start).min(end - t);
    if inside < 0. {
        View::Side(right)
    } else if inside < 0.22 {
        View::Turning(right)
    } else {
        View::Front
    }
}

fn swimmer(
    p: &egui::Painter,
    at: Pos2,
    distant: bool,
    view: View,
    rise: f32,
    night: bool,
    beat: f32,
) {
    let size = SCALE;
    let wake = if night {
        Color32::from_rgb(121, 157, 182)
    } else {
        Color32::from_rgb(190, 238, 226)
    };
    // All swimmers share the river’s pixel grid. Keep the main hippo’s face distinct.
    let rows: &[&str] = match view {
        View::Side(_) => &[
            ".....oo.........",
            ".....osoooo.....",
            ".....ohhssso....",
            "....osssosso....",
            "....ossssssoooo.",
            "....osssoohmmmmo",
            ".oooossommmmmomo",
            "ohhssssommmmmmmo",
            "ossssssoooooooo.",
        ],
        View::Turning(_) => &[
            "..oo..........",
            "..osooooooo...",
            "...ohhssssso..",
            "..ossosssoso..",
            "..osssssssso..",
            ".oossoooooooo.",
            "osssomhhmmmmmo",
            "osssomommmmomo",
            ".oosommmmmmmo.",
            "...ooooooooo..",
        ],
        View::Front if distant => &[
            ".oo......oo.",
            ".osooooooso.",
            "..ohhsssso..",
            ".osohsshoso.",
            ".osssssssso.",
            "..oooooooo..",
            ".omhmmmmmmo.",
            ".ommommommo.",
            "..ommmmmmo..",
            "...oooooo...",
        ],
        View::Front => &[
            "..oo........oo..",
            "..osooooooooso..",
            "..oohhssssshoo..",
            "..oshsssssssso..",
            ".ossoossssoosso.",
            ".osssssssssssso.",
            ".ossoooooooosso.",
            "..oomhhmmmmmoo..",
            "..ommommmmommo..",
            "..ommommmmommo..",
            "..ommmmmmmmmmo..",
            "...oooooooooo...",
        ],
    };
    let half = rows[0].len() as f32 * 0.5;
    let top = at.y - (rise * rows.len() as f32).round() * size;
    for (y, row) in rows.iter().enumerate() {
        let py = top + y as f32 * size;
        if py >= at.y {
            break;
        }
        for (x, ink) in row.bytes().enumerate() {
            let x = if matches!(view, View::Side(false) | View::Turning(false)) {
                row.len() - 1 - x
            } else {
                x
            };
            let colour = match ink {
                b'o' => HIPPO_OUTLINE,
                b'h' => HIPPO_HIGHLIGHT,
                b's' => HIPPO_BODY,
                b'm' => HIPPO_MUZZLE,
                _ => continue,
            };
            block(
                p,
                Pos2::new(at.x + (x as f32 - half) * size, py),
                size,
                size,
                colour,
            );
        }
    }
    // Each stroke leaves two widening ripples behind the shoulders.
    let wake = wake.gamma_multiply(smooth(rise * 3.));
    for side in [-1., 1.] {
        let pulse = (beat * 1.3 + if side < 0. { 0.5 } else { 0. }).fract();
        let reach = (half + 2. + pulse * 6.) * size;
        let len = (4. - pulse * 3.).round() * size;
        block(
            p,
            at + Vec2::new(side * reach - len / 2., size),
            len,
            size,
            wake.gamma_multiply(0.8 * (1. - pulse)),
        );
        let x = side * (half + 2. + (beat * 3.).sin() * 1.5) - (half - 2.) / 2.;
        block(
            p,
            at + Vec2::new(x * size, 0.),
            (half - 2.) * size,
            size,
            wake,
        );
    }
    block(
        p,
        at + Vec2::new((3. - half) * size, 2. * size),
        (2. * half - 6.) * size,
        size,
        wake,
    );
}

pub(super) fn background(p: &egui::Painter, lane: Rect, time: f32, night: bool) {
    let surface_first = time >= CYCLE / 2.;
    let time = time % (CYCLE / 2.);
    let mut rise = 0.94 + 0.05 * (time * 3.).sin();
    let (x, y, view) = if (4. ..18.).contains(&time) {
        let t = (travel_time(time, 9., 11.) - 4.) / 12.;
        (
            lane.right() + 32. - (lane.width() + 64.) * t,
            50.,
            look(time, 9., 11., false),
        )
    } else if surface_first && (29. ..39.).contains(&time) {
        rise *= smooth(time - 29.);
        let x = lane.left() + lane.width() * 0.7;
        let t = ((time - 35.) / 4.).max(0.);
        (
            x + (lane.right() + 32. - x) * t,
            52.,
            look(time, 28., 35., true),
        )
    } else if !surface_first && (24. ..36.).contains(&time) {
        rise *= smooth(36. - time);
        let t = (time - 24.).min(7.) / 7.;
        (
            lane.left() - 32. + (lane.width() * 0.7 + 32.) * t,
            52.,
            look(time, 31., 37., true),
        )
    } else {
        return;
    };
    swimmer(
        p,
        Pos2::new(x, lane.top() + y),
        true,
        view,
        rise,
        night,
        time,
    );
}

pub(super) fn swim_depth(a: Playing) -> f32 {
    if a.kind != Antic::Swim {
        return 0.;
    }
    smooth(a.elapsed.min(a.kind.duration() - a.elapsed) / 2.)
}

pub(super) fn swim(
    p: &egui::Painter,
    origin: Pos2,
    right: bool,
    a: Playing,
    palette: crate::theme::Palette,
    night: bool,
) {
    let shore_time = a.elapsed.min(a.kind.duration() - a.elapsed);
    let depth = swim_depth(a);
    let centre = origin + Vec2::new(38., 50. - 21. * depth);
    if depth < 1. {
        let scale = SCALE * (1. - 0.5 * depth);
        let sink = 22. * smooth((shore_time - 1.15) / 0.85);
        let feet = centre + Vec2::new(0., sink);
        let mut clip = p.clip_rect();
        clip.max.y = clip.max.y.min(centre.y);
        draw_scaled(
            &p.with_clip_rect(clip),
            (feet - Vec2::new(19., 25.) * scale).round(),
            right,
            Step::at(a.elapsed as f64),
            Mood::Content,
            (palette, Mouth::Closed),
            scale,
        );
    } else {
        swimmer(
            p,
            centre,
            false,
            look(a.elapsed, LOOK_START, LOOK_END, right),
            smooth((shore_time - 2.) / 0.48) * (0.94 + 0.06 * (a.elapsed * 4.).sin()),
            night,
            a.elapsed,
        );
    }
    // The expanding rings bridge the two poses while the head is submerged.
    let plunge = (shore_time - 1.45) / 1.05;
    if (0.0..1.).contains(&plunge) {
        let t = if a.elapsed < 2.5 { plunge } else { 1. - plunge };
        let wake = if night {
            Color32::from_rgb(121, 157, 182)
        } else {
            Color32::from_rgb(190, 238, 226)
        };
        for side in [-1., 1.] {
            for i in [0., 0.22] {
                let age = (t - i) / (1. - i);
                if age < 0. {
                    continue;
                }
                let radius = 12. + 28. * age;
                let opacity = (age * std::f32::consts::PI).sin();
                block(
                    p,
                    centre + Vec2::new(side * radius - 6., 2. + i * 12.),
                    12.,
                    2.,
                    wake.gamma_multiply(opacity),
                );
                let height = age * (1. - age) * 48.;
                block(
                    p,
                    centre + Vec2::new(side * (radius - 4.), -height),
                    2.,
                    4.,
                    wake.gamma_multiply(opacity),
                );
            }
        }
    }
}

// Rasterise only during the tumble. Sampling the tucked sprite on the
// pixel grid keeps its outline sharp when the feet point upwards.
pub(super) fn roll(
    p: &egui::Painter,
    ground: Pos2,
    right: bool,
    elapsed: f32,
    palette: crate::theme::Palette,
) {
    let t = smooth(elapsed / Antic::ROLL_TIME);
    if t >= 1. {
        draw_hippo(p, ground, right, Step::Still, Mood::Happy, palette);
        return;
    }
    let mut sprite = [[Color32::TRANSPARENT; 38]; 36];
    let mut paint = |x: f32, y: f32, w: f32, h: f32, c: Color32| {
        for row in &mut sprite[(10. + y) as usize..(10. + y + h) as usize] {
            for ink in &mut row[x as usize..(x + w) as usize] {
                *ink = ink.blend(c);
            }
        }
    };
    hippo_pixels(
        &mut paint,
        Step::Tucked,
        Mood::Worried,
        palette,
        Mouth::Closed,
        false,
    );
    if t < 0.5 {
        flames(paint, Antic::ROLL_START + elapsed, (1. - t * 2.).sqrt());
    }
    let (sin, cos) = (std::f32::consts::TAU * t).sin_cos();
    let tuck = 1. - 0.29 * sin.abs();
    let mut pose = [[Color32::TRANSPARENT; 38]; 38];
    let mut bottom = 0;
    for (y, row) in pose.iter_mut().enumerate() {
        for (x, ink) in row.iter_mut().enumerate() {
            let dx = x as f32 - 18.5;
            let dy = y as f32 - 18.5;
            let sx = ((dx * cos + dy * sin) / tuck + 19.).floor() as i32;
            let sy = (dy * cos - dx * sin + 24.).floor() as i32;
            if (0..38).contains(&sx) && (0..36).contains(&sy) {
                *ink = sprite[sy as usize][sx as usize];
                if *ink != Color32::TRANSPARENT {
                    bottom = y;
                }
            }
        }
    }
    // Plant the lowest occupied row and batch each run of matching inks.
    for (y, row) in pose[..=bottom].iter().enumerate() {
        let mut x = 0;
        for run in row.chunk_by(|a, b| a == b) {
            if run[0] != Color32::TRANSPARENT {
                let left = if right { x } else { 38 - x - run.len() };
                block(
                    p,
                    ground + Vec2::new(left as f32, 24. + y as f32 - bottom as f32) * SCALE,
                    run.len() as f32 * SCALE,
                    SCALE,
                    run[0],
                );
            }
            x += run.len();
        }
    }
    if t >= 0.4 {
        let u = (t - 0.4) / 0.6;
        for i in 0..6 {
            let side = if i % 2 == 0 { -1. } else { 1. };
            let dx = side * (12. + u * (18. + (i / 2) as f32 * 9.));
            let dy = 4. * u * (1. - u) * (5. + (i / 2) as f32 * 4.);
            block(
                p,
                ground + Vec2::new(36. + dx, 48. - dy),
                4.,
                2.,
                Color32::from_rgb(191, 161, 112).gamma_multiply(1. - u),
            );
        }
    }
}

pub(super) fn wallow(
    p: &egui::Painter,
    origin: Pos2,
    right: bool,
    a: Playing,
    palette: crate::theme::Palette,
) {
    let t = a.elapsed;
    let amount = smooth(t.min(a.kind.duration() - t));
    let mud = Color32::from_rgb(102, 66, 53);
    let light = Color32::from_rgb(170, 111, 76);
    let water = origin + Vec2::new(38., 50. - 6. * amount);
    let width = (86. * amount).round();
    // Stepped edges keep the mud pool shallow and rounded as it spreads.
    for (inset, y, height) in [(0., 0., 2.), (4., 2., 3.), (12., 5., 2.)] {
        if width > 2. * inset {
            block(
                p,
                water + Vec2::new(inset - width / 2., y),
                width - 2. * inset,
                height,
                mud,
            );
        }
    }
    let mut clip = p.clip_rect();
    clip.max.y = clip.max.y.min(water.y);
    let bob = Vec2::new(4. * (t * 6.).sin(), 10. + 3. * (t * 7.).sin()) * amount;
    draw_hippo(
        &p.with_clip_rect(clip),
        (origin + bob).round(),
        right,
        Step::Tucked,
        Mood::Happy,
        palette,
    );
    let light = light.gamma_multiply(amount);
    for i in 0..6 {
        let f = (t * (1.35 + 0.1 * (i % 3) as f32) + i as f32 / 6.).fract();
        let side = if i % 2 == 0 { 1. } else { -1. };
        let offset = Vec2::new(side * (22. + 20. * f), -52. * f * (1. - f)) * amount;
        block(p, water + offset, 4., 3., light);
        block(p, water + Vec2::new(offset.x * 0.8, 3.), 6., 2., light);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn turns_ease_near_the_edge_without_jumping_at_ignition_or_roll() {
        let at = |phase, elapsed| {
            bank_position(
                phase,
                Some(Playing {
                    kind: Antic::SmokeFire,
                    elapsed,
                }),
            )
        };
        for edge in [0., 1.] {
            let delta = if edge == 0. { 0.02 } else { -0.02 };
            let x = edge + delta;
            for time in [Antic::SPARK, Antic::ROLL_START] {
                assert!((at(x, time) - x).abs() < 0.0001);
            }
            assert!((at(x, 2.) - edge).abs() < 0.01);
            assert!((at(x, 2.) - at(2. - x, 2.)).abs() < 0.0001);
            assert_eq!(at(edge, 2.), edge);
        }
    }

    #[test]
    fn main_swimmer_matches_the_background_profile_in_both_directions() {
        let ctx = egui::Context::default();
        for right in [true, false] {
            let profile = |distant| {
                let output = ctx.run_ui(Default::default(), |ui| {
                    swimmer(
                        ui.painter(),
                        Pos2::new(100., 60.),
                        distant,
                        View::Side(right),
                        1.,
                        false,
                        0.,
                    );
                });
                let bounds = output
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Rect(r) if r.fill == HIPPO_OUTLINE => Some(r.rect),
                        _ => None,
                    })
                    .fold(Rect::NOTHING, Rect::union);
                output.drop_without_applying_deltas();
                bounds.size()
            };
            assert_eq!(profile(false), Vec2::new(32., 18.));
            assert_eq!(profile(false), profile(true));
        }
    }

    #[test]
    fn swimmer_disappears_beneath_the_surface_between_poses() {
        let ctx = egui::Context::default();
        for elapsed in [2., 7.] {
            let output = ctx.run_ui(Default::default(), |ui| {
                swim(
                    ui.painter(),
                    Pos2::new(100., 20.),
                    true,
                    Playing {
                        kind: Antic::Swim,
                        elapsed,
                    },
                    crate::theme::Palette::new(false),
                    false,
                );
            });
            let mut visible = 0;
            for shape in &output.shapes {
                if let egui::Shape::Rect(r) = &shape.shape {
                    assert_ne!(r.fill, HIPPO_BODY);
                    visible += usize::from(r.fill.a() > 0);
                }
            }
            assert!(visible >= 4);
            output.drop_without_applying_deltas();
        }
    }

    #[test]
    fn fire_dash_turns_at_both_edges_and_stays_in_bounds_during_the_roll() {
        for start in [0.01, 0.35, 0.99, 1.01, 1.35, 1.99] {
            for dt in [0.016, 0.1, 0.19] {
                let mut phase = start;
                let mut elapsed = 0.;
                let mut turns = 0;
                while elapsed < Antic::SmokeFire.duration() {
                    let next = cross(
                        phase,
                        Playing {
                            kind: Antic::SmokeFire,
                            elapsed,
                        },
                        dt,
                    );
                    assert!((0.0..2.).contains(&next));
                    if elapsed + dt <= Antic::SPARK {
                        assert_eq!(next, start);
                    }
                    if phase.floor() != next.floor() {
                        assert!(elapsed < Antic::ROLL_START);
                        turns += 1;
                    }
                    phase = next;
                    elapsed += dt;
                }
                assert!(turns >= 2);
                let expected = if start.fract() > 0.8 {
                    2. - start
                } else {
                    start
                };
                assert!((phase - expected - 0.18).abs() < 0.001);
            }
        }
    }

    #[test]
    fn roll_extinguishes_flames_when_the_back_touches_down() {
        let ctx = egui::Context::default();
        for right in [false, true] {
            for frame in 0..=16 {
                let out = ctx.run_ui(Default::default(), |ui| {
                    roll(
                        ui.painter(),
                        Pos2::new(50., 20.),
                        right,
                        frame as f32 / 10.,
                        crate::theme::Palette::new(true),
                    );
                });
                let mut burning = false;
                let mut grounded = false;
                for shape in &out.shapes {
                    if let egui::Shape::Rect(r) = &shape.shape {
                        burning |= r.fill == Color32::from_rgb(255, 103, 22);
                        assert!(r.rect.top() >= 0. && r.rect.bottom() <= 72.);
                        grounded |= r.rect.bottom() == 70.;
                    }
                }
                assert!(grounded);
                assert_eq!(burning, frame < 6);
                out.drop_without_applying_deltas();
            }
        }
    }

    #[test]
    fn distant_swimmers_share_the_foreground_colours_day_and_night() {
        let ctx = egui::Context::default();
        for night in [false, true] {
            for view in [View::Side(true), View::Turning(false), View::Front] {
                let output = ctx.run_ui(Default::default(), |ui| {
                    swimmer(ui.painter(), Pos2::new(80., 60.), true, view, 1., night, 0.);
                });
                for colour in [HIPPO_OUTLINE, HIPPO_BODY, HIPPO_MUZZLE, HIPPO_HIGHLIGHT] {
                    assert!(output.shapes.iter().any(|s| matches!(
                        &s.shape, egui::epaint::Shape::Rect(r) if r.fill == colour
                    )));
                }
                output.drop_without_applying_deltas();
            }
        }
    }

    #[test]
    fn swimming_pauses_during_turn_and_resumes_in_the_same_direction() {
        for right in [false, true] {
            assert_eq!(look(3., LOOK_START, LOOK_END, right), View::Side(right));
            assert_eq!(look(4., LOOK_START, LOOK_END, right), View::Turning(right));
            assert_eq!(look(4.5, LOOK_START, LOOK_END, right), View::Front);
            assert_eq!(look(6., LOOK_START, LOOK_END, right), View::Side(right));
            let phase = if right { 0.3 } else { 1.3 };
            let swim = |elapsed| Playing {
                kind: Antic::Swim,
                elapsed,
            };
            assert_eq!(cross(phase, swim(4.2), 0.6), phase);
            assert!(cross(phase, swim(5.), 0.3) > phase);
        }
    }
    #[test]
    fn crossing_reaches_far_side_and_stays_there_during_emergence() {
        for kind in [Antic::Gallop, Antic::Swim] {
            for dt in [0.016, 0.1, 0.17] {
                for (start, goal) in [(0.1, 1.), (0.9, 0.), (1.2, 0.), (1.8, 1.)] {
                    let mut phase = start;
                    let mut a = Playing { kind, elapsed: 0. };
                    while a.elapsed < kind.duration() {
                        phase = cross(phase, a, dt);
                        a.elapsed += dt;
                        assert!((0.0..2.0).contains(&phase));
                        if kind == Antic::Swim && a.elapsed >= 7. {
                            assert_eq!(phase, goal);
                        }
                    }
                    assert_eq!(phase, goal);
                }
            }
        }
    }
}

//! Riverbank poses share the existing idle clock and painter.
use super::*;

const LOOK_START: f32 = 3.9;
const LOOK_END: f32 = 5.1;
pub(super) const CYCLE: f32 = 84.;

// Remove the stationary interval from the travel clock, even for frames
// spanning the start or end of a look.
fn travel_time(t: f32, start: f32, end: f32) -> f32 {
    t - (t - start).clamp(0., end - start)
}

// Phase 0..1 travels right, 1..2 travels left. Pick the farther bank
// once, then interpolate over the remaining time, independent of frame rate.
pub(super) fn cross(mut phase: f32, a: Playing, dt: f32) -> f32 {
    let (start, end) = match a.kind {
        Antic::Gallop => (0., a.kind.duration()),
        Antic::Swim => (2., 7.),
        _ => return phase,
    };
    if a.elapsed == 0. && phase.fract() > 0.5 {
        phase = 2. - phase;
    }
    let clock = |t| {
        if a.kind == Antic::Swim {
            travel_time(t, LOOK_START, LOOK_END)
        } else {
            t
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
    // A dedicated smaller sprite keeps the distant features on the pixel grid.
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
    for side in [-1., 1.] {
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
        rise *= (time - 29.).min(1.);
        let x = lane.left() + lane.width() * 0.7;
        let t = ((time - 35.) / 4.).max(0.);
        (
            x + (lane.right() + 32. - x) * t,
            52.,
            look(time, 28., 35., true),
        )
    } else if !surface_first && (24. ..36.).contains(&time) {
        rise *= (36. - time).min(1.);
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

pub(super) fn swim(
    p: &egui::Painter,
    origin: Pos2,
    right: bool,
    a: Playing,
    palette: crate::theme::Palette,
    night: bool,
) {
    let depth = (a.elapsed.min(a.kind.duration() - a.elapsed) / 2.).clamp(0., 1.);
    let centre = origin + Vec2::new(38., 50. - 21. * depth);
    if depth < 1. {
        let scale = 2. - depth * 0.75;
        let sink = 12. * ((depth - 0.65) / 0.35).max(0.);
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
            0.94 + 0.06 * (a.elapsed * 4.).sin(),
            night,
            a.elapsed,
        );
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
    let amount = t.min(a.kind.duration() - t).clamp(0., 1.);
    let mud = Color32::from_rgb(102, 66, 53);
    let light = Color32::from_rgb(170, 111, 76);
    let water = origin + Vec2::new(38., 50. - 6. * amount);
    let width = (86. * amount).round();
    block(p, water - Vec2::new(width / 2., 0.), width, 7., mud);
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
    for i in 0..6 {
        let f = (t * 1.6 + i as f32 / 6.).fract();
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

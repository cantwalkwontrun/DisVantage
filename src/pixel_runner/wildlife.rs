//! Riverbank poses share the existing idle clock and painter.
use super::*;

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
    let remaining = end - a.elapsed.max(start);
    if remaining <= 0.0001 {
        return phase;
    }
    let step = (a.elapsed + dt - start.max(a.elapsed)).clamp(0., remaining);
    let edge = phase.floor() + 1.;
    if remaining - step < 0.0001 {
        return edge % 2.;
    }
    phase + (edge - phase) * step / remaining
}

fn block(p: &egui::Painter, at: Pos2, w: f32, h: f32, c: Color32) {
    p.rect_filled(Rect::from_min_size(at.round(), Vec2::new(w, h)), 0., c);
}

// Ears, eyes and nostrils sit above the water, with the bank hiding the body.
fn swimmer(p: &egui::Painter, at: Pos2, size: f32, rise: f32, night: bool, beat: f32) {
    let skin = if night {
        Color32::from_rgb(112, 124, 159)
    } else {
        HIPPO_BODY
    };
    let wake = if night {
        Color32::from_rgb(121, 157, 182)
    } else {
        Color32::from_rgb(190, 238, 226)
    };
    let top = at.y - (rise * 10.).round() * size;
    let rows = [
        "..oo........oo..",
        "..oso.oooo.oso..",
        "...oooooooooo...",
        "..osssssssssso..",
        ".ossoossssoosso.",
        ".osssssssssssso.",
        "..oooooooooooo..",
        ".ommmmmmmmmmmmo.",
        ".ommoommmmoommo.",
        ".ommmmmmmmmmmmo.",
    ];
    for (y, row) in rows.iter().enumerate() {
        let py = top + y as f32 * size;
        if py >= at.y {
            break;
        }
        for (x, ink) in row.bytes().enumerate() {
            let colour = match ink {
                b'o' => HIPPO_OUTLINE,
                b's' => skin,
                b'm' => Color32::from_rgb(175, 151, 172),
                _ => continue,
            };
            block(
                p,
                Pos2::new(at.x + (x as f32 - 8.) * size, py),
                size,
                size,
                colour,
            );
        }
    }
    for side in [-1., 1.] {
        let x = side * (10. + (beat * 3.).sin() * 2.) - 3.;
        block(p, at + Vec2::new(x * size, 0.), 6. * size, size, wake);
    }
    block(
        p,
        at + Vec2::new(-5. * size, 2. * size),
        10. * size,
        size,
        wake,
    );
}

pub(super) fn background(p: &egui::Painter, lane: Rect, time: f32, night: bool) {
    let (x, y, rise) = if (4. ..18.).contains(&time) {
        let t = (time - 4.) / 14.;
        (
            lane.right() + 20. - (lane.width() + 40.) * t,
            46.,
            0.62 + 0.09 * (time * 3.).sin(),
        )
    } else if (27. ..33.).contains(&time) {
        let t = time - 27.;
        (
            lane.left() + lane.width() * 0.7,
            52.,
            t.min(6. - t).min(1.) * (0.95 + 0.05 * (time * 4.).sin()),
        )
    } else {
        return;
    };
    swimmer(p, Pos2::new(x, lane.top() + y), 1., rise, night, time);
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
            2.,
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

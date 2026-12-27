//! Simulated weather. Only the visible idle animation advances this clock.
use super::*;
use std::hash::{BuildHasher, RandomState};

#[derive(Default)]
pub(super) struct Weather {
    random: RandomState,
    time: f64,
    shower: f32,
    sequence: u32,
}

impl Weather {
    pub(super) fn advance(&mut self, dt: f32) {
        self.time += f64::from(dt);
        self.shower -= dt;
        if self.shower <= 0. {
            self.sequence = self.sequence.wrapping_add(1);
            self.shower = 85. + (self.random.hash_one(self.sequence) % 100) as f32;
        }
    }

    fn rain(&self) -> f32 {
        ((7. - (self.shower - 12.).abs()) / 2.).clamp(0., 1.)
    }

    pub(super) fn quench(&self, antics: &mut Antics) {
        if self.rain() > 0.
            && antics
                .playing
                .is_some_and(|a| matches!(a.kind, Antic::SmokeFire))
        {
            antics.cancel();
        }
    }

    pub(super) fn paint(&self, p: &egui::Painter, lane: Rect, night: bool, wind: f32) {
        let width = lane.width() / SCALE;
        let pixel = |x: f32, y: f32, w: f32, h: f32, c| {
            p.rect_filled(
                Rect::from_min_size(
                    lane.min + egui::vec2(x.round(), y.round()) * SCALE,
                    egui::vec2(w, h) * SCALE,
                ),
                0.,
                c,
            );
        };
        let cover = ((12. - (self.shower - 12.).abs()) / 5.).clamp(0., 1.);
        if cover > 0. {
            p.rect_filled(
                lane,
                0.,
                Color32::from_rgba_unmultiplied(30, 43, 68, (cover * 76.) as u8),
            );
        }
        // Stagger two layers. Randomise a cloud only while it is off screen.
        for i in 0..9 {
            let storm = i >= 4;
            if storm && cover == 0. {
                break;
            }
            let cycle = self.time / (64. + f64::from(i) * 4.)
                + if storm {
                    f64::from(i - 4) * 0.2
                } else {
                    f64::from(i) * 0.25
                };
            let bits = self.random.hash_one((i, cycle.floor() as u64));
            if !storm && bits.is_multiple_of(5) {
                continue;
            }
            let x = cycle.fract() as f32 * (width + 90.) - 90.;
            let y = 2. + ((bits >> 4) % 7) as f32;
            let size = if storm {
                6.
            } else {
                2. + ((bits >> 8) % 3) as f32
            };
            let clear = if night {
                Color32::from_rgb(93, 110, 146)
            } else {
                Color32::from_rgb(247, 245, 231)
            };
            let shade = if night {
                Color32::from_rgb(54, 68, 93)
            } else {
                Color32::from_rgb(121, 141, 166)
            };
            let ink = clear.lerp_to_gamma(shade, cover).gamma_multiply(if storm {
                cover * 0.85
            } else {
                0.62
            });
            for (dx, dy, len) in [
                (0., 3., 10.),
                (1., 2., 8.),
                (3., 1., 5.),
                (4., 0., 2.),
                (11., 3., 1.),
            ] {
                pixel(x + dx * size, y + dy, size * len, 1., ink);
            }
            pixel(x + size, y + 4., size * 8., 1., ink.gamma_multiply(0.55));
        }
        let rain = self.rain();
        if rain == 0. {
            return;
        }
        let streak = Color32::from_rgb(184, 222, 248).gamma_multiply(0.74 * rain);
        for i in 0..(width / 7.) as u32 {
            let cycle = self.time * (1.6 + f64::from(i % 4) * 0.19) + f64::from(i) * 0.618;
            let phase = cycle.fract() as f32;
            // Jitter each new drop once, keeping the impact point fixed
            // throughout its fall and the ripple that follows.
            let bits = self.random.hash_one((i, cycle.floor() as u64));
            let x = (i * 7) as f32 + (bits % 7) as f32;
            let surface = 21. + ((bits >> 8) % 8) as f32;
            if phase < 0.8 {
                let t = phase / 0.8;
                let drift = wind * 7.;
                let head = x - drift * (1. - t);
                pixel(head, t * surface - 1., 1., 1., streak);
                pixel(
                    head - drift / surface,
                    t * surface - 2.,
                    1.,
                    1.,
                    streak.gamma_multiply(0.62),
                );
            } else {
                let t = (phase - 0.8) * 5.;
                let r = (t * 3.).round();
                pixel(
                    x - r,
                    surface,
                    1. + 2. * r,
                    1.,
                    streak.gamma_multiply(1. - t),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn showers_clear_fire_and_leave_other_antics_alone() {
        let mut weather = Weather::default();
        let mut antics = Antics::default();
        for kind in [Antic::SmokeFire, Antic::Swim] {
            antics.playing = Some(Playing { kind, elapsed: 0. });
            weather.shower = 20.;
            weather.quench(&mut antics);
            assert!(antics.playing.is_some());
            weather.shower = 18.9;
            weather.quench(&mut antics);
            assert_eq!(antics.playing.is_some(), kind == Antic::Swim);
        }
        weather.shower = 0.;
        weather.advance(0.1);
        assert_eq!(weather.rain(), 0.);
        assert!(weather.shower >= 85.);
    }
}

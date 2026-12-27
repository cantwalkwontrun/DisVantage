//! Pixel-art riverbank. A second texture lives only during sunrise or sunset.
use eframe::egui::{
    self, Color32, ColorImage, Mesh, Painter, Rect, TextureHandle, TextureId, TextureOptions,
    emath::RectTransform, pos2, vec2,
};

use super::sun::Sky;
use std::sync::Arc;

pub(super) const HEIGHT: usize = 36;
const PIXEL: f32 = super::SCALE;

const fn ink(rgb: u32) -> Color32 {
    let [_, r, g, b] = rgb.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

// The two original silhouettes use the same eight inks in daylight and moonlight.
// Rows run from the tips to the roots, so each can bend without moving its base.
const BULRUSH: &[&str] = &[
    "............t............",
    "............t............",
    "............h............",
    "...........Hhh...........",
    "...........Hhh.....t.....",
    "...........Hhh.....t.....",
    "...........Hhh.....h.....",
    "....t.......h.....Hhh....",
    "....t.......t.....Hhh....",
    "....h.......t.....Hhh....",
    "...Hh.......t......h.....",
    "...Hh.......t......t.....",
    "....h.......t....sst.....",
    "....t...l...t....stss....",
    "....t.lll...t...sst......",
    ".....t..ll..t...sst......",
    ".....ts..l..t...lll......",
    "....ssts.l..t...lt.......",
    "..ss..ts.ll.t..slt.L.....",
    ".......tsll.t..ll.LLLL...",
    "......LLsll.t..ll.L...LL.",
    ".......Lsll.t..llLL......",
    ".......LLsllt..lLL.......",
    ".......LLsllt.slLL.......",
    "........LLllt.lLL........",
    "........LLllt.lLL........",
];
const PLUME: &[&str] = &[
    "...................P...............",
    "..................Ppp..............",
    "..................Ppp..............",
    "..................Ppp.....P........",
    "..................Ppp....Ppp.......",
    "..................ppp....Ppp.......",
    "............P......p.....Ppp.......",
    "...........Ppp.....t.....Ppp.......",
    "...........Ppp.....t.....ppp.......",
    "...........Ppp.....t......p..s.....",
    "...........Ppp..s..t......t..s.....",
    "...........ppp..s..t......t..s.....",
    ".........l..p...s..t...L..t.Ls.....",
    ".........l..t...sL.t...L..t.Ls.....",
    ".........l..t...sL.t.l.L..t.Ls.....",
    ".........lL.t...sL.t.llL..t.Ls.....",
    ".........lL.t.L.sL.t.llL..t.Ls.....",
    ".........lL.t.L.sL.tLllL..t.Ls.l...",
    ".........lL.t.L.sL.tLllL..t.Ls.l...",
    ".........lL.t.LlsL.tLllL..t.Ls.l...",
    ".........lL.t.LlsL.tLllL..t.LsLl...",
    ".........lL.t.LlsL.tLllL..t.LsLl...",
    ".........lL.t.LlsL.tLllL..t.LsLl...",
];
const REED_INKS: &[u8; 8] = b"slLthHpP";

struct Colours {
    sky: [Color32; 2],
    hill: Color32,
    shore: Color32,
    water: Color32,
    ripples: [Color32; 2],
    glints: [Color32; 2],
    turf: Color32,
    turf_light: Color32,
    soil: Color32,
    reeds: [Color32; 8],
}

impl Colours {
    fn mix(&self, other: &Self, t: f32) -> Self {
        let blend = |a: Color32, b| a.lerp_to_gamma(b, t);
        Self {
            sky: std::array::from_fn(|i| blend(self.sky[i], other.sky[i])),
            hill: blend(self.hill, other.hill),
            shore: blend(self.shore, other.shore),
            water: blend(self.water, other.water),
            ripples: std::array::from_fn(|i| blend(self.ripples[i], other.ripples[i])),
            glints: std::array::from_fn(|i| blend(self.glints[i], other.glints[i])),
            turf: blend(self.turf, other.turf),
            turf_light: blend(self.turf_light, other.turf_light),
            soil: blend(self.soil, other.soil),
            reeds: std::array::from_fn(|i| blend(self.reeds[i], other.reeds[i])),
        }
    }
}

const DUSK: Colours = Colours {
    sky: [ink(0x795493), ink(0xff9857)],
    hill: ink(0x645175),
    shore: ink(0x976780),
    water: ink(0x965e80),
    ripples: [ink(0xc4798a), ink(0xe79987)],
    glints: [ink(0xffda83), ink(0xffae61)],
    turf: ink(0x686143),
    turf_light: ink(0xc58a55),
    soil: ink(0x524338),
    reeds: [
        ink(0x433a4a),
        ink(0x63524c),
        ink(0xb88258),
        ink(0x976653),
        ink(0x613544),
        ink(0xcc6650),
        ink(0xb96a59),
        ink(0xffac68),
    ],
};

const DAY: Colours = Colours {
    sky: [ink(0x58afe4), ink(0xa3d9ef)],
    hill: ink(0x75aa89),
    shore: ink(0x6ca99d),
    water: ink(0x54aab5),
    ripples: [ink(0x76c2c3), ink(0x91d0c6)],
    glints: [ink(0xc7dba3), ink(0xa3d1b4)],
    turf: ink(0x93b663),
    turf_light: ink(0xbbcc74),
    soil: ink(0x729654),
    reeds: [
        ink(0x426e50),
        ink(0x5b8350),
        ink(0xa2b65f),
        ink(0x758d4e),
        ink(0x805032),
        ink(0xc58a4c),
        ink(0xa38856),
        ink(0xd7be7a),
    ],
};
const NIGHT: Colours = Colours {
    sky: [ink(0x16213d), ink(0x35435e)],
    hill: ink(0x2a3d4d),
    shore: ink(0x3a5062),
    water: ink(0x284558),
    ripples: [ink(0x36566b), ink(0x44677a)],
    glints: [ink(0x90acbc), ink(0x658c9f)],
    turf: ink(0x344e47),
    turf_light: ink(0x466059),
    soil: ink(0x293d3c),
    reeds: [
        ink(0x314f4a),
        ink(0x507464),
        ink(0x769486),
        ink(0x748c7c),
        ink(0x69554e),
        ink(0xa58970),
        ink(0x8e918b),
        ink(0xb1beb3),
    ],
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Scene {
    width: usize,
    dark: bool,
    light: i32,
    top: usize,
    phase: u16,
    moon: i8,
}

impl Scene {
    fn new(width: usize, sky: Sky) -> Self {
        let Sky {
            dark,
            progress: t,
            moon,
        } = sky;
        let light = (width as f32 * (0.1 + 0.8 * t)).round() as i32;
        let rise = if dark { 3. } else { 7. };
        let top = (1. + rise * (2. * t - 1.).powi(2)).round() as usize;
        Self {
            width,
            dark,
            light,
            top,
            moon: if dark { moon } else { 100 },
            phase: (t * 720.).round() as u16,
        }
    }
    #[cfg(test)]
    fn sample(width: usize, dark: bool) -> Self {
        Self::new(
            width,
            Sky {
                dark,
                moon: -50,
                progress: if dark { 0.725 } else { 0.775 },
            },
        )
    }

    // Landscape in the top 36 rows; below it, a transparent strip for the two stands.
    fn atlas_size(self) -> [usize; 2] {
        [
            self.width.max(BULRUSH[0].len() + PLUME[0].len()),
            HEIGHT + BULRUSH.len(),
        ]
    }

    fn colours(self) -> Colours {
        // Both arcs share the same colours at each horizon.
        let dawn = (self.phase < 360) != self.dark;
        let edge = if dawn {
            Colours {
                sky: [ink(0x788ac8), ink(0xffc399)],
                water: ink(0x807eaa),
                ripples: [ink(0xb69abd), ink(0xdba6ba)],
                glints: [ink(0xffecbc), ink(0xffc19c)],
                ..DUSK.mix(&DAY, 0.22)
            }
        } else {
            DUSK
        };
        let distance = f32::from(self.phase.min(720 - self.phase)) / 720.;
        if self.dark {
            let twilight = Colours {
                sky: [ink(0x292859), ink(0x93669a)],
                ..NIGHT.mix(&edge, 0.26)
            };
            let mut c = if distance < 0.06 {
                edge.mix(&twilight, distance / 0.06)
            } else {
                twilight.mix(&NIGHT, ((distance - 0.06) / 0.22).min(1.))
            };
            let light = f32::from(self.moon.unsigned_abs()) / 100.;
            c.glints = c.glints.map(|g| c.water.lerp_to_gamma(g, light.sqrt()));
            c
        } else {
            let golden = Colours {
                sky: [ink(0x6eafe0), ink(0xffdc97)],
                ..DAY.mix(&edge, 0.38)
            };
            if distance < 0.09 {
                edge.mix(&golden, distance / 0.09)
            } else {
                golden.mix(&DAY, ((distance - 0.09) / 0.22).min(1.))
            }
        }
    }

    fn pixels(self) -> ColorImage {
        let c = self.colours();
        let mut atlas = ColorImage::filled(self.atlas_size(), Color32::TRANSPARENT);
        let pitch = atlas.width();
        let w = self.width as i32;
        let mut span = |x: i32, y: usize, len: i32, colour: Color32| {
            let row = y * pitch;
            atlas.pixels[row + x.clamp(0, w) as usize..row + (x + len).clamp(0, w) as usize]
                .fill(colour);
        };
        for y in 0..HEIGHT {
            let colour = match y {
                0..20 => c.sky[0].lerp_to_gamma(c.sky[1], (y as f32 + 0.5) / 20.0),
                20 => c.shore,
                21..29 => c.water,
                29 => c.turf_light,
                30..34 => c.turf,
                _ => c.soil,
            };
            span(0, y, w, colour);
            // After sunset and before dawn the warm glow is opposite the moon.
            let twilight = 1. - f32::from(self.phase.min(720 - self.phase)) / 60.;
            if self.dark && twilight > 0. && (y < 20 || (21..29).contains(&y)) {
                let horizon = if self.phase < 360 { w - w / 10 } else { w / 10 };
                let (radius, dy, amount) = if y < 20 {
                    (76, (y as f32 - 11.) / 16., 0.74)
                } else {
                    (19, 0., 0.24)
                };
                for dx in -radius..=radius {
                    let fade = (1. - (dx as f32 / radius as f32).powi(2) - dy * dy).max(0.);
                    span(
                        horizon + dx,
                        y,
                        1,
                        colour.lerp_to_gamma(ink(0xffdd87), amount * twilight * fade * fade),
                    );
                }
            }
            // A local glow above the ridge and a narrower path across the river.
            if y < 20 || (21..29).contains(&y) {
                let low = (self.top - 1) as f32 / 7.;
                let (radius, tint, strength) = if y >= 21 {
                    (19, c.glints[0], 0.24)
                } else if self.dark {
                    (
                        23,
                        ink(0x99caff),
                        0.22 * f32::from(self.moon.unsigned_abs()) / 100.,
                    )
                } else {
                    (28 + (low * 48.) as i32, ink(0xffdd87), 0.32 + low * 0.42)
                };
                let dy = if y < 20 {
                    y as f32 - self.top as f32 - 3.
                } else {
                    0.
                };
                for dx in -radius..=radius {
                    let fade =
                        (1. - (dx as f32 / radius as f32).powi(2) - (dy / 16.).powi(2)).max(0.);
                    span(
                        self.light + dx,
                        y,
                        1,
                        colour.lerp_to_gamma(tint, strength * fade * fade),
                    );
                }
            }
        }
        let light = self.light;
        if self.dark {
            for (at, y, bright) in [
                (0.09, 3, false),
                (0.19, 8, true),
                (0.27, 4, false),
                (0.39, 2, true),
                (0.48, 9, false),
                (0.57, 5, true),
                (0.78, 3, false),
                (0.88, 8, true),
                (0.96, 4, false),
            ] {
                let x = (w as f32 * at).round() as i32;
                if (x - light).abs() > 8 {
                    span(x, y, 1, if bright { ink(0x97a9c5) } else { ink(0x667a99) });
                }
            }
            // Each row is a chord of the disc. Scale its lit span so the
            // terminator curves through crescents, quarters and gibbous phases.
            for (y, width) in [5, 7, 9, 9, 9, 9, 9, 7, 5].into_iter().enumerate() {
                let lit = (width * i32::from(self.moon.unsigned_abs()) + 50) / 100;
                let start = light - width / 2 + if self.moon > 0 { width - lit } else { 0 };
                span(
                    start,
                    self.top + y,
                    lit,
                    if y < 7 { ink(0xd3e4ef) } else { ink(0xacbfd8) },
                );
            }
        } else {
            for (y, len) in [3, 5, 7, 7, 7, 5, 3].into_iter().enumerate() {
                span(
                    light - len / 2,
                    self.top + y,
                    len,
                    if y < 5 {
                        ink(0xffdf87)
                    } else {
                        ink(0xf4c46a)
                            .lerp_to_gamma(ink(0xff8559), (self.top as f32 - 3.).max(0.) / 5.)
                    },
                );
            }
        }
        // A softer, more distant ridge adds depth without another texture.
        let haze = c.sky[1].lerp_to_gamma(c.hill, 0.48);
        for x in (0..w).step_by(4) {
            let xf = x as f32;
            let ridge = (1.8 * (xf / 23.).cos() + (xf / 7.).sin()).round() as i32;
            for y in 14 - ridge..20 {
                span(x, y as usize, 4, haze);
            }
        }
        for x in (0..w).step_by(8) {
            let xf = x as f32;
            let hill = (2.0 * (xf / 41.0).sin() + (xf / 19.0).cos()).round() as i32;
            for y in 16 - hill..20 {
                span(x, y as usize, 8, c.hill);
            }
        }
        for (i, x) in (-11..w).step_by(39).enumerate() {
            let phase = i % 3;
            span(x, 22 + phase, 7 + 2 * phase as i32, c.ripples[0]);
            span(x + 13, 26 - phase, 4, c.ripples[1]);
        }
        for (x, y, len) in [(-2, 21, 4), (-4, 23, 7), (2, 25, 3), (-5, 27, 5)] {
            if self.moon != 0 {
                span(light + x, y, len, c.glints[usize::from(y >= 24)]);
            }
        }
        for x in (12..w).step_by(31) {
            span(x, 32, 3, c.turf_light);
            span(x + 9, 35, 2, c.turf);
        }
        for (x0, mask) in [(0, BULRUSH), (BULRUSH[0].len(), PLUME)] {
            for (y, row) in mask.iter().enumerate() {
                for (x, pixel) in row.bytes().enumerate() {
                    if let Some(i) = REED_INKS.iter().position(|&ink| ink == pixel) {
                        atlas[(x0 + x, HEIGHT + y)] = c.reeds[i];
                    }
                }
            }
        }
        atlas
    }

    fn reed_centres(self) -> [f32; 2] {
        let w = self.width as f32;
        [
            (w * 0.05).round().clamp(12., 19.),
            w - (w * 0.065).round().clamp(16., 25.),
        ]
    }

    #[cfg(test)]
    fn mesh(self, texture: TextureId, lane: Rect, bends: [f32; 2]) -> Mesh {
        self.frame(texture, lane, bends, None)
    }

    #[cfg(test)]
    fn frame(self, texture: TextureId, lane: Rect, bends: [f32; 2], fall: Option<f32>) -> Mesh {
        let [mut land, reeds] = self.layers(texture, lane, bends, [0.; 2], fall);
        land.append(reeds);
        land
    }

    fn layers(
        self,
        texture: TextureId,
        lane: Rect,
        bends: [f32; 2],
        contact: [f32; 2],
        fall: Option<f32>,
    ) -> [Mesh; 2] {
        let w = self.width as f32;
        let [aw, ah] = self.atlas_size();
        let rect = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pos2(x, y), vec2(w, h));
        let land = rect(0.0, 0.0, w, HEIGHT as f32);
        let screen = RectTransform::from_to(land, lane);
        let uv = RectTransform::from_to(
            rect(0., 0., aw as f32, ah as f32),
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        );
        let mut layers = [Mesh::with_texture(texture), Mesh::with_texture(texture)];
        let mut emit = |source: Rect, destination: Rect| {
            // The two stands occupy the strip below the landscape in the atlas.
            let layer = usize::from(source.top() >= HEIGHT as f32);
            layers[layer].add_rect_with_uv(
                screen.transform_rect(destination),
                uv.transform_rect(source),
                Color32::WHITE,
            );
        };
        let mut quad = |source: Rect, destination: Rect| {
            if let Some(time) = fall {
                falling_tiles(destination, time, |tile, moved| {
                    emit(tile.translate(source.min - destination.min), moved);
                });
            } else {
                emit(source, destination);
            }
        };
        quad(land, land);
        // Shear individual scanlines as the breeze travels across the river.
        // Reuse the atlas for short wave crests, keeping calm frames cached.
        if w >= 96. && bends.iter().any(|b| b.abs() >= 0.5) {
            let [lead, lag] = bends;
            for (row, speed) in [0.45, 1.2, -0.6, 1.6, 0.45, -0.7, 1.1]
                .into_iter()
                .enumerate()
            {
                let bend = if row < 4 { lead } else { lag };
                let dx = (bend * speed).round();
                if dx != 0. {
                    let source = rect((-dx).max(0.), 21. + row as f32, w - dx.abs(), 1.);
                    quad(source, source.translate(vec2(dx, 0.)));
                }
            }
            let light = self.light as f32;
            for (i, x) in (12..self.width - 16).step_by(37).enumerate() {
                let t = x as f32 / w;
                let wind = lead * (1. - t) + lag * t;
                let len = (wind.abs() * 1.5 - (i % 3) as f32).round().min(7.);
                if len > 0. && self.moon != 0 {
                    let x = x as f32 + (wind * 2.).round();
                    let y = [26., 22., 28., 24.][i % 4];
                    quad(rect(light - 4., 23., len, 1.), rect(x, y, len, 1.));
                }
            }
        }
        let [left, right] = self.reed_centres();
        for (i, (mask, sx, x, base, centre)) in [
            (BULRUSH, 0, left - 12., 32, 12),
            (PLUME, BULRUSH[0].len(), right - 19., 31, 19),
        ]
        .into_iter()
        .enumerate()
        {
            if i == 1 && self.width < 96 {
                continue;
            }
            let top = base + 1 - mask.len();
            let mut strip = |start: usize, end: usize, push: f32| {
                let width = (end - start) as f32;
                reed_bands(mask.len(), bends[i] + push, |row, rows, dx| {
                    quad(
                        rect(
                            (sx + start) as f32,
                            (HEIGHT + row) as f32,
                            width,
                            rows as f32,
                        ),
                        rect(
                            x + start as f32 + dx as f32,
                            (top + row) as f32,
                            width,
                            rows as f32,
                        ),
                    );
                });
            };
            let width = mask[0].len();
            let spread = contact[i];
            if spread.abs() < 0.5 {
                strip(0, width, 0.);
            } else {
                // Separate at the gaps between seed heads. Roots stay planted.
                // The outer stalk has less room near the window edge.
                strip(0, centre - 3, if i == 0 { -0.4 * spread } else { -spread });
                strip(
                    centre - 3,
                    centre + 4,
                    if i == 0 {
                        -0.55 * spread
                    } else {
                        0.55 * spread
                    },
                );
                strip(
                    centre + 4,
                    width,
                    if i == 1 { 0.55 * spread } else { spread },
                );
            }
        }
        layers
    }
}

// Use the same grid for the landscape and both reed sprites. Lower tiles
// start first, then the rows above them drop into the gaps like falling sand.
const FALL_SECONDS: f32 = 2.1;
fn falling_tiles(area: Rect, seconds: f32, mut emit: impl FnMut(Rect, Rect)) {
    const BLOCK: i32 = 3;
    let first = |v: f32| (v as i32).div_euclid(BLOCK) * BLOCK;
    for x in (first(area.left())..area.right() as i32).step_by(BLOCK as usize) {
        let hash = (x as u32).wrapping_mul(0x9e37_79b9);
        // Mix the low bits back in so neighbouring columns don't form stripes.
        let hash = (hash ^ (hash >> 16)).wrapping_mul(0x85eb_ca6b);
        let delay = (hash >> 24) as f32 / 256. * 0.48;
        for y in (first(area.top())..area.bottom() as i32).step_by(BLOCK as usize) {
            let start = delay + (HEIGHT as i32 - BLOCK - y) as f32 * 0.032;
            if seconds <= start {
                continue;
            }
            let progress = ((seconds - start) / 0.55).min(1.);
            // Accelerate the falling pixels and soften the last few rows.
            let travel = progress * progress * (2. - progress);
            let distance = (HEIGHT as f32 * (1. - travel)).round();
            let tile = area.intersect(Rect::from_min_size(
                pos2(x as f32, y as f32),
                vec2(BLOCK as f32, BLOCK as f32),
            ));
            let moved = tile.translate(vec2(0., -distance));
            if moved.bottom() > 0. {
                emit(tile, moved);
            }
        }
    }
}

// Group rows sharing the same displacement: a still plant is a single quad.
fn reed_bands(height: usize, bend: f32, mut emit: impl FnMut(usize, usize, i32)) {
    if bend.abs() < 0.5 {
        emit(0, height, 0);
        return;
    }
    let offset =
        |row: usize| (bend * (1. - row as f32 / (height - 1) as f32).powf(1.7)).round() as i32;
    let (mut first, mut dx) = (0, offset(0));
    for row in 1..height {
        let next = offset(row);
        if next != dx {
            emit(first, row - first, dx);
            first = row;
            dx = next;
        }
    }
    emit(first, height - first, dx);
}

// Seconds of calm after a gust, length of its sway, signed strength. Variation never
// consumes the hippo's own random sequence or advances while the app is hidden.
const GUSTS: [(f32, f32, f32); 5] = [
    (16.8, 2.05, 1.0),
    (22.4, 1.87, 0.90),
    (12.3, 2.22, -1.12),
    (23.8, 2.12, 0.98),
    (14.7, 1.98, -1.05),
];
const LAG: f32 = 0.24;

struct Breeze {
    time: f32,
    cycle: usize,
}

impl Default for Breeze {
    fn default() -> Self {
        Self {
            time: -1.2,
            cycle: 0,
        }
    }
}

impl Breeze {
    // Only the driving stroke carries a spark. The return stroke is spring-back.
    fn headwind(&self, facing_right: bool, dt: f32) -> (bool, bool) {
        let (_, duration, strength) = GUSTS[self.cycle];
        let pushing =
            (0.22..duration * 0.62).contains(&self.time) && (strength < 0.) == facing_right;
        (pushing, pushing && self.time - dt < 0.22)
    }

    fn settle(&mut self) {
        if self.time >= 0.0 {
            self.time = -GUSTS[self.cycle].0;
            self.cycle = (self.cycle + 1) % GUSTS.len();
        }
    }
    fn advance(&mut self, dt: f32, enabled: bool) -> [f32; 2] {
        if !enabled {
            self.settle();
            return [0.; 2];
        }
        self.time += dt;
        let (_, duration, strength) = GUSTS[self.cycle];
        if self.time >= duration + LAG {
            self.settle();
        }
        if self.time <= 0.0 {
            return [0.; 2];
        }
        let sway = |t: f32| {
            let t = t / duration;
            let (fraction, amplitude) = if !(0.0..1.0).contains(&t) {
                return 0.;
            } else if t < 0.62 {
                (t / 0.62, 1.)
            } else {
                ((t - 0.62) / 0.38, -0.32)
            };
            let pulse = (std::f32::consts::PI * fraction).sin().powi(2);
            amplitude * pulse * (1. + 0.085 * (fraction * std::f32::consts::TAU * 2.).sin())
        };
        let lead = sway(self.time);
        let lag = sway(self.time - LAG);
        if strength > 0. {
            [3. * strength * lead, 4.2 * strength * lag]
        } else {
            [3. * strength * lag, 4.2 * strength * lead]
        }
    }
}

// Independent of wind, so brushing the reeds cannot stir the whole river
// or trigger an ember. The damped return gives a small recoil on release.
#[derive(Default)]
struct ReedContact {
    spread: [f32; 2],
    velocity: [f32; 2],
}

impl ReedContact {
    fn advance(&mut self, scene: Scene, centre: f32, depth: f32, dt: f32) -> [f32; 2] {
        for (i, x) in scene.reed_centres().into_iter().enumerate() {
            let overlap = ((28. - (centre - x).abs() - depth * 6.) / 18.).clamp(0., 1.);
            let target = 10. * overlap * (1. - (depth * 1.6 - 0.35).clamp(0., 1.));
            let spread = &mut self.spread[i];
            let speed = &mut self.velocity[i];
            if target == *spread && *speed == 0. {
                continue;
            }
            let mut remaining = dt.min(0.2);
            while remaining > 0. {
                let step = remaining.min(1. / 60.);
                *speed += ((target - *spread) * 165. - 15. * *speed) * step;
                *spread += *speed * step;
                remaining -= step;
            }
            if (*spread - target).abs() < 0.04 && speed.abs() < 0.3 {
                *spread = target;
                *speed = 0.;
            }
        }
        self.spread
    }
}

#[derive(Default)]
pub(super) struct Riverbank {
    contact: ReedContact,
    cached: Option<CachedBank>,
    outgoing: Option<(CachedBank, f32)>,
    breeze: Breeze,
}

struct CachedBank {
    scene: Scene,
    texture: TextureHandle,
    still: (Rect, [Arc<Mesh>; 2]),
    still_contact: [f32; 2],
}

impl CachedBank {
    fn new(scene: Scene, lane: Rect, painter: &Painter) -> Self {
        let texture =
            painter
                .ctx()
                .load_texture("hippo-riverbank", scene.pixels(), TextureOptions::NEAREST);
        let still = (
            lane,
            scene
                .layers(texture.id(), lane, [0.; 2], [0.; 2], None)
                .map(Arc::new),
        );
        Self {
            scene,
            texture,
            still,
            still_contact: [0.; 2],
        }
    }
    fn pose(&mut self, lane: Rect, bends: [f32; 2], contact: [f32; 2]) -> [Arc<Mesh>; 2] {
        if bends.iter().any(|v| v.abs() >= 0.5) {
            return self
                .scene
                .layers(self.texture.id(), lane, bends, contact, None)
                .map(Arc::new);
        }
        // A hippo resting beside a clump should not rebuild a mesh each frame.
        let contact = contact.map(f32::round);
        if self.still.0 != lane || self.still_contact != contact {
            self.still_contact = contact;
            self.still = (
                lane,
                self.scene
                    .layers(self.texture.id(), lane, [0.; 2], contact, None)
                    .map(Arc::new),
            );
        }
        self.still.1.clone()
    }
}

impl Riverbank {
    pub(super) fn wind(&self) -> f32 {
        let (_, duration, strength) = GUSTS[self.breeze.cycle];
        let t = (self.breeze.time / (duration * 0.62)).clamp(0., 1.);
        strength * (std::f32::consts::PI * t).sin().powi(2)
    }
    pub(super) fn headwind(&self, facing_right: bool, dt: f32) -> (bool, bool) {
        self.breeze.headwind(facing_right, dt)
    }

    pub(super) fn settle(&mut self) {
        self.breeze.settle();
        self.outgoing = None;
        self.contact = ReedContact::default();
    }
    pub(super) fn paint(
        &mut self,
        painter: &Painter,
        lane: Rect,
        sky: Sky,
        dt: f32,
        motion: bool,
        hippo: (f32, f32),
    ) -> Option<Arc<Mesh>> {
        if !lane.is_finite() || !lane.is_positive() {
            return None;
        }
        let limit = painter.ctx().input(|i| i.max_texture_side);
        if limit < HEIGHT + BULRUSH.len() {
            return None;
        }
        let width = ((lane.width() / PIXEL).round() as usize).clamp(1, limit);
        let scene = Scene::new(width, sky);
        if self.cached.as_ref().is_some_and(|bank| bank.scene != scene) {
            self.outgoing = self
                .cached
                .take()
                .filter(|old| motion && old.scene.width == width && old.scene.dark != scene.dark)
                .map(|old| (old, 0.));
        }
        let bank = self
            .cached
            .get_or_insert_with(|| CachedBank::new(scene, lane, painter));
        if let Some((old, seconds)) = &mut self.outgoing {
            *seconds += dt;
            if motion && *seconds < FALL_SECONDS {
                self.breeze.settle();
                self.contact = ReedContact::default();
                for mesh in old.pose(lane, [0.; 2], [0.; 2]) {
                    painter.add(egui::Shape::mesh(mesh));
                }
                for mesh in scene.layers(bank.texture.id(), lane, [0.; 2], [0.; 2], Some(*seconds))
                {
                    if !mesh.indices.is_empty() {
                        painter.add(egui::Shape::mesh(mesh));
                    }
                }
                return None;
            }
            self.outgoing = None;
        }
        let bends = self.breeze.advance(dt, motion);
        let contact = if motion {
            self.contact.advance(scene, hippo.0, hippo.1, dt)
        } else {
            self.contact = ReedContact::default();
            [0.; 2]
        };
        let [land, reeds] = bank.pose(lane, bends, contact);
        painter.add(egui::Shape::mesh(land));
        Some(reeds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Composite the real mesh's nearest-neighbour quads in logical pixels.
    fn raster(scene: Scene, bends: [f32; 2]) -> ColorImage {
        let mut out = ColorImage::filled([scene.width, HEIGHT], Color32::TRANSPARENT);
        composite(&mut out, scene, bends, None);
        out
    }

    fn composite(out: &mut ColorImage, scene: Scene, bends: [f32; 2], fall: Option<f32>) {
        let atlas = scene.pixels();
        let bounds = Rect::from_min_size(egui::Pos2::ZERO, vec2(scene.width as f32, HEIGHT as f32));
        let mesh = scene.frame(TextureId::Managed(1), bounds, bends, fall);
        assert!(mesh.is_valid());
        let (quads, remainder) = mesh.vertices.as_chunks::<4>();
        assert!(remainder.is_empty());
        for q in quads {
            let [aw, ah] = atlas.size;
            let sx = (q[0].uv.x * aw as f32).round() as usize;
            let sy = (q[0].uv.y * ah as f32).round() as usize;
            let x = q[0].pos.x.round() as i32;
            let y = q[0].pos.y.round() as i32;
            let w = (q[3].pos.x - q[0].pos.x).round() as usize;
            let h = (q[3].pos.y - q[0].pos.y).round() as usize;
            assert_eq!(sx + w, (q[3].uv.x * aw as f32).round() as usize);
            assert_eq!(sy + h, (q[3].uv.y * ah as f32).round() as usize);
            for dy in 0..h {
                for dx in 0..w {
                    let px = x + dx as i32;
                    let colour = atlas[(sx + dx, sy + dy)];
                    let py = y + dy as i32;
                    if (0..scene.width as i32).contains(&px) && py >= 0 && colour.a() != 0 {
                        out[(px as usize, py as usize)] = colour;
                    }
                }
            }
        }
    }

    #[test]
    fn lunar_disc_waxes_and_wanes_on_opposite_limbs() {
        let disc = |moon| {
            Scene::new(
                320,
                Sky {
                    dark: true,
                    progress: 0.5,
                    moon,
                },
            )
            .pixels()
        };
        let mut previous = 0;
        for phase in [0, 15, 50, 85, 100] {
            let right = disc(phase);
            let left = disc(-phase);
            let mut count = 0;
            for y in 1..=9 {
                let lit = |c| c == ink(0xd3e4ef) || c == ink(0xacbfd8);
                for x in 156..=164 {
                    assert_eq!(lit(right[(x, y)]), lit(left[(320 - x, y)]));
                    count += usize::from(lit(right[(x, y)]));
                }
            }
            if phase == 0 {
                assert_eq!(count, 0);
                assert_eq!(right[(160, 21)], NIGHT.water);
            } else {
                assert!(count > previous);
            }
            previous = count;
        }
    }

    #[test]
    fn sky_and_river_share_twilight_at_both_horizons() {
        let at = |dark, progress| {
            Scene::new(
                320,
                Sky {
                    dark,
                    progress,
                    moon: 100,
                },
            )
        };
        for t in [0., 1.] {
            let day = at(false, t).colours();
            let night = at(true, 1. - t).colours();
            assert_eq!(day.sky, night.sky);
            assert_eq!(day.water, night.water);
            assert_ne!(day.sky, DAY.sky);
            assert_ne!(night.water, NIGHT.water);
            let moon = at(true, t);
            assert_eq!(
                moon.pixels()[(moon.light as usize, 21)],
                moon.colours().glints[0]
            );
        }
        assert_ne!(at(false, 0.).colours().sky, at(false, 1.).colours().sky);
    }

    #[test]
    fn sun_crosses_the_sky_with_its_reflection() {
        let mut last = 0;
        for t in [0., 0.25, 0.5, 0.75, 1.] {
            let scene = Scene::new(
                320,
                Sky {
                    dark: false,
                    progress: t,
                    moon: 100,
                },
            );
            let x = scene.light as usize;
            assert!(x > last);
            last = x;
            let image = raster(scene, [0.; 2]);
            assert_eq!(image[(x, 21)], scene.colours().glints[0]);
            assert_eq!(image[(x, scene.top)], ink(0xffdf87));
            assert_eq!(scene.top == 1, t == 0.5);
        }
    }

    #[test]
    fn pixel_fall_covers_every_tile_in_both_directions() {
        for width in [1, 95, 320, 737] {
            for dark in [true, false] {
                let target = Scene::sample(width, dark);
                let before = raster(Scene::sample(width, !dark), [0.; 2]);
                let after = raster(target, [0.; 2]);
                for time in [0., 1., FALL_SECONDS] {
                    let mut pixels = before.clone();
                    composite(&mut pixels, target, [0.; 2], Some(time));
                    assert_eq!(pixels == before, time == 0.);
                    assert_eq!(pixels == after, time == FALL_SECONDS);
                }
            }
        }
    }

    #[test]
    fn pixel_fall_reuses_textures_and_is_cancelled_by_sleep_resize_or_reduced_motion() {
        let ctx = egui::Context::default();
        let mut bank = Riverbank::default();
        let pass = |bank: &mut Riverbank, dark: bool, width, motion| {
            let out = ctx.run_ui(Default::default(), |ui| {
                let lane = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 72.));
                bank.paint(
                    ui.painter(),
                    lane,
                    Sky {
                        dark,
                        moon: -50,
                        progress: if dark { 0.725 } else { 0.775 },
                    },
                    0.1,
                    motion,
                    (100., 0.),
                );
            });
            let uploaded = out
                .textures_delta
                .set
                .iter()
                .any(|(k, _)| *k == bank.cached.as_ref().unwrap().texture.id());
            out.drop_without_applying_deltas();
            (bank.outgoing.is_some(), uploaded)
        };
        assert_eq!(pass(&mut bank, false, 640., true), (false, true));
        assert_eq!(pass(&mut bank, true, 640., true), (true, true));
        assert_eq!(pass(&mut bank, true, 640., true), (true, false));
        bank.settle();
        assert_eq!(pass(&mut bank, true, 640., true), (false, false));
        assert_eq!(pass(&mut bank, false, 640., true), (true, true));
        assert_eq!(pass(&mut bank, false, 640., false), (false, false));
        assert_eq!(pass(&mut bank, true, 640., true), (true, true));
        assert_eq!(pass(&mut bank, true, 850., true), (false, true));
    }

    #[test]
    fn both_themes_keep_their_sky_reflections_and_planted_reed_roots() {
        for width in [160, 320, 736] {
            for dark in [false, true] {
                let scene = Scene::sample(width, dark);
                let c = scene.colours();
                let light = (width as f32 * if dark { 0.68 } else { 0.72 }).round() as usize;
                let rest = raster(scene, [0.; 2]);
                assert!(rest.pixels.iter().all(|p| p.a() == 255));
                assert_eq!(
                    rest[(light - 1, scene.top)],
                    if dark { ink(0xd3e4ef) } else { ink(0xffdf87) }
                );
                if dark {
                    assert_ne!(rest[(light + 2, 5)], ink(0xd3e4ef), "unlit limb");
                    assert_eq!(
                        rest[((width as f32 * 0.09).round() as usize, 3)],
                        ink(0x667a99)
                    );
                }
                assert_eq!(rest[(light, 21)], c.glints[0]);
                let flexed = raster(scene, [3., 4.2]);
                let mut changes = [0, 0];
                for y in 0..HEIGHT {
                    for x in 0..width {
                        if (21..29).contains(&y) && (40..width - 48).contains(&x) {
                            let shift = [1, 4, -2, 5, 2, -3, 5, 0][y - 21];
                            let crest =
                                (12..width - 16).step_by(37).enumerate().any(|(i, start)| {
                                    let wind = 3. + 1.2 * start as f32 / width as f32;
                                    let left = start + (wind * 2.).round() as usize;
                                    let len = (wind * 1.5 - (i % 3) as f32).round() as usize;
                                    y == [26, 22, 28, 24][i % 4] && (left..left + len).contains(&x)
                                });
                            let expected = if crest {
                                c.glints[0]
                            } else {
                                rest[(x.checked_add_signed(-shift).unwrap(), y)]
                            };
                            assert_eq!(flexed[(x, y)], expected);
                            continue;
                        }
                        if rest[(x, y)] != flexed[(x, y)] {
                            assert!(
                                y < 30 && (x < 40 || x + 48 >= width),
                                "moved outside reeds: {x},{y}"
                            );
                            changes[usize::from(x >= 40)] += 1;
                        }
                    }
                }
                assert!(changes.into_iter().all(|count| count > 20));
                let texture = TextureId::Managed(1);
                let lane = Rect::from_min_size(pos2(3., 9.), vec2(2. * width as f32, 72.));
                assert_eq!(scene.mesh(texture, lane, [0.; 2]).indices.len(), 3 * 6);
                // Seven moving rows and at most one crest per 37 pixels.
                assert!(
                    scene.mesh(texture, lane, [3., 4.2]).indices.len()
                        <= (19 + width.div_ceil(37)) * 6
                );
            }
        }
        for width in [1, 25, 95, 96] {
            assert!(
                raster(Scene::sample(width, true), [3., 4.2])
                    .pixels
                    .iter()
                    .all(|p| p.a() == 255)
            );
        }
    }

    #[test]
    fn reflections_follow_the_gust_then_drift_back_without_moving_the_shore() {
        for dark in [false, true] {
            let scene = Scene::sample(320, dark);
            let calm = raster(scene, [0.; 2]);
            let leading = raster(scene, [3., 0.]);
            let recoil = raster(scene, [-3., -4.2]);
            let gust = raster(scene, [3., 4.2]);
            for y in [22, 23, 24, 26, 27, 28] {
                assert!(
                    (40..280).any(|x| gust[(x, y)] != calm[(x, y)]),
                    "still row {y}"
                );
            }
            let light = if dark { 218 } else { 230 };
            assert_eq!(leading[(light + 2, 21)], calm[(light + 1, 21)]);
            assert_ne!(leading[(light + 2, 21)], calm[(light + 2, 21)]);
            assert_eq!(leading[(light + 4, 25)], calm[(light + 4, 25)]);
            assert_eq!(recoil[(light, 25)], calm[(light + 2, 25)]);
            for y in [20, 29] {
                assert_eq!(calm[(light, y)], recoil[(light, y)]);
            }
        }
    }

    #[test]
    fn stalks_part_locally_then_recoil_and_settle_as_the_hippo_swims_away() {
        let scene = Scene::sample(320, false);
        for (i, x) in scene.reed_centres().into_iter().enumerate() {
            let mut contact = ReedContact::default();
            for _ in 0..10 {
                contact.advance(scene, x, 0., 0.1);
            }
            assert!(contact.spread[i] > 9.);
            assert_eq!(contact.spread[1 - i], 0.);
            let mut recoiled = false;
            for _ in 0..15 {
                recoiled |= contact.advance(scene, x, 1., 0.1)[i] < 0.;
            }
            assert!(recoiled);
            assert_eq!(contact.spread, [0.; 2]);
            assert_eq!(contact.advance(scene, 160., 0., 0.1), [0.; 2]);
        }
    }

    #[test]
    fn hippo_contact_keeps_water_and_reed_roots_fixed() {
        let scene = Scene::sample(320, false);
        let lane = Rect::from_min_size(egui::Pos2::ZERO, vec2(320., 36.));
        let layers = |spread| scene.layers(TextureId::Managed(1), lane, [0.; 2], spread, None);
        let [land, still] = layers([0.; 2]);
        for contact in [[10., 0.], [0., 10.]] {
            let [water, reeds] = layers(contact);
            assert_eq!(land.vertices, water.vertices);
            assert!(reeds.vertices.len() > still.vertices.len());
            let (quads, remainder) = reeds.vertices.as_chunks::<4>();
            assert!(remainder.is_empty());
            for q in quads {
                let base = if q[0].pos.x < 160. { 33. } else { 32. };
                if q[3].pos.y == base {
                    let (sx, x) = if base == 33. { (0., 4.) } else { (25., 280.) };
                    let source = q[0].uv.x * 320.;
                    assert_eq!(q[0].pos.x, x + source.round() - sx);
                }
            }
        }
    }

    #[test]
    fn spark_window_follows_visible_reeds_in_both_directions() {
        for cycle in 0..GUSTS.len() {
            for dt in [0.016, 0.1, 0.2] {
                let mut wind = Breeze { cycle, time: 0. };
                let mut chances = 0;
                let mut flight = 0.;
                while wind.time >= 0. {
                    let bends = wind.advance(dt, true);
                    for right in [false, true] {
                        let (push, onset) = wind.headwind(right, dt);
                        if onset {
                            chances += 1;
                            flight = crate::hippo_antics::Antic::SPARK;
                        }
                        if push && flight > 0. {
                            assert!(bends.iter().any(|&b| if right {
                                b <= -0.5
                            } else {
                                b >= 0.5
                            }));
                            flight -= dt;
                        }
                    }
                }
                assert_eq!(chances, 1);
                assert!(flight <= 0.);
            }
        }
    }

    #[test]
    fn breezes_travel_to_the_plumes_recoil_and_settle_between_gusts() {
        let mut wind = Breeze::default();
        assert_eq!(wind.advance(1.1, true), [0.; 2]);
        let [left, right] = wind.advance(0.3, true);
        assert!(left > 0.5 && right == 0.);
        let [left, right] = wind.advance(0.65, true);
        assert!(left > 2. && right > 3.);
        let [left, right] = wind.advance(0.99, true);
        assert!(left < 0. && right < 0.);
        assert_eq!(wind.advance(0.6, true), [0.; 2]);
        assert!((12.0..=24.0).contains(&-wind.time));
        assert_eq!(wind.advance(12.0, true), [0.; 2]);
        assert!(wind.advance(5.4, true)[0] > 1.);
        assert_eq!(wind.advance(0.1, false), [0.; 2]);
        let calm = wind.time;
        assert_eq!(wind.advance(5000., false), [0.; 2]);
        assert_eq!(wind.time, calm);
        assert_eq!(
            wind.advance(0.1, true),
            [0.; 2],
            "do not replay a hidden or reduced-motion gust"
        );
    }

    #[test]
    fn frames_reuse_the_texture_and_still_mesh_but_follow_theme_width_and_lane_position() {
        let ctx = egui::Context::default();
        let mut bank = Riverbank::default();
        let mut pass = |dark: bool, width: f32, y: f32, dt: f32, enabled: bool| {
            let output = ctx.run_ui(Default::default(), |ui| {
                let lane = Rect::from_min_size(pos2(0., y), vec2(width, 72.));
                bank.paint(
                    ui.painter(),
                    lane,
                    Sky {
                        dark,
                        moon: -50,
                        progress: if dark { 0.725 } else { 0.775 },
                    },
                    dt,
                    enabled,
                    (100., 0.),
                );
            });
            let cached = bank.cached.as_ref().unwrap();
            let id = cached.texture.id();
            let uploaded = output.textures_delta.set.iter().any(|(k, _)| *k == id);
            let mesh = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Mesh(mesh) if mesh.texture_id == id => Some(Arc::clone(mesh)),
                    _ => None,
                })
                .unwrap();
            output.drop_without_applying_deltas();
            (mesh, uploaded)
        };
        let (calm, upload) = pass(false, 640., 0., 0., true);
        assert!(upload);
        let (same, upload) = pass(false, 640., 0., 0.1, true);
        assert!(!upload && Arc::ptr_eq(&calm, &same));
        let (gust, upload) = pass(false, 640., 0., 1.75, true);
        assert!(!upload && gust.vertices.len() > calm.vertices.len());
        let (stopped, upload) = pass(false, 640., 0., 0.1, false);
        assert!(!upload && Arc::ptr_eq(&stopped, &calm));
        let (moved, upload) = pass(false, 640., 30., 0., false);
        assert!(!upload && moved.vertices[0].pos.y == 30.);
        let (night, upload) = pass(true, 640., 30., 0., false);
        assert!(upload && night.texture_id != moved.texture_id);
        let (wider, upload) = pass(true, 900., 30., 0., false);
        assert!(upload && wider.texture_id != night.texture_id);
    }

    #[test]
    #[ignore = "writes frames for a local sunrise and sunset preview"]
    fn render_pixel_fall_preview() {
        std::fs::create_dir_all(".build/pixel-fall").unwrap();
        for n in 0..64 {
            let dark = n < 32;
            let mut frame = raster(Scene::sample(320, !dark), [0.; 2]);
            composite(
                &mut frame,
                Scene::sample(320, dark),
                [0.; 2],
                Some((n % 32) as f32 / 10.),
            );
            let pixels = image::RgbaImage::from_fn(640, 72, |x, y| {
                image::Rgba(frame[((x / 2) as usize, (y / 2) as usize)].to_array())
            });
            pixels
                .save(format!(".build/pixel-fall/{n:02}.png"))
                .unwrap();
        }
    }

    #[test]
    #[ignore = "writes a local contact sheet for visual review"]
    fn render_riverbank_preview() {
        std::fs::create_dir_all(".build").unwrap();
        render_sheet(None)
            .save(".build/riverbank-review.png")
            .unwrap();
    }

    #[test]
    #[ignore = "writes local frames for river motion review"]
    fn render_breeze_preview() {
        std::fs::create_dir_all(".build/breeze").unwrap();
        let mut wind = Breeze::default();
        for n in 0..80 {
            let bends = wind.advance(0.1, true);
            render_sheet(Some((bends, n as f32 * 0.1)))
                .save(format!(".build/breeze/{n:02}.png"))
                .unwrap();
        }
    }

    fn render_sheet(motion: Option<([f32; 2], f32)>) -> image::RgbaImage {
        const WIDTH: usize = 320;
        let mut sheet = image::RgbaImage::new((WIDTH * 2) as u32, (HEIGHT * 8) as u32);
        for (n, (dark, bends)) in [
            (false, [0.; 2]),
            (false, [3., 4.2]),
            (true, [0.; 2]),
            (true, [3., 4.2]),
        ]
        .into_iter()
        .enumerate()
        {
            let (bends, time) = motion.unwrap_or((bends, 2.));
            let scene = raster(Scene::sample(WIDTH, dark), bends);
            let ctx = egui::Context::default();
            let out = ctx.run_ui(Default::default(), |ui| {
                super::super::wildlife::background(
                    ui.painter(),
                    Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2((WIDTH * 2) as f32, (HEIGHT * 2) as f32),
                    ),
                    match n {
                        0 | 2 => 7. + time,
                        1 => 28. + time,
                        _ => 42. + 29. + time,
                    },
                    dark,
                );
                super::super::draw_scene(
                    ui.painter(),
                    pos2(238., 20.),
                    n % 2 == 0,
                    false,
                    super::super::Mood::Content,
                    None,
                    (crate::theme::Palette::new(dark), dark),
                );
            });
            for y in 0..HEIGHT * 2 {
                for x in 0..WIDTH * 2 {
                    sheet.put_pixel(
                        x as u32,
                        (n * HEIGHT * 2 + y) as u32,
                        image::Rgba(scene[(x / 2, y / 2)].to_array()),
                    );
                }
            }
            for shape in &out.shapes {
                if let egui::Shape::Rect(p) = &shape.shape {
                    for y in p.rect.top() as usize..(p.rect.bottom() as usize).min(HEIGHT * 2) {
                        for x in p.rect.left() as usize..(p.rect.right() as usize).min(WIDTH * 2) {
                            image::Pixel::blend(
                                sheet.get_pixel_mut(x as u32, (n * HEIGHT * 2 + y) as u32),
                                &image::Rgba(p.fill.to_srgba_unmultiplied()),
                            );
                        }
                    }
                }
            }
            out.drop_without_applying_deltas();
        }
        sheet
    }
}

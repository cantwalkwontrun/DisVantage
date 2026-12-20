//! A tiny code-drawn footer hippo. No assets, threads or background timers.
mod riverbank;
mod sun;

use crate::hippo_antics::{Antic, Antics, Playing};
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};
use std::time::{Duration, Instant};

const FRAME_INTERVAL: Duration = Duration::from_millis(100);
const SCALE: f32 = 2.0;
const SPRITE_HEIGHT: f32 = 26.0;
pub(crate) const FOOTER_LANE_HEIGHT: u32 = riverbank::HEIGHT as u32 * SCALE as u32;
const SPRITE_WIDTH: f32 = 38.0;
const SPRITE_SIZE: Vec2 = Vec2::new(SPRITE_WIDTH * SCALE, SPRITE_HEIGHT * SCALE);
const HIPPO_HIGHLIGHT: Color32 = Color32::from_rgb(177, 185, 203);
const HIPPO_MUZZLE: Color32 = Color32::from_rgb(191, 176, 194);
const HIPPO_OUTLINE: Color32 = Color32::from_rgb(60, 60, 86);
const MOUTH_INTERIOR: Color32 = Color32::from_rgb(93, 44, 61);
const IVORY: Color32 = Color32::from_rgb(255, 237, 182);
const GRASS: Color32 = Color32::from_rgb(82, 153, 73);
pub(crate) const HIPPO_BODY: Color32 = Color32::from_rgb(155, 162, 187);
mod wildlife;
const REACTION_DURATION: Duration = Duration::from_millis(2500);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mood {
    #[default]
    Content,
    Curious,
    Thinking,
    Happy,
    Worried,
    Surprised,
}

pub struct Speech<'a> {
    pub text: &'a str,
    pub countdown: bool,
    pub warning: bool,
}

impl Speech<'_> {
    // Paint directly over the bank: neither text nor the hit target contributes
    // to the panel's measured size. Mirror the tail when facing left.
    fn paint(
        &self,
        ui: &mut egui::Ui,
        lane: Rect,
        origin: Pos2,
        right: bool,
        cancel_rect: &mut Option<Rect>,
    ) -> bool {
        let p = ui.painter().with_clip_rect(lane.intersect(ui.clip_rect()));
        let ink = Color32::from_rgb(31, 36, 57);
        let paper = if self.warning {
            Color32::from_rgb(255, 218, 193)
        } else {
            Color32::from_rgb(255, 250, 223)
        };
        let anchor = if right {
            origin.x + SPRITE_SIZE.x + 11.
        } else {
            origin.x - 11.
        };
        let room = if right {
            lane.right() - anchor
        } else {
            anchor - lane.left()
        };
        let max_width = (room - 8.).clamp(60., 380.);
        let mut job = egui::text::LayoutJob::simple(
            self.text.into(),
            egui::FontId::monospace(14.),
            ink,
            max_width - 20.,
        );
        job.wrap.max_rows = if self.countdown { 1 } else { 3 };
        job.wrap.break_anywhere = true;
        let text = p.layout_job(job);
        let width = (text.size().x + 22.).clamp(154_f32.min(max_width), max_width);
        let height = (text.size().y + 12. + if self.countdown { 18. } else { 0. }).clamp(29., 62.);
        let x = if right { anchor } else { anchor - width };
        let rect = Rect::from_min_size(
            Pos2::new(x.round(), lane.top() + 6.),
            Vec2::new(width, height),
        );
        for (offset, c) in [(2., ink), (0., paper)] {
            let r = rect.expand(offset);
            p.rect_filled(r.shrink2(Vec2::new(3., 0.)), 0., c);
            p.rect_filled(r.shrink2(Vec2::new(0., 3.)), 0., c);
            for i in 0..6 {
                let dx = 11. - 3. * i as f32;
                let w = 18. - 2. * i as f32;
                let left = if right {
                    rect.left() + dx
                } else {
                    rect.right() - dx - w
                };
                let tail = Rect::from_min_size(
                    Pos2::new(left, rect.top() + 24. + 2. * i as f32),
                    Vec2::new(w, 3.),
                );
                p.rect_filled(tail.expand(offset), 0., c);
            }
        }
        let response = ui.interact(
            rect,
            ui.id().with("hippo-speech"),
            if self.countdown {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        );
        let truncated = text.elided;
        p.galley(
            Pos2::new(rect.center().x - text.size().x / 2., rect.top() + 5.),
            text,
            ink,
        );
        if self.countdown {
            *cancel_rect = Some(rect.intersect(p.clip_rect()));
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Cancel display sleep")
            });
            let colour = if response.hovered() || response.has_focus() {
                Color32::from_rgb(31, 70, 174)
            } else {
                ink
            };
            p.text(
                rect.center_bottom() - Vec2::new(0., 12.),
                egui::Align2::CENTER_CENTER,
                "Cancel (Esc)",
                egui::FontId::proportional(13.),
                colour,
            );
            return response.clicked();
        }
        if truncated {
            response.on_hover_text(self.text);
        }
        false
    }
}

#[derive(Default)]
pub struct Runner {
    pub cancel_rect: Option<Rect>,
    pub background: u8,
    phase: f32,
    river_time: f32,
    last_time: Option<f64>,
    sleeping: bool,
    reaction: Option<(Mood, Instant)>,
    antics: Antics,
    riverbank: riverbank::Riverbank,
    sun: sun::Sun,
    preview_until: Option<Instant>,
}

impl Runner {
    pub fn reference_city(&self) -> Option<(&'static str, crate::model::RiverLocation)> {
        self.sun.zone
    }

    pub fn preview_cycle(&mut self) {
        self.preview_until = Some(Instant::now() + Duration::from_secs(4));
    }

    pub fn pause_for_display_sleep(&mut self) {
        self.preview_until = None;
        self.sleeping = true;
        self.last_time = None;
        self.antics.cancel();
        self.riverbank.settle();
    }

    pub fn react(&mut self, mood: Mood) {
        self.reaction = Some((mood, Instant::now() + REACTION_DURATION));
    }

    fn mood_at(&mut self, context: Mood, now: Instant) -> Mood {
        self.reaction = self.reaction.filter(|(_, deadline)| now < *deadline);
        if self.sleeping {
            Mood::Surprised
        } else if context != Mood::Content {
            context
        } else {
            self.reaction.map_or(Mood::Content, |(mood, _)| mood)
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        context: Mood,
        location: Option<crate::model::RiverLocation>,
        speech: Option<Speech<'_>>,
    ) -> bool {
        if ui.input(|i| i.events.contains(&egui::Event::WindowFocused(true))) {
            // Also pick up changes if the native notification-area window is unavailable.
            crate::theme::refresh_client_animations();
        }
        let motion = ui.style().animation_time > 0.0 && crate::theme::client_animations_enabled();
        self.show_with_motion(ui, context, location, motion, speech)
    }

    fn show_with_motion(
        &mut self,
        ui: &mut egui::Ui,
        context: Mood,
        location: Option<crate::model::RiverLocation>,
        motion: bool,
        speech: Option<Speech<'_>>,
    ) -> bool {
        let (time, visible, input) = ui.input(|input| {
            (
                input.time,
                input.viewport().visible() != Some(false),
                input.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::PointerMoved(_)
                            | egui::Event::PointerButton { pressed: true, .. }
                            | egui::Event::Key { pressed: true, .. }
                            | egui::Event::MouseWheel { .. }
                    )
                }),
            )
        });
        if input {
            self.sleeping = false;
        }
        let now = Instant::now();
        let mood = self.mood_at(context, now);
        let (lane, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), FOOTER_LANE_HEIGHT as f32),
            egui::Sense::hover(),
        );
        // Keep text padding, but let the hippo reach the actual footer edges.
        let lane = Rect::from_min_max(
            Pos2::new((lane.left() - 16.0).max(ui.clip_rect().left()), lane.top()),
            Pos2::new(
                (lane.right() + 16.0).min(ui.clip_rect().right()),
                lane.bottom(),
            ),
        );
        if !visible || !ui.is_rect_visible(lane) {
            self.preview_until = None;
            self.last_time = None;
            self.riverbank.settle();
            return false;
        }
        // Some backends skip UI passes entirely for an obscured window. Don't
        // resume an old gust halfway through after restoring it.
        if self.last_time.is_some_and(|last| time - last > 1.0) {
            self.riverbank.settle();
        }
        let elapsed = self
            .last_time
            .map_or(0.0, |last| (time - last).clamp(0.0, 0.2) as f32);
        self.last_time = motion.then_some(time);
        let travel = (lane.width() - SPRITE_SIZE.x).max(0.0);
        let old_direction = self.phase < 1.0;
        let talking = speech.is_some();
        if motion
            && !talking
            && !matches!(mood, Mood::Surprised | Mood::Thinking | Mood::Worried)
            && self.antics.moving()
            && travel > 0.0
        {
            let speed = if self
                .antics
                .playing
                .is_some_and(|active| matches!(active.kind, Antic::Fire | Antic::SmokeFire))
            {
                56.0
            } else {
                32.0
            };
            self.phase = (self.phase + elapsed * speed / travel).rem_euclid(2.0);
        }
        let before = self.antics.playing;
        self.antics.advance(
            elapsed,
            motion && !talking && mood == Mood::Content,
            old_direction != (self.phase < 1.0),
        );
        if motion && !talking && mood == Mood::Content {
            self.river_time = (self.river_time + elapsed) % wildlife::CYCLE;
            if let Some(a) = before {
                self.phase = wildlife::cross(self.phase, a, elapsed);
            }
        }
        let fraction = if self.phase < 1. {
            self.phase
        } else {
            2.0 - self.phase
        };
        let origin = egui::pos2(
            lane.left() + fraction * travel,
            lane.bottom() - SPRITE_SIZE.y,
        );
        let facing_right = if talking {
            fraction <= 0.5
        } else {
            self.phase < 1.
        };
        let palette = crate::theme::Palette::new(ui.visuals().dark_mode);
        let painter = ui.painter().with_clip_rect(lane.intersect(ui.clip_rect()));
        let awake = !self.sleeping && mood != Mood::Surprised;
        self.preview_until = self.preview_until.filter(|end| now < *end);
        let night = self.sun.night(location) ^ self.preview_until.is_some();
        self.riverbank
            .paint(&painter, lane, night, elapsed, motion && awake);
        crate::theme::blend_sky(&painter, lane, ui.visuals().dark_mode, self.background);
        if motion && awake {
            wildlife::background(&painter, lane, self.river_time, night);
        }
        if !motion {
            draw_shadow(&painter, origin.round(), facing_right, 0.);
            draw_hippo(
                &painter,
                origin.round(),
                facing_right,
                Step::Frozen,
                mood,
                palette,
            );
        } else {
            let walking = !talking && awake && travel > 0.0 && self.antics.moving();
            draw_scene(
                &painter,
                origin,
                facing_right,
                walking,
                mood,
                self.antics.playing,
                (palette, night),
            );
        }
        if awake {
            let delay = if motion {
                FRAME_INTERVAL
            } else {
                // Keep sunrise, preview and expression changes without a frame loop.
                self.preview_until
                    .into_iter()
                    .chain(self.reaction.map(|(_, end)| end))
                    .fold(now + Duration::from_secs(60), Instant::min)
                    .saturating_duration_since(now)
            };
            // egui subtracts the predicted rendering time from delayed repaints.
            let render_time = ui.input(|input| input.predicted_dt.max(0.0));
            ui.ctx()
                .request_repaint_after(delay + Duration::from_secs_f32(render_time));
        }
        self.cancel_rect = None;
        speech.is_some_and(|s| s.paint(ui, lane, origin, facing_right, &mut self.cancel_rect))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mouth {
    Closed,
    Chewing(u8),
    Yawning(u8),
}

fn draw_shadow(painter: &egui::Painter, origin: Pos2, right: bool, lift: f32) {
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

fn draw_scene(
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
                lift = (32. * flight * (1. - flight)).round();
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
                origin.x += (active.elapsed * 30.0).sin();
                mood = Mood::Surprised;
            }
            Antic::Fire | Antic::SmokeFire => mood = Mood::Surprised,
            Antic::Gallop => {
                let beat = active.elapsed * 3.;
                stride = Step::at(f64::from(beat / 2.));
                lift = (3. * (beat * std::f32::consts::TAU).sin().max(0.)).round();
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
            Antic::Splash => stride = Step::Tucked,
            Antic::Shake => {
                origin.x += (active.elapsed * 26.).sin() * 3.;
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
    origin = origin.round();
    draw_shadow(painter, ground, facing_right, lift);
    if mouth == Mouth::Closed {
        draw_hippo(painter, origin, facing_right, stride, mood, palette);
    } else {
        draw_hippo_with_mouth(painter, origin, facing_right, stride, mood, palette, mouth);
    }
    if let Some(active) = playing {
        draw_props(painter, origin, facing_right, active, palette);
    }
}

fn yawn_opening(progress: f32) -> u8 {
    let open = (progress / 0.32).min((1.0 - progress) / 0.30);
    (open.clamp(0.0, 1.0) * 9.0).round() as u8
}

fn grazing_opening(elapsed: f32) -> Option<u8> {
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
    let beat = (active.elapsed * 10.0) as u32;
    match active.kind {
        Antic::Jump | Antic::Yawn | Antic::Swim | Antic::Wallow => {}
        Antic::Splash | Antic::Shake | Antic::Gallop => {
            let running = active.kind == Antic::Gallop;
            let shaking = active.kind == Antic::Shake;
            for i in 0..8 {
                let t = (active.elapsed * 1.8 + i as f32 / 8.).fract();
                let dx = if running || i % 2 == 0 { -1. } else { 1. };
                let x = if running {
                    7.
                } else if shaking {
                    18.
                } else {
                    30.
                };
                let y = if shaking { 10. } else { 24. };
                let arc = if running {
                    4.
                } else if shaking {
                    8.
                } else {
                    15.
                };
                pixel(
                    (x + dx * t * 18.).round(),
                    (y - arc * 4. * t * (1. - t)).round(),
                    2.,
                    1.,
                    if running {
                        Color32::from_rgb(176, 144, 103)
                    } else {
                        Color32::from_rgb(139, 222, 238)
                    },
                );
            }
        }
        Antic::Graze => {
            for x in [31.0, 34.0, 37.0] {
                pixel(x, 21.0, 1.0, 3.0, GRASS);
                pixel(x - 1.0, 20.0, 1.0, 1.0, GRASS);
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
                let rise = ((beat + index * 3) % 10) as f32;
                pixel(36.0 - index as f32, 12.0 - rise, 2.0, 2.0, palette.muted);
            }
        }
        Antic::Bump => {
            let colours = [
                palette.warning,
                palette.accent,
                Color32::from_rgb(223, 129, 190),
            ];
            for (index, colour) in colours.into_iter().enumerate() {
                let x = 12.0 + ((beat + index as u32 * 7) % 16) as f32;
                pixel(x, if index % 2 == 0 { 0.0 } else { -3.0 }, 2.0, 1.0, colour);
                pixel(
                    x + 1.0,
                    if index % 2 == 0 { -1.0 } else { -4.0 },
                    1.0,
                    3.0,
                    colour,
                );
            }
        }
        Antic::Fire | Antic::SmokeFire => {
            for index in 0..5 {
                let height = 5.0 + ((beat + index * 2) % 6) as f32;
                let x = 5.0 + index as f32 * 4.0;
                pixel(
                    x,
                    12.0 - height,
                    3.0,
                    height,
                    Color32::from_rgb(241, 114, 39),
                );
                pixel(
                    x + 1.0,
                    12.0 - height / 2.0,
                    1.0,
                    height / 2.0,
                    Color32::from_rgb(255, 219, 87),
                );
            }
        }
        Antic::Poop => {
            for index in 0..5 {
                let t = (active.progress() * 1.7 - index as f32 * 0.12).clamp(0.0, 1.0);
                if t > 0.0 && t < 1.0 {
                    pixel(
                        -2.0 - 17.0 * t,
                        15.0 - 18.0 * t * (1.0 - t) + 8.0 * t,
                        2.0,
                        2.0,
                        Color32::from_rgb(133, 91, 59),
                    );
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Frozen,
    Tucked,
    Still,
    Extended,
    LiftFront,
    Gathered,
    LiftBack,
}

impl Step {
    const WALK: [Self; 4] = [
        Self::Extended,
        Self::LiftFront,
        Self::Gathered,
        Self::LiftBack,
    ];

    fn at(time: f64) -> Self {
        Self::WALK[(time * 8.0) as usize % Self::WALK.len()]
    }
}

fn draw_hippo(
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
fn draw_scaled(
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
    let shade = Color32::from_rgb(126, 133, 160);
    let pink = Color32::from_rgb(207, 147, 163);
    // Each passing pose lifts a diagonal pair while the other two feet
    // stay planted. A one-pixel tail flick follows the rear leg.
    let (swing, front_lift, back_lift) = match stride {
        Step::Still | Step::Frozen => (0.0, 0.0, 0.0),
        Step::Tucked => (0.0, 1.0, 1.0),
        Step::Extended => (-1.0, 0.0, 0.0),
        Step::LiftFront => (0.0, 1.0, 0.0),
        Step::Gathered => (1.0, 0.0, 0.0),
        Step::LiftBack => (0.0, 0.0, 1.0),
    };

    // The far legs go behind the silhouette, so the belly naturally hides
    // their upper ends. The near pair is painted over the belly below.
    for (x, lift) in [(4.0 + swing, front_lift), (21.0 - swing, back_lift)] {
        pixel(x, 17.0, 4.0, 7.0 - lift, HIPPO_OUTLINE);
        pixel(x + 1.0, 17.0, 2.0, 6.0 - lift, HIPPO_BODY);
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

    for (x, joint, sides, lift) in [
        (9.0 + swing, 18.0, 21.0, back_lift),
        (26.0 - swing, 17.0, 20.0, front_lift),
    ] {
        // Start the outline below the joint. Extend the uninterrupted fill
        // upwards through the belly contour so there's no crosswise seam.
        pixel(x, sides, 4.0, 25.0 - sides - lift, HIPPO_OUTLINE);
        pixel(x + 1.0, joint, 2.0, 24.0 - joint - lift, HIPPO_BODY);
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
            let blink = stride != Step::Frozen
                && painter.ctx().input(|input| {
                    let t = input.time.rem_euclid(9.0);
                    (3.1..3.28).contains(&t) || (7.7..7.86).contains(&t) || (8.0..8.16).contains(&t)
                });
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

#[cfg(test)]
mod tests {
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
        assert!(
            (Duration::from_secs(3)..=Duration::from_secs(4)).contains(&pass(&mut runner, 3.3))
        );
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
                            egui::epaint::Shape::Rect(rect) if rect.fill == colour => {
                                Some(rect.rect)
                            }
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
                        (crate::theme::Palette::new(true), true),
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
                assert_eq!(shadow, (30. - lift * 1.5) * SCALE);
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
                                let colour = output.shapes.iter().rev().find_map(|shape| {
                                    match &shape.shape {
                                        egui::epaint::Shape::Rect(pixel)
                                            if pixel.rect.contains(point) =>
                                        {
                                            Some(pixel.fill)
                                        }
                                        _ => None,
                                    }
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
                    Antic::Fire,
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
            kind: Antic::Fire,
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
}

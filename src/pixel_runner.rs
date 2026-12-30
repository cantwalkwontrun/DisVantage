//! A tiny code-drawn footer hippo. No assets, threads or background timers.
mod riverbank;
mod sprite;
mod sun;

use crate::hippo_antics::{Antic, Antics, Playing};
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};
use sprite::{Step, draw_hippo, draw_scene, draw_shadow};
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
mod weather;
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
    weather: weather::Weather,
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
        // Only a countdown painted in this pass can accept a click.
        self.cancel_rect = None;
        if !visible || !ui.is_rect_visible(lane) {
            self.preview_until = None;
            self.last_time = None;
            self.riverbank.settle();
            return false;
        }
        // Some backends skip UI passes entirely for an obscured window.
        // Treat long gaps like a hidden frame for every animation clock.
        if self.last_time.is_some_and(|last| time - last > 1.0) {
            self.last_time = None;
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
            self.phase = (self.phase + elapsed * 32. / travel).rem_euclid(2.0);
        }
        let before = self.antics.playing;
        self.antics.advance(
            elapsed,
            motion && !talking && mood == Mood::Content,
            old_direction != (self.phase < 1.0),
        );
        if motion && !talking && mood == Mood::Content {
            self.weather.advance(elapsed);
            self.river_time = (self.river_time + elapsed) % wildlife::CYCLE;
            if let Some(a) = before {
                self.phase = wildlife::cross(self.phase, a, elapsed);
            }
        }
        let fraction = wildlife::bank_position(self.phase, self.antics.playing);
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
        let mut sky = self.sun.sky(location);
        if self.preview_until.is_some() {
            sky = sun::Sky {
                dark: !sky.dark,
                progress: 0.5,
                ..sky
            };
        }
        let night = sky.dark;
        let depth = self.antics.playing.map_or(0., wildlife::swim_depth);
        let centre = (origin.x - lane.left() + SPRITE_SIZE.x * 0.5) / SCALE;
        let mut reeds = self.riverbank.paint(
            &painter,
            lane,
            sky,
            elapsed,
            motion && awake,
            (centre, depth),
        );
        crate::theme::blend_sky(&painter, lane, ui.visuals().dark_mode, self.background);
        if motion && awake {
            let (headwind, onset) = self.riverbank.headwind(facing_right, elapsed);
            self.antics.ember(headwind, onset);
            self.weather.quench(&mut self.antics);
            self.weather
                .paint(&painter, lane, night, self.riverbank.wind());
            wildlife::background(&painter, lane, self.river_time, night);
        }
        // Feet start on row 35 and pass the reed roots on the way to row 24.
        if depth < 0.35
            && let Some(mesh) = reeds.take()
        {
            painter.add(egui::Shape::mesh(mesh));
        }
        if !motion {
            if !night {
                draw_shadow(&painter, origin.round(), facing_right, 0.);
            }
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
        if let Some(mesh) = reeds {
            painter.add(egui::Shape::mesh(mesh));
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
        speech.is_some_and(|s| s.paint(ui, lane, origin, facing_right, &mut self.cancel_rect))
    }
}

#[cfg(test)]
mod tests;

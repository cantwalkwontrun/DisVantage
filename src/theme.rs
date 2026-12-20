//! Shared, opaque colours for the application and native tray menu.
use eframe::egui::{self, Color32, Rect, Stroke, pos2, vec2};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, Ordering},
};

static CLIENT_ANIMATIONS: OnceLock<AtomicBool> = OnceLock::new();

fn read_client_animations() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut enabled: windows_sys::core::BOOL = 0;
    // SAFETY: This GET action synchronously writes one BOOL to the supplied pointer.
    let ok = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
    };
    ok != 0 && enabled != 0
}

pub fn client_animations_enabled() -> bool {
    CLIENT_ANIMATIONS
        .get_or_init(|| AtomicBool::new(read_client_animations()))
        .load(Ordering::Relaxed)
}

pub fn refresh_client_animations() {
    if let Some(cached) = CLIENT_ANIMATIONS.get() {
        cached.store(read_client_animations(), Ordering::Relaxed);
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub background: Color32,
    pub surface: Color32,
    pub control: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub input: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub selected_card: Color32,
    pub success: Color32,
    pub success_fill: Color32,
    pub warning: Color32,
    pub error: Color32,
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                background: Color32::from_rgb(19, 22, 31),
                surface: Color32::from_rgb(30, 35, 48),
                control: Color32::from_rgb(43, 50, 66),
                hover: Color32::from_rgb(55, 65, 87),
                pressed: Color32::from_rgb(65, 77, 102),
                input: Color32::from_rgb(17, 23, 34),
                border: Color32::from_rgb(76, 86, 107),
                text: Color32::from_rgb(236, 239, 248),
                muted: Color32::from_rgb(171, 181, 203),
                accent: Color32::from_rgb(86, 102, 214),
                selected_card: Color32::from_rgb(39, 48, 78),
                success: Color32::from_rgb(131, 218, 177),
                success_fill: Color32::from_rgb(23, 60, 47),
                warning: Color32::from_rgb(245, 197, 99),
                error: Color32::from_rgb(255, 180, 171),
            }
        } else {
            Self {
                background: Color32::from_rgb(245, 247, 251),
                surface: Color32::WHITE,
                control: Color32::from_rgb(233, 238, 245),
                hover: Color32::from_rgb(221, 230, 246),
                pressed: Color32::from_rgb(207, 220, 241),
                input: Color32::WHITE,
                border: Color32::from_rgb(181, 192, 209),
                text: Color32::from_rgb(32, 38, 52),
                muted: Color32::from_rgb(87, 101, 122),
                accent: Color32::from_rgb(36, 87, 198),
                selected_card: Color32::from_rgb(231, 239, 255),
                success: Color32::from_rgb(23, 99, 68),
                success_fill: Color32::from_rgb(226, 243, 233),
                warning: Color32::from_rgb(136, 81, 0),
                error: Color32::from_rgb(164, 38, 44),
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Tone(u32, u32);
impl Tone {
    fn colour(self, dark: bool) -> Color32 {
        let [_, r, g, b] = if dark { self.0 } else { self.1 }.to_be_bytes();
        Color32::from_rgb(r, g, b)
    }
}
const INDIGO: Tone = Tone(0x2b315b, 0xdce3fc);
const TEAL: Tone = Tone(0x18343e, 0xdcf0f1);
const BLUE: Tone = Tone(0x173560, 0xd7e9ff);
const MOSS: Tone = Tone(0x203a2b, 0xe2f3dc);
const PLUM: Tone = Tone(0x412558, 0xefe1ff);
const ROSE: Tone = Tone(0x502339, 0xffdfea);
const AMBER: Tone = Tone(0x463019, 0xffeed4);
const SLATE: Tone = Tone(0x273342, 0xe1e9f1);
const BASE: Tone = Tone(0x13161f, 0xf5f7fb);

struct Preset(&'static str, Tone, Tone);
impl Preset {
    fn solid(&self) -> bool {
        self.1 == self.2
    }
}
// Append only: indices are persisted in user settings.
const PRESETS: &[Preset] = &[
    Preset("Riverlight", INDIGO, TEAL),
    Preset("Glacier", BLUE, SLATE),
    Preset("Sunset", ROSE, AMBER),
    Preset("Lagoon", TEAL, BLUE),
    Preset("Orchid", PLUM, ROSE),
    Preset("Woodland", MOSS, TEAL),
    Preset("Dusk", PLUM, INDIGO),
    Preset("Embers", AMBER, SLATE),
    Preset("Northern lights", MOSS, PLUM),
    Preset("Heather", SLATE, PLUM),
    Preset("Deep ocean", BLUE, INDIGO),
    Preset("Apricot", AMBER, ROSE),
    Preset("Bluebell", INDIGO, MOSS),
    Preset("Tidepool", TEAL, SLATE),
    Preset("Wild rose", ROSE, MOSS),
    Preset("Golden hour", AMBER, BLUE),
    Preset("Storm", SLATE, INDIGO),
    Preset("Iris", BLUE, PLUM),
    Preset("Mulberry", ROSE, INDIGO),
    Preset("Evergreen", MOSS, SLATE),
    Preset("Twilight", INDIGO, AMBER),
    Preset("Sunrise", BLUE, ROSE),
    Preset("Peacock", TEAL, PLUM),
    Preset("Harvest", MOSS, AMBER),
    Preset("Neutral", BASE, BASE),
    Preset("Slate", SLATE, SLATE),
    Preset("Indigo", INDIGO, INDIGO),
    Preset("Ocean", BLUE, BLUE),
    Preset("Pine", TEAL, TEAL),
    Preset("Moss", MOSS, MOSS),
    Preset("Plum", PLUM, PLUM),
    Preset("Rose", ROSE, ROSE),
];
fn choice(id: u8) -> &'static Preset {
    PRESETS.get(id as usize).unwrap_or(&PRESETS[0])
}

pub fn background_picker(ui: &mut egui::Ui, selected: &mut u8) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Background");
        egui::ComboBox::from_id_salt("workspace-preset")
            .selected_text(choice(*selected).0)
            .width(152.)
            .height(310.)
            .show_ui(ui, |ui| {
                let dark = ui.visuals().dark_mode;
                for (i, preset) in PRESETS.iter().enumerate() {
                    if i == 0 {
                        ui.strong("Gradients");
                    }
                    if i == 24 {
                        ui.separator();
                        ui.strong("Solid colours");
                    }
                    ui.horizontal(|ui| {
                        let (rect, swatch) =
                            ui.allocate_exact_size(vec2(30., 18.), egui::Sense::click());
                        if ui.is_rect_visible(rect) {
                            ui.painter()
                                .add(egui::Shape::mesh(workspace_mesh(rect, dark, i as u8)));
                            ui.painter().rect_stroke(
                                rect,
                                1.,
                                Stroke::new(
                                    1.,
                                    ui.visuals().widgets.noninteractive.bg_stroke.color,
                                ),
                                egui::StrokeKind::Outside,
                            );
                        }
                        let label = ui.selectable_label(*selected == i as u8, preset.0);
                        if label.clicked()
                            || swatch
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                        {
                            *selected = i as u8;
                            ui.ctx().request_repaint();
                            ui.close();
                        }
                    });
                }
            });
    });
}

// Use the exact workspace edge samples. Fade premultiplied colour over
// the first few sky rows, leaving scenery, speech and sprites untouched.
pub fn blend_sky(painter: &egui::Painter, lane: Rect, dark: bool, background: u8) {
    let key = egui::Id::new("riverbank-transition");
    let cached = painter
        .ctx()
        .data(|d| d.get_temp::<(Rect, bool, u8, Arc<egui::Mesh>)>(key));
    let mesh = match cached {
        Some((bounds, night, choice, mesh))
            if (bounds, night, choice) == (lane, dark, background) =>
        {
            mesh
        }
        _ => {
            let mesh = Arc::new(sky_mesh(lane, dark, background));
            painter
                .ctx()
                .data_mut(|d| d.insert_temp(key, (lane, dark, background, mesh.clone())));
            mesh
        }
    };
    painter.add(egui::Shape::Mesh(mesh));
}

fn sky_mesh(lane: Rect, dark: bool, background: u8) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    for column in 0..=STEPS {
        let x = column as f32 / STEPS as f32;
        let start = lane.left_top() + vec2(x * lane.width(), 0.);
        let colour = workspace_colour(dark, background, x, 1.);
        for (dy, opacity) in [(0., 1.), (2., 0.9), (6., 0.5), (10., 0.1), (13., 0.)] {
            mesh.colored_vertex(start + vec2(0., dy), colour.gamma_multiply(opacity));
        }
        if column > 0 {
            for i in 0..4 {
                let a = (column - 1) * 5 + i;
                mesh.add_triangle(a, a + 5, a + 1);
                mesh.add_triangle(a + 1, a + 5, a + 6);
            }
        }
    }
    mesh
}

/// Paint behind the work area without taking up space or requesting a repaint.
pub fn paint_workspace_background(ui: &egui::Ui, background: u8) {
    let rect = ui.clip_rect();
    if !rect.is_finite() || !rect.is_positive() {
        return;
    }
    ui.painter().add(egui::Shape::Mesh(cached_workspace(
        ui.ctx(),
        rect,
        ui.visuals().dark_mode,
        background,
    )));
}

// Keep just the most recent size: expanding cards can generate many intermediate sizes.
fn cached_workspace(
    ctx: &egui::Context,
    rect: Rect,
    dark: bool,
    background: u8,
) -> Arc<egui::Mesh> {
    let id = egui::Id::new("workspace-background");
    if let Some((bounds, night, choice, mesh)) =
        ctx.data(|data| data.get_temp::<(Rect, bool, u8, Arc<egui::Mesh>)>(id))
        && bounds == rect
        && night == dark
        && choice == background
    {
        return mesh;
    }
    let mesh = Arc::new(workspace_mesh(rect, dark, background));
    ctx.data_mut(|data| data.insert_temp(id, (rect, dark, background, Arc::clone(&mesh))));
    mesh
}

const STEPS: u32 = 8;
fn workspace_mesh(rect: Rect, dark: bool, background: u8) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    if choice(background).solid() {
        mesh.add_colored_rect(rect, workspace_colour(dark, background, 0., 0.));
        return mesh;
    }
    for row in 0..=STEPS {
        for column in 0..=STEPS {
            let x = column as f32 / STEPS as f32;
            let y = row as f32 / STEPS as f32;
            mesh.colored_vertex(
                rect.min + vec2(x * rect.width(), y * rect.height()),
                workspace_colour(dark, background, x, y),
            );
            if row < STEPS && column < STEPS {
                let top = row * (STEPS + 1) + column;
                let bottom = top + STEPS + 1;
                mesh.add_triangle(top, top + 1, bottom);
                mesh.add_triangle(top + 1, bottom + 1, bottom);
            }
        }
    }

    // A small, fading dot grid gives the top-right light a little texture.
    let inset = 16.0;
    for row in 0..7 {
        for column in 0..13 {
            let centre = pos2(
                rect.right() - inset - column as f32 * 14.0,
                rect.top() + inset + row as f32 * 14.0,
            );
            let dot = Rect::from_center_size(centre, vec2(1.5, 1.5));
            if rect.shrink(2.0).contains_rect(dot) {
                let alpha = (30 - 2 * column - 3 * row).max(0) as u8;
                if alpha != 0 {
                    let (r, g, b) = if dark { (163, 176, 244) } else { (62, 97, 171) };
                    mesh.add_colored_rect(dot, Color32::from_rgba_unmultiplied(r, g, b, alpha));
                }
            }
        }
    }
    mesh
}

fn workspace_colour(dark: bool, background: u8, x: f32, y: f32) -> Color32 {
    let base = Palette::new(dark).background;
    let preset = choice(background);
    let indigo = preset.1.colour(dark);
    let teal = preset.2.colour(dark);
    if preset.solid() {
        return indigo;
    }
    let glow = |cx: f32, cy: f32, width: f32, height: f32| {
        let distance = ((x - cx) / width).powi(2) + ((y - cy) / height).powi(2);
        (1.0 - distance).max(0.0).powi(2)
    };
    let top = glow(0.92, 0.05, 1.0, 0.92);
    let bottom = glow(0.06, 0.93, 0.86, 0.74);
    let mix = |base: u8, top_channel: u8, bottom_channel: u8| {
        let base = f32::from(base);
        (base + (f32::from(top_channel) - base) * top + (f32::from(bottom_channel) - base) * bottom)
            .round() as u8
    };
    Color32::from_rgb(
        mix(base.r(), indigo.r(), teal.r()),
        mix(base.g(), indigo.g(), teal.g()),
        mix(base.b(), indigo.b(), teal.b()),
    )
}

pub fn visuals(dark: bool) -> egui::Visuals {
    let p = Palette::new(dark);
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    // Widget-specific foregrounds must remain available for selected controls.
    visuals.override_text_color = None;
    visuals.weak_text_color = Some(p.muted);
    visuals.panel_fill = p.background;
    visuals.window_fill = p.surface;
    visuals.window_stroke = Stroke::new(1.0_f32, p.border);
    visuals.extreme_bg_color = p.input;
    visuals.text_edit_bg_color = Some(p.input);
    visuals.faint_bg_color = p.control;
    visuals.code_bg_color = p.control;
    visuals.selection.bg_fill = p.accent;
    visuals.selection.stroke = Stroke::new(1.5_f32, Color32::WHITE);
    visuals.hyperlink_color = if dark {
        Color32::from_rgb(151, 183, 255)
    } else {
        p.accent
    };
    visuals.warn_fg_color = p.warning;
    visuals.error_fg_color = p.error;
    for (widget, fill) in [
        (&mut visuals.widgets.noninteractive, p.surface),
        (&mut visuals.widgets.inactive, p.control),
        (&mut visuals.widgets.hovered, p.hover),
        (&mut visuals.widgets.active, p.pressed),
        (&mut visuals.widgets.open, p.selected_card),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1.0_f32, p.border);
        widget.fg_stroke = Stroke::new(1.5_f32, p.text);
        widget.corner_radius = egui::CornerRadius::same(8);
    }
    visuals.menu_corner_radius = egui::CornerRadius::same(10);
    visuals
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn workspace_reuses_mesh_until_bounds_or_theme_change() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(pos2(0., 0.), vec2(640., 800.));
        let mesh = cached_workspace(&ctx, rect, true, 0);
        assert!(Arc::ptr_eq(&mesh, &cached_workspace(&ctx, rect, true, 0)));
        assert!(!Arc::ptr_eq(&mesh, &cached_workspace(&ctx, rect, true, 1)));
        let light = cached_workspace(&ctx, rect, false, 0);
        assert!(!Arc::ptr_eq(&mesh, &light));
        assert!(!Arc::ptr_eq(
            &light,
            &cached_workspace(&ctx, rect.shrink(2.), false, 0)
        ));
    }

    #[test]
    fn focus_indicator_has_contrast_in_both_themes() {
        for dark in [true, false] {
            let p = Palette::new(dark);
            for background in [p.control, p.selected_card, p.hover] {
                assert!(contrast(visuals(dark).hyperlink_color, background) >= 3.);
            }
        }
    }
    fn contrast(a: Color32, b: Color32) -> f64 {
        let luminance = |c: Color32| {
            let linear = |v: u8| {
                let v = f64::from(v) / 255.0;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b())
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn sky_fades_from_exact_workspace_edge_to_transparent() {
        let lane = Rect::from_min_size(pos2(0., 500.), vec2(640., 108.));
        for dark in [true, false] {
            for index in 0..PRESETS.len() as u8 {
                let sky = sky_mesh(lane, dark, index);
                assert!(sky.is_valid());
                for (i, column) in sky.vertices.as_chunks::<5>().0.iter().enumerate() {
                    assert_eq!(
                        column[0].color,
                        workspace_colour(dark, index, i as f32 / STEPS as f32, 1.)
                    );
                    assert_eq!(column[4].color, Color32::TRANSPARENT);
                    assert!(column.windows(2).all(|v| v[0].color.a() > v[1].color.a()));
                }
            }
        }
        assert_eq!(choice(255).0, choice(0).0);
    }
    #[test]
    fn workspace_background_stays_readable_and_inside_the_panel() {
        for dark in [true, false] {
            let palette = Palette::new(dark);
            assert_ne!(
                workspace_colour(dark, 0, 0.9, 0.1),
                workspace_colour(dark, 0, 0.1, 0.9)
            );
            for index in 0..PRESETS.len() as u8 {
                for size in [vec2(480.0, 240.0), vec2(1100.0, 910.0), vec2(20.0, 20.0)] {
                    let rect = Rect::from_min_size(pos2(6.0, 36.0), size);
                    let mesh = workspace_mesh(rect, dark, index);
                    assert_eq!(mesh.vertices.len() == 4, choice(index).solid());
                    assert_eq!(mesh.calc_bounds(), rect);
                    assert!(mesh.is_valid());
                    for vertex in mesh
                        .vertices
                        .iter()
                        .filter(|vertex| vertex.color.is_opaque())
                    {
                        for foreground in
                            [palette.text, palette.muted, palette.warning, palette.error]
                        {
                            assert!(
                                contrast(foreground, vertex.color) >= 4.5,
                                "Insufficient workspace contrast: {foreground:?} on {:?}",
                                vertex.color
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn selected_text_and_status_colours_have_readable_contrast_in_both_themes() {
        for dark in [true, false] {
            let p = Palette::new(dark);
            for (foreground, background) in [
                (Color32::WHITE, p.accent),
                (p.text, p.surface),
                (p.text, p.selected_card),
                (p.muted, p.background),
                (p.success, p.success_fill),
                (p.error, p.background),
                (p.warning, p.background),
            ] {
                assert!(
                    contrast(foreground, background) >= 4.5,
                    "Insufficient contrast: {foreground:?} on {background:?}"
                );
            }
            let v = visuals(dark);
            assert_eq!(v.selection.stroke.color, Color32::WHITE);
            assert_eq!(v.panel_fill.a(), 255);
            assert!(v.override_text_color.is_none());
        }
    }
}

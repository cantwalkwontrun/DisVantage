//! Monitor inventory, diagram, cards and reordering.
use super::*;

pub(super) const MONITOR_CARD_HEIGHT: f32 = 102.0;
const MONITOR_CARD_GAP: f32 = 10.0;

pub(super) struct DisabledButton {
    text: std::sync::Arc<egui::Galley>,
    size: Vec2,
}

pub(super) enum MonitorAction {
    Toggle(String),
    Reorder(String, String),
}

pub(super) fn monitor_columns(count: usize) -> usize {
    match count {
        0..=3 => 1,
        4..=6 => 2,
        _ => 3,
    }
}

pub(super) fn monitor_columns_at_width(count: usize, width: f32) -> usize {
    monitor_columns(count).min(
        ((width + MONITOR_CARD_GAP) / (300.0 + MONITOR_CARD_GAP))
            .floor()
            .max(1.0) as usize,
    )
}

pub(super) fn monitor_window_width(count: usize, monitor_width: f32) -> f32 {
    let preferred: f32 = match monitor_columns(count) {
        1 => 640.0,
        2 => 880.0,
        _ => 1240.0,
    };
    preferred.min((monitor_width - 64.0).max(480.0))
}
pub(super) fn monitor_information(
    ui: &mut egui::Ui,
    monitor: &Monitor,
) -> egui::collapsing_header::CollapsingResponse<()> {
    egui::CollapsingHeader::new("Monitor information")
        .id_salt(("monitor-information", &monitor.path))
        .show(ui, |ui| {
            ui.add_space(4.0);
            monitor_detail_row(
                ui,
                "Windows source",
                if monitor.device.is_empty() {
                    "Not active"
                } else {
                    &monitor.device
                },
            );
            let position = monitor.geometry.as_ref().map_or_else(
                || "Not active".into(),
                |geometry| format!("X {} · Y {}", geometry.x, geometry.y),
            );
            monitor_detail_row(ui, "Position", &position);
            ui.add_space(5.0);
            ui.label(RichText::new("Physical identifier").small().weak());
            let palette = theme::Palette::new(ui.visuals().dark_mode);
            egui::Frame::new()
                .fill(palette.input)
                .stroke(egui::Stroke::new(1.0, palette.border))
                .corner_radius(5.0)
                .inner_margin(7.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width().max(1.0));
                    ui.add(
                        egui::Label::new(RichText::new(&monitor.path).small())
                            .wrap()
                            .halign(egui::Align::Min),
                    );
                });
        })
}

fn monitor_detail_row(ui: &mut egui::Ui, label: &str, value: &str) {
    let gap = 12.0;
    let label_width = 92.0_f32.min(ui.available_width() * 0.4);
    let value_width = (ui.available_width() - label_width - gap).max(1.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.allocate_ui_with_layout(
            Vec2::new(label_width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(label_width);
                ui.add(
                    egui::Label::new(RichText::new(label).small().weak())
                        .wrap()
                        .halign(egui::Align::Min),
                );
            },
        );
        ui.allocate_ui_with_layout(
            Vec2::new(value_width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(value_width);
                ui.add(egui::Label::new(value).wrap().halign(egui::Align::Min));
            },
        );
    });
}

pub(super) fn monitor_drag_grip(ui: &mut egui::Ui, path: &str, enabled: bool) -> egui::Response {
    let (_, rect) = ui.allocate_space(Vec2::new(28.0, 27.0));
    let response = ui.interact(
        rect,
        ui.id().with(("monitor-drag-grip", path)),
        if enabled {
            egui::Sense::drag()
        } else {
            egui::Sense::hover()
        },
    );
    let palette = theme::Palette::new(ui.visuals().dark_mode);
    let highlighted = enabled && (response.hovered() || response.dragged());
    if highlighted {
        ui.painter().rect_filled(rect, 6.0, palette.control);
    }
    let colour = if highlighted {
        palette.text
    } else if enabled {
        palette.muted
    } else {
        palette.border
    };
    for x in [-3.0, 3.0] {
        for y in [-5.0, 0.0, 5.0] {
            ui.painter()
                .circle_filled(rect.center() + Vec2::new(x, y), 1.5, colour);
        }
    }
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            enabled,
            "Drag to reorder this monitor",
        )
    });
    response
        .on_hover_cursor(if enabled {
            egui::CursorIcon::Grab
        } else {
            egui::CursorIcon::Default
        })
        .on_hover_text("Drag to reorder this monitor")
}

pub(super) fn monitor_alias_editor(
    ui: &mut egui::Ui,
    path: &str,
    alias: &mut String,
    width: f32,
) -> egui::Response {
    ui.add_sized(
        [width, 26.0],
        egui::TextEdit::singleline(alias)
            .id_salt(("monitor-alias", path))
            .desired_width(width),
    )
}

pub(super) fn move_monitor(monitors: &mut Vec<Monitor>, from: &str, to: &str) -> bool {
    let Some(from_index) = monitors.iter().position(|monitor| monitor.path == from) else {
        return false;
    };
    let Some(to_index) = monitors.iter().position(|monitor| monitor.path == to) else {
        return false;
    };
    if from_index == to_index {
        return false;
    }
    let monitor = monitors.remove(from_index);
    monitors.insert(to_index, monitor);
    true
}

/// Fit the complete Windows pixel layout using one scale for every display.
pub(super) fn diagram_layout(
    geometries: &[&Geometry],
    width: f32,
) -> Option<(f32, Vec<egui::Rect>)> {
    const PADDING: f32 = 8.0;
    const MIN_HEIGHT: f32 = 120.0;
    const MAX_HEIGHT: f32 = 200.0;
    if geometries.is_empty() || !width.is_finite() || width <= PADDING * 2.0 {
        return None;
    }
    let min_x = geometries.iter().map(|g| i64::from(g.x)).min()?;
    let min_y = geometries.iter().map(|g| i64::from(g.y)).min()?;
    let max_x = geometries
        .iter()
        .map(|g| i64::from(g.x) + i64::from(g.effective_size().0))
        .max()?;
    let max_y = geometries
        .iter()
        .map(|g| i64::from(g.y) + i64::from(g.effective_size().1))
        .max()?;
    let layout_width = (max_x - min_x).max(1) as f32;
    let layout_height = (max_y - min_y).max(1) as f32;
    let height = ((width - 2.0 * PADDING) * layout_height / layout_width + 2.0 * PADDING)
        .clamp(MIN_HEIGHT, MAX_HEIGHT);
    let scale =
        ((width - 2.0 * PADDING) / layout_width).min((height - 2.0 * PADDING) / layout_height);
    let origin = egui::pos2(
        (width - layout_width * scale) / 2.0,
        (height - layout_height * scale) / 2.0,
    );
    let rectangles = geometries
        .iter()
        .map(|g| {
            let pos = origin
                + Vec2::new(
                    (i64::from(g.x) - min_x) as f32,
                    (i64::from(g.y) - min_y) as f32,
                ) * scale;
            let (w, h) = g.effective_size();
            egui::Rect::from_min_size(pos, Vec2::new(w as f32, h as f32) * scale)
        })
        .collect();
    Some((height, rectangles))
}

impl Application {
    pub(super) fn diagram_monitor_menu(
        &self,
        response: &egui::Response,
        monitor: &Monitor,
    ) -> bool {
        let command = if response.secondary_clicked() {
            Some(egui::SetOpenCommand::Bool(true))
        } else if response.clicked() {
            Some(egui::SetOpenCommand::Toggle)
        } else {
            None
        };
        let mut chosen = false;
        egui::Popup::menu(response).open_memory(command).show(|ui| {
            ui.label(self.settings.title(monitor));
            if ui
                .add_enabled(
                    self.can_toggle_monitor(&monitor.path),
                    egui::Button::new(if monitor.active {
                        "Disable display"
                    } else {
                        "Enable display"
                    }),
                )
                .clicked()
            {
                chosen = true;
                ui.close();
            }
            if monitor.active && self.monitors.iter().filter(|m| m.active).count() == 1 {
                ui.label("At least one display must remain enabled.");
            }
        });
        chosen
    }
    pub(super) fn disabled_button_layout(
        &self,
        ui: &egui::Ui,
        monitor: &Monitor,
    ) -> DisabledButton {
        let width = ui.available_width().max(1.0);
        let mut job = egui::text::LayoutJob::simple(
            self.settings.title(monitor),
            egui::TextStyle::Button.resolve(ui.style()),
            theme::Palette::new(ui.visuals().dark_mode).text,
            (width - 40.0).max(1.0),
        );
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let text = ui.painter().layout_job(job);
        let size = Vec2::new(
            (text.size().x + 40.0).min(width),
            (text.size().y + 8.0).max(26.0),
        );
        DisabledButton { text, size }
    }
    pub(super) fn disabled_monitor_button(
        &self,
        ui: &mut egui::Ui,
        monitor: &Monitor,
        DisabledButton { text, size }: DisabledButton,
    ) -> egui::Response {
        let label = text.text();
        let (_, rect) = ui.allocate_space(size);
        let id = egui::Id::new(("diagram-disabled-monitor", &monitor.path));
        let response = ui.interact(rect, id, egui::Sense::click());
        let palette = theme::Palette::new(ui.visuals().dark_mode);
        let highlighted = response.hovered() || response.has_focus();
        ui.painter().rect(
            rect,
            16.0,
            if highlighted {
                palette.hover
            } else {
                palette.surface
            },
            egui::Stroke::new(
                if highlighted { 2.0 } else { 1.0 },
                if highlighted {
                    ui.visuals().hyperlink_color
                } else {
                    palette.border
                },
            ),
            egui::StrokeKind::Inside,
        );
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        painter.galley(
            egui::pos2(rect.left() + 12.0, rect.center().y - text.size().y / 2.0),
            text.clone(),
            palette.text,
        );
        let arrow = egui::pos2(rect.right() - 15.0, rect.center().y);
        painter.add(egui::epaint::Shape::line(
            vec![
                arrow + egui::vec2(-3.0, -1.5),
                arrow + egui::vec2(0.0, 1.5),
                arrow + egui::vec2(3.0, -1.5),
            ],
            egui::Stroke::new(1.5, palette.muted),
        ));
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                format!("{label} — disabled display"),
            )
        });
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{label} · Click for display actions"))
    }

    pub(super) fn topology(&self, ui: &mut egui::Ui) -> Option<String> {
        let mut action = None;
        let palette = theme::Palette::new(ui.visuals().dark_mode);
        let active: Vec<_> = self
            .monitors
            .iter()
            .filter(|m| m.active)
            .filter_map(|m| m.geometry.as_ref().map(|g| (m, g)))
            .collect();
        if active.is_empty() {
            return None;
        }
        let geometries: Vec<_> = active.iter().map(|(_, geometry)| *geometry).collect();
        let (height, rectangles) = diagram_layout(&geometries, ui.available_width())?;
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), height),
            egui::Sense::hover(),
        );
        for ((m, g), relative) in active.into_iter().zip(rectangles) {
            let r = relative.translate(rect.min.to_vec2());
            let primary = g.x == 0 && g.y == 0;
            let label = self.settings.title(m);
            let description = if primary {
                format!("{label} · Main display")
            } else {
                label.clone()
            };
            let response = ui
                .interact(
                    r,
                    ui.id().with(("diagram-monitor", &m.path)),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("{description} · Click for display actions"));
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &description)
            });
            let highlighted = response.hovered() || response.has_focus();
            let accent = ui.visuals().hyperlink_color;
            ui.painter().rect_filled(
                r,
                7.0,
                if highlighted {
                    palette.hover
                } else if primary {
                    palette.selected_card
                } else {
                    ui.visuals().widgets.inactive.bg_fill
                },
            );
            ui.painter().rect_stroke(
                r,
                7.0,
                egui::Stroke::new(
                    if highlighted { 2.0 } else { 1.0 },
                    if highlighted || primary {
                        accent
                    } else {
                        ui.visuals().weak_text_color()
                    },
                ),
                egui::StrokeKind::Inside,
            );
            // A short taskbar marks the main display even without colour.
            if primary && r.width() >= 32.0 && r.height() >= 40.0 {
                let bar = egui::Rect::from_center_size(
                    egui::pos2(r.center().x, r.bottom() - 7.0),
                    Vec2::new((r.width() * 0.32).min(48.0), 3.0),
                );
                ui.painter().rect_filled(bar, 1.5, accent);
            }
            let width = (r.width() - 6.0).max(1.0);
            let natural = ui.painter().layout_no_wrap(
                label.clone(),
                egui::FontId::proportional(14.0),
                ui.visuals().text_color(),
            );
            let text = if natural.size().x <= width {
                natural
            } else {
                let font_size = (14.0 * width / natural.size().x).clamp(9.0, 14.0);
                let mut job = egui::text::LayoutJob::simple(
                    label,
                    egui::FontId::proportional(font_size),
                    ui.visuals().text_color(),
                    width,
                );
                job.wrap.max_rows = 1;
                job.wrap.break_anywhere = true;
                ui.painter().layout_job(job)
            };
            ui.painter()
                .with_clip_rect(r.intersect(ui.clip_rect()))
                .galley(
                    r.center() - text.size() / 2.0,
                    text,
                    ui.visuals().text_color(),
                );
            if self.diagram_monitor_menu(&response, m) {
                action = Some(m.path.clone());
            }
        }
        if self.monitors.iter().any(|m| !m.active) {
            let width = ui.available_width();
            let gap = ui.spacing().item_spacing.x;
            let row_height = (ui.text_style_height(&egui::TextStyle::Button) + 8.0).max(26.0);
            let caption = "Disabled displays";
            let caption_font = egui::FontId::proportional(13.0);
            let caption_width = ui
                .painter()
                .layout_no_wrap(
                    caption.into(),
                    caption_font.clone(),
                    ui.visuals().text_color(),
                )
                .size()
                .x;
            let mut rows = vec![(caption_width, Vec::new())];
            for monitor in self.monitors.iter().filter(|monitor| !monitor.active) {
                let layout = self.disabled_button_layout(ui, monitor);
                let button_width = layout.size.x;
                let (used, _) = rows.last().unwrap();
                if *used > 0.0 && used + gap + button_width > width {
                    rows.push((0.0, Vec::new()));
                }
                let (used, monitors) = rows.last_mut().unwrap();
                *used += if *used > 0.0 {
                    gap + button_width
                } else {
                    button_width
                };
                monitors.push((monitor, layout));
            }
            for (index, (used, monitors)) in rows.into_iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_space(((width - used) / 2.0).max(0.0));
                    if index == 0 {
                        ui.add_sized(
                            [caption_width, row_height],
                            egui::Label::new(
                                RichText::new(caption).font(caption_font.clone()).weak(),
                            ),
                        );
                    }
                    for (monitor, layout) in monitors {
                        let response = self.disabled_monitor_button(ui, monitor, layout);
                        if self.diagram_monitor_menu(&response, monitor) {
                            action = Some(monitor.path.clone());
                        }
                    }
                });
            }
        }
        action
    }
    pub(super) fn monitor_card(
        &self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        monitor: &Monitor,
        width: f32,
    ) -> (egui::Response, f32, Option<MonitorAction>) {
        let mut action = None;
        let movable = self.can_reorder();
        let palette = theme::Palette::new(ui.visuals().dark_mode);
        let id = ui.id().with(("monitor-card", &monitor.path));
        ui.scope_builder(
            egui::UiBuilder::new()
                .id(id)
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                let frame = egui::Frame::new()
                    .fill(palette.surface)
                    .corner_radius(10.0)
                    .inner_margin(11.0)
                    .show(ui, |ui| {
                        let inner_width = (width - 22.0).max(1.0);
                        ui.set_min_width(inner_width);
                        ui.set_max_width(inner_width);
                        ui.spacing_mut().item_spacing.y = 3.0;
                        self.card_heading(ui, ctx, monitor, movable, &palette);
                        let info = monitor_information(ui, monitor);
                        let content = ui.min_rect();
                        let action_height = ui
                            .spacing()
                            .interact_size
                            .y
                            .max(
                                ui.text_style_height(&egui::TextStyle::Button)
                                    + 2.0 * ui.spacing().button_padding.y,
                            )
                            .ceil();
                        let share_row = info.body_response.is_none()
                            && content.right() - info.header_response.rect.right() >= 192.0;
                        let action_width = if share_row { 182.0 } else { inner_width };
                        let footer_offset = if share_row {
                            info.header_response.rect.top() - content.top()
                        } else {
                            content.height() + 4.0
                        };
                        let natural_height = footer_offset + action_height + 22.0;
                        let target_height = MONITOR_CARD_HEIGHT.max(natural_height);
                        let footer_top = content.top() + target_height - 22.0 - action_height;
                        let actions = egui::Rect::from_min_size(
                            egui::pos2(content.left() + inner_width - action_width, footer_top),
                            Vec2::new(action_width, action_height),
                        );
                        // A refresh between press and release can reverse the toggle
                        // or change the neighbouring display targeted by an arrow.
                        let index = self
                            .monitors
                            .iter()
                            .position(|item| item.path == monitor.path);
                        let neighbour = |direction: isize| {
                            index
                                .and_then(|i| i.checked_add_signed(direction))
                                .and_then(|i| self.monitors.get(i))
                                .map(|m| &m.path)
                        };
                        let actions_id = id.with((monitor.active, neighbour(-1), neighbour(1)));
                        ui.scope_builder(
                            egui::UiBuilder::new()
                                .id(actions_id)
                                .max_rect(actions)
                                .layout(egui::Layout::right_to_left(egui::Align::Center)),
                            |ui| {
                                ui.set_min_size(actions.size());
                                if ui
                                    .add_enabled(
                                        self.can_toggle_monitor(&monitor.path),
                                        egui::Button::new(if monitor.active {
                                            "Disable"
                                        } else {
                                            "Enable"
                                        })
                                        .min_size(Vec2::new(84.0, action_height)),
                                    )
                                    .clicked()
                                {
                                    action = Some(MonitorAction::Toggle(monitor.path.clone()));
                                }
                                for (label, direction, tooltip) in [
                                    ("↓", 1_isize, "Move monitor down"),
                                    ("↑", -1, "Move monitor up"),
                                ] {
                                    let target = neighbour(direction);
                                    let button = ui
                                        .add_enabled(
                                            movable && target.is_some(),
                                            egui::Button::new(label)
                                                .min_size(Vec2::new(30.0, action_height)),
                                        )
                                        .on_hover_text(tooltip);
                                    button.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::WidgetType::Button,
                                            movable && target.is_some(),
                                            tooltip,
                                        )
                                    });
                                    if button.clicked()
                                        && let Some(target) = target
                                    {
                                        action = Some(MonitorAction::Reorder(
                                            monitor.path.clone(),
                                            target.clone(),
                                        ));
                                    }
                                }
                            },
                        );
                        ui.expand_to_include_rect(egui::Rect::from_min_size(
                            ui.min_rect().min,
                            Vec2::new(inner_width, target_height - 22.0),
                        ));
                        natural_height
                    });
                (frame.response, frame.inner, action)
            },
        )
        .inner
    }

    pub(super) fn monitors(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let palette = theme::Palette::new(ui.visuals().dark_mode);
        // Draw against one borrowed inventory, then process at most one action.
        let mut action = self.topology(ui).map(MonitorAction::Toggle);
        ui.add_space(6.0);
        let columns = monitor_columns_at_width(self.monitors.len(), ui.available_width());
        let width =
            (ui.available_width() - MONITOR_CARD_GAP * (columns - 1) as f32) / columns as f32;
        let mut natural_height = MONITOR_CARD_HEIGHT;
        egui::Grid::new("monitor-card-grid")
            .num_columns(columns)
            .min_col_width(width)
            .max_col_width(width)
            .spacing(Vec2::splat(MONITOR_CARD_GAP))
            .show(ui, |ui| {
                for (index, monitor) in self.monitors.iter().enumerate() {
                    let (response, height, clicked) = self.monitor_card(ui, ctx, monitor, width);
                    action = action.take().or(clicked);
                    natural_height = natural_height.max(height);
                    if let Some(payload) = response.dnd_hover_payload::<String>()
                        && *payload != monitor.path
                    {
                        ui.painter().rect_stroke(
                            response.rect,
                            10.0,
                            egui::Stroke::new(2.0, palette.accent),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if let Some(payload) = response.dnd_release_payload::<String>()
                        && *payload != monitor.path
                    {
                        action.get_or_insert_with(|| {
                            MonitorAction::Reorder(payload.as_ref().clone(), monitor.path.clone())
                        });
                    }
                    if (index + 1) % columns == 0 {
                        ui.end_row();
                    }
                }
            });
        if (natural_height - self.monitor_card_height).abs() > 0.5 {
            self.monitor_card_height = natural_height;
            ctx.request_repaint();
        }
        match action {
            Some(MonitorAction::Reorder(from, to)) => self.reorder_monitors(&from, &to),
            Some(MonitorAction::Toggle(path)) if self.can_toggle_monitor(&path) => {
                match desired_for_toggle(&self.monitors, &path) {
                    Ok(targets) => self.request(
                        targets,
                        format!("Monitor '{}'", self.display_title(&path)),
                        None,
                        ctx,
                    ),
                    Err(error) => self.report(error, true),
                }
            }
            _ => {}
        }
    }
    pub(super) fn can_reorder(&self) -> bool {
        !self.busy && !self.modal_active() && self.storage_ok && !self.shutting_down()
    }
    pub(super) fn reorder_monitors(&mut self, from: &str, to: &str) {
        if !self.can_reorder() {
            return;
        }
        let mut ordered = self.monitors.clone();
        if move_monitor(&mut ordered, from, to) {
            let mut next = self.settings.clone();
            // Fill connected slots in the new order, keeping unplugged displays
            // in place. Newly discovered displays add slots at the end.
            let mut paths = ordered.iter().map(|monitor| monitor.path.clone());
            for slot in &mut next.order {
                if ordered.iter().any(|monitor| monitor.path == *slot)
                    && let Some(path) = paths.next()
                {
                    *slot = path;
                }
            }
            next.order.extend(paths);
            if self.save_settings(next) {
                self.monitors = ordered;
            }
        }
    }
    pub(super) fn monitor_active_badge(&self, ui: &mut egui::Ui) {
        let palette = theme::Palette::new(ui.visuals().dark_mode);
        let active = self.monitors.iter().filter(|m| m.active).count();
        let all_active = active > 0 && active == self.monitors.len();
        egui::Frame::new()
            .fill(if all_active {
                palette.success_fill
            } else {
                palette.control
            })
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!("{active} of {} active", self.monitors.len()))
                        .size(13.0)
                        .strong()
                        .color(if all_active {
                            palette.success
                        } else {
                            palette.text
                        }),
                );
            });
    }

    fn card_heading(
        &self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        monitor: &Monitor,
        movable: bool,
        palette: &theme::Palette,
    ) {
        let title = self.settings.title(monitor);
        let summary = Self::monitor_summary(monitor, &title);
        ui.horizontal(|ui| {
            let drag = monitor_drag_grip(ui, &monitor.path, movable);
            if drag.drag_started() {
                drag.dnd_set_drag_payload(monitor.path.clone());
            }
            if drag.dragged() {
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            let status = if monitor.active { "Active" } else { "Disabled" };
            let status_width = ui
                .painter()
                .layout_no_wrap(
                    status.into(),
                    egui::FontId::proportional(13.0),
                    palette.text,
                )
                .size()
                .x
                + 16.0;
            let title_width =
                (ui.available_width() - status_width - ui.spacing().item_spacing.x).max(1.0);
            ui.allocate_ui_with_layout(
                Vec2::new(title_width, 27.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_size(Vec2::new(title_width, 27.0));
                    ui.add(
                        egui::Label::new(RichText::new(title).strong().size(17.0))
                            .truncate()
                            .halign(egui::Align::Min),
                    );
                },
            );
            egui::Frame::new()
                .fill(if monitor.active {
                    palette.success_fill
                } else {
                    palette.control
                })
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(status)
                            .size(13.0)
                            .strong()
                            .color(if monitor.active {
                                palette.success
                            } else {
                                palette.warning
                            }),
                    );
                });
        });
        // Align with the leftmost dots of the 28-point grip.
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 10,
                ..egui::Margin::ZERO
            })
            .show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(&summary).small().weak()).truncate())
                    .on_hover_text(&summary);
            });
    }
    fn monitor_summary(monitor: &Monitor, title: &str) -> String {
        let mode = monitor
            .geometry
            .as_ref()
            .map(|g| {
                format!(
                    "{} × {} · {}{}",
                    g.effective_size().0,
                    g.effective_size().1,
                    match g.rotation {
                        2 => "Portrait",
                        3 => "Landscape flipped",
                        4 => "Portrait flipped",
                        _ => "Landscape",
                    },
                    if g.x == 0 && g.y == 0 {
                        " · Primary"
                    } else {
                        ""
                    }
                )
            })
            .unwrap_or_else(|| "Not part of the active desktop".into());
        let model = monitor.name.trim();
        if model.is_empty() || title.trim().eq_ignore_ascii_case(model) {
            mode
        } else {
            format!("{model} · {mode}")
        }
    }
}

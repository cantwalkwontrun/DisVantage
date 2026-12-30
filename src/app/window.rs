//! Window sizing, navigation and eframe callbacks.
use super::*;

pub(super) fn navigation_tabs(ui: &mut egui::Ui, selected: Tab) -> Option<Tab> {
    const TAB_SIZE: Vec2 = Vec2::new(84.0, 26.0);
    let palette = theme::Palette::new(ui.visuals().dark_mode);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let mut selection = None;
        for tab in Tab::ALL {
            let current = tab == selected;
            let text = RichText::new(tab.label()).size(13.0).color(if current {
                palette.text
            } else {
                palette.muted
            });
            let response = ui.add(
                egui::Button::selectable(current, if current { text.strong() } else { text })
                    .frame(false)
                    .min_size(TAB_SIZE),
            );
            let underline = if current {
                Some(egui::Stroke::new(2.0, palette.accent))
            } else if response.hovered() || response.has_focus() {
                Some(egui::Stroke::new(1.0, palette.muted))
            } else {
                None
            };
            if let Some(stroke) = underline {
                let rect = response.rect;
                let y = rect.bottom() - 1.0;
                ui.painter().line_segment(
                    [
                        egui::pos2(rect.left() + 9.0, y),
                        egui::pos2(rect.right() - 9.0, y),
                    ],
                    stroke,
                );
            }
            if response.has_focus() && !ui.input(|i| i.pointer.any_down()) {
                ui.painter().rect_stroke(
                    response.rect,
                    4.0,
                    egui::Stroke::new(1.0, palette.muted),
                    egui::StrokeKind::Inside,
                );
            }
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() && !current {
                selection = Some(tab);
            }
        }
        selection
    })
    .inner
}

impl Application {
    pub(super) fn fit_monitor_window(
        &mut self,
        ctx: &egui::Context,
        scroll: &egui::scroll_area::ScrollAreaOutput<()>,
    ) {
        let (inner, screen, maximized) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.inner_rect.map(|rect| rect.size()),
                viewport.monitor_size.unwrap_or(Vec2::new(1920.0, 1080.0)),
                viewport.maximized == Some(true) || viewport.fullscreen == Some(true),
            )
        });
        let Some(inner) = inner else {
            return;
        };
        if maximized {
            self.last_window_size_request = None;
            return;
        }
        let width = monitor_window_width(
            if self.tab == Tab::Monitors {
                self.monitors.len()
            } else {
                0
            },
            screen.x,
        );
        let max_height = (screen.y - 80.0).max(300.0);
        let width_changed = self.last_window_size_request.map(|size| size.x) != Some(width);
        let size = if (inner.x - width).abs() > 2.0 && width_changed {
            // Give Windows one pass to resize. If the width is constrained,
            // measure wrapping at the actual width on the next pass.
            ctx.request_repaint();
            Vec2::new(width, inner.y.min(max_height))
        } else {
            // egui reports the revealed portion of the details each frame.
            // Follow that height directly so the footer and window move with
            // the card, instead of waiting for the reveal to finish.
            let chrome = (inner.y - scroll.inner_rect.height()).max(0.0);
            Vec2::new(
                width,
                (chrome + scroll.content_size.y + 2.0)
                    .clamp(300.0, max_height)
                    .ceil(),
            )
        };
        if (inner - size).abs().max_elem() < 1.0 {
            self.last_window_size_request = None;
        } else if self.last_window_size_request != Some(size) {
            self.last_window_size_request = Some(size);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        }
    }

    pub(super) fn frame_logic(
        &mut self,
        ctx: &egui::Context,
        turn_off: impl FnOnce() -> AppResult<()>,
    ) {
        self.background_logic(ctx);
        self.process_display_off(Instant::now(), ctx, turn_off);
        // A hidden window gets no UI pass. Publish only after any pending
        // display sleep completed or was cancelled, so the tray is actionable.
        if ctx.input(|input| input.viewport().visible() == Some(false)) {
            self.finish_frame(ctx);
        }
    }

    fn finish_frame(&self, ctx: &egui::Context) {
        self.publish_tray_state();
        self.schedule_background_wake(ctx);
    }
}
impl eframe::App for Application {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.frame_logic(ctx, || {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                PostMessageW, SC_MONITORPOWER, WM_SYSCOMMAND,
            };
            let posted = match frame.window_handle().map(|handle| handle.as_raw()) {
                Ok(RawWindowHandle::Win32(window)) => unsafe {
                    PostMessageW(
                        window.hwnd.get() as _,
                        WM_SYSCOMMAND,
                        SC_MONITORPOWER as usize,
                        2,
                    ) != 0
                },
                _ => false,
            };
            if posted {
                Ok(())
            } else {
                Err("Unable to turn off the displays.".into())
            }
        });
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ui.set_style(ctx.global_style());
        egui::Panel::top("header")
            .frame(
                egui::Frame::new()
                    .fill(ctx.global_style().visuals.panel_fill)
                    .inner_margin(egui::Margin::symmetric(12, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(tab) = navigation_tabs(ui, self.tab) {
                        self.tab = tab;
                        self.sync_live_preferences(&ctx);
                        self.footer_runner.react(pixel_runner::Mood::Curious);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                                .small()
                                .color(if ui.visuals().dark_mode {
                                    ui.visuals().hyperlink_color
                                } else {
                                    ui.visuals().selection.bg_fill
                                }),
                        );
                    });
                });
            });
        if self.tab != Tab::Diagnostics {
            self.diagnostics = None;
        }
        self.status_bar(ui);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(16.0))
            .show(ui, |ui| {
                theme::paint_workspace_background(ui, self.live_background());
                if matches!(self.tab, Tab::Monitors | Tab::Profiles) {
                    self.profile_strip(ui, &ctx);
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.available_width() < 500. {
                            ui.spacing_mut().button_padding.x = 7.;
                            ui.spacing_mut().item_spacing.x = 7.;
                        }
                        if ui
                            .add_enabled(!self.busy, egui::Button::new("Refresh"))
                            .clicked()
                        {
                            self.manual_refresh(&ctx);
                        }
                        if ui
                            .add_enabled(
                                self.reliable && !self.busy && self.storage_ok,
                                egui::Button::new("Save current set"),
                            )
                            .clicked()
                        {
                            self.save_name = self.settings.selected.clone();
                            self.save_primary = current_primary(&self.monitors).map(str::to_owned);
                            self.save_dialog = true;
                        }
                        if self.tab == Tab::Profiles
                            && ui
                                .add_enabled(
                                    !self.busy
                                        && self.storage_ok
                                        && self.settings.profile().is_some(),
                                    egui::Button::new("Delete profile…"),
                                )
                                .clicked()
                        {
                            self.delete_profile = Some(self.settings.selected.clone());
                        }
                        if self.tab == Tab::Monitors
                            && ui
                                .add_enabled(
                                    self.can_turn_off_displays(),
                                    egui::Button::new("Turn off displays"),
                                )
                                .on_hover_text(
                                    "Move the mouse or press a key to wake the displays.",
                                )
                                .clicked()
                        {
                            self.turn_off_displays(&ctx);
                        }
                        if self.tab == Tab::Monitors {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    self.monitor_active_badge(ui);
                                },
                            );
                        }
                    });
                    ui.add_space(6.0);
                }
                let scroll = egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.tab {
                        Tab::Monitors => self.monitors(ui, &ctx),
                        Tab::Profiles => self.profiles_ui(ui),
                        Tab::Settings => self.settings_ui(ui, &ctx),
                        Tab::Diagnostics => self.diagnostics_ui(ui),
                    });
                self.fit_monitor_window(&ctx, &scroll);
            });
        if std::mem::take(&mut self.updates.return_to_tray) && self.tray_available() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        self.dialogs(&ctx);
        if let Some(id) = self.updates.startup_signal.take() {
            updates::signal_ready(&id);
        }
        if self.tab == Tab::Settings {
            self.sync_live_preferences(&ctx);
        }
        // A modal may have closed during this UI pass; resume its scan deadline.
        self.finish_frame(&ctx);
    }
}

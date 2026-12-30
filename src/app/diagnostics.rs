//! Status messages and the cached diagnostics view.
use super::*;

impl Application {
    pub(super) fn set_status(&mut self, message: impl Into<String>, error: bool) {
        self.status = message.into();
        self.error = error;
        if error {
            self.footer_runner.react(pixel_runner::Mood::Worried);
        }
        self.status_expires = (!self.status.is_empty())
            .then(|| Instant::now() + Duration::from_secs(if error { 15 } else { 5 }));
    }
    pub(super) fn report(&mut self, message: impl Into<String>, error: bool) {
        self.set_status(message, error);
        store::log(&self.dir, &self.status);
        self.diagnostics = None;
    }
    pub(super) fn load_diagnostics_if_needed(&mut self) {
        self.diagnostics
            .get_or_insert_with(|| store::read_diagnostics(&self.dir));
    }

    pub(super) fn diagnostics_ui(&mut self, ui: &mut egui::Ui) {
        self.load_diagnostics_if_needed();
        let palette = theme::Palette::new(ui.visuals().dark_mode);
        ui.heading("Diagnostics");
        ui.label(
            RichText::new("Stored on this PC. Review the log before sharing it.")
                .color(palette.muted),
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Refresh").clicked() {
                self.diagnostics = Some(store::read_diagnostics(&self.dir));
            }
            let log = self
                .diagnostics
                .as_ref()
                .and_then(|result| result.as_ref().ok());
            let has_log = log.is_some_and(|log| !log.trim().is_empty());
            if ui
                .add_enabled(has_log, primary_button(ui, "Copy log"))
                .clicked()
                && let Some(log) = log
            {
                ui.ctx().copy_text(log.clone());
            }
            let can_clear = self
                .diagnostics
                .as_ref()
                .is_some_and(|result| result.as_ref().is_err() || has_log);
            if ui
                .add_enabled(can_clear, egui::Button::new("Clear log"))
                .clicked()
            {
                match std::fs::remove_file(self.dir.join("diagnostics.log")) {
                    Ok(()) => {
                        self.diagnostics = Some(Ok(String::new()));
                        self.set_status("Diagnostics cleared.", false);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        self.diagnostics = Some(Ok(String::new()));
                    }
                    Err(error) => self.set_status(error.to_string(), true),
                }
            }
        });
        ui.add_space(12.0);
        egui::Frame::new()
            .fill(palette.surface)
            .stroke(egui::Stroke::new(1.0, palette.border))
            .corner_radius(6.0)
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new("ACTIVITY LOG")
                        .monospace()
                        .strong()
                        .color(palette.text),
                );
                ui.separator();
                match self.diagnostics.as_ref() {
                    Some(Ok(log)) if !log.trim().is_empty() => {
                        ui.add(egui::Label::new(RichText::new(log).monospace()).selectable(true));
                    }
                    Some(Err(error)) => {
                        ui.colored_label(palette.error, "Log unavailable");
                        ui.label(error);
                    }
                    _ => {
                        ui.label(RichText::new("No activity recorded yet.").color(palette.muted));
                    }
                }
            });
    }

    pub(super) fn footer_mood(&self) -> pixel_runner::Mood {
        use pixel_runner::Mood;
        if self.display_off_due.is_some() {
            Mood::Surprised
        } else if self.quarantined || (self.error && !self.status.is_empty()) {
            Mood::Worried
        } else if self.busy {
            Mood::Thinking
        } else if self.modal_active() {
            Mood::Curious
        } else {
            Mood::Content
        }
    }
    pub(super) fn status_bar(&mut self, ui: &mut egui::Ui) {
        let fill = ui.visuals().panel_fill;
        egui::Panel::bottom("status")
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(fill)
                    .inner_margin(egui::Margin::symmetric(16, 0)),
            )
            .show(ui, |ui| {
                let mood = self.footer_mood();
                let countdown = self.display_off_due.is_some();
                let message = if let Some(deadline) = self.display_off_due {
                    if deadline.saturating_duration_since(Instant::now()) > Duration::from_secs(1) {
                        "Displays off in 2s"
                    } else {
                        "Displays off in 1s"
                    }
                } else if self.quarantined {
                    "Display changes locked. Check Windows Display Settings before restarting."
                } else if !self.status.is_empty() {
                    &self.status
                } else if self.busy {
                    "Checking displays…"
                } else {
                    ""
                };
                let speech = (!message.is_empty()).then_some(pixel_runner::Speech {
                    text: message,
                    countdown,
                    warning: !countdown && (self.quarantined || self.error),
                });
                self.footer_runner.background = self.live_background();
                if self.footer_runner.show(
                    ui,
                    mood,
                    self.settings.preferences.river_location,
                    speech,
                ) {
                    self.cancel_display_sleep(ui.ctx());
                }
            });
    }
}

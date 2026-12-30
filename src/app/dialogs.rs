//! Save, apply and delete confirmations.
use super::*;

impl Application {
    pub(super) fn retry_detection_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if !self.reliable {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Could not verify displays. Retry detection, then review your choices.",
            );
            if ui
                .add_enabled(!self.busy, egui::Button::new("Retry detection"))
                .clicked()
            {
                // Refresh the list only. Never replay the failed request.
                self.set_status("", false);
                self.manual_refresh(ctx);
            }
        }
    }

    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        self.update_dialog(ctx);
        let screen = ctx.content_rect().size();
        let width = (screen.x - 60.).clamp(280., 410.);
        self.save_profile_dialog(ctx, width);
        self.apply_profile_dialog(ctx, width, screen.y);
        self.delete_profile_dialog(ctx, width);
    }

    fn save_profile_dialog(&mut self, ctx: &egui::Context, width: f32) {
        if self.save_dialog {
            egui::Modal::new(egui::Id::new("save_profile")).show(ctx, |ui| {
                ui.set_width(width);
                ui.heading("Save enabled monitors");
                self.retry_detection_ui(ui, ctx);
                ui.label("Windows keeps your display arrangement.");
                ui.add(
                    egui::TextEdit::singleline(&mut self.save_name)
                        .char_limit(100)
                        .hint_text("Profile name")
                        .desired_width(width),
                );
                ui.horizontal(|ui| {
                    ui.label("Main display:");
                    let label = save_primary_label(
                        self.save_primary.as_deref(),
                        &self.settings,
                        &self.monitors,
                    );
                    egui::ComboBox::from_id_salt("save-profile-primary")
                        .width(ui.available_width())
                        .wrap_mode(egui::TextWrapMode::Truncate)
                        .selected_text(&label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.save_primary,
                                None,
                                "Keep current main if possible",
                            );
                            for monitor in self.monitors.iter().filter(|m| m.active) {
                                ui.selectable_value(
                                    &mut self.save_primary,
                                    Some(monitor.path.clone()),
                                    self.settings.title(monitor),
                                );
                            }
                        })
                        .response
                        .on_hover_text(label);
                });
                let exists = self
                    .settings
                    .profiles
                    .iter()
                    .any(|p| profile_names_equal(&p.name, self.save_name.trim()));
                let valid_main = self
                    .save_primary
                    .as_ref()
                    .is_none_or(|path| self.monitors.iter().any(|m| m.active && &m.path == path));
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            valid_main
                                && profile_name_valid(self.save_name.trim())
                                && self.reliable
                                && !self.busy
                                && self.storage_ok,
                            primary_button(
                                ui,
                                if exists {
                                    "Replace profile"
                                } else {
                                    "Save profile"
                                },
                            ),
                        )
                        .clicked()
                    {
                        match active_geometry(&self.monitors) {
                            Ok(baseline) => self.preflight(
                                PreflightAction::Save {
                                    name: self.save_name.clone(),
                                    primary: self.save_primary.clone(),
                                    baseline,
                                },
                                ctx,
                            ),
                            Err(error) => self.report(error, true),
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        self.save_dialog = false;
                    }
                });
            });
        }
    }

    fn apply_profile_dialog(&mut self, ctx: &egui::Context, width: f32, height: f32) {
        if self.pending.is_some() {
            egui::Modal::new(egui::Id::new("confirm_apply")).show(ctx, |ui| {
                ui.set_width(width);
                ui.heading("Apply monitor profile?");
                self.retry_detection_ui(ui, ctx);
                let Some(targets) = self.pending.as_ref() else {
                    return;
                };
                let present = self.targets_present(targets);
                if !present {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "A required display was disconnected. Cancel and refresh before applying.",
                    );
                }
                let changes = self.profile_changes(targets, self.pending_primary.as_deref());
                let changed = !changes.is_empty();
                if !changed && self.reliable {
                    ui.label("These displays already match. No changes needed.");
                } else if self.reliable {
                    egui::ScrollArea::vertical()
                        .max_height((height - 190.).clamp(64., 320.))
                        .show(ui, |ui| {
                            for line in changes {
                                ui.label(line);
                            }
                        });
                }
                let mut apply = false;
                let mut cancel = false;
                ui.horizontal(|ui| {
                    apply = ui
                        .add_enabled(
                            changed
                                && present
                                && !self.busy
                                && self.reliable
                                && !self.quarantined
                                && self.storage_ok,
                            egui::Button::new("Apply"),
                        )
                        .clicked();
                    cancel = ui.button("Cancel").clicked();
                });
                if apply {
                    match active_geometry(&self.monitors) {
                        Ok(baseline) => self.preflight(
                            PreflightAction::Apply {
                                targets: targets.clone(),
                                name: self.pending_name.clone(),
                                primary: self.pending_primary.clone(),
                                baseline,
                            },
                            ctx,
                        ),
                        Err(error) => self.report(error, true),
                    }
                } else if cancel {
                    self.pending = None;
                    self.pending_primary = None;
                }
            });
        }
    }

    fn delete_profile_dialog(&mut self, ctx: &egui::Context, width: f32) {
        if let Some(name) = self.delete_profile.clone() {
            egui::Modal::new(egui::Id::new("delete_profile")).show(ctx, |ui| {
                ui.set_width(width);
                ui.heading("Delete profile?");
                ui.add(egui::Label::new(RichText::new(&name).strong()).truncate())
                    .on_hover_text(&name);
                ui.label(
                    "This deletes the saved profile. Your Windows display setup is unchanged.",
                );
                if self.settings.preferences.apply_on_start && self.settings.selected == name {
                    if let Some(next) = self.settings.profiles.iter().find(|p| p.name != name) {
                        ui.label(format!(
                            "DisVantage will try to apply ‘{}’ next time it starts.",
                            next.name
                        ));
                    } else {
                        ui.label("No saved profile will be available at startup.");
                    }
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.storage_ok && !self.busy,
                            egui::Button::new("Delete profile"),
                        )
                        .clicked()
                        && self.delete_saved_profile(&name)
                    {
                        self.delete_profile = None;
                        self.report("Profile deleted.", false);
                    }
                    if ui.button("Cancel").clicked() {
                        self.delete_profile = None;
                    }
                });
            });
        }
    }
}

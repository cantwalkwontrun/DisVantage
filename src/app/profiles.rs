//! Profile selection, previews and editing.
use super::*;

pub(super) fn current_primary(monitors: &[Monitor]) -> Option<&str> {
    let mut candidates = monitors
        .iter()
        .filter(|m| m.active && m.geometry.as_ref().is_some_and(|g| g.x == 0 && g.y == 0));
    let first = candidates.next()?;
    candidates.next().is_none().then_some(first.path.as_str())
}

pub(super) fn fallback_label(settings: &Settings, monitors: &[Monitor]) -> String {
    match settings.fallback.as_ref() {
        None => "Windows chooses".into(),
        Some(path) => monitors
            .iter()
            .find(|m| &m.path == path)
            .map(|m| settings.title(m))
            .unwrap_or_else(|| {
                settings
                    .aliases
                    .get(path)
                    .filter(|name| !name.trim().is_empty())
                    .map(|name| format!("{name} · unavailable"))
                    .unwrap_or_else(|| "Unavailable display".into())
            }),
    }
}

pub(super) fn save_primary_label(
    primary: Option<&str>,
    settings: &Settings,
    monitors: &[Monitor],
) -> String {
    match primary {
        None => "Keep current main if possible".into(),
        Some(path) => monitors
            .iter()
            .find(|m| m.path == path && m.active)
            .map(|m| settings.title(m))
            .unwrap_or_else(|| "Unavailable display — choose again".into()),
    }
}

impl Application {
    pub(super) fn delete_saved_profile(&mut self, name: &str) -> bool {
        if !self
            .settings
            .profiles
            .iter()
            .any(|profile| profile.name == name)
        {
            self.report("This profile no longer exists.", true);
            return false;
        }
        let mut next = self.settings.clone();
        next.profiles.retain(|profile| profile.name != name);
        if next.selected == name {
            next.selected = next
                .profiles
                .first()
                .map(|profile| profile.name.clone())
                .unwrap_or_else(|| "Default".into());
        }
        self.save_settings(next)
    }

    pub(super) fn profile_hint(&self, palette: theme::Palette) -> (&'static str, Color32) {
        if self.quarantined {
            ("Display changes locked", palette.warning)
        } else if !self.storage_ok {
            ("Settings unavailable", palette.warning)
        } else if self.busy {
            ("Checking displays…", palette.muted)
        } else if !self.reliable {
            ("Detection unavailable · Refresh to retry", palette.warning)
        } else if self.settings.profile().is_none() {
            ("Save current set to create a profile", palette.muted)
        } else if self
            .settings
            .profile()
            .is_some_and(|p| !self.targets_present(&p.targets))
        {
            ("Reconnect missing displays", palette.warning)
        } else if self.can_apply() {
            ("Click Apply to use this profile", palette.text)
        } else if self.modal_active() || self.shutting_down() {
            ("", palette.muted)
        } else {
            ("Current profile", palette.success)
        }
    }

    pub(super) fn display_title(&self, path: &str) -> String {
        self.monitors
            .iter()
            .find(|m| m.path == path)
            .map(|m| self.settings.title(m))
            .or_else(|| {
                self.settings
                    .aliases
                    .get(path)
                    .filter(|s| !s.trim().is_empty())
                    .cloned()
            })
            .unwrap_or_else(|| "Unavailable display".into())
    }

    pub(super) fn profile_changes(
        &self,
        targets: &BTreeSet<String>,
        primary: Option<&str>,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        for path in targets {
            if !self.monitors.iter().any(|m| &m.path == path) {
                lines.push(format!("Reconnect: {}", self.display_title(path)));
            }
        }
        if !lines.is_empty() {
            return lines;
        }
        for m in &self.monitors {
            let enabled = targets.contains(&m.path);
            if enabled != m.active {
                let action = if enabled { "Enable" } else { "Disable" };
                lines.push(format!("{action}: {}", self.settings.title(m)));
            }
        }
        let current = current_primary(&self.monitors);
        if let Some(path) = primary {
            if Some(path) != current {
                lines.push(format!("Main display: {}", self.display_title(path)));
            }
        } else if current.is_some_and(|path| !targets.contains(path)) {
            let replacement = self
                .settings
                .fallback
                .as_ref()
                .filter(|path| targets.contains(*path))
                .or_else(|| targets.first().filter(|_| targets.len() == 1));
            let title = replacement
                .map(|path| self.display_title(path))
                .unwrap_or_else(|| "Windows chooses".into());
            lines.push(format!("Main display: {title}"));
        }
        lines
    }

    pub(super) fn apply_preview(&self, ui: &mut egui::Ui) {
        let palette = theme::Palette::new(ui.visuals().dark_mode);
        let available = self.can_apply();
        if !available {
            let (hint, colour) = self.profile_hint(palette);
            ui.colored_label(colour, hint);
        }
        if let Some(profile) = self.settings.profile()
            && (available
                || (self.reliable && !self.busy && !self.targets_present(&profile.targets)))
        {
            for line in self.profile_changes(&profile.targets, profile.primary.as_deref()) {
                ui.label(line);
            }
        }
    }

    pub(super) fn profile_strip(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let palette = theme::Palette::new(ui.visuals().dark_mode);
        let inline = ui.available_width() >= 600.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Profile").strong());
            let mut selected = self.settings.selected.clone();
            let can_select = !self.busy && self.storage_ok && !self.settings.profiles.is_empty();
            ui.add_enabled_ui(can_select, |ui| {
                ui.set_width(180.0);
                egui::ComboBox::from_id_salt("profile")
                    .width(180.0)
                    .wrap_mode(egui::TextWrapMode::Truncate)
                    .selected_text(&selected)
                    .show_ui(ui, |ui| {
                        for p in &self.settings.profiles {
                            ui.selectable_value(&mut selected, p.name.clone(), &p.name);
                        }
                    })
                    .response
                    .on_hover_text(&self.settings.selected);
            });
            if self.settings.selected != selected {
                self.startup_pending = false;
                let mut next = self.settings.clone();
                next.selected = selected;
                if self.save_settings(next) {
                    self.status.clear();
                }
            }
            if inline {
                let (hint, color) = self.profile_hint(palette);
                ui.label(RichText::new(hint).size(12.0).color(color));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(self.can_apply(), primary_button(ui, "Apply profile"))
                    .on_hover_ui(|ui| self.apply_preview(ui))
                    .on_disabled_hover_ui(|ui| self.apply_preview(ui))
                    .clicked()
                {
                    let p = self.settings.profile().unwrap().clone();
                    self.request(p.targets, p.name, p.primary, ctx);
                }
            });
        });
        if !inline {
            let (hint, color) = self.profile_hint(palette);
            ui.label(RichText::new(hint).size(12.0).color(color));
        }
    }

    pub(super) fn profiles_ui(&mut self, ui: &mut egui::Ui) {
        let palette = theme::Palette::new(ui.visuals().dark_mode);
        ui.horizontal(|ui| {
            ui.heading("Saved profiles");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} saved", self.settings.profiles.len()))
                        .small()
                        .weak(),
                );
            });
        });
        ui.label(
            RichText::new("Select a profile to review its enabled monitors, then click Apply.")
                .small()
                .weak(),
        );
        ui.add_space(6.0);
        if self.settings.profiles.is_empty() {
            ui.label("No profiles saved yet. Save your current monitor set to create one.");
        }
        let mut selection = None;
        let mut primary_change: Option<(String, Option<String>)> = None;
        for profile in &self.settings.profiles {
            let selected = profile.name == self.settings.selected;
            let current = self.reliable && profile_matches(profile, &self.monitors);
            let border = if selected {
                egui::Stroke::new(1.0_f32, palette.accent)
            } else {
                egui::Stroke::new(1.0_f32, ui.visuals().widgets.noninteractive.bg_stroke.color)
            };
            egui::Frame::new()
                .fill(if selected {
                    palette.selected_card
                } else {
                    palette.surface
                })
                .stroke(border)
                .corner_radius(10.0)
                .inner_margin(16.0)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            let controls = if current && !selected { 208.0 } else { 126.0 };
                            ui.set_width((ui.available_width() - controls).max(80.0));
                            ui.add(
                                egui::Label::new(RichText::new(&profile.name).size(18.0).strong())
                                    .truncate(),
                            )
                            .on_hover_text(&profile.name);
                            ui.label(
                                RichText::new(format!(
                                    "{} {} enabled",
                                    profile.targets.len(),
                                    if profile.targets.len() == 1 {
                                        "monitor"
                                    } else {
                                        "monitors"
                                    }
                                ))
                                .small()
                                .weak(),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !selected
                                && ui
                                    .add_enabled(
                                        !self.busy && self.storage_ok,
                                        egui::Button::new("Select profile"),
                                    )
                                    .clicked()
                            {
                                selection = Some(profile.name.clone());
                            }
                            if current || selected {
                                let (text, ink, fill) = if current {
                                    ("Current", palette.success, palette.success_fill)
                                } else {
                                    ("Selected", ui.visuals().hyperlink_color, palette.control)
                                };
                                ui.add(
                                    egui::Button::new(RichText::new(text).color(ink))
                                        .fill(fill)
                                        .stroke(egui::Stroke::NONE)
                                        .corner_radius(6.0)
                                        .sense(egui::Sense::hover()),
                                );
                            }
                        });
                    });
                    ui.add_space(5.0);
                    self.profile_targets(ui, profile);
                    ui.add_space(6.0);
                    if let Some(change) = self.profile_primary_editor(ui, profile) {
                        primary_change = Some(change);
                    }
                });
            ui.add_space(3.0);
        }
        if let Some((name, primary)) = primary_change {
            let mut next = self.settings.clone();
            if let Some(profile) = next.profiles.iter_mut().find(|p| p.name == name) {
                profile.primary = primary;
                if let Err(error) = next.validate() {
                    self.report(error, true);
                } else if self.save_settings(next) {
                    self.report(
                        "Main display choice saved. Apply the profile to use it.",
                        false,
                    );
                }
            }
        }
        if let Some(name) = selection {
            let mut next = self.settings.clone();
            next.selected = name;
            self.startup_pending = false;
            if self.save_settings(next) {
                self.status.clear();
            }
        }
    }

    fn profile_primary_editor(
        &self,
        ui: &mut egui::Ui,
        profile: &Profile,
    ) -> Option<(String, Option<String>)> {
        ui.horizontal(|ui| {
            ui.label("Main display:");
            let mut chosen = profile.primary.clone();
            let label = chosen
                .as_ref()
                .map(|path| self.display_title(path))
                .unwrap_or_else(|| "Keep current main if possible".into());
            ui.add_enabled_ui(!self.busy && self.storage_ok, |ui| {
                egui::ComboBox::from_id_salt(("profile-primary", &profile.name))
                    .width(ui.available_width().min(250.0))
                    .wrap_mode(egui::TextWrapMode::Truncate)
                    .selected_text(&label)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut chosen, None, "Keep current main if possible");
                        for path in &profile.targets {
                            let name = self.display_title(path);
                            ui.selectable_value(&mut chosen, Some(path.clone()), name);
                        }
                    })
                    .response
                    .on_hover_text(label);
            });
            (chosen != profile.primary).then(|| (profile.name.clone(), chosen))
        })
        .inner
    }

    fn profile_targets(&self, ui: &mut egui::Ui, profile: &Profile) {
        let mut targets: Vec<_> = profile.targets.iter().collect();
        targets.sort_by_key(|p| {
            self.settings
                .order
                .iter()
                .position(|k| k == *p)
                .unwrap_or(usize::MAX)
        });
        ui.horizontal_wrapped(|ui| {
            for target in targets {
                let connected = self.monitors.iter().find(|m| &m.path == target);
                let name = self.display_title(target);
                let unavailable = self.reliable && connected.is_none();
                egui::Frame::new()
                    .fill(ui.visuals().extreme_bg_color)
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(if unavailable {
                                format!("{name} · disconnected")
                            } else {
                                name
                            })
                            .small(),
                        );
                    });
            }
        });
    }
}

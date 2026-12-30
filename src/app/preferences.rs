//! Settings drafts, persistence and live appearance.
use super::*;

impl Application {
    pub(super) fn theme(&self, ctx: &egui::Context) {
        Self::set_theme(ctx, self.settings.preferences.dark);
    }
    pub(crate) fn set_theme(ctx: &egui::Context, dark: bool) {
        ctx.set_theme(if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        ctx.set_visuals(theme::visuals(dark));
        ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if dark {
            egui::SystemTheme::Dark
        } else {
            egui::SystemTheme::Light
        }));
        ctx.request_repaint();
    }
    pub(super) fn live_background(&self) -> u8 {
        if self.tab == Tab::Settings {
            self.settings_draft.preferences.background
        } else {
            self.settings.preferences.background
        }
    }
    pub(super) fn sync_live_preferences(&mut self, ctx: &egui::Context) {
        let preferences = if self.tab == Tab::Settings {
            &self.settings_draft.preferences
        } else {
            &self.settings.preferences
        };
        let next = (preferences.dark, preferences.always_on_top);
        if self.live_preferences.map(|previous| previous.0) != Some(next.0)
            || ctx.global_style().visuals.dark_mode != next.0
        {
            Self::set_theme(ctx, next.0);
        }
        if self.live_preferences.map(|previous| previous.1) != Some(next.1) {
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if next.1 {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            }));
            ctx.request_repaint();
        }
        self.live_preferences = Some(next);
    }

    pub(super) fn save_settings(&mut self, next: Settings) -> bool {
        if self.shutting_down() || !self.storage_ok {
            return false;
        }
        if let Err(e) = store::save(&self.dir, &next) {
            self.report(format!("Could not save settings: {e}"), true);
            return false;
        }
        self.startup_pending &= next.preferences.apply_on_start;
        self.settings = next;
        self.footer_runner.react(pixel_runner::Mood::Happy);
        true
    }
    pub(super) fn save_preferences(&mut self, next: Settings) -> bool {
        if self.shutting_down() || !self.storage_ok {
            return false;
        }
        let enabled = next.preferences.start_with_windows;
        match next
            .validate()
            .and_then(|_| startup::save(enabled, || store::save(&self.dir, &next)))
        {
            Ok(()) => {
                self.startup_pending &= next.preferences.apply_on_start;
                self.settings = next;
                self.startup_registered = Some(enabled);
                self.footer_runner.react(pixel_runner::Mood::Happy);
                true
            }
            Err(error) => {
                // A failed save may have lost a race or failed to roll back.
                self.startup_registered = startup::registered().ok();
                if !self.startup_choice_dirty {
                    self.startup_choice = self
                        .startup_registered
                        .unwrap_or(self.settings.preferences.start_with_windows);
                }
                self.report(format!("Could not save settings: {error}"), true);
                false
            }
        }
    }
    pub(super) fn save_settings_page(&mut self) -> bool {
        let mut next = self.settings.clone();
        next.preferences = self.settings_draft.preferences.clone();
        if self.startup_choice_dirty {
            next.preferences.start_with_windows = self.startup_choice;
        }
        next.aliases = self
            .settings_draft
            .aliases
            .iter()
            .filter(|(_, alias)| !alias.trim().is_empty())
            .map(|(path, alias)| (path.clone(), alias.clone()))
            .collect();
        next.fallback = self.settings_draft.fallback.clone();
        let saved = if self.startup_choice_dirty {
            self.save_preferences(next)
        } else {
            self.save_settings(next)
        };
        if saved {
            self.startup_choice_dirty = false;
            self.settings_draft = self.settings.clone();
            self.report("Settings saved.", false);
        }
        saved
    }
    pub(super) fn toggle_preference(&mut self, preference: tray_menu::Preference) {
        use tray_menu::Preference;
        let mut next = self.settings.clone();
        match preference {
            Preference::Dark => next.preferences.dark = !next.preferences.dark,
            Preference::AlwaysOnTop => {
                next.preferences.always_on_top = !next.preferences.always_on_top
            }
            Preference::ConfirmDisabling => {
                next.preferences.confirm_disabling = !next.preferences.confirm_disabling
            }
            Preference::ApplyOnStart => {
                next.preferences.apply_on_start = !next.preferences.apply_on_start
            }
            Preference::StartWithWindows => {
                // Honour the displayed checkmark. startup::save checks the live
                // entry before writing, even if Windows has already changed it.
                let Some(displayed) = self.startup_registered else {
                    return;
                };
                next.preferences.start_with_windows = !displayed;
            }
        }
        let saved = if preference == Preference::StartWithWindows {
            self.save_preferences(next)
        } else {
            self.save_settings(next)
        };
        if saved {
            let saved = &self.settings.preferences;
            let draft = &mut self.settings_draft.preferences;
            match preference {
                Preference::Dark => draft.dark = saved.dark,
                Preference::AlwaysOnTop => draft.always_on_top = saved.always_on_top,
                Preference::ConfirmDisabling => draft.confirm_disabling = saved.confirm_disabling,
                Preference::ApplyOnStart => draft.apply_on_start = saved.apply_on_start,
                Preference::StartWithWindows => {
                    draft.start_with_windows = saved.start_with_windows;
                    self.startup_choice = saved.start_with_windows;
                    self.startup_choice_dirty = false;
                }
            }
            self.report("Settings saved.", false);
        }
    }

    pub(super) fn window_preferences(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.settings_draft.preferences.dark, "Dark appearance");
        theme::background_picker(ui, &mut self.settings_draft.preferences.background);
        ui.checkbox(
            &mut self.settings_draft.preferences.always_on_top,
            "Always on top",
        );
        ui.add_enabled(
            self.tray_available(),
            egui::Checkbox::new(
                &mut self.settings_draft.preferences.minimise_to_tray,
                "Close to notification area",
            ),
        );
    }

    pub(super) fn set_startup_choice(&mut self, enabled: bool) {
        if self.startup_choice != enabled {
            self.startup_choice = enabled;
            // A second change restores the original checkbox, even when the
            // registry became unreadable during an unsuccessful save.
            self.startup_choice_dirty = self
                .startup_registered
                .map_or(!self.startup_choice_dirty, |registered| {
                    registered != enabled
                });
        }
    }

    pub(super) fn startup_preferences(&mut self, ui: &mut egui::Ui) {
        let mut enabled = self.startup_choice;
        ui.checkbox(&mut enabled, "Start with Windows");
        self.set_startup_choice(enabled);
        ui.checkbox(
            &mut self.settings_draft.preferences.confirm_disabling,
            "Confirm before disabling monitors",
        );
        ui.checkbox(
            &mut self.settings_draft.preferences.apply_on_start,
            "Apply profile on app launch",
        );
    }

    pub(super) fn settings_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let was_dark = self.settings_draft.preferences.dark;
        let group =
            |app: &mut Self, ui: &mut egui::Ui, title: &str, body: fn(&mut Self, &mut egui::Ui)| {
                egui::Frame::new()
                    .fill(ui.visuals().window_fill)
                    .inner_margin(12)
                    .corner_radius(10)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.strong(title);
                        ui.add_space(4.0);
                        body(app, ui);
                    });
            };
        if ui.available_width() >= 540.0 {
            ui.columns(2, |columns| {
                group(self, &mut columns[0], "Window", Self::window_preferences);
                group(
                    self,
                    &mut columns[1],
                    "Behaviour",
                    Self::startup_preferences,
                );
            });
        } else {
            group(self, ui, "Window", Self::window_preferences);
            group(self, ui, "Behaviour", Self::startup_preferences);
        }
        if was_dark != self.settings_draft.preferences.dark {
            Self::set_theme(ctx, self.settings_draft.preferences.dark);
        }
        ui.separator();
        self.river_preferences(ui, ctx);
        ui.separator();
        self.monitor_preferences(ui);
        ui.add_space(10.);
        self.update_preferences(ui, ctx);
        ui.add_space(14.0);
        if ui
            .add_enabled(self.storage_ok, primary_button(ui, "Save settings"))
            .clicked()
        {
            self.save_settings_page();
        }
        ui.separator();
        Self::about(ui, ctx);
    }

    fn about(ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(
            RichText::new(concat!(
                "DisVantage ",
                env!("CARGO_PKG_VERSION"),
                " · Windows x64"
            ))
            .weak(),
        );
        ui.hyperlink_to(
            "Source repository",
            "https://github.com/cantwalkwontrun/DisVantage",
        );
        ui.collapsing("Open-source licences", |ui| {
            ui.label("GPL-3.0-only · Copyright © 2026 DisVantage contributors");
            ui.label(
                "The GPL and complete dependency licence bundle are embedded in this executable.",
            );
            if ui.button("Copy all licence texts").clicked() {
                ctx.copy_text(format!(
                    "{}\n\n{}",
                    include_str!("../../LICENSE"),
                    include_str!("../../assets/THIRD-PARTY-LICENCES.txt")
                ));
            }
        });
    }

    fn update_preferences(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(
                &mut self.settings_draft.preferences.check_updates_daily,
                "Check GitHub daily for updates",
            );
            let checking = self.updates.checking.is_some();
            if ui
                .add_enabled(
                    !checking,
                    egui::Button::new(if checking {
                        "Checking…"
                    } else {
                        "Check for updates"
                    }),
                )
                .clicked()
            {
                self.check_updates(ctx);
            }
        });
        let prefs = &mut self.settings_draft.preferences;
        if !prefs.check_updates_daily {
            prefs.install_updates_in_tray = false;
        }
        let auto = egui::Checkbox::new(
            &mut prefs.install_updates_in_tray,
            "Install updates automatically when idle in the tray",
        );
        ui.add_enabled(prefs.check_updates_daily,auto).on_hover_text(
    "DisVantage will verify the unsigned download against GitHub’s SHA-256 digest and restart in the tray."
);
    }

    fn monitor_preferences(&mut self, ui: &mut egui::Ui) {
        ui.heading("Monitor names");
        let font = egui::TextStyle::Body.resolve(ui.style());
        let label_width = self
            .monitors
            .iter()
            .map(|m| {
                ui.painter()
                    .layout_no_wrap(m.name.clone(), font.clone(), ui.visuals().text_color())
                    .size()
                    .x
            })
            .fold(80.0_f32, f32::max)
            .min(180.0);
        let field_width = (ui.available_width() - label_width - 12.0).max(100.0);
        egui::Grid::new("monitor-name-fields")
            .num_columns(2)
            .spacing(Vec2::new(12.0, 10.0))
            .show(ui, |ui| {
                for m in &self.monitors {
                    ui.add_sized([label_width, 26.0], egui::Label::new(&m.name).truncate());
                    if let Some(alias) = self.settings_draft.aliases.get_mut(&m.path) {
                        monitor_alias_editor(ui, &m.path, alias, field_width);
                    } else {
                        let mut alias = String::new();
                        if monitor_alias_editor(ui, &m.path, &mut alias, field_width).changed() {
                            self.settings_draft.aliases.insert(m.path.clone(), alias);
                        }
                    }
                    ui.end_row();
                }
            });
        ui.add_space(10.0);
        ui.label("Main display if the current one is disabled");
        let fallback = fallback_label(&self.settings_draft, &self.monitors);
        egui::ComboBox::from_id_salt("fallback")
            .width(ui.available_width().min(250.))
            .wrap_mode(egui::TextWrapMode::Truncate)
            .selected_text(&fallback)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.settings_draft.fallback, None, "Windows chooses");
                for m in &self.monitors {
                    let title = self.settings_draft.title(m);
                    ui.selectable_value(
                        &mut self.settings_draft.fallback,
                        Some(m.path.clone()),
                        title,
                    );
                }
            })
            .response
            .on_hover_text(fallback);
    }

    fn river_preferences(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.collapsing("Riverbank sunrise and sunset", |ui| {
    let city = self.footer_runner.reference_city();
    let custom = &mut self.settings_draft.preferences.river_location;
    let mut auto = custom.is_none();
    if ui.checkbox(&mut auto, "Follow Windows time zone").changed() {
        *custom = (!auto).then(|| city.map(|(_, place)| place)
            .unwrap_or(RiverLocation { latitude: 0., longitude: 0. }));
    }
    if let Some(location) = custom {
        ui.horizontal_wrapped(|ui| {
        ui.label("Latitude");
        ui.add(egui::DragValue::new(&mut location.latitude)
            .range(-90.0..=90.0).speed(0.1).fixed_decimals(1).suffix("°"));
        ui.label("Longitude");
        ui.add(egui::DragValue::new(&mut location.longitude)
            .range(-180.0..=180.0).speed(0.1).fixed_decimals(1).suffix("°"));
        });
        ui.small("Use a nearby town. South and west are negative. Save settings to apply.");
    } else if let Some((name, _)) = city {
        ui.small(format!("Estimated for {name} using your time zone. Turn off automatic mode to use a nearby town."));
    } else {
        ui.small("No reference city. Daylight runs from 06:00 to 18:00 local time.");
    }
    if ui.button("Preview day / night").clicked() {
        self.footer_runner.preview_cycle();
        ctx.request_repaint();
    }
});
    }
}

//! Manual and daily checks, installation gates and dialogue.
use super::*;

impl Application {
    pub(super) fn check_updates(&mut self, ctx: &egui::Context) {
        if self.shutting_down() || self.modal_active() || self.updates.checking.is_some() {
            return;
        }
        self.updates.start(ctx, &self.dir, true);
        self.set_status("Checking GitHub for updates…", false);
    }

    pub(super) fn update_events(&mut self, ctx: &egui::Context) {
        use mpsc::TryRecvError::Empty;
        if self.shutting_down() {
            return;
        }
        if let Some(rx) = &self.updates.installing {
            match rx.try_recv() {
                Err(Empty) => return,
                Ok(Ok(())) => {
                    self.exit = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
                result => {
                    self.updates.installing = None;
                    let error = result
                        .unwrap_or(Err("The update was interrupted."))
                        .unwrap_err();
                    self.updates.error = Some(error);
                    self.report(format!("Update installation failed: {error}"), true);
                    self.defer_overdue_check();
                    return;
                }
            }
        }
        if let Some(rx) = &self.updates.checking {
            match rx.try_recv() {
                Err(Empty) => return,
                result => {
                    self.updates.checking = None;
                    if self.updates.manual || self.settings.preferences.check_updates_daily {
                        match result {
                            Ok(updates::Check::Available(release)) => {
                                self.updates.ready = Some(release);
                                self.set_status("Update available.", false);
                            }
                            Ok(updates::Check::Current) if self.updates.manual => {
                                self.set_status("DisVantage is up to date.", false)
                            }
                            _ if self.updates.manual => {
                                self.set_status("Could not check GitHub. Try again later.", true)
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        // Refresh an old offer before unattended installation. A visible
        // dialogue keeps the release the user is reviewing until dismissed.
        if self.settings.preferences.check_updates_daily
            && self.updates.next.is_some_and(|t| t <= Instant::now())
        {
            if self.updates.open {
                self.updates.next = None;
            } else {
                self.updates.start(ctx, &self.dir, false);
            }
            return;
        }
        if self.updates.ready.is_some()
            && self.auto_install_allowed()
            && self
                .tray
                .as_ref()
                .is_some_and(tray::Tray::main_window_hidden)
        {
            self.updates.begin_install(ctx, true);
        }
    }

    pub(super) fn update_warning(&self) -> Option<&'static str> {
        if self.quarantined || !self.storage_ok {
            Some("Resolve the display or settings error before updating.")
        } else if self.startup_choice_dirty
            || self.settings_draft.preferences != self.settings.preferences
            || self.settings_draft.aliases != self.settings.aliases
            || self.settings_draft.fallback != self.settings.fallback
        {
            Some("Choose Later and save your changes in Settings before updating.")
        } else {
            None
        }
    }

    pub(super) fn auto_install_allowed(&self) -> bool {
        self.settings.preferences.check_updates_daily
            && self.settings.preferences.install_updates_in_tray
            && !self.updates.manual
            && self.updates.error.is_none()
            && self.updates.checking.is_none()
            && !self.busy
            && !self.shutting_down()
            && !self.modal_active()
            && self.reliable
            && !self.startup_pending
            && self.display_off_due.is_none()
            && self.display_change_due.is_none()
            && self.update_warning().is_none()
    }

    fn defer_overdue_check(&mut self) {
        let now = Instant::now();
        if self.updates.next.is_none_or(|deadline| deadline <= now) {
            self.updates.next = Some(now + Duration::from_secs(24 * 60 * 60));
        }
    }

    fn dismiss_update(&mut self) {
        self.updates.open = false;
        self.updates.ready = None;
        self.updates.error = None;
        self.defer_overdue_check();
    }

    pub(super) fn update_dialog(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested() || i.viewport().visible() == Some(false)) {
            return;
        }
        if self.shutting_down()
            || (self.busy && !self.updates.open)
            || self.display_off_due.is_some()
            || self.display_dialog_active()
        {
            return;
        }
        let Some(release) = &self.updates.ready else {
            return;
        };
        self.updates.open = true;
        let warning = if self.busy {
            Some("Checking connected monitors…")
        } else {
            self.update_warning()
        };
        match updates::dialog(
            ctx,
            release,
            self.updates.installing.is_some(),
            warning,
            self.updates.error,
        ) {
            updates::Action::Later => self.dismiss_update(),
            updates::Action::Install => self.updates.begin_install(ctx, false),
            updates::Action::Wait => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::application;
    use super::*;

    #[test]
    fn later_defers_a_check_that_fell_due_during_review() {
        let mut app = application();
        let ctx = egui::Context::default();
        app.settings.preferences.check_updates_daily = true;
        app.updates.open = true;
        app.updates.ready = Some(updates::test_release());
        app.updates.next = Some(Instant::now());
        app.update_events(&ctx);
        assert!(app.updates.next.is_none());
        app.dismiss_update();
        assert!(!app.updates.open && app.updates.ready.is_none());
        assert!(app.updates.next.unwrap() > Instant::now() + Duration::from_secs(23 * 3600));
    }

    #[test]
    fn failed_tray_install_reports_error_even_when_a_refresh_is_due() {
        let mut app = application();
        // Use a file as the directory to exercise unavailable diagnostics storage.
        app.dir = std::env::current_exe().unwrap();
        app.settings.preferences.check_updates_daily = true;
        app.settings.preferences.install_updates_in_tray = true;
        app.settings_draft = app.settings.clone();
        app.updates.ready = Some(updates::test_release());
        app.updates.next = Some(Instant::now());
        let (tx, rx) = mpsc::channel();
        app.updates.installing = Some(rx);
        tx.send(Err("Download failed")).unwrap();
        app.update_events(&egui::Context::default());
        assert!(app.error && app.status.contains("Download failed"));
        assert_eq!(app.updates.error, Some("Download failed"));
        assert!(app.updates.ready.is_some() && !app.auto_install_allowed());
        assert!(app.updates.next.unwrap() > Instant::now());
    }
}

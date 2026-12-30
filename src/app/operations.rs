//! Display requests, sleep countdown and worker results.
use super::*;

pub(super) enum WorkerEvent {
    Detected(AppResult<Vec<Monitor>>),
    Applied(display::ApplyOutcome),
    Checked(PreflightAction, AppResult<Vec<Monitor>>),
}

pub(super) enum PreflightAction {
    Save {
        name: String,
        primary: Option<String>,
        baseline: std::collections::BTreeMap<String, Geometry>,
    },
    Apply {
        targets: BTreeSet<String>,
        name: String,
        primary: Option<String>,
        baseline: std::collections::BTreeMap<String, Geometry>,
    },
}

pub(super) fn active_geometry(
    monitors: &[Monitor],
) -> AppResult<std::collections::BTreeMap<String, Geometry>> {
    let mut result = std::collections::BTreeMap::new();
    for monitor in monitors.iter().filter(|m| m.active) {
        let geometry = monitor
            .geometry
            .clone()
            .ok_or("Active display geometry is unavailable. Refresh and try again.")?;
        if result.insert(monitor.path.clone(), geometry).is_some() {
            return Err("Duplicate active display identity. Refresh and try again.".into());
        }
    }
    if result.is_empty() {
        return Err("No active displays were detected. Refresh and try again.".into());
    }
    Ok(result)
}

impl Application {
    pub(super) fn manual_refresh(&mut self, ctx: &egui::Context) {
        self.startup_pending = false;
        self.scan(ctx);
    }
    pub(super) fn scan(&mut self, ctx: &egui::Context) {
        if self.shutting_down() || self.busy {
            return;
        }
        self.display_change_due = None;
        self.detect_for(ctx, None);
    }

    // A single outstanding job owns the busy flag until events() consumes its result.
    fn start_worker(
        &mut self,
        ctx: &egui::Context,
        job: impl FnOnce() -> WorkerEvent + Send + 'static,
    ) -> AppResult<()> {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        match std::thread::Builder::new().spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        }) {
            Ok(_) => {
                self.busy = true;
                Ok(())
            }
            Err(error) => Err(format!("Cannot start the display worker: {error}")),
        }
    }

    fn detect_for(&mut self, ctx: &egui::Context, action: Option<PreflightAction>) {
        if let Err(error) = self.start_worker(ctx, move || {
            let result = std::panic::catch_unwind(display::detect)
                .unwrap_or_else(|_| Err("Monitor detection failed unexpectedly.".into()));
            match action {
                Some(action) => WorkerEvent::Checked(action, result),
                None => WorkerEvent::Detected(result),
            }
        }) {
            self.last_scan = Instant::now();
            self.detection_failed(error);
        }
    }

    pub(super) fn preflight_allowed(&self, action: &PreflightAction) -> bool {
        !self.shutting_down()
            && !self.busy
            && self.reliable
            && self.storage_ok
            && !(self.quarantined && matches!(action, PreflightAction::Apply { .. }))
    }
    pub(super) fn preflight(&mut self, action: PreflightAction, ctx: &egui::Context) {
        if !self.preflight_allowed(&action) {
            return;
        }
        self.detect_for(ctx, Some(action));
    }
    pub(super) fn targets_present(&self, targets: &BTreeSet<String>) -> bool {
        targets
            .iter()
            .all(|path| self.monitors.iter().any(|m| &m.path == path))
    }

    pub(super) fn can_apply(&self) -> bool {
        !self.shutting_down()
            && !self.busy
            && !self.modal_active()
            && self.reliable
            && !self.quarantined
            && self.storage_ok
            && self.settings.profile().is_some_and(|p| {
                self.targets_present(&p.targets) && !profile_matches(p, &self.monitors)
            })
    }
    pub(super) fn can_turn_off_displays(&self) -> bool {
        !self.shutting_down()
            && !self.busy
            && !self.modal_active()
            && self.display_off_due.is_none()
    }
    pub(super) fn turn_off_displays(&mut self, ctx: &egui::Context) {
        if self.can_turn_off_displays() {
            self.display_off_due = Some(Instant::now() + Duration::from_secs(2));
            self.footer_runner.cancel_rect = None;
            ctx.request_repaint();
            self.schedule_background_wake(ctx);
        }
    }
    pub(super) fn process_display_off(
        &mut self,
        now: Instant,
        ctx: &egui::Context,
        turn_off: impl FnOnce() -> AppResult<()>,
    ) {
        let Some(deadline) = self.display_off_due else {
            return;
        };
        if self.shutting_down() {
            self.display_off_due = None;
        } else if ctx.input_mut(|input| {
            input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                || self.footer_runner.cancel_rect.is_some_and(|rect| {
                    input.events.iter().any(|event| {
                        matches!(event, egui::Event::PointerButton {
                        pos, button: egui::PointerButton::Primary, pressed: true, ..
                    } if rect.contains(*pos))
                    })
                })
        }) {
            self.cancel_display_sleep(ctx);
        } else if self.busy || self.modal_active() {
            self.display_off_due = None;
            self.report(
                "Display sleep cancelled because another action started.",
                false,
            );
            ctx.request_repaint();
        } else if now >= deadline {
            self.display_off_due = None;
            match turn_off() {
                Ok(()) => self.footer_runner.pause_for_display_sleep(),
                Err(error) => {
                    self.report(error, true);
                    ctx.request_repaint();
                }
            }
        }
    }
    pub(super) fn cancel_display_sleep(&mut self, ctx: &egui::Context) {
        self.display_off_due = None;
        self.set_status("Display sleep cancelled.", false);
        ctx.request_repaint();
    }
    pub(super) fn can_toggle_monitor(&self, path: &str) -> bool {
        !self.shutting_down()
            && self.reliable
            && !self.busy
            && !self.modal_active()
            && !self.quarantined
            && self.storage_ok
            && self.display_off_due.is_none()
            && self
                .monitors
                .iter()
                .find(|m| m.path == path)
                .is_some_and(|target| {
                    !target.active || self.monitors.iter().any(|m| m.active && m.path != path)
                })
    }

    pub(super) fn request(
        &mut self,
        targets: BTreeSet<String>,
        name: String,
        primary: Option<String>,
        ctx: &egui::Context,
    ) {
        if self.shutting_down()
            || self.busy
            || !self.reliable
            || self.quarantined
            || !self.storage_ok
        {
            return;
        }
        let requested = Profile {
            name: name.clone(),
            targets: targets.clone(),
            primary: primary.clone(),
        };
        if profile_matches(&requested, &self.monitors) {
            self.report("Current profile", false);
            return;
        }
        self.startup_pending = false;
        let disabling = !active_set(&self.monitors).is_subset(&targets);
        if self.settings.preferences.confirm_disabling && disabling {
            self.pending = Some(targets);
            self.pending_name = name;
            self.pending_primary = primary;
        } else {
            match active_geometry(&self.monitors) {
                Ok(baseline) => self.apply(targets, name, primary, baseline, ctx),
                Err(error) => self.report(error, true),
            }
        }
    }
    pub(super) fn apply(
        &mut self,
        targets: BTreeSet<String>,
        name: String,
        primary: Option<String>,
        baseline: std::collections::BTreeMap<String, Geometry>,
        ctx: &egui::Context,
    ) {
        if self.shutting_down() || self.busy || self.quarantined {
            return;
        }
        let fallback = self.settings.fallback.clone();
        if let Err(error) = self.start_worker(ctx, move || {
            let result = std::panic::catch_unwind(|| {
                display::apply(&targets, fallback.as_deref(), primary.as_deref(), Some(&baseline))
            }).unwrap_or_else(|_| display::ApplyOutcome {
                message: "The display worker failed unexpectedly. Further changes are locked; check Windows Display Settings.".into(),
                quarantined: true,
                success: false,
            });
            WorkerEvent::Applied(result)
        }) {
            self.report(error, true);
        } else {
            self.pending_name = name;
            self.report("Applying monitor profile…", false);
        }
    }
    pub(super) fn replace_monitors(&mut self, mut monitors: Vec<Monitor>) {
        // A disabled display has no CCD friendly name. Reuse its last name
        // by physical identity, never by the temporary Windows source number.
        for monitor in monitors.iter_mut().filter(|m| !m.active) {
            if let Some(previous) = self.monitors.iter().find(|old| old.path == monitor.path) {
                monitor.name.clone_from(&previous.name);
            }
        }
        monitors.sort_by_key(|m| {
            self.settings
                .order
                .iter()
                .position(|p| p == &m.path)
                .unwrap_or(usize::MAX)
        });
        self.monitors = monitors;
    }
    fn detection_failed(&mut self, error: String) {
        self.reliable = false;
        self.detection_failures += 1;
        if self.detection_failures <= 3 && !self.shutting_down() {
            self.display_change_due
                .get_or_insert(self.last_scan + Duration::from_secs(2));
        } else {
            self.startup_pending = false;
        }
        self.report(error, true);
    }

    fn detected(&mut self, result: AppResult<Vec<Monitor>>, ctx: &egui::Context) {
        self.last_scan = Instant::now();
        let monitors = match result {
            Ok(monitors) => monitors,
            Err(error) => return self.detection_failed(error),
        };
        self.detection_failures = 0;
        self.replace_monitors(monitors);
        self.reliable = true;
        // A notification during this scan means startup needs the next snapshot.
        if self.startup_pending && self.display_change_due.is_none() {
            self.startup_pending = false;
            if self.can_apply() {
                let p = self.settings.profile().unwrap().clone();
                self.request(p.targets, p.name, p.primary, ctx);
            }
        }
    }

    fn checked(
        &mut self,
        action: PreflightAction,
        result: AppResult<Vec<Monitor>>,
        ctx: &egui::Context,
    ) {
        self.last_scan = Instant::now();
        if self.shutting_down() {
            return;
        }
        if self.display_change_due.is_some() {
            self.reliable = false;
            self.report("The display setup changed during verification. Retry detection and review your choices.", true);
            return;
        }
        let observed = match result.and_then(|monitors| {
            let geometry = active_geometry(&monitors);
            self.replace_monitors(monitors);
            geometry
        }) {
            Ok(geometry) => geometry,
            Err(error) => {
                self.detection_failed(format!("Could not verify the display setup: {error}"));
                return;
            }
        };
        self.detection_failures = 0;
        self.reliable = true;
        match action {
            PreflightAction::Save {
                name,
                primary,
                baseline,
            } => {
                if !self.save_dialog || self.save_name != name || self.save_primary != primary {
                    return;
                }
                if observed != baseline {
                    self.report("The display setup changed. Review the current monitors and main display, then save again.", true);
                    return;
                }
                match self
                    .settings
                    .with_profile(&name, active_set(&self.monitors), primary)
                {
                    Ok(next) => {
                        if self.save_settings(next) {
                            self.save_dialog = false;
                            self.report("Profile saved.", false);
                        }
                    }
                    Err(error) => self.report(error, true),
                }
            }
            PreflightAction::Apply {
                targets,
                name,
                primary,
                baseline,
            } => {
                if self.pending.as_ref() != Some(&targets)
                    || self.pending_name != name
                    || self.pending_primary != primary
                {
                    return;
                }
                if observed != baseline || !self.targets_present(&targets) {
                    self.pending = None;
                    self.pending_primary = None;
                    self.report(
                        "The display setup changed. Review the new setup and apply again.",
                        true,
                    );
                    return;
                }
                self.pending = None;
                self.pending_primary = None;
                self.apply(targets, name, primary, baseline, ctx);
            }
        }
    }

    fn applied(&mut self, result: display::ApplyOutcome, ctx: &egui::Context) {
        self.quarantined |= result.quarantined;
        self.reliable = false;
        if result.success {
            self.footer_runner.react(pixel_runner::Mood::Happy);
            self.report(format!("{} applied.", self.pending_name), false);
        } else {
            self.report(result.message, true);
        }
        if !self.shutting_down() && self.display_change_due.is_none() {
            self.scan(ctx);
        }
    }

    pub(super) fn events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.rx.try_recv() {
            self.busy = false;
            match event {
                WorkerEvent::Detected(result) => self.detected(result, ctx),
                WorkerEvent::Checked(action, result) => self.checked(action, result, ctx),
                WorkerEvent::Applied(result) => self.applied(result, ctx),
            }
        }
        let events: Vec<_> = self
            .tray
            .as_ref()
            .map(|t| t.events.try_iter().collect())
            .unwrap_or_default();
        for e in events {
            self.handle_tray_event(e, ctx);
        }
        if self.close_when_done && !self.busy {
            self.exit = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::application;
    use super::*;

    #[test]
    fn failed_preflight_retries_after_dialog_closes_without_another_notification() {
        for result in [Err("Temporary failure".into()), Ok(Vec::new())] {
            let mut app = application();
            app.dir = PathBuf::from("NUL");
            app.display_notifications = true;
            app.save_dialog = true;
            let action = PreflightAction::Save {
                name: "Draft".into(),
                primary: None,
                baseline: Default::default(),
            };
            app.checked(action, result, &egui::Context::default());
            assert!(!app.reliable);
            let due = app.last_scan + Duration::from_secs(2);
            assert_eq!(app.monitor_scan_delay(due), None);
            app.save_dialog = false;
            assert_eq!(app.monitor_scan_delay(due), Some(Duration::ZERO));
        }
    }

    #[test]
    fn hotplug_invalidates_a_save_without_discarding_the_draft() {
        let mut app = application();
        app.dir = PathBuf::from("NUL");
        app.save_dialog = true;
        app.save_name = "Draft".into();
        app.note_display_change(Instant::now());
        let action = PreflightAction::Save {
            name: app.save_name.clone(),
            primary: None,
            baseline: Default::default(),
        };
        app.checked(action, Ok(vec![]), &egui::Context::default());
        assert!(!app.reliable && app.save_dialog);
        assert_eq!(app.save_name, "Draft");
        assert_eq!(app.monitors.len(), 1);
        assert!(app.display_change_due.is_some());
    }

    #[test]
    fn startup_waits_for_scan_after_hotplug() {
        let mut app = application();
        let ctx = egui::Context::default();
        app.startup_pending = true;
        app.note_display_change(Instant::now());
        app.detected(Ok(app.monitors.clone()), &ctx);
        assert!(app.startup_pending);
        app.display_change_due = None;
        app.detected(Ok(app.monitors.clone()), &ctx);
        assert!(!app.startup_pending);
    }

    #[test]
    fn overdue_poll_waits_for_hotplug_to_settle() {
        let mut app = application();
        let now = Instant::now();
        app.display_notifications = false;
        app.last_scan = now - MONITOR_SCAN_INTERVAL;
        app.note_display_change(now);
        assert_eq!(app.monitor_scan_delay(now), Some(DISPLAY_CHANGE_SETTLE));
    }
}

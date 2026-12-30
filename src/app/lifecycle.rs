//! Frame scheduling, tray commands and shutdown.
use super::*;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum CloseAction {
    Hide,
    Wait,
    Exit,
}

pub(super) fn close_action(tray_enabled: bool, busy: bool) -> CloseAction {
    if tray_enabled {
        CloseAction::Hide
    } else if busy {
        CloseAction::Wait
    } else {
        CloseAction::Exit
    }
}

impl Application {
    pub(super) fn tray_available(&self) -> bool {
        self.tray.as_ref().is_some_and(tray::Tray::is_available)
    }
    pub(super) fn maintain_tray(&mut self) {
        match self.tray.as_mut().and_then(tray::Tray::maintain) {
            Some(tray::TrayStatus::Unavailable(error)) => self.report(error, true),
            Some(tray::TrayStatus::Restored) => {
                self.report("Notification-area icon restored.", false);
            }
            None => {}
        }
    }
    pub(super) fn background_wake_delay(&self) -> Option<Duration> {
        if self.exit {
            return None;
        }
        let scan = self.monitor_scan_delay(Instant::now());
        let retry = self.tray.as_ref().and_then(tray::Tray::next_retry_delay);
        scan.into_iter()
            .chain(retry)
            .chain(
                self.updates
                    .next
                    .filter(|_| {
                        self.settings.preferences.check_updates_daily && !self.shutting_down()
                    })
                    .map(|t| t.saturating_duration_since(Instant::now())),
            )
            .chain(
                self.status_expires
                    .map(|deadline| deadline.saturating_duration_since(Instant::now())),
            )
            .chain(self.display_off_due.map(|deadline| {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining > Duration::from_secs(1) {
                    remaining - Duration::from_secs(1)
                } else {
                    remaining
                }
            }))
            .min()
            // egui may subtract a predicted frame interval from repaint delays.
            // Never repeatedly request an immediate wake just before a deadline.
            .map(|delay| delay.max(MIN_BACKGROUND_WAKE))
    }
    pub(super) fn schedule_background_wake(&self, ctx: &egui::Context) {
        if let Some(delay) = self.background_wake_delay() {
            ctx.request_repaint_after(delay);
        }
    }
    pub(super) fn monitor_scan_delay(&self, now: Instant) -> Option<Duration> {
        if self.shutting_down()
            || self.busy
            || self.updates.installing.is_some()
            || self.display_dialog_active()
            || self.display_off_due.is_some()
        {
            return None;
        }
        // An overdue fallback poll must not consume a pending hotplug before it settles.
        if let Some(due) = self.display_change_due {
            return Some(due.saturating_duration_since(now));
        }
        (!self.display_notifications).then(|| {
            MONITOR_SCAN_INTERVAL.saturating_sub(now.saturating_duration_since(self.last_scan))
        })
    }
    pub(super) fn note_display_change(&mut self, now: Instant) {
        if !self.shutting_down() {
            self.display_change_due = Some(now + DISPLAY_CHANGE_SETTLE);
            self.detection_failures = 0;
        }
    }
    pub(super) fn background_logic(&mut self, ctx: &egui::Context) {
        self.maintain_tray();
        if self
            .tray
            .as_ref()
            .is_some_and(tray::Tray::take_display_change)
        {
            self.note_display_change(Instant::now());
        }
        // Observe a native Close before draining worker/tray results, so a
        // completion arriving in this frame cannot start follow-up work.
        if ctx.input(|input| input.viewport().close_requested()) && !self.exit {
            if self.updates.installing.is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else {
                match close_action(
                    self.settings.preferences.minimise_to_tray && self.tray_available(),
                    self.busy,
                ) {
                    CloseAction::Hide => {
                        if self.updates.open {
                            self.updates.next.get_or_insert(Instant::now());
                        }
                        self.updates.open = false;
                        if self.updates.ready.is_some()
                            && self.settings.preferences.install_updates_in_tray
                        {
                            // Recheck once after Windows has applied the hide command.
                            ctx.request_repaint_after(Duration::from_millis(150));
                        }
                        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                    }
                    CloseAction::Wait => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                        self.close_when_done = true;
                    }
                    CloseAction::Exit => self.exit = true,
                }
            }
        }
        self.events(ctx);
        if self.updates.open
            && self.updates.installing.is_none()
            && ctx.input(|i| i.viewport().visible() == Some(false))
        {
            self.updates.open = false;
        }
        self.update_events(ctx);
        if self
            .status_expires
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.status.clear();
            self.error = false;
            self.status_expires = None;
            ctx.request_repaint();
        }
        self.sync_live_preferences(ctx);
        if self
            .monitor_scan_delay(Instant::now())
            .is_some_and(|delay| delay.is_zero())
        {
            self.scan(ctx);
        }
    }

    pub(super) fn modal_active(&self) -> bool {
        self.updates.open || self.updates.installing.is_some() || self.display_dialog_active()
    }
    pub(super) fn display_dialog_active(&self) -> bool {
        self.save_dialog || self.pending.is_some() || self.delete_profile.is_some()
    }
    pub(super) fn shutting_down(&self) -> bool {
        self.exit || self.close_when_done
    }

    pub(super) fn handle_tray_event(&mut self, event: tray::TrayEvent, ctx: &egui::Context) {
        // Commands may already be queued when Exit starts. Let the current
        // worker finish, but never accept more work while a close is pending.
        if self.shutting_down() {
            return;
        }
        if self.updates.installing.is_some() {
            return;
        }
        // Native menus can already have queued an action when a modal opens.
        // Guard the handler as well as the menu's displayed enabled state.
        if self.modal_active()
            && matches!(
                &event,
                tray::TrayEvent::Apply
                    | tray::TrayEvent::SelectProfile(_)
                    | tray::TrayEvent::SaveProfile
                    | tray::TrayEvent::Refresh
                    | tray::TrayEvent::TurnOffDisplays
            )
        {
            return;
        }
        match event {
            tray::TrayEvent::Show => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            tray::TrayEvent::Apply => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                if self.can_apply() {
                    let p = self.settings.profile().unwrap().clone();
                    self.request(p.targets, p.name, p.primary, ctx);
                }
            }
            tray::TrayEvent::SelectProfile(name) => {
                if !self.busy
                    && self.storage_ok
                    && self
                        .settings
                        .profiles
                        .iter()
                        .any(|profile| profile.name == name)
                {
                    let mut next = self.settings.clone();
                    next.selected = name;
                    self.startup_pending = false;
                    if self.save_settings(next) {
                        self.status.clear();
                    }
                }
            }
            tray::TrayEvent::SaveProfile => {
                if self.reliable && !self.busy && self.storage_ok {
                    self.save_name = self.settings.selected.clone();
                    self.save_primary = current_primary(&self.monitors).map(str::to_owned);
                    self.save_dialog = true;
                }
            }
            tray::TrayEvent::Refresh => self.manual_refresh(ctx),
            tray::TrayEvent::TurnOffDisplays => self.turn_off_displays(ctx),
            tray::TrayEvent::Settings => self.tab = Tab::Settings,
            tray::TrayEvent::Diagnostics => self.tab = Tab::Diagnostics,
            tray::TrayEvent::CheckUpdates => self.check_updates(ctx),
            tray::TrayEvent::Toggle(preference) => {
                // Preferences do not mutate the display transaction. Do not
                // drop a menu command when a background scan starts.
                self.toggle_preference(preference);
            }
            tray::TrayEvent::Failure(error) => self.report(error, true),
            tray::TrayEvent::Exit => {
                if self.busy {
                    self.close_when_done = true;
                    self.report(
                        "Finishing the current display operation before exiting…",
                        false,
                    );
                } else {
                    self.exit = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        self.sync_live_preferences(ctx);
        self.publish_tray_state();
        ctx.request_repaint();
    }
    pub(super) fn publish_tray_state(&self) {
        let primary = current_primary(&self.monitors);
        let can_apply = self.can_apply();
        tray_menu::update(&self.settings, |state| {
            if !active_matches(&state.active, &self.monitors) {
                state.active = active_set(&self.monitors);
            }
            if state.primary.as_deref() != primary {
                state.primary = primary.map(str::to_owned);
            }
            state.reliable = self.reliable;
            state.busy = self.busy;
            state.installing = self.updates.installing.is_some();
            state.checking_updates = self.updates.checking.is_some();
            state.modal_active = self.modal_active();
            state.storage_ok = self.storage_ok;
            state.can_apply = can_apply;
            state.can_turn_off_displays = self.can_turn_off_displays();
            state.startup = self.startup_registered;
        });
    }
}

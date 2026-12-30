//! Owns the window and its long-lived state. Feature modules implement
//! operations on that state and keep Windows handles in their native owners.
use crate::{display, model::*, pixel_runner, startup, store, theme, tray, tray_menu, updates};
use eframe::egui::{self, Color32, RichText, Vec2};
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

const MONITOR_SCAN_INTERVAL: Duration = Duration::from_secs(30);
const DISPLAY_CHANGE_SETTLE: Duration = Duration::from_millis(500);
const MIN_BACKGROUND_WAKE: Duration = Duration::from_millis(50);
mod diagnostics;
mod dialogs;
mod lifecycle;
mod monitors;
mod operations;
mod preferences;
mod profiles;
mod updater;
mod window;

use monitors::{MONITOR_CARD_HEIGHT, monitor_alias_editor, monitor_window_width};
use operations::{PreflightAction, WorkerEvent, active_geometry};
use profiles::{current_primary, fallback_label, save_primary_label};

fn primary_button(ui: &egui::Ui, label: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label).color(Color32::WHITE))
        .fill(ui.visuals().selection.bg_fill)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Monitors,
    Profiles,
    Settings,
    Diagnostics,
}

impl Tab {
    const ALL: [Self; 4] = [
        Self::Monitors,
        Self::Profiles,
        Self::Settings,
        Self::Diagnostics,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Monitors => "Monitors",
            Self::Profiles => "Profiles",
            Self::Settings => "Settings",
            Self::Diagnostics => "Diagnostics",
        }
    }
}
pub(crate) struct Application {
    settings: Settings,
    settings_draft: Settings,
    dir: PathBuf,
    monitors: Vec<Monitor>,
    reliable: bool,
    busy: bool,
    quarantined: bool,
    rx: mpsc::Receiver<WorkerEvent>,
    tx: mpsc::Sender<WorkerEvent>,
    status: String,
    error: bool,
    status_expires: Option<Instant>,
    tab: Tab,
    diagnostics: Option<AppResult<String>>,
    last_scan: Instant,
    save_dialog: bool,
    save_name: String,
    save_primary: Option<String>,
    pending: Option<BTreeSet<String>>,
    pending_name: String,
    pending_primary: Option<String>,
    delete_profile: Option<String>,
    tray: Option<tray::Tray>,
    exit: bool,
    close_when_done: bool,
    startup_pending: bool,
    storage_ok: bool,
    startup_choice: bool,
    startup_choice_dirty: bool,
    startup_registered: Option<bool>,
    live_preferences: Option<(bool, bool)>,
    display_off_due: Option<Instant>,
    display_change_due: Option<Instant>,
    display_notifications: bool,
    detection_failures: usize,
    monitor_card_height: f32,
    last_window_size_request: Option<Vec2>,
    updates: updates::Updates,
    footer_runner: pixel_runner::Runner,
}

impl Application {
    pub(crate) fn new(
        cc: &eframe::CreationContext<'_>,
        restarting: bool,
        return_to_tray: bool,
    ) -> Self {
        let mut app = Self::initialise(tray::Tray::new(cc));
        Self::configure_egui(&cc.egui_ctx);
        app.theme(&cc.egui_ctx);
        app.updates = updates::Updates::initialise(&app.dir);
        if restarting {
            app.startup_pending = false;
            app.updates.return_to_tray = return_to_tray;
            app.updates.startup_signal = updates::ready_id(&std::env::args().collect::<Vec<_>>());
        }
        app.scan(&cc.egui_ctx);
        app
    }

    fn initialise(tray_result: Result<tray::Tray, String>) -> Self {
        let dir = store::data_dir();
        let loaded = store::load(&dir);
        let storage_ok = loaded.is_ok();
        let (settings, status) = loaded.unwrap_or_else(|e| (Settings::default(), e));
        let startup_pending = settings.preferences.apply_on_start;
        let startup_state = startup::registered();
        let startup_choice = startup_state
            .as_ref()
            .copied()
            .unwrap_or(settings.preferences.start_with_windows);
        let settings_draft = settings.clone();
        let startup_registered = startup_state.as_ref().ok().copied();
        let (tray, tray_error) = match tray_result {
            Ok(tray) => (Some(tray), None),
            Err(error) => (None, Some(error)),
        };
        let (tx, rx) = mpsc::channel();
        let display_notifications = tray
            .as_ref()
            .is_some_and(tray::Tray::supports_display_changes);
        let mut app = Self {
            settings,
            settings_draft,
            dir,
            monitors: vec![],
            reliable: false,
            busy: false,
            quarantined: false,
            rx,
            tx,
            status,
            error: !storage_ok,
            status_expires: Some(
                Instant::now() + Duration::from_secs(if storage_ok { 5 } else { 15 }),
            ),
            tab: Tab::Monitors,
            diagnostics: None,
            last_scan: Instant::now(),
            save_dialog: false,
            save_name: String::new(),
            save_primary: None,
            pending: None,
            pending_name: String::new(),
            pending_primary: None,
            delete_profile: None,
            tray,
            exit: false,
            close_when_done: false,
            startup_pending,
            storage_ok,
            startup_choice,
            startup_choice_dirty: false,
            startup_registered,
            live_preferences: None,
            display_off_due: None,
            display_change_due: None,
            display_notifications,
            detection_failures: 0,
            monitor_card_height: MONITOR_CARD_HEIGHT,
            last_window_size_request: None,
            updates: updates::Updates::default(),
            footer_runner: pixel_runner::Runner::default(),
        };
        if let Err(error) = startup_state {
            app.report(error, true);
        }
        if let Some(error) = tray_error {
            app.report(
                format!("{error} The window will remain available; closing it exits the app."),
                true,
            );
        }
        app
    }

    pub(crate) fn configure_egui(ctx: &egui::Context) {
        // Use the installed Windows font; do not redistribute Microsoft's font.
        if let Some(bytes) = std::env::var_os("WINDIR").and_then(|directory| {
            std::fs::read(PathBuf::from(directory).join("Fonts/segoeui.ttf")).ok()
        }) {
            let mut fonts = egui::FontDefinitions::default();
            let name = "Segoe UI".to_owned();
            fonts
                .font_data
                .insert(name.clone(), egui::FontData::from_owned(bytes).into());
            for names in fonts.families.values_mut() {
                names.insert(0, name.clone());
            }
            ctx.set_fonts(fonts);
        }
        let mut style = (*ctx.global_style()).clone();
        style.spacing.item_spacing = Vec2::new(10.0, 10.0);
        style.spacing.button_padding = Vec2::new(13.0, 4.0);
        style.spacing.interact_size.y = 24.0;
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(15.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
        style
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
        for dark in [true, false] {
            let mut style = style.clone();
            style.visuals = theme::visuals(dark);
            ctx.set_style_of(
                if dark {
                    egui::Theme::Dark
                } else {
                    egui::Theme::Light
                },
                style,
            );
        }
    }
}
#[cfg(test)]
mod tests;

use super::lifecycle::{CloseAction, close_action};
use super::monitors::{
    diagram_layout, monitor_columns, monitor_columns_at_width, monitor_drag_grip,
    monitor_information, move_monitor,
};
use super::window::navigation_tabs;
use super::*;
mod lifecycle;
mod monitors;
mod profiles;
mod settings;
mod startup_settings;
mod window;

pub(super) fn application() -> Application {
    let path = r"\\?\DISPLAY#MODEL#A#{GUID}".to_owned();
    let other = r"\\?\DISPLAY#MODEL#B#{GUID}".to_owned();
    let (tx, rx) = mpsc::channel();
    let settings = Settings {
        selected: "Work".into(),
        profiles: vec![
            Profile {
                name: "Work".into(),
                targets: BTreeSet::from([path.clone()]),
                primary: None,
            },
            Profile {
                name: "Default".into(),
                targets: BTreeSet::from([path.clone(), other]),
                primary: None,
            },
        ],
        ..Default::default()
    };
    Application {
        settings_draft: settings.clone(),
        settings,
        dir: PathBuf::new(),
        monitors: vec![Monitor {
            path,
            name: String::new(),
            device: String::new(),
            active: true,
            geometry: None,
        }],
        reliable: true,
        busy: false,
        quarantined: false,
        rx,
        tx,
        status: String::new(),
        error: false,
        status_expires: None,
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
        tray: None,
        exit: false,
        close_when_done: false,
        startup_pending: false,
        storage_ok: true,
        startup_choice: false,
        startup_choice_dirty: false,
        startup_registered: Some(false),
        live_preferences: None,
        display_off_due: None,
        display_change_due: None,
        display_notifications: false,
        detection_failures: 0,
        monitor_card_height: MONITOR_CARD_HEIGHT,
        last_window_size_request: None,
        updates: updates::Updates::default(),
        footer_runner: pixel_runner::Runner::default(),
    }
}
fn connect_disabled_display(app: &mut Application) {
    let path = app.settings.profiles[1]
        .targets
        .iter()
        .find(|path| **path != app.monitors[0].path)
        .unwrap()
        .clone();
    app.monitors.push(Monitor {
        path,
        active: false,
        ..app.monitors[0].clone()
    });
}

fn hidden_input() -> egui::RawInput {
    let mut input = egui::RawInput::default();
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .occluded = Some(true);
    input
}

fn key_press(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    }
}

fn label_rect(shape: &egui::epaint::Shape, text: &str) -> Option<egui::Rect> {
    match shape {
        egui::epaint::Shape::Text(shape) if shape.galley.text() == text => {
            Some(shape.galley.rect.translate(shape.pos.to_vec2()))
        }
        egui::epaint::Shape::Vec(shapes) => shapes.iter().find_map(|shape| label_rect(shape, text)),
        _ => None,
    }
}

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod display;
mod hippo_antics;
mod model;
mod monitor_devices;
mod pixel_runner;
mod startup;
mod store;
#[cfg(test)]
mod test_dir;
mod theme;
mod tray;
mod tray_menu;
mod updates;
use app::Application;
use eframe::egui;

fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args.iter().any(|a| a == "--inspect") {
        // Read-only hardware check. It never imports settings or changes topology.
        let result = display::detect()
            .and_then(|m| serde_json::to_string_pretty(&m).map_err(|e| e.to_string()));
        let output = args
            .iter()
            .position(|a| a == "--output")
            .and_then(|i| args.get(i + 1));
        match result {
            Ok(text) => {
                if let Some(path) = output {
                    if std::fs::write(path, text).is_err() {
                        std::process::exit(2);
                    }
                } else {
                    println!("{text}");
                }
            }
            Err(e) => {
                if let Some(path) = output {
                    let _ = std::fs::write(path, e);
                }
                std::process::exit(1);
            }
        }
        return;
    }
    if args.get(1).is_some_and(|arg| arg == "--finish-update") {
        if let Err(error) = updates::finish(&args) {
            show_error(error);
        }
        return;
    }
    let restarting = args.iter().any(|arg| arg == "--after-update");
    let return_to_tray = restarting && args.iter().any(|a| a == "--return-to-tray");
    let _instance = match tray::Instance::acquire(restarting) {
        Ok(Some(i)) => i,
        Ok(None) => return,
        Err(e) => {
            show_error(&e);
            return;
        }
    };
    let image = image::load_from_memory_with_format(
        include_bytes!("../assets/app.ico"),
        image::ImageFormat::Ico,
    )
    .expect("Embedded icon")
    .into_rgba8();
    let icon = egui::IconData {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("DisVantage")
            .with_inner_size([640.0, 760.0])
            .with_resizable(false)
            .with_maximize_button(false)
            .with_icon(icon),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(
        "DisVantage",
        options,
        Box::new(|cc| Ok(Box::new(Application::new(cc, restarting, return_to_tray)))),
    ) {
        show_error(&e.to_string());
    }
}

fn show_error(message: &str) {
    let text: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            windows_sys::core::w!("DisVantage"),
            windows_sys::Win32::UI::WindowsAndMessaging::MB_OK
                | windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONWARNING,
        );
    }
}

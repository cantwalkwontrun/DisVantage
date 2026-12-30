//! Stable DisVantage releases. Treat release notes as plain text.
use eframe::egui::{self, Color32, RichText, vec2};
use std::{
    fs,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

mod installation;
mod transport;

use installation::{InstallResult, install};
pub use installation::{finish, ready_id, signal_ready};
use transport::fetch;

const MAX_ASSET_SIZE: usize = 64 * 1024 * 1024;
const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug)]
pub struct Release {
    tag: String,
    digest: String,
    size: usize,
    notes: String,
}

fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split('.');
    let mut numbers = [0u32; 3];
    for n in &mut numbers {
        let part = parts.next()?;
        *n = part.parse().ok()?;
        if part != n.to_string() {
            return None;
        }
    }
    parts.next().is_none().then_some(numbers)
}

fn notes(body: &str) -> String {
    let lines: Vec<_> = body.lines().map(str::trim).collect();
    let start = lines.iter().position(|line| {
        let heading = line.trim_start_matches('#').trim();
        heading.eq_ignore_ascii_case("What's new") || heading.eq_ignore_ascii_case("What’s new")
    });
    let mut text = String::new();
    for line in lines.into_iter().skip(start.map_or(0, |i| i + 1)) {
        if line.starts_with('#') && (start.is_some() || !text.is_empty()) {
            break;
        }
        if line.starts_with('#') {
            continue;
        }
        if line.is_empty() || line.starts_with("- ") || line.starts_with("* ") {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
        } else if !text.is_empty() && !text.ends_with('\n') {
            text.push(' ');
        }
        if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            text.push_str("• ");
            text.push_str(item);
        } else {
            text.push_str(line);
        }
        if text.len() > 8192 {
            break;
        }
    }
    let result = text.trim().replace("**", "").replace('`', "");
    if result.is_empty() {
        return "See the GitHub release for details of this update.".into();
    }
    let mut clean = result.chars().filter(|c| !c.is_control() || *c == '\n');
    let mut short: String = clean.by_ref().take(2500).collect();
    if clean.next().is_some() {
        short.push('…');
    }
    short
}

fn parse(bytes: &[u8], current: &str) -> Option<Option<Release>> {
    let json: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    if json["draft"].as_bool()? || json["prerelease"].as_bool()? {
        return None;
    }
    let tag = json["tag_name"].as_str()?;
    if version(tag.strip_prefix('v')?)? <= version(current)? {
        return Some(None);
    }
    let asset = json["assets"]
        .as_array()?
        .iter()
        .find(|a| a["name"] == "DisVantage.exe" && a["state"] == "uploaded")?;
    let digest = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    let size = usize::try_from(asset["size"].as_u64()?).ok()?;
    if !(1..=MAX_ASSET_SIZE).contains(&size)
        || digest.len() != 64
        || !digest.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    Some(Some(Release {
        digest: digest.to_ascii_lowercase(),
        size,
        tag: tag.into(),
        notes: notes(json["body"].as_str().unwrap_or("")),
    }))
}

const DAY: Duration = Duration::from_secs(86400);
const MARKER: &str = "update-check.timestamp";

pub enum Check {
    Available(Release),
    Current,
    Failed,
}

#[derive(Default)]
pub struct Updates {
    pub checking: Option<mpsc::Receiver<Check>>,
    pub installing: Option<mpsc::Receiver<InstallResult>>,
    pub ready: Option<Release>,
    pub open: bool,
    pub error: Option<&'static str>,
    pub manual: bool,
    pub return_to_tray: bool,
    pub startup_signal: Option<String>,
    pub next: Option<Instant>,
}

fn worker<T: Send + 'static>(
    ctx: &egui::Context,
    task: impl FnOnce() -> T + Send + 'static,
) -> mpsc::Receiver<T> {
    let (tx, rx) = mpsc::channel();
    let wake = ctx.clone();
    if std::thread::Builder::new()
        .name("release".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task));
            if let Ok(result) = result {
                let _ = tx.send(result);
            }
            drop(tx);
            wake.request_repaint();
        })
        .is_err()
    {
        ctx.request_repaint();
    }
    rx
}

impl Updates {
    pub fn initialise(dir: &Path) -> Self {
        let elapsed = fs::metadata(dir.join(MARKER))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .unwrap_or(DAY);
        Self {
            next: Some(Instant::now() + DAY.saturating_sub(elapsed)),
            ..Self::default()
        }
    }

    pub fn start(&mut self, ctx: &egui::Context, dir: &Path, manual: bool) {
        if self.checking.is_some() || self.installing.is_some() || self.open {
            return;
        }
        self.manual = manual;
        self.ready = None;
        self.error = None;
        self.next = Some(Instant::now() + DAY);
        let marker = dir.join(MARKER);
        self.checking = Some(worker(ctx, move || {
            let _ = crate::store::atomic_write(&marker, b"");
            match fetch(None).and_then(|data| parse(&data, CURRENT)) {
                Some(Some(release)) => Check::Available(release),
                Some(None) => Check::Current,
                None => Check::Failed,
            }
        }));
    }

    pub fn begin_install(&mut self, ctx: &egui::Context, return_to_tray: bool) {
        if let Some(release) = self.ready.clone()
            && self.installing.is_none()
        {
            self.error = None;
            self.installing = Some(worker(ctx, move || install(&release, return_to_tray)));
        }
    }
}

fn badge(ui: &mut egui::Ui, surface: Color32, mint: Color32) {
    // Draw assets/app.svg in its 100-unit coordinate space so the linked
    // outlines stay sharp at fractional Windows scaling factors.
    let (r, _) = ui.allocate_exact_size(vec2(68., 60.), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(
        egui::Rect::from_min_size(r.min, vec2(56., 56.)),
        14.,
        Color32::from_rgb(8, 15, 24),
    );
    let point = |x, y| r.min + vec2(4., 4.) + vec2(x, y) * 0.48;
    let navy = Color32::from_rgb(16, 26, 49);
    let teal = egui::Stroke::new(3., Color32::from_rgb(83, 235, 206));
    let blue = egui::Stroke::new(3., Color32::from_rgb(129, 155, 255));
    for (x, y, stroke) in [(6., 12., teal), (33., 40., blue)] {
        let screen = egui::Rect::from_min_size(point(x, y), vec2(61., 48.) * 0.48);
        p.rect(screen, 4., navy, stroke, egui::StrokeKind::Middle);
    }
    p.line_segment([point(33., 60.), point(59., 60.)], teal);
    p.add(egui::epaint::QuadraticBezierShape::from_points_stroke(
        [point(59., 60.), point(67., 60.), point(67., 52.)],
        false,
        Color32::TRANSPARENT,
        teal,
    ));
    p.line_segment([point(67., 52.), point(67., 40.)], teal);

    let c = r.min + vec2(52., 48.);
    p.circle_filled(c, 12.5, surface);
    p.circle_filled(c, 10.5, mint);
    let stroke = egui::Stroke::new(2., navy);
    p.line_segment([c + vec2(0., 6.), c - vec2(0., 6.)], stroke);
    p.add(egui::Shape::line(
        vec![c + vec2(-5., -1.), c - vec2(0., 6.), c + vec2(5., -1.)],
        stroke,
    ));
}

#[derive(PartialEq, Debug)]
pub enum Action {
    Later,
    Install,
    Wait,
}

pub fn dialog(
    ctx: &egui::Context,
    release: &Release,
    installing: bool,
    warning: Option<&str>,
    error: Option<&str>,
) -> Action {
    let mut action = Action::Wait;
    let screen = ctx.content_rect();
    let dark = ctx.global_style().visuals.dark_mode;
    let palette = crate::theme::Palette::new(dark);
    let mint = Color32::from_rgb(88, 226, 199);
    let accent = if dark {
        mint
    } else {
        Color32::from_rgb(0, 104, 89)
    };
    let surface = if dark {
        Color32::from_rgb(16, 23, 31)
    } else {
        palette.surface
    };
    let inset = if dark {
        Color32::from_rgb(23, 32, 42)
    } else {
        palette.control
    };
    let compact = screen.height() < 420.;
    let pad = if compact { 12 } else { 22 };
    let width = (screen.width() - 36.).min(552.) - 2. * pad as f32;
    let message = if installing {
        "Downloading and verifying the update. DisVantage will restart when it’s ready."
    } else {
        error.or(warning).unwrap_or(
            "This build is unsigned. DisVantage will check its SHA-256 against GitHub and restart without applying a display profile."
        )
    };
    let response = egui::Modal::new(egui::Id::new("release_notes"))
        .frame(
            egui::Frame::new()
                .fill(surface)
                .corner_radius(8.)
                .inner_margin(pad)
                .stroke(egui::Stroke::new(1., palette.border)),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = if compact { 2. } else { 5. };
            ui.horizontal(|ui| {
                badge(ui, surface, mint);
                ui.vertical(|ui| {
                    ui.label(RichText::new("What’s new").size(26.).color(palette.text));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("v{CURRENT} installed")).size(14.));
                        ui.label(RichText::new("→").color(palette.muted).size(18.));
                        ui.label(
                            RichText::new(format!("{} available", release.tag))
                                .size(14.)
                                .color(accent),
                        );
                    });
                });
            });
            if !compact {
                ui.add_space(12.);
            }
            egui::ScrollArea::vertical()
                .id_salt(&release.tag)
                .max_height((screen.height() - if compact { 235. } else { 302. }).clamp(36., 260.))
                .show(ui, |ui| {
                    for line in release.notes.lines().filter(|line| !line.is_empty()) {
                        ui.add(egui::Label::new(RichText::new(line).size(15.)).wrap());
                        ui.add_space(if compact { 3. } else { 8. });
                    }
                });
            ui.separator();
            if !compact {
                ui.add_space(4.);
            }
            egui::Frame::new()
                .fill(inset)
                .corner_radius(10.)
                .inner_margin(if compact { 7 } else { 12 })
                .show(ui, |ui| {
                    ui.set_width(width - if compact { 14. } else { 24. });
                    ui.horizontal_top(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(17., 19.), egui::Sense::hover());
                        let c = rect.center();
                        ui.painter()
                            .circle_stroke(c, 7., egui::Stroke::new(1.3, palette.muted));
                        ui.painter()
                            .circle_filled(c - vec2(0., 3.), 1., palette.muted);
                        ui.painter().line_segment(
                            [c - vec2(0., 0.5), c + vec2(0., 3.5)],
                            egui::Stroke::new(1.6, palette.muted),
                        );
                        let colour = if error.is_some() {
                            palette.error
                        } else {
                            palette.text
                        };
                        ui.add(
                            egui::Label::new(RichText::new(message).color(colour).size(13.5))
                                .wrap(),
                        );
                    });
                });
            ui.add_space(if compact { 4. } else { 8. });
            ui.horizontal(|ui| {
                let url = format!(
                    "https://github.com/cantwalkwontrun/DisVantage/releases/tag/{}",
                    release.tag
                );
                ui.hyperlink_to(RichText::new("Release notes").color(accent), url);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if installing {
                        "Updating…"
                    } else {
                        "Install update"
                    };
                    let button =
                        egui::Button::new(RichText::new(label).color(Color32::from_rgb(8, 28, 32)))
                            .min_size(vec2(132., 36.))
                            .corner_radius(18.)
                            .fill(mint);
                    if ui
                        .add_enabled(!installing && warning.is_none(), button)
                        .clicked()
                    {
                        action = Action::Install;
                    }
                    let later = egui::Button::new("Later")
                        .min_size(vec2(70., 36.))
                        .corner_radius(18.)
                        .stroke(egui::Stroke::new(1., palette.muted));
                    if ui.add_enabled(!installing, later).clicked() {
                        action = Action::Later;
                    }
                });
            });
        });
    if !installing && response.should_close() {
        Action::Later
    } else {
        action
    }
}

#[cfg(test)]
pub fn test_release() -> Release {
    Release {
        tag: "v2.0.0".into(),
        notes: "Example".into(),
        size: 0,
        digest: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use installation::{RESTORED, VERIFY_ERROR, launch_ready, replace, verified, write_new};
    use std::{io, process::Command};

    fn fixture() -> serde_json::Value {
        serde_json::json!({"draft":false,"prerelease":false,"tag_name":"v1.10.0",
            "body":"# DisVantage\n## What's new\n- A **new** feature\n  with more detail.\n- Fixes\n## Upgrading\nSkip this",
            "assets":[{"name":"DisVantage.exe","state":"uploaded","size":3,
            "digest":"sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}]})
    }

    fn release() -> Release {
        parse(fixture().to_string().as_bytes(), "1.9.0")
            .unwrap()
            .unwrap()
    }

    #[test]
    fn only_new_stable_complete_assets_are_offered() {
        assert_eq!(
            release().notes,
            "• A new feature with more detail.\n• Fixes"
        );
        for current in ["1.10.0", "1.11.0", "2.0.0"] {
            assert!(
                parse(fixture().to_string().as_bytes(), current)
                    .unwrap()
                    .is_none()
            );
        }
        for (key, value) in [
            ("draft", serde_json::json!(true)),
            ("prerelease", serde_json::json!(true)),
            ("tag_name", serde_json::json!("v2.0.0/other")),
            ("tag_name", serde_json::json!("v2.0.0-beta")),
            ("assets", serde_json::json!([])),
        ] {
            let mut v = fixture();
            v[key] = value;
            assert!(parse(v.to_string().as_bytes(), "1.0.0").is_none());
        }
        for size in [0, MAX_ASSET_SIZE + 1] {
            let mut v = fixture();
            v["assets"][0]["size"] = serde_json::json!(size);
            assert!(parse(v.to_string().as_bytes(), "1.0.0").is_none());
        }
        for key in ["size", "digest", "name", "state"] {
            let mut v = fixture();
            v["assets"][0][key] = serde_json::json!("bad");
            assert!(parse(v.to_string().as_bytes(), "1.0.0").is_none());
        }
    }

    #[test]
    fn rejects_tampering_and_restores_previous_app_if_launch_fails() {
        let dir = std::env::temp_dir().join(format!("dv-update-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let exe = dir.join("fixture.bin");
        fs::write(&exe, b"previous").unwrap();
        let r = release();
        let stage = dir.join("fixture.pending");
        assert!(!verified(b"abd", &r));
        assert!(!verified(b"ab", &r));
        write_new(&stage, b"abd").unwrap();
        assert_eq!(
            replace(&exe, &stage, b"previous", b"abc", |_| panic!()),
            Err(VERIFY_ERROR)
        );
        assert_eq!(fs::read(&exe).unwrap(), b"previous");
        fs::remove_file(&stage).unwrap();
        write_new(&stage, b"abc").unwrap();
        let rollback = stage.with_extension("rollback");
        write_new(&rollback, b"unrelated").unwrap();
        assert!(replace(&exe, &stage, b"previous", b"abc", |_| panic!()).is_err());
        assert_eq!(fs::read(&rollback).unwrap(), b"unrelated");
        assert_eq!(fs::read(&exe).unwrap(), b"previous");
        fs::remove_file(&rollback).unwrap();
        assert_eq!(
            replace(&exe, &stage, b"previous", b"abc", |_| Err(
                io::Error::other("test")
            )),
            Err(RESTORED)
        );
        assert_eq!(fs::read(&exe).unwrap(), b"previous");
        write_new(&stage, b"abc").unwrap();
        replace(&exe, &stage, b"previous", b"abc", |p| {
            assert_eq!(fs::read(p)?, b"abc");
            Ok(())
        })
        .unwrap();
        fs::remove_file(exe).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn release_controls_fit_short_and_normal_windows() {
        for dark in [true, false] {
            for size in [vec2(480., 300.), vec2(640., 760.)] {
                let ctx = egui::Context::default();
                crate::Application::configure_egui(&ctx);
                crate::Application::set_theme(&ctx, dark);
                let mut r = release();
                r.notes = "Long release notes for testing. ".repeat(75);
                for pass in 0..4 {
                    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
                    let output = ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(screen),
                            time: Some(pass as f64),
                            ..Default::default()
                        },
                        |_| {
                            assert_eq!(dialog(&ctx, &r, false, None, None), Action::Wait);
                        },
                    );
                    if pass == 3 {
                        for label in ["Later", "Install update", "What’s new", "Release notes"] {
                            let text = output
                                .shapes
                                .iter()
                                .find_map(|s| match &s.shape {
                                    egui::Shape::Text(t) if t.galley.text().trim() == label => {
                                        Some(t)
                                    }
                                    _ => None,
                                })
                                .unwrap();
                            let rect = egui::Rect::from_min_size(text.pos, text.galley.size());
                            assert!(
                                screen.contains_rect(rect),
                                "{label}: {rect:?} in {screen:?}"
                            );
                        }
                    }
                    output.drop_without_applying_deltas();
                }
            }
        }
    }

    #[test]
    #[ignore = "Exercises the backup helper and startup signal using disposable Windows executables."]
    fn running_copy_can_restart() {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        let run = |path: &Path, stage: &str| {
            let mut cmd = Command::new(path);
            cmd.args([
                "--exact",
                "updates::tests::running_copy_can_restart",
                "--ignored",
            ])
            .env("DV_TEST_RESTART_STAGE", stage)
            .creation_flags(CREATE_NO_WINDOW);
            cmd
        };
        let source = std::env::current_exe().unwrap();
        match std::env::var("DV_TEST_RESTART_STAGE").as_deref() {
            Ok("new") => {
                signal_ready(&std::env::var("DV_FIXTURE_READY").unwrap());
                std::thread::sleep(Duration::from_millis(250));
                return;
            }
            Ok("failed") => return,
            Ok("helper") => {
                assert_eq!(source.file_name().unwrap(), "fixture.exe.12.bak");
                let exe = source.with_file_name("fixture.exe");
                let stage = source.with_extension("pending");
                let bytes = fs::read(&source).unwrap();
                let old = b"previous";
                write_new(&exe, old).unwrap();
                write_new(&stage, &bytes).unwrap();
                assert_eq!(
                    replace(&exe, &stage, old, &bytes, |p| launch_ready(run(
                        p, "failed"
                    ))),
                    Err(RESTORED)
                );
                assert_eq!(fs::read(&exe).unwrap(), old);
                write_new(&stage, &bytes).unwrap();
                replace(&exe, &stage, old, &bytes, |p| launch_ready(run(p, "new"))).unwrap();
                return;
            }
            _ => {}
        }
        let dir = std::env::temp_dir().join(format!("dv-restart-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let backup = dir.join("fixture.exe.12.bak");
        fs::copy(&source, &backup).unwrap();
        let result = run(&backup, "helper").output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stdout)
        );
        fs::remove_file(dir.join("fixture.exe")).unwrap();
        fs::remove_file(backup).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    #[ignore = "Downloads the public release to memory only. Never writes or launches it."]
    fn public_asset_matches_github_digest() {
        let r = parse(&fetch(None).expect("metadata"), "0.0.0")
            .unwrap()
            .unwrap();
        let bytes = fetch(Some(&r)).expect("asset");
        assert!(verified(&bytes, &r));
    }
}

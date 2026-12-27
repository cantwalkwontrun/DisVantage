//! Stable DisVantage releases. Treat release notes as plain text.
use eframe::egui::{self, Color32, RichText, vec2};
use std::{
    ffi::c_void,
    ptr,
    time::{Duration, Instant},
};
use windows_sys::{Win32::Networking::WinHttp::*, core::w};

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
    if !(1..=64 * 1024 * 1024).contains(&size)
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

struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Option<Self> {
        if raw.is_null() { None } else { Some(Self(raw)) }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn fetch(asset: Option<&Release>) -> Option<Vec<u8>> {
    let (host, path, limit, seconds) = if let Some(r) = asset {
        (
            w!("github.com"),
            format!(
                "/cantwalkwontrun/DisVantage/releases/download/{}/DisVantage.exe",
                r.tag
            ),
            r.size,
            120,
        )
    } else {
        (
            w!("api.github.com"),
            "/repos/cantwalkwontrun/DisVantage/releases/latest".into(),
            512 * 1024,
            20,
        )
    };
    let path: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    let start = Instant::now();
    // Synchronous WinHTTP handles stay on this worker and close in reverse order.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("DisVantage"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 5000) == 0 {
            return None;
        }
        let connection = Handle::new(WinHttpConnect(session.0, host, 443, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            path.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let disabled = WINHTTP_DISABLE_AUTHENTICATION
            | WINHTTP_DISABLE_COOKIES
            | if asset.is_none() {
                WINHTTP_DISABLE_REDIRECTS
            } else {
                0
            };
        if WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&raw const disabled).cast(),
            4,
        ) == 0
            || WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(request.0, ptr::null_mut()) == 0
        {
            return None;
        }
        let mut status = 0u32;
        let mut len = 4;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            (&raw mut status).cast(),
            &mut len,
            ptr::null_mut(),
        ) == 0
            || status != 200
        {
            return None;
        }
        let mut bytes = Vec::new();
        let mut buffer = [0u8; 8192];
        while start.elapsed() < Duration::from_secs(seconds) {
            let mut read = 0;
            if WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut read,
            ) == 0
            {
                return None;
            }
            if read == 0 {
                return Some(bytes);
            }
            if bytes.len() + read as usize > limit {
                return None;
            }
            bytes.extend_from_slice(&buffer[..read as usize]);
        }
        None
    }
}
use std::{
    fs,
    io::{self, Write},
    path::Path,
    process::Command,
    sync::mpsc,
};
use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};

fn sha256(data: &[u8]) -> Option<String> {
    let mut hash = [0u8; 32];
    let count = u32::try_from(data.len()).ok()?;
    // Windows 10+ supplies the SHA-256 pseudo-handle. No external hash utility.
    if unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            ptr::null(),
            0,
            data.as_ptr(),
            count,
            hash.as_mut_ptr(),
            32,
        )
    } != 0
    {
        return None;
    }
    Some(hash.iter().map(|b| format!("{b:02x}")).collect())
}

fn verified(data: &[u8], release: &Release) -> bool {
    data.len() == release.size && sha256(data).as_ref() == Some(&release.digest)
}

type InstallResult = Result<(), &'static str>;
const WRITE_ERROR: &str = "Could not prepare the update. Check folder permissions and free space.";
const VERIFY_ERROR: &str = "The download failed verification. The existing app has been kept.";
const RESTORED: &str = "Update failed. The previous executable was restored.";
const RECOVER: &str =
    "Could not restore automatically. Keep the verified .bak file in the app folder.";
const READY_ARG: &str = "--update-ready=";

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::*};

fn event_name(id: &str) -> Vec<u16> {
    format!("Local\\DisVantageReady-{id}")
        .encode_utf16()
        .chain(Some(0))
        .collect()
}

// Signal only after the helper has verified its inputs or the replacement
// owns the instance lock and has completed its first UI pass.
pub fn signal_ready(id: &str) {
    unsafe {
        let raw = OpenEventW(EVENT_MODIFY_STATE, 0, event_name(id).as_ptr());
        if !raw.is_null() {
            let event = OwnedHandle::from_raw_handle(raw);
            SetEvent(event.as_raw_handle());
        }
    }
}

fn launch_ready(mut cmd: Command) -> io::Result<()> {
    let id = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let event = unsafe {
        let raw = CreateEventW(ptr::null(), 1, 0, event_name(&id).as_ptr());
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        OwnedHandle::from_raw_handle(raw)
    };
    #[cfg(test)]
    cmd.env("DV_FIXTURE_READY", &id);
    #[cfg(not(test))]
    cmd.arg(format!("{READY_ARG}{id}"));
    let mut child = cmd.spawn()?;
    let handles = [child.as_raw_handle(), event.as_raw_handle()];
    let status = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, 30000) };
    if status == WAIT_OBJECT_0 + 1 {
        #[cfg(test)]
        assert_eq!(
            unsafe { WaitForSingleObject(child.as_raw_handle(), 5000) },
            WAIT_OBJECT_0
        );
        return Ok(());
    }
    if status != WAIT_OBJECT_0 {
        // Only the uninitialised process started by this call may be stopped.
        child.kill()?;
        unsafe {
            WaitForSingleObject(child.as_raw_handle(), 5000);
        }
    }
    Err(io::Error::other("Update process did not confirm startup"))
}

pub fn ready_id(args: &[String]) -> Option<String> {
    args.iter()
        .find_map(|arg| arg.strip_prefix(READY_ARG))
        .map(str::to_owned)
}

fn write_new(path: &Path, data: &[u8]) -> InstallResult {
    let mut file = fs::File::create_new(path).map_err(|_| WRITE_ERROR)?;
    let written = file.write_all(data).and_then(|_| file.sync_all());
    drop(file);
    if written.is_err() || !fs::read(path).is_ok_and(|bytes| bytes == data) {
        let _ = fs::remove_file(path);
        return Err(WRITE_ERROR);
    }
    Ok(())
}

fn with_verified_file<T>(
    path: &Path,
    expected: &[u8],
    run: impl FnOnce() -> io::Result<T>,
) -> io::Result<T> {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
    let mut file = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)?;
    let mut data = Vec::new();
    (&mut file)
        .take(expected.len() as u64 + 1)
        .read_to_end(&mut data)?;
    if data != expected {
        return Err(io::Error::other(VERIFY_ERROR));
    }
    run()
}

// Both renames replace an existing directory entry on the same volume.
// The backup remains intact even if restoration fails.
fn replace(
    exe: &Path,
    staged: &Path,
    old: &[u8],
    new: &[u8],
    launch: impl FnOnce(&Path) -> io::Result<()>,
) -> InstallResult {
    if !fs::read(exe).is_ok_and(|d| d == old) || !fs::read(staged).is_ok_and(|d| d == new) {
        return Err(VERIFY_ERROR);
    }
    fs::rename(staged, exe).map_err(|_| WRITE_ERROR)?;
    if with_verified_file(exe, new, || launch(exe)).is_ok() {
        return Ok(());
    }
    crate::store::atomic_write(exe, old).map_err(|_| RECOVER)?;
    if !fs::read(exe).is_ok_and(|data| data == old) {
        return Err(RECOVER);
    }
    Err(RESTORED)
}

fn restart(exe: &Path, tray: bool) -> Command {
    let mut cmd = Command::new(exe);
    cmd.arg("--after-update");
    if tray {
        cmd.arg("--return-to-tray");
    }
    cmd
}

fn install(release: &Release, tray: bool) -> InstallResult {
    let exe = std::env::current_exe().map_err(|_| WRITE_ERROR)?;
    let bytes =
        fetch(Some(release)).ok_or("Download failed. Check your connection and try again.")?;
    if !verified(&bytes, release) {
        return Err(VERIFY_ERROR);
    }
    let old = fs::read(&exe).map_err(|_| WRITE_ERROR)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| WRITE_ERROR)?
        .as_millis();
    let mut name = exe.as_os_str().to_owned();
    name.push(format!(".{stamp}.bak"));
    let backup = std::path::PathBuf::from(name);
    let staged = backup.with_extension("pending");
    write_new(&backup, &old)?;
    let result = (|| {
        write_new(&staged, &bytes)?;
        let mut cmd = Command::new(&backup);
        cmd.arg("--finish-update")
            .arg(std::process::id().to_string())
            .arg(&release.digest);
        if tray {
            cmd.arg("--return-to-tray");
        }
        let result = with_verified_file(&backup, &old, || launch_ready(cmd));
        if result.is_err() {
            let _ = fs::remove_file(&staged);
        }
        result.map_err(|_| "Could not start the update helper. The existing app has been kept.")
    })();
    if result.is_err() {
        let _ = fs::remove_file(backup);
    }
    result
}

pub fn finish(args: &[String]) -> InstallResult {
    let backup = std::env::current_exe().map_err(|_| WRITE_ERROR)?;
    let staged = backup.with_extension("pending");
    let base = backup.with_extension("");
    let exe = base.with_extension("");
    if backup.extension() != Some("bak".as_ref())
        || base
            .extension()
            .and_then(|s| s.to_str()?.parse::<u128>().ok())
            .is_none()
        || !exe
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return Err(VERIFY_ERROR);
    }
    let id = ready_id(args).ok_or(VERIFY_ERROR)?;
    let pid = args
        .get(2)
        .and_then(|x| x.parse().ok())
        .ok_or(VERIFY_ERROR)?;
    let parent = unsafe {
        let raw = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if raw.is_null() {
            return Err(WRITE_ERROR);
        }
        OwnedHandle::from_raw_handle(raw)
    };
    let old = fs::read(&backup).map_err(|_| WRITE_ERROR)?;
    let new = fs::read(&staged).map_err(|_| WRITE_ERROR)?;
    if sha256(&new).as_ref() != args.get(3) || !fs::read(&exe).is_ok_and(|d| d == old) {
        return Err(VERIFY_ERROR);
    }
    signal_ready(&id);
    if unsafe { WaitForSingleObject(parent.as_raw_handle(), 30000) } != WAIT_OBJECT_0 {
        let _ = fs::remove_file(staged);
        return Err("The previous instance did not exit. The update was cancelled.");
    }
    let tray = args.iter().any(|a| a == "--return-to-tray");
    let result = replace(&exe, &staged, &old, &new, |path| {
        launch_ready(restart(path, tray))
    });
    if result.is_err() {
        let _ = fs::remove_file(staged);
        if fs::read(&exe).is_ok_and(|d| d == old) {
            let _ = with_verified_file(&exe, &old, || restart(&exe, tray).spawn());
        }
    }
    result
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

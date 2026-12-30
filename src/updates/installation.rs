//! Verify and stage an update, hand off to the backup, and restart or roll back.
use super::{MAX_ASSET_SIZE, Release, transport::fetch};
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
    process::Command,
    ptr,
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

pub(super) fn verified(data: &[u8], release: &Release) -> bool {
    data.len() == release.size && sha256(data).as_ref() == Some(&release.digest)
}

pub(super) type InstallResult = Result<(), &'static str>;
const WRITE_ERROR: &str = "Could not prepare the update. Check folder permissions and free space.";
pub(super) const VERIFY_ERROR: &str =
    "The download failed verification. The existing app has been kept.";
pub(super) const RESTORED: &str = "Update failed. The previous executable was restored.";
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
    let _ = notify_parent(id);
}

fn notify_parent(id: &str) -> bool {
    unsafe {
        let raw = OpenEventW(EVENT_MODIFY_STATE, 0, event_name(id).as_ptr());
        if raw.is_null() {
            return false;
        }
        let event = OwnedHandle::from_raw_handle(raw);
        SetEvent(event.as_raw_handle()) != 0
    }
}

pub(super) fn launch_ready(mut cmd: Command) -> io::Result<()> {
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

// Bound the read itself even if the file grows after it was opened.
fn read_bounded(reader: impl Read, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::Error::new(io::ErrorKind::InvalidData, VERIFY_ERROR));
    }
    Ok(bytes)
}

fn read_image(path: &Path) -> Result<Vec<u8>, &'static str> {
    let file = fs::File::open(path).map_err(|_| WRITE_ERROR)?;
    let bytes = read_bounded(file, MAX_ASSET_SIZE).map_err(|_| VERIFY_ERROR)?;
    if bytes.is_empty() {
        return Err(VERIFY_ERROR);
    }
    Ok(bytes)
}

fn matches_file(path: &Path, expected: &[u8]) -> bool {
    with_verified_file(path, expected, || Ok(())).is_ok()
}

pub(super) fn write_new(path: &Path, data: &[u8]) -> InstallResult {
    let mut file = fs::File::create_new(path).map_err(|_| WRITE_ERROR)?;
    let written = file.write_all(data).and_then(|_| file.sync_all());
    drop(file);
    if written.is_err() || !matches_file(path, data) {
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
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
    let file = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)?;
    let data = read_bounded(&file, expected.len())?;
    if data != expected {
        return Err(io::Error::other(VERIFY_ERROR));
    }
    run()
}

// Both renames replace an existing directory entry on the same volume.
// The backup remains intact even if restoration fails.
pub(super) fn replace(
    exe: &Path,
    staged: &Path,
    old: &[u8],
    new: &[u8],
    launch: impl FnOnce(&Path) -> io::Result<()>,
) -> InstallResult {
    // Reserve the old image before committing. Recovery must still work if
    // the volume fills up during startup. Never reuse an existing rollback file.
    let rollback = staged.with_extension("rollback");
    write_new(&rollback, old)?;
    if !matches_file(exe, old) || !matches_file(staged, new) {
        let _ = fs::remove_file(&rollback);
        return Err(VERIFY_ERROR);
    }
    if fs::rename(staged, exe).is_err() {
        let _ = fs::remove_file(&rollback);
        return Err(WRITE_ERROR);
    }
    if with_verified_file(exe, new, || launch(exe)).is_ok() {
        let _ = fs::remove_file(&rollback);
        return Ok(());
    }
    if !matches_file(&rollback, old) {
        return Err(RECOVER);
    }
    fs::rename(&rollback, exe).map_err(|_| RECOVER)?;
    if !matches_file(exe, old) {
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

pub(super) fn install(release: &Release, tray: bool) -> InstallResult {
    let exe = std::env::current_exe().map_err(|_| WRITE_ERROR)?;
    let bytes =
        fetch(Some(release)).ok_or("Download failed. Check your connection and try again.")?;
    if !verified(&bytes, release) {
        return Err(VERIFY_ERROR);
    }
    let old = read_image(&exe)?;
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
    let old = read_image(&backup)?;
    let new = read_image(&staged)?;
    let digest = args.get(3).ok_or(VERIFY_ERROR)?;
    if sha256(&new).as_ref() != Some(digest) || !matches_file(&exe, &old) {
        return Err(VERIFY_ERROR);
    }
    if !notify_parent(&id) {
        return Err("Could not confirm update readiness. The existing app has been kept.");
    }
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
        if !matches_file(&exe, &old) {
            return Err(RECOVER);
        }
        if with_verified_file(&exe, &old, || launch_ready(restart(&exe, tray))).is_err() {
            return Err(
                "The previous executable is in place but could not restart. Open it manually.",
            );
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_reads_accept_exact_length_and_stop_at_one_extra_byte() {
        assert_eq!(read_bounded(&b"abc"[..], 3).unwrap(), b"abc");
        let mut input = &b"abcdef"[..];
        let err = read_bounded(&mut input, 3).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert_eq!(input, b"ef");
    }
}

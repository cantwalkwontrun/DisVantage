use crate::model::*;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Write},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("WorkMonitorSwitcher")
}
fn read(path: &Path) -> AppResult<String> {
    if fs::metadata(path).map_err(|e| e.to_string())?.len() > MAX_FILE_BYTES {
        return Err("Settings/profile file exceeds 2 MiB.".into());
    }
    read_utf8(path).map_err(|e| e.to_string())
}

fn read_utf8(path: &Path) -> std::io::Result<String> {
    fs::read_to_string(path).map(|s| s.trim_start_matches('\u{feff}').to_owned())
}

fn check_primary_size(path: &Path) -> AppResult<()> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.len() > MAX_FILE_BYTES => Err("The primary settings file exceeds 2 MiB; the settings and backup were preserved. Restore a known compatible settings file before saving.".into()),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

fn supported_version(contents: &str) -> AppResult<()> {
    // Check the version before deserialising the current schema: a future
    // version may have different required fields and is not a corrupt file.
    if let Ok(value) = serde_json::from_str::<Value>(contents)
        && value
            .get("version")
            .is_some_and(|version| !matches!(version.as_u64(), Some(1 | 2)))
    {
        return Err("Unsupported settings version; the settings and backup were preserved. Use a compatible application version.".into());
    }
    Ok(())
}

fn parse_settings(contents: &str) -> AppResult<Settings> {
    let mut settings: Settings = serde_json::from_str(contents).map_err(|e| e.to_string())?;
    if settings.version == 1 {
        for profile in &mut settings.profiles {
            profile.primary = None;
        }
        settings.version = 2;
    }
    for profile in &mut settings.profiles {
        profile.primary = profile.primary.as_deref().map(key);
    }
    let canonical_if_physical = |path: String| if strong_path(&path) { key(&path) } else { path };
    let mut aliases = BTreeMap::new();
    for (path, alias) in settings.aliases {
        if alias.trim().is_empty() {
            continue;
        }
        if let Some(previous) = aliases.insert(canonical_if_physical(path), alias.clone())
            && previous != alias
        {
            return Err("Settings contain conflicting aliases for the same monitor.".into());
        }
    }
    settings.aliases = aliases;
    let mut ordered = BTreeSet::new();
    settings.order = settings
        .order
        .into_iter()
        .map(canonical_if_physical)
        .filter(|path| ordered.insert(path.clone()))
        .collect();
    settings.fallback = settings.fallback.map(canonical_if_physical);
    settings.validate()?;
    Ok(settings)
}

pub fn load(dir: &Path) -> AppResult<(Settings, String)> {
    let path = dir.join("settings.json");
    check_primary_size(&path)?;
    if !path.try_exists().map_err(|e| e.to_string())?
        && !dir
            .join("settings.json.bak")
            .try_exists()
            .map_err(|e| e.to_string())?
    {
        let legacy = dir.parent().unwrap_or(dir).join("WorkMonitorSwitcher");
        let (s, w) = import_legacy(&legacy)?;
        save(dir, &s)?;
        return Ok((s, w));
    }
    let primary = read(&path);
    if let Ok(contents) = &primary {
        supported_version(contents)?;
    }
    match primary.and_then(|contents| parse_settings(&contents)) {
        Ok(s) => Ok((s, String::new())),
        Err(e) => match read(&dir.join("settings.json.bak"))
            .and_then(|contents| parse_settings(&contents))
        {
            Ok(s) => Ok((s, format!("Recovered settings from backup: {e}"))),
            Err(backup) => Err(format!(
                "Unable to read settings: {e}. Backup: {backup}. Original files were preserved."
            )),
        },
    }
}

pub fn save(dir: &Path, settings: &Settings) -> AppResult<()> {
    settings.validate()?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join("settings.json");
    check_primary_size(&path)?;
    let previous = if path.exists() {
        match fs::read_to_string(&path) {
            Ok(contents) => {
                supported_version(contents.trim_start_matches('\u{feff}'))?;
                Some(contents)
            }
            // Invalid UTF-8 is corruption, not a valid future JSON schema.
            // Keep the good backup while replacing the malformed primary.
            Err(error) if error.kind() == std::io::ErrorKind::InvalidData => None,
            Err(error) => return Err(error.to_string()),
        }
    } else {
        None
    };
    let bytes = serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err("Settings exceed 2 MiB; the previous settings were preserved.".into());
    }
    // Never replace the last good backup with corrupt settings.
    if let Some(contents) =
        previous.filter(|contents| parse_settings(contents.trim_start_matches('\u{feff}')).is_ok())
    {
        atomic_write(&dir.join("settings.json.bak"), contents.as_bytes())
            .map_err(|e| format!("Unable to preserve the settings backup: {e}"))?;
    }
    atomic_write(&path, &bytes).map_err(|e| format!("Unable to atomically save settings: {e}"))
}

pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{}.{}.pending", std::process::id(), sequence));
    let stage = PathBuf::from(name);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&stage)?;
    let written = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let result = written.and_then(|()| {
        let source = wide(&stage);
        let target = wide(path);
        // SAFETY: Both buffers are NUL-terminated and outlive the synchronous call.
        if unsafe {
            MoveFileExW(
                source.as_ptr(),
                target.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    });
    if result.is_err() {
        let _ = fs::remove_file(&stage);
    }
    result
}

pub fn parse_profile(contents: &str) -> AppResult<BTreeSet<String>> {
    let mut targets = BTreeSet::new();
    let mut version = false;
    for line in contents.lines().map(str::trim) {
        if line == "NativeProfileVersion=1" {
            version = true;
        }
        if let Some(p) = line.strip_prefix("MonitorDevicePath=")
            && (!strong_path(p) || !targets.insert(key(p)))
        {
            return Err("Profile has a missing or duplicate native target identity.".into());
        }
    }
    if !version || targets.is_empty() {
        return Err(
            "Only native version-1 profiles with physical monitor identities can be imported."
                .into(),
        );
    }
    Ok(targets)
}

fn legacy_json<T: serde::de::DeserializeOwned>(dir: &Path, name: &str) -> AppResult<Option<T>> {
    let path = dir.join(name);
    if !path
        .try_exists()
        .map_err(|e| format!("Cannot check {name}: {e}"))?
    {
        return Ok(None);
    }
    read(&path)
        .and_then(|text| serde_json::from_str(&text).map_err(|e| e.to_string()))
        .map(Some)
        .map_err(|e| format!("Cannot import {name}: {e}. Fix the file and restart to retry."))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LegacyAlias {
    last_native_target_path: Option<String>,
    name: Option<String>,
    preferred_order: Option<i64>,
    is_fallback_primary: Option<bool>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LegacyUi {
    selected_layout_profile: Option<String>,
    dark_mode: Option<bool>,
    always_on_top: Option<bool>,
    minimize_to_tray: Option<bool>,
    confirm_before_disable: Option<bool>,
}

pub fn import_legacy(legacy: &Path) -> AppResult<(Settings, String)> {
    let mut settings = Settings::default();
    if !legacy.try_exists().map_err(|e| e.to_string())? {
        return Ok((
            settings,
            "Create a profile by saving your current enabled monitors.".into(),
        ));
    }
    let profile_names = match legacy_json::<Vec<String>>(legacy, "layouts/profiles.json")? {
        Some(names) => names,
        None if legacy
            .join("monitor-layout.cfg")
            .try_exists()
            .map_err(|e| e.to_string())? =>
        {
            vec!["Default".into()]
        }
        None => Vec::new(),
    };
    for name in profile_names {
        if name.is_empty() || name.contains(['/', '\\', ':']) || name == "." || name == ".." {
            return Err("Invalid legacy profile name in layouts/profiles.json.".into());
        }
        let path = if name.eq_ignore_ascii_case("Default") {
            legacy.join("monitor-layout.cfg")
        } else {
            legacy.join("layouts").join(format!("{name}.cfg"))
        };
        let import = (|| -> AppResult<Profile> {
            let targets = parse_profile(&read(&path)?)?;
            let mut identity = path.as_os_str().to_owned();
            identity.push(".identity.json");
            let sidecar: Value =
                serde_json::from_str(&read(Path::new(&identity))?).map_err(|e| e.to_string())?;
            let identities = sidecar["Monitors"]
                .as_array()
                .ok_or("Missing identity sidecar monitors.")?;
            let side_targets: BTreeSet<_> = identities
                .iter()
                .filter_map(|i| i["NativeTargetPath"].as_str())
                .map(key)
                .collect();
            if side_targets != targets || identities.len() != targets.len() {
                return Err("The profile and its identity sidecar disagree.".into());
            }
            Ok(Profile {
                name: name.clone(),
                targets,
                primary: None,
            })
        })();
        match import {
            Ok(p) => settings.profiles.push(p),
            Err(e) => {
                return Err(format!(
                    "Could not import {name}: {e}. Fix the profile and restart to retry."
                ));
            }
        }
    }
    if let Some(aliases) =
        legacy_json::<BTreeMap<String, LegacyAlias>>(legacy, "monitor-aliases.json")?
    {
        let mut order = Vec::new();
        for alias in aliases.values() {
            let Some(path) = alias
                .last_native_target_path
                .as_deref()
                .filter(|p| strong_path(p))
            else {
                continue;
            };
            let path = key(path);
            if let Some(name) = alias.name.as_ref().filter(|name| !name.trim().is_empty())
                && let Some(previous) = settings.aliases.insert(path.clone(), name.clone())
                && previous != *name
            {
                return Err(
                    "Conflicting names for the same monitor in monitor-aliases.json.".into(),
                );
            }
            order.push((alias.preferred_order.unwrap_or(i64::MAX), path.clone()));
            if alias.is_fallback_primary == Some(true) {
                settings.fallback = Some(path);
            }
        }
        order.sort();
        let mut seen = BTreeSet::new();
        settings.order = order
            .into_iter()
            .map(|(_, p)| p)
            .filter(|p| seen.insert(p.clone()))
            .collect();
    }
    if let Some(ui) = legacy_json::<LegacyUi>(legacy, "ui-settings.json")? {
        if let Some(selected) = ui.selected_layout_profile {
            settings.selected = selected;
        }
        settings.preferences.dark = ui.dark_mode.unwrap_or(true);
        settings.preferences.always_on_top = ui.always_on_top.unwrap_or(false);
        settings.preferences.minimise_to_tray = ui.minimize_to_tray.unwrap_or(true);
        settings.preferences.confirm_disabling = ui.confirm_before_disable.unwrap_or(true);
    }
    if !settings
        .profiles
        .iter()
        .any(|p| p.name == settings.selected)
    {
        settings.selected = settings
            .profiles
            .first()
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "Default".into());
    }
    settings.validate()?;
    let imported = format!(
        "Imported {} profiles and {} aliases. Automatic profile application is disabled.",
        settings.profiles.len(),
        settings.aliases.len()
    );
    Ok((settings, imported))
}

pub fn read_diagnostics(dir: &Path) -> AppResult<String> {
    match fs::read_to_string(dir.join("diagnostics.log")) {
        Ok(log) => Ok(log),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(format!("Unable to read diagnostics: {error}")),
    }
}

pub fn log(dir: &Path, message: &str) {
    let _ = fs::create_dir_all(dir);
    let path = dir.join("diagnostics.log");
    let previous = fs::read_to_string(&path).unwrap_or_default();
    let lines: Vec<_> = previous.lines().rev().take(199).collect();
    let mut text = lines.into_iter().rev().collect::<Vec<_>>().join("\n");
    text.push_str(&format!(
        "\n[{}] {message}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    ));
    let _ = fs::write(path, text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_import_retries_after_bad_files_and_preserves_windows_paths() {
        use std::{ffi::OsString, os::windows::ffi::OsStringExt};
        let mut name: Vec<u16> = format!(
            "legacy-test-{}-{}",
            std::process::id(),
            TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        )
        .encode_utf16()
        .collect();
        name.push(0xd800);
        let directory = crate::test_dir::TestDir::new();
        let root = directory.path().join(OsString::from_wide(&name));
        fs::create_dir(&root).unwrap();
        let dir = root.join("WorkMonitorSwitcher");
        fs::create_dir_all(dir.join("layouts")).unwrap();
        let primary = dir.join("settings.json");
        let index = dir.join("layouts/profiles.json");
        fs::write(&index, "{").unwrap();
        assert!(load(&dir).unwrap_err().contains("profiles.json"));
        assert!(!primary.exists());

        let path = r"\\?\DISPLAY#MODEL#A#{GUID}";
        fs::write(&index, r#"["Default"]"#).unwrap();
        fs::write(
            dir.join("monitor-layout.cfg"),
            format!("NativeProfileVersion=1\nMonitorDevicePath={path}"),
        )
        .unwrap();
        assert!(load(&dir).is_err());
        assert!(!primary.exists());
        fs::write(
            dir.join("monitor-layout.cfg.identity.json"),
            serde_json::json!({"Monitors":[{"NativeTargetPath":path}]}).to_string(),
        )
        .unwrap();
        let ui = dir.join("ui-settings.json");
        fs::write(&ui, r#"{"DarkMode":"invalid"}"#).unwrap();
        assert!(load(&dir).unwrap_err().contains("ui-settings.json"));
        assert!(!primary.exists());
        fs::write(&ui, r#"{"DarkMode":false}"#).unwrap();
        let aliases = dir.join("monitor-aliases.json");
        let names = |other: &str| {
            serde_json::json!({
                "first":{"LastNativeTargetPath":path,"Name":"Desk"},
                "second":{"LastNativeTargetPath":path.to_ascii_lowercase(),"Name":other}
            })
            .to_string()
        };
        fs::write(&aliases, names("Different")).unwrap();
        assert!(load(&dir).unwrap_err().contains("Conflicting"));
        assert!(!primary.exists());
        fs::write(&aliases, names(" ")).unwrap();
        let (settings, _) = load(&dir).unwrap();
        assert_eq!(settings.order, [path]);
        assert_eq!(settings.aliases[path], "Desk");
        assert!(!settings.preferences.dark);
        assert!(settings.profile().unwrap().targets.contains(path));
        assert!(primary.exists());
        assert!(load(&dir).unwrap().1.is_empty());
    }

    #[test]
    fn loaded_monitor_identities_are_canonical_and_duplicate_targets_are_rejected() {
        let native = r"\\?\DISPLAY#MODEL#A#{GUID}";
        let lower = format!(" \"{}\" ", native.to_ascii_lowercase());
        let settings_json = |targets| {
            serde_json::json!({
                "version": 2, "selected": "Example",
                "profiles": [{"name": "Example", "targets": targets, "primary": lower}],
                "aliases": { (lower.clone()): "Example display" },
                "order": [lower, native],
                "fallback": lower,
            })
        };
        let settings = parse_settings(&settings_json(vec![&lower]).to_string()).unwrap();
        let profile = settings.profile().unwrap();
        assert_eq!(profile.targets, BTreeSet::from([native.to_owned()]));
        assert_eq!(profile.primary.as_deref(), Some(native));
        assert_eq!(settings.aliases[native], "Example display");
        assert_eq!(settings.order, [native]);
        assert_eq!(settings.fallback.as_deref(), Some(native));
        let canonical = native.to_owned();
        for repeated in [vec![&lower, &canonical], vec![&canonical, &canonical]] {
            assert!(
                parse_settings(&settings_json(repeated).to_string())
                    .unwrap_err()
                    .contains("duplicate")
            );
        }
    }

    #[test]
    fn a_locked_backup_leaves_both_existing_files_untouched() {
        use std::os::windows::fs::OpenOptionsExt;
        let directory = crate::test_dir::TestDir::new();
        let dir = directory.path().to_owned();
        let original = Settings::default();
        save(&dir, &original).unwrap();
        save(&dir, &original).unwrap();
        let path = dir.join("settings.json");
        let backup = dir.join("settings.json.bak");
        let primary_bytes = fs::read(&path).unwrap();
        let backup_bytes = fs::read(&backup).unwrap();
        let pin = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&backup)
            .unwrap();
        let updated = Settings {
            selected: "Next".into(),
            ..original
        };
        assert!(
            save(&dir, &updated)
                .unwrap_err()
                .contains("settings backup")
        );
        assert_eq!(fs::read(&path).unwrap(), primary_bytes);
        assert_eq!(fs::read(&backup).unwrap(), backup_bytes);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        drop(pin);
        save(&dir, &updated).unwrap();
        assert_eq!(fs::read(&backup).unwrap(), primary_bytes);
        fs::remove_file(&backup).unwrap();
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn v1_settings_migrate_without_inventing_a_primary() {
        let old = r#"{"version":1,"selected":"Work","profiles":[{"name":"Work","targets":["\\\\?\\DISPLAY#MODEL#A#{GUID}"]}]}"#;
        let settings = parse_settings(old).unwrap();
        assert_eq!(settings.version, 2);
        assert_eq!(settings.profiles.len(), 1);
        assert_eq!(settings.profiles[0].primary, None);
        let saved = serde_json::to_value(settings).unwrap();
        assert_eq!(saved["version"], 2);
        assert_eq!(saved["profiles"][0]["primary"], Value::Null);
    }
    #[test]
    fn recovered_non_utf8_settings_can_be_saved_without_losing_the_good_backup() {
        let directory = crate::test_dir::TestDir::new();
        let dir = directory.path().to_owned();
        let settings = Settings::default()
            .with_profile(
                "Saved",
                BTreeSet::from([r"\\?\DISPLAY#MODEL#A#{GUID}".into()]),
                None,
            )
            .unwrap();
        save(&dir, &settings).unwrap();
        save(&dir, &settings).unwrap();
        let backup = fs::read(dir.join("settings.json.bak")).unwrap();
        fs::write(dir.join("settings.json"), [0xff, 0xfe, 0]).unwrap();
        let (recovered, warning) = load(&dir).unwrap();
        assert!(warning.contains("Recovered"));
        assert_eq!(recovered.selected, "Saved");
        save(&dir, &recovered).unwrap();
        assert_eq!(fs::read(dir.join("settings.json.bak")).unwrap(), backup);
        let (saved, warning) = load(&dir).unwrap();
        assert_eq!(saved.selected, "Saved");
        assert!(warning.is_empty());
    }
    #[test]
    fn oversized_primary_is_preserved_and_never_loaded_as_writable_backup_recovery() {
        let directory = crate::test_dir::TestDir::new();
        let dir = directory.path().to_owned();
        let settings = Settings::default();
        save(&dir, &settings).unwrap();
        save(&dir, &settings).unwrap();
        let backup = fs::read(dir.join("settings.json.bak")).unwrap();
        let oversized = format!(
            r#"{{"version":2,"future":"{}"}}"#,
            "x".repeat(MAX_FILE_BYTES as usize)
        );
        fs::write(dir.join("settings.json"), &oversized).unwrap();
        assert!(load(&dir).unwrap_err().contains("exceeds 2 MiB"));
        assert!(save(&dir, &settings).unwrap_err().contains("exceeds 2 MiB"));
        assert_eq!(
            fs::read_to_string(dir.join("settings.json")).unwrap(),
            oversized
        );
        assert_eq!(fs::read(dir.join("settings.json.bak")).unwrap(), backup);
        assert!(!dir.join("settings.json.pending").exists());
    }
    #[test]
    fn unsupported_primary_never_recovers_or_overwrites_an_older_backup() {
        let directory = crate::test_dir::TestDir::new();
        let dir = directory.path().to_owned();
        let old = Settings::default();
        save(&dir, &old).unwrap();
        save(&dir, &old).unwrap();
        let backup = fs::read(dir.join("settings.json.bak")).unwrap();
        // Deliberately omit fields required by version 1, as a future schema may.
        for future in [
            r#"{"version":3,"future_preferences":{"enabled":true}}"#,
            r#"{"version":"next","future_preferences":{"enabled":true}}"#,
        ] {
            fs::write(dir.join("settings.json"), future).unwrap();
            assert!(
                load(&dir)
                    .unwrap_err()
                    .contains("Unsupported settings version")
            );
            assert!(
                save(&dir, &old)
                    .unwrap_err()
                    .contains("Unsupported settings version")
            );
            assert_eq!(
                fs::read_to_string(dir.join("settings.json")).unwrap(),
                future
            );
            assert_eq!(fs::read(dir.join("settings.json.bak")).unwrap(), backup);
            assert!(!dir.join("settings.json.pending").exists());
        }
    }
    #[test]
    fn saves_windows_paths_without_lossy_unicode_conversion() {
        use std::{ffi::OsString, os::windows::ffi::OsStringExt};
        let mut name: Vec<u16> = format!("monitor-path-test-{}-", std::process::id())
            .encode_utf16()
            .collect();
        name.push(0xd800);
        let directory = crate::test_dir::TestDir::new();
        let dir = directory.path().join(OsString::from_wide(&name));
        assert!(!dir.exists());
        save(&dir, &Settings::default()).unwrap();
        assert!(load(&dir).is_ok());
    }
    #[test]
    fn missing_settings_recovers_the_existing_backup_instead_of_reimporting() {
        let directory = crate::test_dir::TestDir::new();
        let dir = directory.path().to_owned();
        let settings = Settings::default()
            .with_profile(
                "Saved",
                BTreeSet::from([r"\\?\DISPLAY#MODEL#A#{GUID}".into()]),
                None,
            )
            .unwrap();
        save(&dir, &settings).unwrap();
        fs::rename(dir.join("settings.json"), dir.join("settings.json.bak")).unwrap();
        let (recovered, warning) = load(&dir).unwrap();
        assert_eq!(recovered.selected, "Saved");
        assert_eq!(recovered.profiles.len(), 1);
        assert!(warning.contains("Recovered"));
    }
    #[test]
    fn oversized_settings_do_not_overwrite_the_readable_copy() {
        let directory = crate::test_dir::TestDir::new();
        let dir = directory.path().to_owned();
        let settings = Settings::default();
        save(&dir, &settings).unwrap();
        let mut oversized = settings.clone();
        oversized
            .aliases
            .insert("test".into(), "x".repeat(MAX_FILE_BYTES as usize));
        assert!(save(&dir, &oversized).is_err());
        assert!(load(&dir).unwrap().0.aliases.is_empty());
    }
    #[test]
    fn import_rejects_weak_or_duplicate_paths() {
        assert!(parse_profile("NativeProfileVersion=1\nMonitorDevicePath=DISPLAY1").is_err());
        let p = r"\\?\DISPLAY#A#B#{GUID}";
        assert!(
            parse_profile(&format!(
                "NativeProfileVersion=1\nMonitorDevicePath={p}\nMonitorDevicePath={p}"
            ))
            .is_err()
        );
    }
    #[test]
    fn corruption_does_not_destroy_last_good_backup() {
        let directory = crate::test_dir::TestDir::new();
        let dir = directory.path().to_owned();
        let a = Settings::default();
        save(&dir, &a).unwrap();
        save(&dir, &a).unwrap();
        fs::write(dir.join("settings.json"), "{broken").unwrap();
        let (recovered, warning) = load(&dir).unwrap();
        assert!(!warning.is_empty());
        save(&dir, &recovered).unwrap();
        assert!(load(&dir).is_ok());
    }
}

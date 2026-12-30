//! Semantic snapshot verification and consecutive sample checks.
use super::*;

pub(super) fn same_rate(a: DISPLAYCONFIG_RATIONAL, b: DISPLAYCONFIG_RATIONAL) -> bool {
    if a.Denominator == 0 || b.Denominator == 0 {
        return a.Numerator == b.Numerator && a.Denominator == b.Denominator;
    }
    u64::from(a.Numerator) * u64::from(b.Denominator)
        == u64::from(b.Numerator) * u64::from(a.Denominator)
}

fn target_signal(snapshot: &Snapshot, entry: &Entry) -> AppResult<DISPLAYCONFIG_VIDEO_SIGNAL_INFO> {
    // QueryDisplayConfig is deliberately not virtual-mode-aware, so this is an ordinary index.
    let index = unsafe { entry.path.targetInfo.Anonymous.modeInfoIdx } as usize;
    let mode = snapshot
        .modes
        .get(index)
        .ok_or("Missing target mode during rollback verification.")?;
    if mode.infoType != DISPLAYCONFIG_MODE_INFO_TYPE_TARGET
        || luid(mode.adapterId) != luid(entry.path.targetInfo.adapterId)
        || mode.id != entry.path.targetInfo.id
    {
        return Err("Inconsistent target mode during rollback verification.".into());
    }
    Ok(unsafe { mode.Anonymous.targetMode.targetVideoSignalInfo })
}

fn same_signal(a: DISPLAYCONFIG_VIDEO_SIGNAL_INFO, b: DISPLAYCONFIG_VIDEO_SIGNAL_INFO) -> bool {
    a.pixelRate == b.pixelRate
        && same_rate(a.hSyncFreq, b.hSyncFreq)
        && same_rate(a.vSyncFreq, b.vSyncFreq)
        && a.activeSize.cx == b.activeSize.cx
        && a.activeSize.cy == b.activeSize.cy
        && a.totalSize.cx == b.totalSize.cx
        && a.totalSize.cy == b.totalSize.cy
        && a.scanLineOrdering == b.scanLineOrdering
        // Compare video standard and VSync divider, not the ten reserved bits or struct padding.
        && unsafe { a.Anonymous.videoStandard & 0x003f_ffff == b.Anonymous.videoStandard & 0x003f_ffff }
}

pub(super) fn verify_snapshot(expected: &Snapshot, actual: &Snapshot) -> AppResult<()> {
    verify_geometry(&geometry(expected)?, &geometry(actual)?)?;
    verify_modes(expected, actual, false)
}

pub(super) fn verify_retained_topology(
    original: &Snapshot,
    desired: &BTreeMap<String, Geometry>,
    actual: &Snapshot,
) -> AppResult<()> {
    verify_geometry(desired, &geometry(actual)?)?;
    verify_modes(original, actual, true)
}

pub(super) fn verify_approved_topology(
    approved: Option<&BTreeMap<String, Geometry>>,
    actual: &BTreeMap<String, Geometry>,
) -> AppResult<()> {
    if approved.is_some_and(|expected| expected != actual) {
        return Err(
            "Display setup changed. Refresh and review the request; no monitors were changed."
                .into(),
        );
    }
    Ok(())
}

pub(super) fn verify_modes(
    expected: &Snapshot,
    actual: &Snapshot,
    retained_only: bool,
) -> AppResult<()> {
    for entry in expected.entries.iter().filter(|e| e.monitor.active) {
        let observed = actual
            .entries
            .iter()
            .find(|e| e.monitor.active && e.monitor.path == entry.monitor.path);
        let observed = match observed {
            Some(observed) => observed,
            None if retained_only => continue,
            None => return Err("Missing physical monitor during mode verification.".into()),
        };
        let target = entry.path.targetInfo;
        let observed_target = observed.path.targetInfo;
        if source_mode(expected, entry)?.1.pixelFormat
            != source_mode(actual, observed)?.1.pixelFormat
            || target.scaling != observed_target.scaling
            || !same_rate(target.refreshRate, observed_target.refreshRate)
            || target.scanLineOrdering != observed_target.scanLineOrdering
            || !same_signal(
                target_signal(expected, entry)?,
                target_signal(actual, observed)?,
            )
        {
            return Err(format!(
                "Display mode verification failed for {}: source format, scaling, refresh rate or target timing differs.",
                entry.monitor.path
            ));
        }
    }
    Ok(())
}

pub(super) fn wait_for_snapshot(expected: &Snapshot) -> AppResult<()> {
    wait_for_verified(|actual| verify_snapshot(expected, actual)).map(drop)
}

// A missing or invalid reading breaks the run, including when the next
// snapshot would otherwise match a reading from before the interruption.
pub(super) fn consecutive(previous: &mut Option<Snapshot>, current: Option<Snapshot>) -> bool {
    let matches = previous
        .as_ref()
        .zip(current.as_ref())
        .is_some_and(|(last, now)| verify_snapshot(last, now).is_ok());
    *previous = current;
    matches
}

pub(super) fn wait_for_verified(check: impl Fn(&Snapshot) -> AppResult<()>) -> AppResult<Snapshot> {
    let mut previous = None;
    let mut reason = "Display configuration did not stabilise.".to_string();
    for _ in 0..10 {
        let current = query(false).and_then(|s| {
            check(&s)?;
            Ok(s)
        });
        if let Err(e) = &current {
            reason = e.clone();
        }
        if consecutive(&mut previous, current.ok())
            && let Some(snapshot) = previous.take()
        {
            return Ok(snapshot);
        }
        thread::sleep(Duration::from_millis(200));
    }
    Err(reason)
}

// Geometry is deliberately rebased to the requested primary; every other
// mode property must still match the original snapshot.
pub(super) fn verify_primary_change(
    original: &Snapshot,
    desired: &BTreeMap<String, Geometry>,
    actual: &Snapshot,
) -> AppResult<()> {
    verify_geometry(desired, &geometry(actual)?)?;
    let mut rebased = actual.clone();
    for entry in rebased
        .entries
        .iter_mut()
        .filter(|entry| entry.monitor.active)
    {
        let original_entry = original
            .entries
            .iter()
            .find(|candidate| {
                candidate.monitor.active && candidate.monitor.path == entry.monitor.path
            })
            .ok_or("Missing monitor during primary-change verification.")?;
        entry.monitor.geometry = original_entry.monitor.geometry.clone();
    }
    verify_snapshot(original, &rebased)
}

pub(super) fn wait_for_primary_change(
    original: &Snapshot,
    desired: &BTreeMap<String, Geometry>,
) -> AppResult<()> {
    wait_for_verified(|actual| verify_primary_change(original, desired, actual)).map(drop)
}

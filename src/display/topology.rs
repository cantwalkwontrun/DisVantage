//! Extended desktop geometry, route selection and binding checks.
use super::*;

pub(super) fn geometry(snapshot: &Snapshot) -> AppResult<BTreeMap<String, Geometry>> {
    let mut result = BTreeMap::new();
    let mut sources = BTreeSet::new();
    for e in snapshot.entries.iter().filter(|e| e.monitor.active) {
        if result
            .insert(
                e.monitor.path.clone(),
                e.monitor
                    .geometry
                    .clone()
                    .ok_or("Missing active geometry.")?,
            )
            .is_some()
            || !sources.insert(source(&e.path))
        {
            return Err("Mirrored displays or duplicate physical targets are not supported. Use an extended desktop.".into());
        }
    }
    if result.is_empty() || result.values().filter(|g| g.x == 0 && g.y == 0).count() != 1 {
        return Err("An extended desktop with exactly one primary monitor is required.".into());
    }
    Ok(result)
}

pub(super) fn correction(
    snapshot: &Snapshot,
    desired: &BTreeMap<String, Geometry>,
) -> AppResult<Snapshot> {
    let mut adjusted = snapshot.clone();
    let mut bindings = BTreeMap::new();
    for e in &snapshot.entries {
        let g = desired
            .get(&e.monitor.path)
            .ok_or("Unexpected monitor during arrangement correction.")?;
        let (index, mut s) = source_mode(snapshot, e)?;
        if bindings.insert(source(&e.path), (e, g)).is_some() {
            return Err("Duplicate source binding during arrangement correction.".into());
        }
        s.position.x = g.x;
        s.position.y = g.y;
        s.width = g.width;
        s.height = g.height;
        adjusted.modes[index].Anonymous.sourceMode = s;
    }
    let mut paths = Vec::with_capacity(adjusted.paths.len());
    for mut p in std::mem::take(&mut adjusted.paths) {
        let (entry, g) = bindings.get(&source(&p)).ok_or("Invalid path binding.")?;
        p.targetInfo.rotation = g.rotation as i32;
        if entry.monitor.geometry.as_ref().is_some_and(|old| {
            old.width != g.width || old.height != g.height || old.rotation != g.rotation
        }) {
            // Request fresh target timing when source dimensions/orientation change.
            p.targetInfo.Anonymous.modeInfoIdx = u32::MAX;
        }
        paths.push((!(g.x == 0 && g.y == 0), p));
    }
    paths.sort_by_key(|(not_primary, _)| *not_primary);
    adjusted.paths = paths.into_iter().map(|(_, path)| path).collect();
    Ok(adjusted)
}

pub(super) fn routes(
    all: &Snapshot,
    wanted: &BTreeSet<String>,
) -> AppResult<Vec<DISPLAYCONFIG_PATH_INFO>> {
    let mut groups = Vec::new();
    for target in wanted {
        let mut entries: Vec<_> = all
            .entries
            .iter()
            .filter(|e| e.monitor.path == *target)
            .collect();
        if entries.is_empty() {
            return Err(format!(
                "A monitor saved in this profile is disconnected: {target}. No displays were changed."
            ));
        }
        entries.sort_by_key(|e| (!e.monitor.active, source(&e.path)));
        groups.push(entries);
    }
    groups.sort_by_key(|g| g.len());
    fn assign(
        groups: &[Vec<&Entry>],
        i: usize,
        used: &mut BTreeSet<((i32, u32), u32)>,
        out: &mut Vec<DISPLAYCONFIG_PATH_INFO>,
        budget: &mut usize,
    ) -> bool {
        if i == groups.len() {
            return true;
        }
        if *budget == 0 {
            return false;
        }
        *budget -= 1;
        for e in &groups[i] {
            let s = source(&e.path);
            if used.insert(s) {
                out.push(e.path);
                if assign(groups, i + 1, used, out, budget) {
                    return true;
                }
                out.pop();
                used.remove(&s);
            }
        }
        false
    }
    let mut result = Vec::new();
    if !assign(&groups, 0, &mut BTreeSet::new(), &mut result, &mut 100000) {
        return Err("Windows has no unique extended-desktop route for this monitor set.".into());
    }
    for p in &mut result {
        p.flags |= DISPLAYCONFIG_PATH_ACTIVE;
        p.sourceInfo.Anonymous.modeInfoIdx = u32::MAX;
        p.targetInfo.Anonymous.modeInfoIdx = u32::MAX;
    }
    Ok(result)
}

fn same_route(a: &DISPLAYCONFIG_PATH_INFO, b: &DISPLAYCONFIG_PATH_INFO) -> bool {
    source(a) == source(b)
        && luid(a.targetInfo.adapterId) == luid(b.targetInfo.adapterId)
        && a.targetInfo.id == b.targetInfo.id
}

// Compare the selected Windows bindings, ignoring path order and mode indices.
pub(super) fn verify_routes(
    planned: &Snapshot,
    paths: &[DISPLAYCONFIG_PATH_INFO],
    latest: &Snapshot,
) -> AppResult<()> {
    verify_bindings(planned, paths, latest, true)
}

// Rollback deliberately restores the previous active set. The physical
// destination of each original route must still be the same.
pub(super) fn verify_restore_routes(original: &Snapshot, latest: &Snapshot) -> AppResult<()> {
    verify_bindings(original, &original.paths, latest, false)
}

fn verify_bindings(
    planned: &Snapshot,
    paths: &[DISPLAYCONFIG_PATH_INFO],
    latest: &Snapshot,
    check_active: bool,
) -> AppResult<()> {
    for path in paths {
        let expected = planned.entries.iter().find(|e| same_route(&e.path, path));
        let observed = latest.entries.iter().find(|e| same_route(&e.path, path));
        if !expected.zip(observed).is_some_and(|(a, b)| {
            a.monitor.path == b.monitor.path
                && (!check_active || a.monitor.active == b.monitor.active)
        }) {
            return Err("A selected display route changed during preflight.".into());
        }
    }
    Ok(())
}

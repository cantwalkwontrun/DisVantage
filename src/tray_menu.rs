//! Native, keyboard-accessible popup menus with explicit light/dark rendering.
//! No undocumented Windows theme APIs are used.
use crate::{model::*, tray::TrayEvent};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    mem::size_of,
    ptr,
    rc::Rc,
    sync::Mutex,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{Controls::*, HiDpi::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preference {
    Dark,
    AlwaysOnTop,
    StartWithWindows,
    ConfirmDisabling,
    ApplyOnStart,
}

#[derive(Clone, Default)]
pub struct State {
    pub settings: Settings,
    pub active: BTreeSet<String>,
    pub primary: Option<String>,
    pub reliable: bool,
    pub busy: bool,
    pub checking_updates: bool,
    pub installing: bool,
    pub modal_active: bool,
    pub storage_ok: bool,
    pub can_apply: bool,
    pub can_turn_off_displays: bool,
    pub startup: Option<bool>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

impl State {
    fn sync_settings(&mut self, settings: &Settings) {
        // Animation redraws can publish twice per frame. Keep owned copies of
        // just the fields used by the menu, and reuse unchanged profile trees.
        let cached = &mut self.settings;
        if cached.profiles != settings.profiles {
            cached.profiles.clone_from(&settings.profiles);
        }
        if cached.selected != settings.selected {
            cached.selected.clone_from(&settings.selected);
        }
        cached.preferences.clone_from(&settings.preferences);
    }
}

pub fn update(settings: &Settings, update_live: impl FnOnce(&mut State)) {
    let mut slot = STATE.lock().unwrap_or_else(|poison| poison.into_inner());
    let state = slot.get_or_insert_with(State::default);
    state.sync_settings(settings);
    update_live(state);
}

struct Item {
    label: String,
    event: Option<TrayEvent>,
    enabled: bool,
    checked: bool,
    children: Vec<Item>,
}

impl Item {
    // Segoe MDL2 Assets, supplied by Windows. Use the command, never its
    // display text, so user-defined names cannot change the icon.
    fn glyph(&self) -> Option<u16> {
        Some(match &self.event {
            None if self.label.is_empty() => return None,
            None => 0xe8fd,                              // Library
            Some(TrayEvent::Show) => 0xe7f4,             // PC
            Some(TrayEvent::SelectProfile(_)) => 0xe7f8, // Devices
            Some(TrayEvent::Apply) => 0xe73e,
            Some(TrayEvent::SaveProfile) => 0xe74e,
            Some(TrayEvent::Refresh) => 0xe72c,
            Some(TrayEvent::TurnOffDisplays) => 0xe7e8,
            Some(TrayEvent::Settings) => 0xe713,
            Some(TrayEvent::Diagnostics) => 0xe9d9,
            Some(TrayEvent::Toggle(pref)) => match pref {
                Preference::StartWithWindows => 0xe8a7,
                Preference::Dark => 0xe708,
                Preference::AlwaysOnTop => 0xe718,
                Preference::ConfirmDisabling => 0xe7ba,
                Preference::ApplyOnStart => 0xe768,
            },
            Some(TrayEvent::CheckUpdates) => 0xe896,
            Some(TrayEvent::Exit) => 0xe8bb,
            Some(TrayEvent::Failure(_)) => return None,
        })
    }

    fn action(label: impl Into<String>, event: TrayEvent, enabled: bool) -> Self {
        Self {
            label: label.into(),
            event: Some(event),
            enabled,
            checked: false,
            children: vec![],
        }
    }
    fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
    fn separator() -> Self {
        Self {
            label: String::new(),
            event: None,
            enabled: false,
            checked: false,
            children: vec![],
        }
    }
}

fn items(state: &State) -> Vec<Item> {
    if state.installing {
        return vec![Item::action(
            "Installing update…",
            TrayEvent::CheckUpdates,
            false,
        )];
    }
    let editable = state.storage_ok;
    let monitors_editable = editable && !state.busy && !state.modal_active;
    let profiles = state
        .settings
        .profiles
        .iter()
        .map(|profile| {
            let current = state.reliable
                && profile.targets == state.active
                && profile
                    .primary
                    .as_ref()
                    .is_none_or(|primary| state.primary.as_ref() == Some(primary));
            Item::action(
                if current {
                    format!("{} (current)", profile.name)
                } else {
                    profile.name.clone()
                },
                TrayEvent::SelectProfile(profile.name.clone()),
                monitors_editable,
            )
            .checked(profile.name == state.settings.selected)
        })
        .collect::<Vec<_>>();
    let mut result = vec![
        Item::action("Open DisVantage", TrayEvent::Show, true),
        Item {
            label: "Profiles".into(),
            event: None,
            enabled: !profiles.is_empty(),
            checked: false,
            children: profiles,
        },
        Item::action(
            "Apply selected profile",
            TrayEvent::Apply,
            state.can_apply && !state.modal_active,
        ),
        Item::action(
            "Save current set…",
            TrayEvent::SaveProfile,
            monitors_editable && state.reliable,
        ),
        Item::action(
            "Refresh monitors",
            TrayEvent::Refresh,
            !state.busy && !state.modal_active,
        ),
        Item::action(
            "Turn off all displays",
            TrayEvent::TurnOffDisplays,
            state.can_turn_off_displays,
        ),
        Item::separator(),
        Item::action("Settings", TrayEvent::Settings, true),
        Item::action("Diagnostics", TrayEvent::Diagnostics, true),
        Item::separator(),
    ];
    for (label, preference, checked, enabled) in [
        (
            "Start with Windows",
            Preference::StartWithWindows,
            state.startup.unwrap_or(false),
            editable && state.startup.is_some(),
        ),
        (
            "Dark appearance",
            Preference::Dark,
            state.settings.preferences.dark,
            editable,
        ),
        (
            "Always on top",
            Preference::AlwaysOnTop,
            state.settings.preferences.always_on_top,
            editable,
        ),
        (
            "Confirm before disabling",
            Preference::ConfirmDisabling,
            state.settings.preferences.confirm_disabling,
            editable,
        ),
        (
            "Apply profile on app start",
            Preference::ApplyOnStart,
            state.settings.preferences.apply_on_start,
            editable,
        ),
    ] {
        result.push(Item::action(label, TrayEvent::Toggle(preference), enabled).checked(checked));
    }
    result.push(Item::separator());
    result.push(Item::action(
        "Check for updates…",
        TrayEvent::CheckUpdates,
        !state.modal_active && !state.checking_updates,
    ));
    result.push(Item::action("Exit", TrayEvent::Exit, true));
    result
}

#[derive(Clone, Copy)]
struct Palette {
    background: COLORREF,
    text: COLORREF,
    muted: COLORREF,
    highlight: COLORREF,
    accent: COLORREF,
    line: COLORREF,
}
const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}
impl Palette {
    fn new(dark: bool) -> Self {
        let p = crate::theme::Palette::new(dark);
        let colour = |c: eframe::egui::Color32| rgb(c.r(), c.g(), c.b());
        Self {
            background: colour(p.surface),
            text: colour(p.text),
            muted: colour(p.muted),
            highlight: colour(p.selected_card),
            accent: if dark {
                rgb(145, 185, 255)
            } else {
                colour(p.accent)
            },
            line: colour(p.border),
        }
    }
}

struct Row {
    key: usize,
    glyph: Option<u16>,
    icons: HFONT,
    label: Vec<u16>,
    checked: bool,
    separator: bool,
    submenu: bool,
    palette: Palette,
    font: HFONT,
    dpi: u32,
}

// Owner-draw messages can also describe unrelated menus. Pass an opaque key
// through Windows and release the registry borrow before calling GDI.
thread_local! {
    static NEXT_KEY: Cell<usize> = const { Cell::new(1) };
    static LIVE_ROWS: RefCell<BTreeMap<usize, Rc<Row>>> = const { RefCell::new(BTreeMap::new()) };
}

fn live_row(key: usize) -> Option<Rc<Row>> {
    LIVE_ROWS.with_borrow(|rows| rows.get(&key).cloned())
}

impl Row {
    fn px(&self, value: i32) -> i32 {
        (value as i64 * self.dpi as i64 / 96) as i32
    }
}

struct Menu {
    root: HMENU,
    rows: Vec<Rc<Row>>,
    events: Vec<Option<TrayEvent>>,
    icons: HFONT,
    font: HFONT,
    background: HBRUSH,
    palette: Palette,
    dpi: u32,
}

impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {
            if !self.root.is_null() {
                DestroyMenu(self.root);
            }
            LIVE_ROWS.with_borrow_mut(|rows| {
                for row in &self.rows {
                    rows.remove(&row.key);
                }
            });
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
            if !self.icons.is_null() {
                DeleteObject(self.icons);
            }
            if !self.background.is_null() {
                DeleteObject(self.background);
            }
        }
    }
}

impl Menu {
    fn new(hwnd: HWND, state: &State) -> AppResult<Self> {
        let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
        let palette = Palette::new(state.settings.preferences.dark);
        let mut metrics = NONCLIENTMETRICSW {
            cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
            ..Default::default()
        };
        let font = unsafe {
            if SystemParametersInfoForDpi(
                SPI_GETNONCLIENTMETRICS,
                metrics.cbSize,
                (&mut metrics as *mut NONCLIENTMETRICSW).cast(),
                0,
                dpi,
            ) == 0
            {
                return Err("Windows could not provide the tray menu font.".into());
            }
            CreateFontIndirectW(&metrics.lfMenuFont)
        };
        let mut icon_font = LOGFONTW {
            lfQuality: ANTIALIASED_QUALITY,
            lfHeight: -((dpi * 16 / 96) as i32),
            ..Default::default()
        };
        for (unit, ch) in icon_font
            .lfFaceName
            .iter_mut()
            .zip("Segoe MDL2 Assets".encode_utf16())
        {
            *unit = ch;
        }
        let mut menu = Self {
            icons: unsafe { CreateFontIndirectW(&icon_font) },
            root: ptr::null_mut(),
            rows: vec![],
            events: vec![None],
            font,
            background: unsafe { CreateSolidBrush(palette.background) },
            palette,
            dpi,
        };
        if menu.font.is_null() || menu.background.is_null() {
            return Err("Windows could not create the tray menu resources.".into());
        }
        menu.root = menu.create_popup()?;
        menu.append(menu.root, items(state))?;
        Ok(menu)
    }
    fn create_popup(&self) -> AppResult<HMENU> {
        let popup = unsafe { CreatePopupMenu() };
        if popup.is_null() {
            return Err("Windows could not create the tray menu.".into());
        }
        let info = MENUINFO {
            cbSize: size_of::<MENUINFO>() as u32,
            fMask: MIM_BACKGROUND | MIM_STYLE,
            hbrBack: self.background,
            dwStyle: MNS_NOCHECK,
            ..Default::default()
        };
        if unsafe { SetMenuInfo(popup, &info) } == 0 {
            unsafe {
                DestroyMenu(popup);
            }
            return Err("Windows could not style the tray menu.".into());
        }
        Ok(popup)
    }
    fn append(&mut self, popup: HMENU, items: Vec<Item>) -> AppResult<()> {
        for item in items {
            let id = u32::try_from(self.events.len()).map_err(|_| "Too many tray menu items.")?;
            let key = NEXT_KEY.get();
            NEXT_KEY.set(key.checked_add(1).ok_or("Tray menu keys exhausted.")?);
            let submenu = if item.children.is_empty() {
                ptr::null_mut()
            } else {
                self.create_popup()?
            };
            let glyph = item.glyph();
            self.events
                .push(if item.enabled { item.event } else { None });
            let separator = item.label.is_empty();
            let mut row = Row {
                key,
                glyph,
                icons: self.icons,
                label: item.label.encode_utf16().chain(Some(0)).collect(),
                checked: item.checked,
                separator,
                submenu: !submenu.is_null(),
                palette: self.palette,
                font: self.font,
                dpi: self.dpi,
            };
            let info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_FTYPE | MIIM_STATE | MIIM_ID | MIIM_DATA | MIIM_STRING | MIIM_SUBMENU,
                fType: MFT_OWNERDRAW,
                fState: (if item.enabled {
                    MFS_ENABLED
                } else {
                    MFS_DISABLED
                }) | if item.checked {
                    MFS_CHECKED
                } else {
                    MFS_UNCHECKED
                },
                wID: id,
                hSubMenu: submenu,
                dwItemData: key,
                dwTypeData: row.label.as_mut_ptr(),
                cch: row.label.len().saturating_sub(1) as u32,
                ..Default::default()
            };
            if unsafe { InsertMenuItemW(popup, u32::MAX, 1, &info) } == 0 {
                if !submenu.is_null() {
                    unsafe {
                        DestroyMenu(submenu);
                    }
                }
                return Err("Windows could not add a tray menu item.".into());
            }
            let row = Rc::new(row);
            LIVE_ROWS.with_borrow_mut(|rows| {
                rows.insert(key, Rc::clone(&row));
            });
            self.rows.push(row);
            if !submenu.is_null() {
                self.append(submenu, item.children)?;
            }
        }
        Ok(())
    }
}

fn anchor(point: &mut POINT, work: RECT) -> u32 {
    // The native window includes one clipped border pixel on each edge.
    const VISIBLE_GAP_PX: i32 = 7;
    let gap = VISIBLE_GAP_PX - 1;
    let mut flags = TPM_WORKAREA;
    if point.y >= work.bottom - gap {
        point.y = work.bottom - gap;
        flags |= TPM_BOTTOMALIGN;
    } else if point.y < work.top + gap {
        point.y = work.top + gap;
    }
    if point.x >= work.right - gap {
        point.x = work.right - gap;
        flags |= TPM_RIGHTALIGN;
    } else if point.x < work.left + gap {
        point.x = work.left + gap;
    }
    flags
}

fn popup_position(point: &mut POINT) -> u32 {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: Query only the monitor and window underneath this tray click.
    unsafe {
        let monitor = MonitorFromPoint(*point, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return TPM_WORKAREA;
        }
        let mut work = info.rcWork;
        // Auto-hide may leave the visible taskbar inside the work area.
        let bar = GetAncestor(WindowFromPoint(*point), GA_ROOT);
        let mut class = [0u16; 64];
        let mut bounds = RECT::default();
        let len = GetClassNameW(bar, class.as_mut_ptr(), class.len() as i32);
        if len > 0
            && matches!(
                String::from_utf16_lossy(&class[..len as usize]).as_str(),
                "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            )
            && GetWindowRect(bar, &mut bounds) != 0
        {
            let screen = info.rcMonitor;
            if bounds.right - bounds.left > bounds.bottom - bounds.top {
                if bounds.top - screen.top < screen.bottom - bounds.bottom {
                    work.top = work.top.max(bounds.bottom);
                } else {
                    work.bottom = work.bottom.min(bounds.top);
                }
            } else if bounds.left - screen.left < screen.right - bounds.right {
                work.left = work.left.max(bounds.right);
            } else {
                work.right = work.right.min(bounds.left);
            }
        }
        anchor(point, work)
    }
}

// TrackPopupMenu creates a separate system menu window (class atom 0x8000)
// for each level. Restrict styling to this tray thread while tracking.
unsafe extern "system" fn popup_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 && lp != 0 {
            let msg = &*(lp as *const CWPSTRUCT);
            if msg.message == WM_WINDOWPOSCHANGED
                && msg.lParam != 0
                && GetClassLongPtrW(msg.hwnd, GCW_ATOM) == 0x8000
            {
                let pos = &*(msg.lParam as *const WINDOWPOS);
                // SetWindowRgn sends another position change without resizing.
                if pos.flags & SWP_NOSIZE == 0 || pos.flags & SWP_SHOWWINDOW != 0 {
                    let mut rect = RECT::default();
                    if GetWindowRect(msg.hwnd, &mut rect) != 0 {
                        let region = popup_region(
                            rect.right - rect.left,
                            rect.bottom - rect.top,
                            GetDpiForWindow(msg.hwnd),
                        );
                        // Windows owns the region only on success.
                        if !region.is_null() && SetWindowRgn(msg.hwnd, region, 1) == 0 {
                            DeleteObject(region);
                        }
                    }
                }
            }
        }
        CallNextHookEx(ptr::null_mut(), code, wp, lp)
    }
}

fn popup_region(width: i32, height: i32, dpi: u32) -> HRGN {
    if width <= 2 || height <= 2 {
        return ptr::null_mut();
    }
    // Clip the single physical pixel Windows paints around the menu.
    // GDI already omits the far edge. Only the corner radius scales with DPI.
    let diameter = (20 * dpi.max(96) / 96) as i32;
    unsafe { CreateRoundRectRgn(1, 1, width, height, diameter, diameter) }
}

pub fn show(hwnd: HWND) -> AppResult<Option<TrayEvent>> {
    let state = STATE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clone()
        .unwrap_or_default();
    let mut point = POINT::default();
    unsafe {
        if GetCursorPos(&mut point) == 0 {
            return Err(format!(
                "Could not locate the notification-area menu: {}",
                std::io::Error::last_os_error()
            ));
        }
        // Move only the invisible menu owner so DPI measurement follows the
        // monitor whose notification area was clicked.
        SetWindowPos(
            hwnd,
            ptr::null_mut(),
            point.x,
            point.y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    let menu = Menu::new(hwnd, &state)?;
    let placement = popup_position(&mut point);
    let choice = unsafe {
        SetForegroundWindow(hwnd);
        let hook = SetWindowsHookExW(
            WH_CALLWNDPROC,
            Some(popup_hook),
            ptr::null_mut(),
            windows_sys::Win32::System::Threading::GetCurrentThreadId(),
        );
        let choice = TrackPopupMenu(
            menu.root,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | placement,
            point.x,
            point.y,
            0,
            hwnd,
            ptr::null(),
        );
        if !hook.is_null() {
            UnhookWindowsHookEx(hook);
        }
        PostMessageW(hwnd, WM_NULL, 0, 0);
        choice
    };
    Ok(menu.events.get(choice as usize).cloned().flatten())
}

/// # Safety
/// `lp` must be the live, aligned and exclusively writable pointer supplied
/// with `WM_MEASUREITEM`, or zero.
pub unsafe fn measure(hwnd: HWND, lp: LPARAM) -> bool {
    if lp == 0 {
        return false;
    }
    let info = unsafe { &mut *(lp as *mut MEASUREITEMSTRUCT) };
    if info.CtlType != ODT_MENU {
        return false;
    }
    let Some(row) = live_row(info.itemData) else {
        return false;
    };
    let dc = unsafe { GetDC(hwnd) };
    if dc.is_null() {
        return false;
    }
    unsafe {
        let previous = SelectObject(dc, row.font);
        let mut size = SIZE::default();
        GetTextExtentPoint32W(
            dc,
            row.label.as_ptr(),
            row.label.len().saturating_sub(1) as i32,
            &mut size,
        );
        SelectObject(dc, previous);
        ReleaseDC(hwnd, dc);
        info.itemWidth = (size.cx + row.px(80)).max(row.px(180)) as u32;
        info.itemHeight = if row.separator {
            row.px(9)
        } else {
            (size.cy + row.px(14)).max(row.px(32))
        } as u32;
    }
    true
}

/// # Safety
/// `lp` must be the live, aligned pointer supplied with `WM_DRAWITEM`, or zero.
pub unsafe fn draw(lp: LPARAM) -> bool {
    if lp == 0 {
        return false;
    }
    let info = unsafe { &*(lp as *const DRAWITEMSTRUCT) };
    if info.CtlType != ODT_MENU {
        return false;
    }
    let Some(row) = live_row(info.itemData) else {
        return false;
    };
    let disabled = info.itemState & (ODS_DISABLED | ODS_GRAYED) != 0;
    let highlighted = !disabled && info.itemState & ODS_SELECTED != 0;
    unsafe {
        let saved = SaveDC(info.hDC);
        if saved == 0 {
            return false;
        }
        let brush = GetStockObject(DC_BRUSH);
        SelectObject(info.hDC, brush);
        SelectObject(info.hDC, GetStockObject(NULL_PEN));
        SetDCBrushColor(info.hDC, row.palette.background);
        FillRect(info.hDC, &info.rcItem, brush);
        if highlighted {
            let r = info.rcItem;
            SetDCBrushColor(info.hDC, row.palette.highlight);
            RoundRect(
                info.hDC,
                r.left + row.px(4),
                r.top + row.px(1),
                r.right - row.px(4),
                r.bottom - row.px(1),
                row.px(10),
                row.px(10),
            );
        }
        if row.separator {
            let line = CreateSolidBrush(row.palette.line);
            if !line.is_null() {
                let mut rect = info.rcItem;
                rect.left += row.px(12);
                rect.right -= row.px(12);
                rect.top = (rect.top + rect.bottom) / 2;
                rect.bottom = rect.top + 1;
                FillRect(info.hDC, &rect, line);
                DeleteObject(line);
            }
        } else {
            SelectObject(info.hDC, row.font);
            SetBkMode(info.hDC, TRANSPARENT as i32);
            SetTextColor(
                info.hDC,
                if disabled {
                    row.palette.muted
                } else {
                    row.palette.text
                },
            );
            let mut text = info.rcItem;
            text.left += row.px(40);
            text.right -= row.px(36);
            DrawTextW(
                info.hDC,
                row.label.as_ptr(),
                row.label.len().saturating_sub(1) as i32,
                &mut text,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            );
            let icons = !row.icons.is_null() && !SelectObject(info.hDC, row.icons).is_null();
            let draw_symbol = |symbol: u16, left: i32, colour| {
                let mut rect = info.rcItem;
                rect.left = left;
                rect.right = left + row.px(22);
                SetTextColor(info.hDC, if disabled { row.palette.muted } else { colour });
                DrawTextW(
                    info.hDC,
                    &symbol,
                    1,
                    &mut rect,
                    DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX,
                );
            };
            if let Some(glyph) = row.glyph.filter(|_| icons) {
                draw_symbol(glyph, info.rcItem.left + row.px(10), row.palette.accent);
            }
            let trailing = info.rcItem.right - row.px(32);
            if row.checked {
                draw_symbol(
                    if icons { 0xe73e } else { '✓' as u16 },
                    trailing,
                    row.palette.accent,
                );
            } else if row.submenu {
                draw_symbol(
                    if icons { 0xe76c } else { '›' as u16 },
                    trailing,
                    row.palette.text,
                );
            }
        }
        if saved != 0 {
            RestoreDC(info.hDC, saved);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_popup_clips_the_native_frame_at_every_scale() {
        assert!(popup_region(2, 300, 96).is_null());
        assert!(popup_region(240, 2, 96).is_null());
        for dpi in [96, 120, 144, 192, 288] {
            unsafe {
                let region = popup_region(240, 300, dpi);
                assert!(!region.is_null());
                let mut bounds = RECT::default();
                let kind = GetRgnBox(region, &mut bounds);
                let inset = 1 + (2 * dpi / 96) as i32;
                let rounded = [inset, 239 - inset].into_iter().all(|x| {
                    [inset, 299 - inset]
                        .into_iter()
                        .all(|y| PtInRegion(region, x, y) == 0)
                });
                let intact = [(1, 150), (238, 150), (120, 1), (120, 298)]
                    .into_iter()
                    .all(|(x, y)| PtInRegion(region, x, y) != 0);
                DeleteObject(region);
                assert_eq!(kind, COMPLEXREGION);
                assert_eq!(
                    (bounds.left, bounds.top, bounds.right, bounds.bottom),
                    (1, 1, 239, 299)
                );
                let mut point = POINT { x: 500, y: 960 };
                let work = RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 940,
                };
                assert_ne!(anchor(&mut point, work) & TPM_BOTTOMALIGN, 0);
                let visible_bottom = point.y - 300 + bounds.bottom;
                assert_eq!(work.bottom - visible_bottom, 7);
                assert!(rounded && intact, "Unexpected popup shape at {dpi} DPI");
            }
        }
    }

    #[test]
    fn installing_menu_offers_no_ignored_commands() {
        let rows = items(&State {
            installing: true,
            storage_ok: true,
            ..Default::default()
        });
        assert!(
            !rows.is_empty()
                && rows
                    .iter()
                    .all(|row| !row.enabled && row.children.is_empty())
        );
    }
    #[test]
    fn menu_respects_taskbars_on_all_edges_and_negative_coordinates() {
        let work = RECT {
            left: -1920,
            top: -100,
            right: 0,
            bottom: 940,
        };
        for (x, y, px, py, flags) in [
            (-25, 960, -25, 934, TPM_BOTTOMALIGN),
            (-25, -120, -25, -94, 0),
            (-1930, 250, -1914, 250, 0),
            (12, 250, -6, 250, TPM_RIGHTALIGN),
            (-1, 942, -6, 934, TPM_RIGHTALIGN | TPM_BOTTOMALIGN),
            (-500, 250, -500, 250, 0),
        ] {
            let mut point = POINT { x, y };
            assert_eq!(anchor(&mut point, work), TPM_WORKAREA | flags);
            assert_eq!((point.x, point.y), (px, py));
        }
    }

    #[test]
    fn native_command_icons_exist_even_for_disabled_actions() {
        let mut state = State::default();
        state.settings.profiles.push(Profile {
            name: "Desk".into(),
            targets: Default::default(),
            primary: None,
        });
        let menu = Menu::new(ptr::null_mut(), &state).unwrap();
        let glyphs: Vec<_> = menu
            .rows
            .iter()
            .filter(|row| !row.separator)
            .map(|row| row.glyph.expect("command icon"))
            .collect();
        let mut indices = vec![0; glyphs.len()];
        // SAFETY: the menu owns the font for the entire DC lifetime, and
        // the input and output buffers contain the same number of entries.
        unsafe {
            let dc = CreateCompatibleDC(ptr::null_mut());
            assert!(!dc.is_null());
            let old = SelectObject(dc, menu.icons);
            let count = GetGlyphIndicesW(
                dc,
                glyphs.as_ptr(),
                glyphs.len() as i32,
                indices.as_mut_ptr(),
                GGI_MARK_NONEXISTING_GLYPHS,
            );
            SelectObject(dc, old);
            DeleteDC(dc);
            assert_eq!(count as usize, glyphs.len());
        }
        for (glyph, index) in glyphs.into_iter().zip(indices) {
            assert_ne!(index, u16::MAX, "missing glyph U+{glyph:04X}");
        }
    }

    #[test]
    fn tray_reuses_profile_targets_and_refreshes_same_named_edits() {
        let mut settings = Settings::default();
        settings.profiles.push(Profile {
            name: settings.selected.clone(),
            targets: BTreeSet::from(["LEFT".into(), "RIGHT".into()]),
            primary: None,
        });
        settings.aliases.insert("LEFT".into(), "Desk".into());
        let mut state = State::default();
        state.sync_settings(&settings);
        let target = state.settings.profiles[0].targets.first().unwrap().as_ptr();
        settings.preferences.dark = false;
        settings.selected = "Other".into();
        state.sync_settings(&settings);
        assert_eq!(
            target,
            state.settings.profiles[0].targets.first().unwrap().as_ptr()
        );
        assert!(!state.settings.preferences.dark);
        assert_eq!(state.settings.selected, "Other");
        assert!(state.settings.aliases.is_empty());

        settings.profiles[0].primary = Some("RIGHT".into());
        state.sync_settings(&settings);
        assert_eq!(state.settings.profiles, settings.profiles);
        settings.profiles[0].targets.remove("LEFT");
        state.sync_settings(&settings);
        assert_eq!(state.settings.profiles, settings.profiles);
        settings.profiles.clear();
        state.sync_settings(&settings);
        assert!(state.settings.profiles.is_empty());
    }

    #[test]
    fn owner_draw_rejects_unknown_and_expired_keys() {
        let menu = Menu::new(ptr::null_mut(), &State::default()).unwrap();
        let key = menu.rows[0].key;
        let other = Menu::new(ptr::null_mut(), &State::default()).unwrap();
        assert!(live_row(key).is_some());
        drop(menu);
        assert!(live_row(other.rows[0].key).is_some());
        for invalid in [0, usize::MAX, key] {
            assert!(live_row(invalid).is_none());
            let mut measurement = MEASUREITEMSTRUCT {
                CtlType: ODT_MENU,
                itemData: invalid,
                ..Default::default()
            };
            let drawing = DRAWITEMSTRUCT {
                CtlType: ODT_MENU,
                itemData: invalid,
                ..Default::default()
            };
            unsafe {
                assert!(!measure(
                    ptr::null_mut(),
                    (&mut measurement as *mut MEASUREITEMSTRUCT) as LPARAM,
                ));
                assert!(!draw((&drawing as *const DRAWITEMSTRUCT) as LPARAM));
            }
        }
    }

    #[test]
    fn native_menu_retains_accessible_text_and_draws_both_themes() {
        for dark in [true, false] {
            let mut state = State {
                storage_ok: true,
                ..Default::default()
            };
            state.settings.preferences.dark = dark;
            let menu = Menu::new(ptr::null_mut(), &state).unwrap();
            let mut text = [0_u16; 100];
            let mut info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_STRING | MIIM_DATA,
                dwTypeData: text.as_mut_ptr(),
                cch: text.len() as u32,
                ..Default::default()
            };
            assert_ne!(unsafe { GetMenuItemInfoW(menu.root, 0, 1, &mut info) }, 0);
            assert_eq!(
                String::from_utf16(&text[..info.cch as usize]).unwrap(),
                "Open DisVantage"
            );
            let mut measurement = MEASUREITEMSTRUCT {
                CtlType: ODT_MENU,
                itemData: info.dwItemData,
                ..Default::default()
            };
            assert!(unsafe {
                measure(
                    ptr::null_mut(),
                    (&mut measurement as *mut MEASUREITEMSTRUCT) as LPARAM,
                )
            });
            assert!(measurement.itemWidth >= 160);
            assert!(measurement.itemHeight >= 20);
            unsafe {
                let screen = GetDC(ptr::null_mut());
                assert!(!screen.is_null());
                let dc = CreateCompatibleDC(screen);
                let bitmap = CreateCompatibleBitmap(screen, 400, 80);
                ReleaseDC(ptr::null_mut(), screen);
                assert!(!dc.is_null() && !bitmap.is_null());
                let old = SelectObject(dc, bitmap);
                let drawing = DRAWITEMSTRUCT {
                    CtlType: ODT_MENU,
                    hDC: dc,
                    rcItem: RECT {
                        left: 0,
                        top: 0,
                        right: 400,
                        bottom: 80,
                    },
                    itemData: info.dwItemData,
                    ..Default::default()
                };
                let drawn = draw((&drawing as *const DRAWITEMSTRUCT) as LPARAM);
                let colour = GetPixel(dc, 1, 1);
                SelectObject(dc, old);
                DeleteObject(bitmap);
                DeleteDC(dc);
                assert!(drawn);
                assert_eq!(colour, Palette::new(dark).background);
            }
        }
    }
    #[test]
    fn display_sleep_menu_follows_availability() {
        for available in [false, true] {
            let state = State {
                can_turn_off_displays: available,
                ..Default::default()
            };
            let menu = items(&state);
            let item = menu
                .iter()
                .find(|item| matches!(item.event, Some(TrayEvent::TurnOffDisplays)))
                .unwrap();
            assert_eq!(item.label, "Turn off all displays");
            assert_eq!(item.enabled, available);
        }
    }

    #[test]
    fn current_profile_requires_matching_explicit_primary() {
        let path = r"\\?\DISPLAY#MODEL#A#{GUID}".to_owned();
        let mut state = State {
            reliable: true,
            storage_ok: true,
            active: BTreeSet::from([path.clone()]),
            ..Default::default()
        };
        state.settings.profiles.push(Profile {
            name: "Work".into(),
            targets: state.active.clone(),
            primary: Some(path.clone()),
        });
        assert!(!items(&state)[1].children[0].label.ends_with("(current)"));
        state.primary = Some(path);
        assert!(items(&state)[1].children[0].label.ends_with("(current)"));
    }

    #[test]
    fn profiles_are_not_limited_to_three_and_current_selection_is_marked() {
        let path = r"\\?\DISPLAY#MODEL#A#{GUID}".to_owned();
        let mut state = State {
            reliable: true,
            storage_ok: true,
            active: BTreeSet::from([path.clone()]),
            ..Default::default()
        };
        state.settings.selected = "Profile 17".into();
        state.settings.profiles = (0..40)
            .map(|i| Profile {
                name: format!("Profile {i}"),
                targets: BTreeSet::from([path.clone()]),
                primary: None,
            })
            .collect();
        let menu = items(&state);
        assert_eq!(menu[1].children.len(), 40);
        assert!(menu[1].children[17].checked);
        assert_eq!(
            menu[1].children.iter().filter(|item| item.checked).count(),
            1
        );
        assert!(menu[1].children[17].label.ends_with("(current)"));
        assert!(!menu[2].enabled);
        state.busy = true;
        assert!(items(&state)[1].children.iter().all(|item| !item.enabled));
    }
    #[test]
    fn theme_and_startup_choices_follow_saved_state() {
        assert_ne!(
            Palette::new(true).background,
            Palette::new(false).background
        );
        let mut state = State {
            storage_ok: true,
            startup: Some(true),
            ..Default::default()
        };
        let startup = |state: &State| {
            items(state)
                .into_iter()
                .find(|item| {
                    matches!(
                        item.event,
                        Some(TrayEvent::Toggle(Preference::StartWithWindows))
                    )
                })
                .unwrap()
        };
        assert!(startup(&state).checked);
        state.startup = None;
        assert!(!startup(&state).enabled);
    }
    #[test]
    fn background_scans_do_not_disable_preference_commands() {
        let state = State {
            busy: true,
            storage_ok: true,
            startup: Some(false),
            ..Default::default()
        };
        let toggles: Vec<_> = items(&state)
            .into_iter()
            .filter(|item| matches!(item.event, Some(TrayEvent::Toggle(_))))
            .collect();
        assert_eq!(toggles.len(), 5);
        assert!(toggles.iter().all(|item| item.enabled));
    }

    #[test]
    fn confirmation_dialogs_disable_conflicting_menu_actions() {
        let mut state = State {
            reliable: true,
            storage_ok: true,
            can_apply: true,
            modal_active: true,
            ..Default::default()
        };
        state.settings.profiles.push(Profile {
            name: "Work".into(),
            targets: BTreeSet::from([r"\\?\DISPLAY#MODEL#A#{GUID}".into()]),
            primary: None,
        });
        let menu = items(&state);
        assert!(menu[1].children.iter().all(|item| !item.enabled));
        for item in &menu {
            if matches!(
                item.event,
                Some(TrayEvent::Apply | TrayEvent::SaveProfile | TrayEvent::Refresh)
            ) {
                assert!(!item.enabled);
            }
        }
        assert!(
            menu.iter()
                .any(|item| { matches!(item.event, Some(TrayEvent::Exit)) && item.enabled })
        );
    }
}

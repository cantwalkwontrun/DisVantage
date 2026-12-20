//! Use the same multi-resolution resource as the executable and shortcuts.
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(super) struct TrayIcon(pub(super) HICON);

impl TrayIcon {
    pub(super) fn new() -> Option<Self> {
        let size = unsafe { GetSystemMetrics(SM_CXSMICON) };
        Self::at_size(size.clamp(16, 128))
    }

    fn at_size(size: i32) -> Option<Self> {
        // SAFETY: winresource embeds the app icon as group 1. Without
        // LR_SHARED, the returned icon belongs to us until Drop.
        let handle = unsafe {
            LoadImageW(
                GetModuleHandleW(std::ptr::null()),
                std::ptr::without_provenance(1),
                IMAGE_ICON,
                size,
                size,
                LR_DEFAULTCOLOR,
            )
        };
        (!handle.is_null()).then(|| Self(handle))
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe { DestroyIcon(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::*;

    #[test]
    fn linked_icon_loads_at_native_tray_sizes() {
        for size in [16, 20, 24, 28, 32, 40, 48, 56, 64, 80, 96, 128] {
            let icon = TrayIcon::at_size(size).expect("embedded DisVantage icon");
            let mut info = ICONINFO::default();
            let mut bitmap = BITMAP::default();
            // SAFETY: GetIconInfo copies the two bitmaps for the caller to own.
            unsafe {
                assert_ne!(GetIconInfo(icon.0, &mut info), 0);
                let read = GetObjectW(
                    info.hbmColor,
                    size_of::<BITMAP>() as i32,
                    (&raw mut bitmap).cast(),
                );
                DeleteObject(info.hbmColor);
                DeleteObject(info.hbmMask);
                assert_ne!(read, 0);
            }
            assert_eq!((bitmap.bmWidth, bitmap.bmHeight), (size, size));
            assert_eq!(bitmap.bmBitsPixel, 32);
        }
    }
}

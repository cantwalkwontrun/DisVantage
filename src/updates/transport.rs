//! Bounded WinHTTP downloads for release metadata and executables.
use super::{MAX_ASSET_SIZE, Release};
use std::{
    ffi::c_void,
    ptr,
    time::{Duration, Instant},
};
use windows_sys::{Win32::Networking::WinHttp::*, core::w};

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

pub(super) fn fetch(asset: Option<&Release>) -> Option<Vec<u8>> {
    let (host, path, limit, seconds) = if let Some(r) = asset {
        if !(1..=MAX_ASSET_SIZE).contains(&r.size) {
            return None;
        }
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

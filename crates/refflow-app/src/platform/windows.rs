use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, RECT,
};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetSystemMetrics, GetWindowRect, HWND_NOTOPMOST, HWND_TOPMOST, IsZoomed,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SPI_GETWORKAREA,
    SW_RESTORE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetForegroundWindow, SetWindowPos, ShowWindow,
    SystemParametersInfoW,
};
use windows::core::{BOOL, PCWSTR};

const SINGLE_INSTANCE_MUTEX_NAME: &str = "Local\\RefFlow_SingleInstance_Mutex_v2";
const MIN_VISIBLE_PX: i32 = 120;

/// Holds the named Win32 mutex for the lifetime of the primary application instance.
pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            // SAFETY: `self.handle` is a valid mutex handle created by `CreateMutexW`.
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Acquires the single-instance lock.
///
/// If another instance is already running, focuses its existing window by title and returns `None`.
pub fn acquire_single_instance(window_title: &str) -> Option<SingleInstanceGuard> {
    let mutex_name = to_wide_null(SINGLE_INSTANCE_MUTEX_NAME);
    // SAFETY: `mutex_name` is null-terminated UTF-16 and lives across the call.
    let handle = unsafe { CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) }.ok()?;

    // SAFETY: Immediate `GetLastError` after `CreateMutexW` checks whether the mutex pre-existed.
    let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if already_exists {
        // SAFETY: Valid handle that we no longer need in the secondary instance.
        unsafe {
            let _ = CloseHandle(handle);
        }
        focus_existing_window(window_title);
        return None;
    }

    Some(SingleInstanceGuard { handle })
}

fn focus_existing_window(window_title: &str) {
    let title_wide = to_wide_null(window_title);
    // SAFETY: `title_wide` is null-terminated UTF-16.
    if let Ok(hwnd) = unsafe { FindWindowW(PCWSTR::null(), PCWSTR(title_wide.as_ptr())) }
        && !hwnd.is_invalid()
    {
        // SAFETY: `hwnd` is a valid top-level window handle returned by `FindWindowW`.
        unsafe {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

fn extract_hwnd(window: &Window) -> Option<HWND> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(HWND(win32.hwnd.get() as *mut c_void)),
        _ => None,
    }
}

/// Applies Win32 `HWND_TOPMOST` / `HWND_NOTOPMOST` to keep RefFlow floating above painting apps.
pub fn set_window_always_on_top(window: &Window, always_on_top: bool) -> bool {
    let Some(hwnd) = extract_hwnd(window) else {
        return false;
    };
    let insert_after = if always_on_top {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    // SAFETY: `hwnd` belongs to the active GPUI window.
    unsafe {
        SetWindowPos(
            hwnd,
            Some(insert_after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
        .is_ok()
    }
}

/// Enables or disables Windows 10/11 dark DWM window border & frame styling.
pub fn set_window_dark_chrome(window: &Window, dark: bool) {
    let Some(hwnd) = extract_hwnd(window) else {
        return;
    };
    let enabled = BOOL::from(dark);
    // SAFETY: Standard DWM attribute call with valid `BOOL` buffer.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const enabled).cast::<c_void>(),
            std::mem::size_of::<BOOL>() as u32,
        );
    }
}

/// Enables Windows 10/11 dark DWM window border & frame styling to match the `#09090b` theme.
#[allow(dead_code)]
pub fn apply_dark_window_chrome(window: &Window) {
    set_window_dark_chrome(window, true);
}

#[allow(dead_code)]
fn format_explorer_select_arg(path: &Path) -> Option<String> {
    let raw = path.to_string_lossy();
    if raw.trim().is_empty() {
        return None;
    }
    let win_path = raw.replace('/', "\\");
    Some(format!("/select,\"{win_path}\""))
}

/// Opens Windows Explorer and selects the target file or folder.
///
/// Uses `raw_arg` because standard `.arg()` escapes embedded quotes around
/// `/select,"C:\path\file.jpg"`, which breaks `explorer.exe` argument parsing.
/// Returns the local system date formatted as `YYYY-MM-DD` (matching Electron `todayKey()`).
#[allow(dead_code)]
#[must_use]
pub fn local_today_date_key() -> String {
    // SAFETY: `GetLocalTime` writes a valid `SYSTEMTIME` struct with no preconditions.
    let st = unsafe { GetLocalTime() };
    refflow_core::date_key_from_ymd(
        i32::from(st.wYear),
        u32::from(st.wMonth),
        u32::from(st.wDay),
    )
}

/// Returns the current outer window rectangle `(x, y, width, height)` in physical screen pixels.
#[allow(dead_code)]
pub fn get_window_rect_physical(window: &Window) -> Option<(i32, i32, i32, i32)> {
    let hwnd = extract_hwnd(window)?;
    let mut rect = RECT::default();
    // SAFETY: `hwnd` is owned by the active window and `rect` is valid writable memory.
    unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    Some((
        rect.left,
        rect.top,
        (rect.right - rect.left).max(1),
        (rect.bottom - rect.top).max(1),
    ))
}

#[allow(clippy::too_many_arguments)]
fn clamp_rect_to_virtual_bounds(
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    virt_x: i32,
    virt_y: i32,
    virt_w: i32,
    virt_h: i32,
) -> (i32, i32, i32, i32) {
    let w = width.max(1);
    let h = height.max(1);
    if virt_w <= 0 || virt_h <= 0 {
        return (x, y, w, h);
    }

    let virt_right = virt_x.saturating_add(virt_w);
    let virt_bottom = virt_y.saturating_add(virt_h);
    let vis_x = MIN_VISIBLE_PX.min(w).min(virt_w);
    let vis_y = MIN_VISIBLE_PX.min(h).min(virt_h);

    let min_x = virt_x.saturating_add(vis_x).saturating_sub(w);
    let max_x = virt_right.saturating_sub(vis_x).max(min_x);
    let min_y = virt_y;
    let max_y = virt_bottom.saturating_sub(vis_y).max(min_y);

    (x.clamp(min_x, max_x), y.clamp(min_y, max_y), w, h)
}

/// Moves and resizes the window in physical screen pixels without changing z-order or focus.
#[allow(dead_code)]
pub fn set_window_rect_physical(window: &Window, x: i32, y: i32, width: i32, height: i32) -> bool {
    let Some(hwnd) = extract_hwnd(window) else {
        return false;
    };
    // SAFETY: `hwnd` belongs to the active GPUI window, and `GetSystemMetrics` has no preconditions.
    unsafe {
        if IsZoomed(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let virt_x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let virt_y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let virt_w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let virt_h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        let (cx, cy, cw, ch) =
            clamp_rect_to_virtual_bounds(x, y, width, height, virt_x, virt_y, virt_w, virt_h);
        SetWindowPos(
            hwnd,
            None,
            cx,
            cy,
            cw,
            ch,
            SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE,
        )
        .is_ok()
    }
}

/// Computes `(x, y)` in physical screen pixels to place a window in the primary work-area bottom-right corner.
#[allow(dead_code)]
pub fn work_area_bottom_right_physical(width: i32, height: i32, margin: i32) -> Option<(i32, i32)> {
    let mut rect = RECT::default();
    // SAFETY: `rect` is valid writable memory for `SPI_GETWORKAREA`.
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&raw mut rect).cast::<c_void>()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .ok()?;
    let x = (rect.right - width - margin).max(rect.left);
    let y = (rect.bottom - height - margin).max(rect.top);
    Some((x, y))
}

#[allow(dead_code)]
pub fn show_item_in_folder(path: &Path) -> bool {
    let Some(select_arg) = format_explorer_select_arg(path) else {
        return false;
    };
    Command::new("explorer.exe")
        .raw_arg(select_arg)
        .spawn()
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_select_arg_converts_forward_slashes() {
        let arg = format_explorer_select_arg(Path::new("C:/refs/pose.jpg"));
        assert_eq!(arg.as_deref(), Some(r#"/select,"C:\refs\pose.jpg""#));
    }

    #[test]
    fn explorer_select_arg_preserves_spaces_and_chinese() {
        let arg = format_explorer_select_arg(Path::new("D:/参考图 库/人体 速写 01.png"));
        assert_eq!(
            arg.as_deref(),
            Some(r#"/select,"D:\参考图 库\人体 速写 01.png""#)
        );
    }

    #[test]
    fn explorer_select_arg_keeps_backslashes() {
        let arg = format_explorer_select_arg(Path::new(r"E:\art\study.webp"));
        assert_eq!(arg.as_deref(), Some(r#"/select,"E:\art\study.webp""#));
    }

    #[test]
    fn explorer_select_arg_rejects_empty_and_whitespace() {
        assert_eq!(format_explorer_select_arg(Path::new("")), None);
        assert_eq!(format_explorer_select_arg(Path::new("   ")), None);
    }

    #[test]
    fn clamp_rect_preserves_primary_monitor_position() {
        assert_eq!(
            clamp_rect_to_virtual_bounds(120, 80, 920, 660, 0, 0, 1920, 1080),
            (120, 80, 920, 660)
        );
    }

    #[test]
    fn clamp_rect_preserves_left_secondary_monitor_negative_x() {
        assert_eq!(
            clamp_rect_to_virtual_bounds(-1910, 100, 920, 660, -1920, 0, 3840, 1080),
            (-1910, 100, 920, 660)
        );
    }

    #[test]
    fn clamp_rect_brings_disconnected_monitor_window_back_on_screen() {
        // Left secondary monitor disconnected: keep at least 120px visible on primary.
        assert_eq!(
            clamp_rect_to_virtual_bounds(-1910, 100, 920, 660, 0, 0, 1920, 1080),
            (-800, 100, 920, 660)
        );
        // Right secondary monitor disconnected: keep at least 120px visible on primary.
        assert_eq!(
            clamp_rect_to_virtual_bounds(2400, 100, 920, 660, 0, 0, 1920, 1080),
            (1800, 100, 920, 660)
        );
        // Top secondary monitor disconnected: keep title bar inside top edge.
        assert_eq!(
            clamp_rect_to_virtual_bounds(200, -900, 920, 660, 0, 0, 1920, 1080),
            (200, 0, 920, 660)
        );
    }
}

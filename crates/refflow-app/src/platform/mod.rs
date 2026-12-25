// Wired into Library / Player right-click menus in M3–M5.
#[allow(dead_code)]
pub mod clipboard;
#[cfg(target_os = "windows")]
mod windows;

#[allow(unused_imports)]
pub use self::clipboard::{ClipboardError, copy_image_file_to_clipboard, copy_rgba_to_clipboard};
#[cfg(target_os = "windows")]
pub use self::windows::*;

#[cfg(not(target_os = "windows"))]
pub struct SingleInstanceGuard;

#[cfg(not(target_os = "windows"))]
pub fn acquire_single_instance(_window_title: &str) -> Option<SingleInstanceGuard> {
    Some(SingleInstanceGuard)
}

#[cfg(not(target_os = "windows"))]
pub fn set_window_always_on_top(_window: &gpui::Window, _always_on_top: bool) -> bool {
    false
}

#[cfg(not(target_os = "windows"))]
pub fn set_window_dark_chrome(_window: &gpui::Window, _dark: bool) {}

#[cfg(not(target_os = "windows"))]
pub fn apply_dark_window_chrome(_window: &gpui::Window) {}

#[cfg(not(target_os = "windows"))]
pub fn show_item_in_folder(_path: &std::path::Path) -> bool {
    false
}

#[cfg(not(target_os = "windows"))]
#[must_use]
pub fn local_today_date_key() -> String {
    refflow_core::today_date_key_utc()
}

#[cfg(not(target_os = "windows"))]
pub fn get_window_rect_physical(_window: &gpui::Window) -> Option<(i32, i32, i32, i32)> {
    None
}

#[cfg(not(target_os = "windows"))]
pub fn set_window_rect_physical(
    _window: &gpui::Window,
    _x: i32,
    _y: i32,
    _width: i32,
    _height: i32,
) -> bool {
    false
}

#[cfg(not(target_os = "windows"))]
pub fn work_area_bottom_right_physical(
    _width: i32,
    _height: i32,
    _margin: i32,
) -> Option<(i32, i32)> {
    None
}

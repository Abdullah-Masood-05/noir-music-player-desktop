//! Tints the native Windows title bar to match the app's header, so the top
//! of the window isn't a grey strip above the red. Uses Windows 11's caption
//! colour; older Windows keeps its default bar. Elsewhere this does nothing.

use gpui_kit::Window;

/// The header's top colour over the window background, as 0xRRGGBB.
const DARK_CAPTION: u32 = 0x411616;
const DARK_TEXT: u32 = 0xFFFFFF;
const LIGHT_CAPTION: u32 = 0xF5D0CF;
const LIGHT_TEXT: u32 = 0x1A1A1A;

#[cfg(windows)]
pub fn tint(window: &Window, light: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    };

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = win32.hwnd.get() as windows_sys::Win32::Foundation::HWND;
    let (caption, text) = if light {
        (LIGHT_CAPTION, LIGHT_TEXT)
    } else {
        (DARK_CAPTION, DARK_TEXT)
    };
    let dark: i32 = i32::from(!light);
    let caption = colorref(caption);
    let text = colorref(text);
    // SAFETY: `hwnd` is this window's live handle, and each value is a
    // 4-byte attribute of the size passed. Failures (older Windows) are
    // ignored and leave the default title bar.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&raw const dark).cast(),
            4,
        );
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR as u32,
            (&raw const caption).cast(),
            4,
        );
        DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR as u32, (&raw const text).cast(), 4);
    }
}

#[cfg(not(windows))]
pub fn tint(_window: &Window, _light: bool) {}

/// 0xRRGGBB to Windows' 0x00BBGGRR.
#[cfg_attr(not(windows), allow(dead_code))]
fn colorref(rgb: u32) -> u32 {
    ((rgb & 0xFF) << 16) | (rgb & 0xFF00) | ((rgb >> 16) & 0xFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_swapped_into_bgr_order() {
        assert_eq!(colorref(0x411616), 0x161641);
        assert_eq!(colorref(0x123456), 0x563412);
    }

    #[test]
    fn captions_differ_by_theme() {
        assert_ne!(DARK_CAPTION, LIGHT_CAPTION);
        assert_ne!(DARK_TEXT, LIGHT_TEXT);
    }
}

//! Tints the native Windows title bar a deep red that sits with the app's
//! dark chrome instead of Windows' grey. Uses Windows 11's caption
//! colour; older Windows keeps its default bar. Elsewhere this does nothing.

// The colours are only applied on Windows.
#![cfg_attr(not(windows), allow(dead_code))]

use gpui_kit::Window;

/// A deep oxblood: dark enough to sit with the near-black sidebar under the
/// bar's left end, with enough red that the header's glow below continues it.
/// A saturated red here would be the loudest thing at the window's edge.
const DARK_CAPTION: u32 = 0x1A0C0D;
/// Soft white rather than pure white, so the title doesn't glare.
const DARK_TEXT: u32 = 0xE6E6EA;
/// The light window background with a faint warm tint.
const LIGHT_CAPTION: u32 = 0xFBF0F0;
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
fn colorref(rgb: u32) -> u32 {
    ((rgb & 0xFF) << 16) | (rgb & 0xFF00) | ((rgb >> 16) & 0xFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_swapped_into_bgr_order() {
        assert_eq!(colorref(0x1A0C0D), 0x0D0C1A);
        assert_eq!(colorref(0x123456), 0x563412);
    }

    #[test]
    fn captions_differ_by_theme() {
        assert_ne!(DARK_CAPTION, LIGHT_CAPTION);
        assert_ne!(DARK_TEXT, LIGHT_TEXT);
    }
}

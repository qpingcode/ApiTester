//! Remembers the window's size, position and maximized state between launches (`window.json`).
//!
//! On Windows this is the window *placement*: the restored (normal) rectangle plus whether the
//! window was maximized. Reading it on exit gives the right normal size even while maximized,
//! and `SetWindowPlacement` keeps a restored window on a connected monitor.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tao::window::Window;

const FILE: &str = "window.json";

/// The normal (not maximized) window rectangle in physical pixels, Windows workspace coordinates.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Bounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct WindowState {
    pub bounds: Bounds,
    pub maximized: bool,
}

pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE)
}

pub fn load(file: &Path) -> Option<WindowState> {
    let state: WindowState = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let b = state.bounds;
    (b.right > b.left && b.bottom > b.top).then_some(state)
}

pub fn save(file: &Path, state: &WindowState) {
    if let Ok(json) = serde_json::to_vec_pretty(state) {
        let _ = std::fs::write(file, json);
    }
}

/// Restores a saved placement; the window should still be hidden, so it shows up in place.
#[cfg(windows)]
pub fn restore(window: &Window, state: &WindowState) {
    use tao::platform::windows::WindowExtWindows;
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SW_SHOWMAXIMIZED, SW_SHOWNORMAL, SetWindowPlacement, WINDOWPLACEMENT};
    let b = state.bounds;
    let placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        flags: 0,
        showCmd: (if state.maximized { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL }) as u32,
        ptMinPosition: POINT { x: -1, y: -1 },
        ptMaxPosition: POINT { x: -1, y: -1 },
        rcNormalPosition: RECT { left: b.left, top: b.top, right: b.right, bottom: b.bottom },
    };
    // SAFETY: the handle belongs to a live window and `placement` is a fully initialized struct.
    unsafe { SetWindowPlacement(window.hwnd() as _, &placement) };
}

/// The current placement: the normal rectangle even while maximized or minimized.
#[cfg(windows)]
pub fn capture(window: &Window) -> Option<WindowState> {
    use tao::platform::windows::WindowExtWindows;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowPlacement, SW_SHOWMAXIMIZED, WINDOWPLACEMENT};
    // SAFETY: WINDOWPLACEMENT is plain data, so all-zero is a valid value to fill in.
    let mut placement: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
    placement.length = size_of::<WINDOWPLACEMENT>() as u32;
    // SAFETY: the handle belongs to a live window and `placement.length` is set as required.
    if unsafe { GetWindowPlacement(window.hwnd() as _, &mut placement) } == 0 {
        return None;
    }
    let r = placement.rcNormalPosition;
    // A window closed while minimized comes back normal, unless it had been maximized before.
    let maximized = placement.showCmd == SW_SHOWMAXIMIZED as u32 || window.is_maximized();
    Some(WindowState { bounds: Bounds { left: r.left, top: r.top, right: r.right, bottom: r.bottom }, maximized })
}

#[cfg(not(windows))]
pub fn restore(window: &Window, state: &WindowState) {
    use tao::dpi::{PhysicalPosition, PhysicalSize};
    let b = state.bounds;
    window.set_outer_position(PhysicalPosition::new(b.left, b.top));
    window.set_inner_size(PhysicalSize::new((b.right - b.left) as u32, (b.bottom - b.top) as u32));
    window.set_maximized(state.maximized);
}

#[cfg(not(windows))]
pub fn capture(window: &Window) -> Option<WindowState> {
    let position = window.outer_position().ok()?;
    let size = window.outer_size();
    Some(WindowState {
        bounds: Bounds {
            left: position.x,
            top: position.y,
            right: position.x + size.width as i32,
            bottom: position.y + size.height as i32,
        },
        maximized: window.is_maximized(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_rejects_missing_bad_or_empty_files() {
        let directory = std::env::temp_dir().join(format!("api-tester-window-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&directory).unwrap();
        let file = path(&directory);
        assert_eq!(load(&file), None);
        let state = WindowState { bounds: Bounds { left: 10, top: 20, right: 910, bottom: 620 }, maximized: true };
        save(&file, &state);
        assert_eq!(load(&file), Some(state));
        std::fs::write(&file, "not json").unwrap();
        assert_eq!(load(&file), None);
        save(&file, &WindowState { bounds: Bounds { left: 0, top: 0, right: 0, bottom: 0 }, maximized: false });
        assert_eq!(load(&file), None);
        std::fs::remove_dir_all(&directory).unwrap();
    }
}

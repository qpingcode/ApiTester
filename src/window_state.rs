//! Remembers the window's size, position and maximized state between launches (`window.json`).
//! Sizes and positions are logical pixels, so they survive a change of display scaling.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event_loop::EventLoopWindowTarget;
use tao::window::{Window, WindowBuilder};

const FILE: &str = "window.json";
/// How much of the title bar must lie on a monitor for a saved position to be reused.
const VISIBLE_MARGIN: f64 = 48.0;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct WindowState {
    /// The last size and position while neither maximized nor minimized.
    pub bounds: Option<Bounds>,
    pub maximized: bool,
}

pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE)
}

pub fn load(file: &Path) -> WindowState {
    std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

pub fn save(file: &Path, state: &WindowState) {
    if let Ok(json) = serde_json::to_vec_pretty(state) {
        let _ = std::fs::write(file, json);
    }
}

/// Applies the saved size, and the saved position when it is still on a connected monitor.
pub fn apply<T>(builder: WindowBuilder, state: &WindowState, target: &EventLoopWindowTarget<T>, minimum: (f64, f64)) -> WindowBuilder {
    let Some(bounds) = state.bounds else { return builder.with_maximized(state.maximized) };
    let size = LogicalSize::new(bounds.width.max(minimum.0), bounds.height.max(minimum.1));
    let mut builder = builder.with_inner_size(size).with_maximized(state.maximized);
    if on_screen(&bounds, target) {
        builder = builder.with_position(LogicalPosition::new(bounds.x, bounds.y));
    }
    builder
}

fn on_screen<T>(bounds: &Bounds, target: &EventLoopWindowTarget<T>) -> bool {
    target.available_monitors().any(|monitor| {
        let scale = monitor.scale_factor();
        let origin = monitor.position().to_logical::<f64>(scale);
        let size = monitor.size().to_logical::<f64>(scale);
        let (left, top) = (bounds.x + VISIBLE_MARGIN, bounds.y + VISIBLE_MARGIN / 2.0);
        left >= origin.x && left <= origin.x + size.width && top >= origin.y && top <= origin.y + size.height
    })
}

/// The window's current bounds, or `None` while maximized or minimized (those are not restorable sizes).
pub fn current_bounds(window: &Window) -> Option<Bounds> {
    if window.is_maximized() || window.is_minimized() {
        return None;
    }
    let scale = window.scale_factor();
    let position = window.outer_position().ok()?.to_logical::<f64>(scale);
    let size = window.inner_size().to_logical::<f64>(scale);
    (size.width > 0.0 && size.height > 0.0).then_some(Bounds { x: position.x, y: position.y, width: size.width, height: size.height })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_tolerates_missing_or_bad_files() {
        let directory = std::env::temp_dir().join(format!("api-tester-window-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&directory).unwrap();
        let file = path(&directory);
        assert_eq!(load(&file), WindowState::default());
        let state = WindowState { bounds: Some(Bounds { x: 10.0, y: 20.0, width: 900.0, height: 600.0 }), maximized: true };
        save(&file, &state);
        assert_eq!(load(&file), state);
        std::fs::write(&file, "not json").unwrap();
        assert_eq!(load(&file), WindowState::default());
        std::fs::remove_dir_all(&directory).unwrap();
    }
}

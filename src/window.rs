//! The desktop window: a frameless WebView2 (wry) view of the local server. The page draws its
//! own title bar and sends window commands (drag, minimize, maximize, close) over wry's IPC.

use std::path::Path;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Window, WindowBuilder};
use wry::{WebContext, WebView, WebViewBuilder};

use crate::window_state::{self, WindowState};

const TITLE: &str = "API Tester";
const WIDTH: f64 = 1280.0;
const HEIGHT: f64 = 820.0;
const MINIMUM_WIDTH: f64 = 720.0;
const MINIMUM_HEIGHT: f64 = 480.0;
/// The page's hook for window state; see web/src/bus/WindowControls.vue.
const STATE_HOOK: &str = "window.__apiTesterWindowState";

/// A window command from the page's title bar.
#[derive(Debug, Clone, Copy)]
enum Command {
    Drag,
    Minimize,
    ToggleMaximize,
    Close,
    QueryState,
}

impl Command {
    fn parse(message: &str) -> Option<Self> {
        Some(match message {
            "drag" => Self::Drag,
            "minimize" => Self::Minimize,
            "toggle-maximize" => Self::ToggleMaximize,
            "close" => Self::Close,
            "state" => Self::QueryState,
            _ => return None,
        })
    }
}

/// Opens the window and runs the event loop until it is closed. Never returns.
pub fn run(url: &str, data_dir: &Path) -> anyhow::Result<()> {
    let event_loop = EventLoopBuilder::<Command>::with_user_event().build();
    let state_file = window_state::path(data_dir);
    let mut state = window_state::load(&state_file);
    let builder = WindowBuilder::new();
    #[cfg(windows)]
    let builder = with_windows_frame(builder);
    let builder = builder
        .with_title(TITLE)
        .with_decorations(false)
        .with_inner_size(LogicalSize::new(WIDTH, HEIGHT))
        .with_min_inner_size(LogicalSize::new(MINIMUM_WIDTH, MINIMUM_HEIGHT));
    let window = window_state::apply(builder, &state, &event_loop, (MINIMUM_WIDTH, MINIMUM_HEIGHT)).build(&event_loop)?;
    // Keep WebView2's profile beside the app data instead of next to the executable.
    let mut context = WebContext::new(Some(data_dir.join("webview")));
    let proxy = event_loop.create_proxy();
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(url)
        .with_ipc_handler(move |request| {
            if let Some(command) = Command::parse(request.body()) {
                let _ = proxy.send_event(command);
            }
        })
        .build(&window)?;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        let exit = match event {
            Event::UserEvent(command) => handle(command, &window, &webview),
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => {
                track(&mut state, &window);
                report_state(&window, &webview);
                false
            }
            Event::WindowEvent { event: WindowEvent::Moved(_), .. } => {
                track(&mut state, &window);
                false
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => true,
            _ => false,
        };
        if exit {
            track(&mut state, &window);
            window_state::save(&state_file, &state);
            *control_flow = ControlFlow::Exit;
        }
    })
}

/// Records the maximized flag and, while the window has a normal size, its bounds.
fn track(state: &mut WindowState, window: &Window) {
    if window.is_minimized() {
        return;
    }
    state.maximized = window.is_maximized();
    if let Some(bounds) = window_state::current_bounds(window) {
        state.bounds = Some(bounds);
    }
}

/// Applies a command; returns true when the app should exit.
fn handle(command: Command, window: &Window, webview: &WebView) -> bool {
    match command {
        Command::Drag => {
            let _ = window.drag_window();
        }
        Command::Minimize => window.set_minimized(true),
        Command::ToggleMaximize => window.set_maximized(!window.is_maximized()),
        Command::Close => return true,
        Command::QueryState => report_state(window, webview),
    }
    false
}

/// Tells the page whether the window is maximized, so it can show the restore icon.
fn report_state(window: &Window, webview: &WebView) {
    let script = format!("{STATE_HOOK}?.({{maximized: {}}})", window.is_maximized());
    let _ = webview.evaluate_script(&script);
}

/// The embedded icon for the taskbar and Alt+Tab, plus the native shadow and rounded corners
/// that a frameless window would otherwise lose.
#[cfg(windows)]
fn with_windows_frame(builder: WindowBuilder) -> WindowBuilder {
    use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows};
    use tao::window::Icon;
    const ICON_RESOURCE_ID: u16 = 1;
    let builder = builder.with_undecorated_shadow(true);
    let (Ok(small), Ok(large)) = (Icon::from_resource(ICON_RESOURCE_ID, None), Icon::from_resource(ICON_RESOURCE_ID, None)) else {
        return builder;
    };
    builder.with_window_icon(Some(small)).with_taskbar_icon(Some(large))
}

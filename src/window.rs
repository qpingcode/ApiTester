//! The desktop window: a WebView2 (wry) view of the local server.

use std::path::Path;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::WindowBuilder;
use wry::{WebContext, WebViewBuilder};

const TITLE: &str = "API Tester";
const WIDTH: f64 = 1280.0;
const HEIGHT: f64 = 820.0;
const MINIMUM_WIDTH: f64 = 720.0;
const MINIMUM_HEIGHT: f64 = 480.0;

/// Opens the window and runs the event loop until it is closed. Never returns.
pub fn run(url: &str, data_dir: &Path) -> anyhow::Result<()> {
    let event_loop = EventLoop::new();
    let builder = WindowBuilder::new();
    #[cfg(windows)]
    let builder = with_icon(builder);
    let window = builder
        .with_title(TITLE)
        .with_inner_size(LogicalSize::new(WIDTH, HEIGHT))
        .with_min_inner_size(LogicalSize::new(MINIMUM_WIDTH, MINIMUM_HEIGHT))
        .build(&event_loop)?;
    // Keep WebView2's profile beside the app data instead of next to the executable.
    let mut context = WebContext::new(Some(data_dir.join("webview")));
    let webview = WebViewBuilder::new_with_web_context(&mut context).with_url(url).build(&window)?;
    event_loop.run(move |event, _, control_flow| {
        let _keep_alive = (&window, &webview);
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
            *control_flow = ControlFlow::Exit;
        }
    })
}

/// Uses the icon embedded by build.rs for the title bar and the taskbar.
#[cfg(windows)]
fn with_icon(builder: WindowBuilder) -> WindowBuilder {
    use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows};
    use tao::window::Icon;
    const ICON_RESOURCE_ID: u16 = 1;
    let (Ok(small), Ok(large)) = (Icon::from_resource(ICON_RESOURCE_ID, None), Icon::from_resource(ICON_RESOURCE_ID, None)) else {
        return builder;
    };
    builder.with_window_icon(Some(small)).with_taskbar_icon(Some(large))
}

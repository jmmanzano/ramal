// No console window behind the app on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::atomic::Ordering;

#[cfg(target_os = "linux")]
use std::os::unix::fs::FileTypeExt as _;

use ramal::app;

fn main() -> eframe::Result {
    // Started by ssh to ask the user something (see `askpass`): ask the window and exit.
    if let Some(code) = ramal::askpass::run_if_asked() {
        std::process::exit(code);
    }
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Ramal")
            // Matches ramal.desktop, so Linux desktops show its icon and group its windows.
            .with_app_id("ramal")
            .with_inner_size([1400.0, 860.0])
            .with_min_inner_size([800.0, 500.0])
            .with_icon(app::window_icon()),
        // Runs after eframe restored the last session's size and position.
        window_builder: Some(Box::new(|builder| {
            if cfg!(windows) && builder.maximized == Some(true) {
                app::MAXIMIZE_WHEN_SHOWN.store(true, Ordering::Relaxed);
                builder.with_maximized(false)
            } else {
                builder
            }
        })),
        ..Default::default()
    };
    #[cfg(target_os = "linux")]
    if prefer_wslg_x11(
        std::path::Path::new("/mnt/wslg/versions.txt").is_file()
            && std::fs::metadata("/tmp/.X11-unix/X0")
                .is_ok_and(|metadata| metadata.file_type().is_socket()),
        std::env::var("DISPLAY").as_deref().ok(),
        std::env::var_os("RAMAL_WSLG_WAYLAND").as_deref() == Some(std::ffi::OsStr::new("1")),
    ) {
        use winit::platform::x11::EventLoopBuilderExtX11 as _;

        // WSLg manages title-bar clicks and reads the embedded window icon on XWayland.
        options.event_loop_builder = Some(Box::new(|builder| {
            builder.with_x11();
        }));
    }

    // Enumerating OpenGL adapters can crash inside older Windows graphics drivers.
    // Use DirectX 12 by default, while allowing an explicit wgpu backend override.
    #[cfg(target_os = "windows")]
    if std::env::var_os("WGPU_BACKEND").is_none()
        && let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup
    {
        setup.instance_descriptor.backends = eframe::wgpu::Backends::DX12;
    }
    eframe::run_native(
        "ramal",
        options,
        Box::new(|cc| {
            let open_arg = std::env::args_os().nth(1).map(std::path::PathBuf::from);
            Ok(Box::new(app::App::new(cc, open_arg)))
        }),
    )
}

#[cfg(target_os = "linux")]
fn prefer_wslg_x11(wslg_x11_available: bool, display: Option<&str>, prefer_wayland: bool) -> bool {
    wslg_x11_available && matches!(display, Some(":0" | ":0.0")) && !prefer_wayland
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::prefer_wslg_x11;

    #[test]
    fn x11_is_preferred_only_for_the_wslg_display() {
        assert!(prefer_wslg_x11(true, Some(":0"), false));
        assert!(prefer_wslg_x11(true, Some(":0.0"), false));
        assert!(!prefer_wslg_x11(false, Some(":0"), false));
        assert!(!prefer_wslg_x11(true, None, false));
        assert!(!prefer_wslg_x11(true, Some("localhost:10.0"), false));
        assert!(!prefer_wslg_x11(true, Some(":1"), false));
        assert!(!prefer_wslg_x11(true, Some(":0"), true));
    }
}

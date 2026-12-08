//! Windows 系统托盘常驻：支持左键呼出主窗口、右键快捷连接/断开/打开浏览器/彻底退出。

use tauri::{
    image::Image,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};

use crate::{commands, state::AppState, types::TorState};

const MENU_SHOW: &str = "tray_show";
const MENU_CONNECT: &str = "tray_connect";
const MENU_ROTATE: &str = "tray_rotate";
const MENU_DISCONNECT: &str = "tray_disconnect";
const MENU_BROWSER: &str = "tray_browser";
const MENU_QUIT: &str = "tray_quit";

pub fn show_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

pub fn init(app: &tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, MENU_SHOW, "Show TorFlow", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let connect = MenuItem::with_id(app, MENU_CONNECT, "Connect to Tor", true, None::<&str>)?;
    let rotate = MenuItem::with_id(app, MENU_ROTATE, "New Exit (0ms Switch)", true, None::<&str>)?;
    let disconnect = MenuItem::with_id(app, MENU_DISCONNECT, "Disconnect", true, None::<&str>)?;
    let browser = MenuItem::with_id(app, MENU_BROWSER, "Open Private Browser", true, None::<&str>)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, MENU_QUIT, "Quit TorFlow", true, None::<&str>)?;

    let menu = Menu::with_items(app, &[&show, &sep1, &connect, &rotate, &disconnect, &browser, &sep2, &quit])?;

    let mut builder = TrayIconBuilder::with_id("torflow-tray")
        .menu(&menu)
        .tooltip("TorFlow - Arti Tor Client")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            MENU_SHOW => show_main_window(app),
            MENU_CONNECT => {
                let h = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = commands::start_internal(&h, true).await {
                        let st = h.state::<AppState>();
                        st.logs.error(format!("Tray connect failed: {e}"));
                    }
                });
            }
            MENU_ROTATE => {
                let h = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = commands::rotate_circuit(h.clone()).await {
                        let st = h.state::<AppState>();
                        st.logs.error(format!("Tray exit rotation failed: {e}"));
                    }
                });
            }
            MENU_DISCONNECT => {
                if let Err(e) = commands::stop_internal(app) {
                    let st = app.state::<AppState>();
                    st.logs.error(format!("Tray disconnect failed: {e}"));
                }
            }
            MENU_BROWSER => {
                let h = app.clone();
                tauri::async_runtime::spawn(async move {
                    let st = h.state::<AppState>();
                    let settings = st.settings_clone();
                    let running = st.proxy.lock().map(|g| g.is_some()).unwrap_or(false);
                    if !running {
                        st.logs.warn("Connect to Tor before launching the private browser from tray");
                        show_main_window(&h);
                        return;
                    }
                    let profile_dir = st.paths.root.join("browser-profile");
                    let _ = std::fs::create_dir_all(&profile_dir);
                    let port = settings.proxy_port;
                    let res = tokio::task::spawn_blocking(move || {
                        crate::browser::open_tor_browser(port, &profile_dir)
                    })
                    .await;
                    match res {
                        Ok(Ok(())) => st.logs.info("Private browser launched from tray"),
                        Ok(Err(e)) => st.logs.error(format!("Failed to open browser: {e}")),
                        Err(e) => st.logs.error(format!("Browser launch task failed: {e}")),
                    }
                });
            }
            MENU_QUIT => {
                crate::shutdown(app);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(win) = app.get_webview_window("main") {
                    if win.is_visible().unwrap_or(false) {
                        let _ = win.hide();
                    } else {
                        show_main_window(app);
                    }
                }
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(with_status_badge(icon, TorState::Stopped));
    }
    builder.build(app)?;
    Ok(())
}

/// 根据当前 Tor 连接状态动态更新托盘图标右下角状态灯与鼠标悬停提示。
pub fn sync_status(app: &AppHandle, state: TorState, exit_ip: Option<&str>) {
    let Some(tray) = app.tray_by_id("torflow-tray") else {
        return;
    };
    if let Some(base) = app.default_window_icon() {
        let _ = tray.set_icon(Some(with_status_badge(base, state)));
    }
    let tip = match state {
        TorState::Connected => match exit_ip {
            Some(ip) if !ip.is_empty() => format!("TorFlow v{} · Protected (Exit {ip})", env!("CARGO_PKG_VERSION")),
            _ => format!("TorFlow v{} · Connected to Tor", env!("CARGO_PKG_VERSION")),
        },
        TorState::Starting | TorState::Bootstrapping => {
            format!("TorFlow v{} · Bootstrapping Tor circuit…", env!("CARGO_PKG_VERSION"))
        }
        TorState::Failed => format!("TorFlow v{} · Connection Failed (Direct fallback blocked)", env!("CARGO_PKG_VERSION")),
        TorState::Stopped => format!("TorFlow v{} · Disconnected", env!("CARGO_PKG_VERSION")),
    };
    let _ = tray.set_tooltip(Some(tip));
}

/// 在托盘底图右下角合成高对比度状态指示圆点（翡翠绿/北欧金/珊瑚红/暗灰）。
fn with_status_badge(base: &Image<'_>, state: TorState) -> Image<'static> {
    let w = base.width();
    let h = base.height();
    let mut rgba = base.rgba().to_vec();
    if w < 8 || h < 8 || rgba.len() != (w * h * 4) as usize {
        return Image::new_owned(rgba, w, h);
    }

    let color: [u8; 3] = match state {
        TorState::Connected => [0x34, 0xD3, 0x99],                     // 翡翠绿
        TorState::Starting | TorState::Bootstrapping => [0xF0, 0xB9, 0x3A], // 北欧金
        TorState::Failed => [0xE3, 0x40, 0x39],                        // 珊瑚红
        TorState::Stopped => [0x64, 0x74, 0x8B],                       // 暗石板灰
    };

    let radius = (w.min(h) as f32 * 0.22).max(3.0);
    let border = (radius * 0.34).max(1.2);
    let cx = w as f32 - radius - border - 0.5;
    let cy = h as f32 - radius - border - 0.5;
    let outer_r = radius + border;

    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist <= outer_r + 0.6 {
                let idx = ((y * w + x) * 4) as usize;
                let (sr, sg, sb, sa) = if dist <= radius - 0.5 {
                    (color[0], color[1], color[2], 1.0_f32)
                } else if dist <= radius + 0.5 {
                    let t = (dist - (radius - 0.5)).clamp(0.0, 1.0);
                    let r = (color[0] as f32 * (1.0 - t) + 12.0 * t) as u8;
                    let g = (color[1] as f32 * (1.0 - t) + 14.0 * t) as u8;
                    let b = (color[2] as f32 * (1.0 - t) + 26.0 * t) as u8;
                    (r, g, b, 1.0_f32)
                } else {
                    let alpha = (1.0 - (dist - outer_r).max(0.0) / 0.6).clamp(0.0, 1.0);
                    (12u8, 14u8, 26u8, alpha)
                };
                if sa >= 0.99 {
                    rgba[idx] = sr;
                    rgba[idx + 1] = sg;
                    rgba[idx + 2] = sb;
                    rgba[idx + 3] = 255;
                } else if sa > 0.0 {
                    let inv = 1.0 - sa;
                    rgba[idx] = (sr as f32 * sa + rgba[idx] as f32 * inv) as u8;
                    rgba[idx + 1] = (sg as f32 * sa + rgba[idx + 1] as f32 * inv) as u8;
                    rgba[idx + 2] = (sb as f32 * sa + rgba[idx + 2] as f32 * inv) as u8;
                    rgba[idx + 3] = ((sa + (rgba[idx + 3] as f32 / 255.0) * inv).min(1.0) * 255.0) as u8;
                }
            }
        }
    }
    Image::new_owned(rgba, w, h)
}

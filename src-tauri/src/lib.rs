//! TorFlow 核心库：模块化组织 Arti 管理、SOCKS5 代理、监控与性能测试。

mod arti;
mod browser;
mod commands;
mod config;
mod database;
mod diag;
mod logging;
mod monitor;
mod perf;
mod proxy;
mod single_instance;
mod state;
mod sysproxy;
mod tray;
mod types;

use std::sync::{atomic::AtomicBool, atomic::AtomicU32, Arc, Mutex, OnceLock};

use tauri::Manager;

use crate::{
    arti::ArtiManager,
    config::Paths,
    database::Db,
    logging::LogBuffer,
    state::AppState,
    types::StatusSnapshot,
};

pub fn run() {
    // V2.2 单实例守卫：若已有主实例常驻托盘，则唤醒主窗口并优雅退出，彻底杜绝 9150 端口冲突。
    let Some(instance_guard) =
        single_instance::SingleInstanceGuard::acquire_or_wake(single_instance::DEFAULT_LOCK_PORT)
    else {
        return;
    };

    let paths = match Paths::init() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("TorFlow 初始化失败：{e}");
            std::process::exit(1);
        }
    };
    let settings = config::load_settings(&paths.config);
    let log_guard = logging::init(&paths, &settings.log_level);
    let logs = Arc::new(LogBuffer::default());
    let db = match Db::open(&paths.db) {
        Ok(db) => db,
        Err(e) => {
            eprintln!("TorFlow 数据库初始化失败：{e}");
            std::process::exit(1);
        }
    };

    let initial_status = StatusSnapshot {
        proxy_address: format!("{}:{}", settings.proxy_host, settings.proxy_port),
        arti_socks_address: format!("127.0.0.1:{}", settings.arti_socks_port),
        auto_reconnect: settings.auto_reconnect,
        direct_fallback_blocked: true,
        portable_mode: paths.portable,
        data_dir: paths.root.to_string_lossy().to_string(),
        ..Default::default()
    };

    let arti = ArtiManager::new(&paths);
    let state = AppState {
        settings: Mutex::new(settings),
        paths,
        arti: Mutex::new(arti),
        proxy: Mutex::new(None),
        logs,
        db,
        status: Mutex::new(initial_status),
        latest_stats: Mutex::new(Default::default()),
        perf_running: Arc::new(AtomicBool::new(false)),
        reconnect_attempts: AtomicU32::new(0),
        restarting: AtomicBool::new(false),
        app_handle: OnceLock::new(),
        _log_guard: Mutex::new(log_guard),
        sysproxy_active: AtomicBool::new(false),
        sysproxy_prev: Mutex::new(None),
    };

    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            commands::save_settings,
            commands::list_perf_profiles,
            commands::apply_perf_profile,
            commands::start_arti,
            commands::stop_arti,
            commands::restart_arti,
            commands::rotate_circuit,
            commands::get_status,
            commands::get_stats,
            commands::clear_exit_quarantine,
            commands::get_logs,
            commands::export_logs,
            commands::test_connection,
            commands::run_perf,
            commands::get_perf_history,
            commands::clear_perf_history,
            commands::security_audit,
            commands::diagnose_link,
            commands::check_port,
            commands::open_data_dir,
            commands::set_system_proxy,
            commands::get_system_proxy,
            commands::open_tor_browser
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            instance_guard.spawn_wake_listener(handle.clone());
            {
                let st = app.state::<AppState>();
                st.logs.attach(handle.clone());
                let _ = st.app_handle.set(handle.clone());
                if st.paths.portable {
                    st.logs.info(format!(
                        "TorFlow started (Portable Mode, data dir: {})",
                        st.paths.root.display()
                    ));
                } else {
                    st.logs.info("TorFlow started");
                }
                st.db.insert_event("app_start", env!("CARGO_PKG_VERSION"));
            }
            monitor::spawn(handle.clone());
            if let Err(e) = tray::init(app) {
                let st = app.state::<AppState>();
                st.logs.warn(format!("Failed to initialize system tray: {e}"));
            }

            let settings = app.state::<AppState>().settings_clone();
            if settings.start_minimized {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.hide();
                }
            }
            if settings.auto_start {
                let h = handle.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = commands::start_internal(&h, true).await {
                        let st = h.state::<AppState>();
                        st.logs.error(format!("Auto-connect failed: {e}"));
                    }
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // 关闭窗口时缩入系统托盘保持 Tor 链路运行；从托盘点「退出 TorFlow」才会真正退出。
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .build(tauri::generate_context!())
        .expect("构建 TorFlow 应用失败")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                shutdown(app);
            }
        });
}

/// 退出时先恢复系统代理、再关代理、最后停 Arti，避免留下孤儿进程、占用端口或断网。
pub(crate) fn shutdown(app: &tauri::AppHandle) {
    let st = app.state::<AppState>();
    st.restore_system_proxy();
    if let Ok(mut guard) = st.proxy.lock() {
        if let Some(mut handle) = guard.take() {
            handle.stop();
        }
    }
    if let Ok(mut arti) = st.arti.lock() {
        let _ = arti.stop();
    };
}

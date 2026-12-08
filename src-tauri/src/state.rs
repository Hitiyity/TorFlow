//! 应用全局状态。

use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    Arc, Mutex, OnceLock,
};

use tauri::{AppHandle, Emitter};

use crate::{
    arti::ArtiManager,
    config::Paths,
    database::Db,
    logging::LogBuffer,
    proxy::ProxyHandle,
    types::{Settings, StatsSnapshot, StatusSnapshot, TorState},
};

pub struct AppState {
    pub settings: Mutex<Settings>,
    pub paths: Paths,
    pub arti: Mutex<ArtiManager>,
    pub proxy: Mutex<Option<ProxyHandle>>,
    pub logs: Arc<LogBuffer>,
    pub db: Db,
    pub status: Mutex<StatusSnapshot>,
    pub latest_stats: Mutex<StatsSnapshot>,
    pub perf_running: Arc<AtomicBool>,
    pub reconnect_attempts: AtomicU32,
    pub restarting: AtomicBool,
    pub app_handle: OnceLock<AppHandle>,
    pub _log_guard: Mutex<Option<tracing_appender::non_blocking::WorkerGuard>>,
    /// TorFlow 是否已开启系统代理（用于退出/停止时恢复）。
    pub sysproxy_active: AtomicBool,
    /// 开启系统代理前的原始 (ProxyEnable, ProxyServer)，用于恢复用户原设置。
    pub sysproxy_prev: Mutex<Option<(u32, String)>>,
}

impl AppState {
    pub fn settings_clone(&self) -> Settings {
        self.settings.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn emit_status(&self) {
        if let Some(app) = self.app_handle.get() {
            let snap = self.status.lock().map(|g| g.clone()).unwrap_or_default();
            let _ = app.emit("torflow://status", &snap);
        }
    }

    pub fn set_state(&self, state: TorState, stage: impl Into<String>) {
        {
            let settings = self.settings_clone();
            let mut s = match self.status.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            s.state = state;
            s.state_label = state.label().to_string();
            s.stage_text = stage.into();
            s.auto_reconnect = settings.auto_reconnect;
            s.proxy_address = format!("{}:{}", settings.proxy_host, settings.proxy_port);
            s.arti_socks_address = format!("127.0.0.1:{}", settings.arti_socks_port);
            s.direct_fallback_blocked = true;
            if matches!(state, TorState::Stopped) {
                s.pid = None;
                s.exit_ip = None;
                s.bootstrap_percent = None;
                s.started_at = None;
                s.uptime_secs = 0;
            }
        }
        self.emit_status();
    }

    pub fn update_status<F: FnOnce(&mut StatusSnapshot)>(&self, f: F) {
        if let Ok(mut s) = self.status.lock() {
            f(&mut s);
        }
        self.emit_status();
    }

    pub fn reset_reconnect(&self) {
        self.reconnect_attempts.store(0, Ordering::Relaxed);
    }

    pub fn next_reconnect_attempt(&self) -> u32 {
        self.reconnect_attempts.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// 若 TorFlow 曾开启系统代理，恢复用户原设置；停止/退出时调用，避免断网。
    pub fn restore_system_proxy(&self) {
        if !self.sysproxy_active.load(Ordering::Relaxed) {
            return;
        }
        let prev = self.sysproxy_prev.lock().ok().and_then(|g| g.clone());
        match crate::sysproxy::disable(prev) {
            Ok(()) => {
                self.sysproxy_active.store(false, Ordering::Relaxed);
                if let Ok(mut g) = self.sysproxy_prev.lock() {
                    *g = None;
                }
            }
            Err(e) => self.logs.error(format!("Failed to restore system proxy: {e}")),
        }
    }
}

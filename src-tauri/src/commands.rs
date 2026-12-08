//! Tauri 命令：前端与核心引擎之间的唯一接口层。

use std::sync::atomic::Ordering;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::{
    config,
    diag,
    perf,
    proxy::{self, ProxyUpstream},
    state::AppState,
    types::{
        CmdResult, ConnectionTest, DiagnosticReport, PerfProfile, PerfReport, PerfRequest,
        SecurityAudit, Settings, StatsSnapshot, StatusSnapshot, TorState,
    },
};

fn now_rfc3339() -> String {
    chrono::Local::now().to_rfc3339()
}

fn snapshot(state: &AppState) -> StatusSnapshot {
    state.status.lock().map(|s| s.clone()).unwrap_or_default()
}

fn map_lock_err<T>(_: T) -> String {
    "Internal state lock error".to_string()
}

/// 启动 Arti 与内置 SOCKS5 代理。注意：此函数返回时仅代表进程已启动，
/// Tor 电路是否建立由后台探测任务确认。
/// `reset_reconnect`: 手动启动时为 true；自动重连调用时为 false，避免清零重试计数导致无限循环。
pub async fn start_internal(app: &AppHandle, reset_reconnect: bool) -> Result<StatusSnapshot, String> {
    let state = app.state::<AppState>();
    let settings = state.settings_clone();
    settings.validate()?;

    {
        let mut arti = state.arti.lock().map_err(map_lock_err)?;
        if arti.is_running() {
            drop(arti);
            return Ok(snapshot(&state));
        }
    }

    if let Ok(mut guard) = state.proxy.lock() {
        if let Some(mut handle) = guard.take() {
            handle.stop();
        }
    }

    if reset_reconnect {
        state.reset_reconnect();
    }
    let (pid, shared_tor, shared_isolator, shared_circuit_gen) = {
        let mut arti = state.arti.lock().map_err(map_lock_err)?;
        let pid = arti.start(&settings, &state.paths, state.logs.clone())?;
        (
            pid,
            arti.shared_client(),
            arti.shared_isolator(),
            arti.shared_circuit_gen(),
        )
    };
    state.db.insert_event("arti_start", &format!("embedded pid={pid}"));

    let proxy_handle = match proxy::start(
        settings.proxy_port,
        ProxyUpstream::EmbeddedArti {
            client: shared_tor,
            isolator: shared_isolator,
            circuit_gen: shared_circuit_gen,
            domain_isolation: settings.domain_isolation,
        },
        settings.connect_timeout_ms,
        state.logs.clone(),
    ) {
        Ok(p) => p,
        Err(e) => {
            if let Ok(mut arti) = state.arti.lock() {
                let _ = arti.stop();
            }
            state.set_state(TorState::Failed, "Failed to start local proxy port");
            state.update_status(|s| s.last_error = Some(e.clone()));
            state.logs.error(e.clone());
            return Err(e);
        }
    };
    if let Ok(mut guard) = state.proxy.lock() {
        *guard = Some(proxy_handle);
    }
    state.db.insert_event("proxy_start", &format!("127.0.0.1:{}", settings.proxy_port));

    state.update_status(|s| {
        s.state = TorState::Starting;
        s.state_label = TorState::Starting.label().to_string();
        s.stage_text = "Arti started, building Tor circuit…".into();
        s.pid = Some(pid);
        s.started_at = Some(now_rfc3339());
        s.exit_ip = None;
        s.last_error = None;
        s.bootstrap_percent = None;
        s.proxy_listening = true;
        s.proxy_address = format!("{}:{}", settings.proxy_host, settings.proxy_port);
        s.arti_socks_address = "Embedded arti-client (in-process)".into();
        s.auto_reconnect = settings.auto_reconnect;
        s.direct_fallback_blocked = true;
    });
    state.logs.info(format!(
        "Tor startup initiated: SOCKS5 {}:{} -> embedded arti-client",
        settings.proxy_host, settings.proxy_port
    ));

    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        bootstrap_watch(app2).await;
    });

    Ok(snapshot(&state))
}

/// 后台等待 Tor 电路可用；先等待内嵌 Arti 报 `ready_for_traffic()`，再经 Tor 实测出口 IP，
/// 避免在 Arti 尚未就绪时抢跑探测白白浪费 20 秒超时。
async fn bootstrap_watch(app: AppHandle) {
    let state = app.state::<AppState>();
    let settings = state.settings_clone();
    let mut last_error: Option<String> = None;

    // 阶段 1：高频轮询内嵌 Arti 原生就绪信号（最多等 60 秒，实时刷新进度百分比）。
    for _ in 0..120 {
        let (running, ready, boot, note) = state
            .arti
            .lock()
            .map(|mut g| {
                (
                    g.is_running(),
                    g.is_ready_for_traffic(),
                    g.bootstrap_percent(),
                    g.stage_note(),
                )
            })
            .unwrap_or((false, false, None, None));
        if !running {
            return;
        }
        let current = state.status.lock().map(|s| s.state).unwrap_or(TorState::Failed);
        if !matches!(current, TorState::Starting | TorState::Bootstrapping) {
            return;
        }
        let stage = match (boot, note) {
            (Some(p), Some(n)) => format!("Arti bootstrapping {p}% ({n})"),
            (Some(p), None) => format!("Arti bootstrapping {p}%…"),
            (None, Some(n)) => n,
            (None, None) => "Initializing embedded Arti…".to_string(),
        };
        state.update_status(|s| {
            s.state = TorState::Bootstrapping;
            s.state_label = TorState::Bootstrapping.label().to_string();
            s.stage_text = stage;
            s.bootstrap_percent = boot;
        });
        if ready {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }

    // 阶段 1.5（V2.3）：内嵌 Arti 引导就绪后立即发起冷启动双路并行竞速 + 慢路转热备，
    // 显著压低冷启动首开延迟，同时刚连上就自带一条 0ms 瞬切热备电路。
    let (shared_client, shared_standby) = state
        .arti
        .lock()
        .map(|g| (g.shared_client(), g.shared_standby()))
        .unwrap_or_else(|_| {
            (
                std::sync::Arc::new(std::sync::RwLock::new(None)),
                std::sync::Arc::new(std::sync::RwLock::new(None)),
            )
        });
    state.update_status(|s| {
        s.stage_text = "Kernel cold-start dual-circuit race in progress…".into();
    });
    let _ = crate::arti::prime_cold_start_race(&shared_client, &shared_standby, &state.logs).await;

    // 阶段 2：内嵌 Arti 已就绪，发起真实 HTTPS 出口验证。
    for _ in 0..60 {
        let running = state
            .arti
            .lock()
            .map(|mut g| g.is_running())
            .unwrap_or(false);
        if !running {
            return;
        }
        let current = state.status.lock().map(|s| s.state).unwrap_or(TorState::Failed);
        if !matches!(current, TorState::Starting | TorState::Bootstrapping) {
            return;
        }
        state.update_status(|s| {
            s.stage_text = "Embedded Arti ready, verifying Tor exit IP…".into();
        });

        let test = perf::check_connection(settings.proxy_port, 20_000).await;
        if test.ok && test.is_tor != Some(false) {
            let exit_ip = test.exit_ip.clone().unwrap_or_default();
            state.update_status(|s| {
                s.state = TorState::Connected;
                s.state_label = TorState::Connected.label().to_string();
                s.stage_text = if settings.domain_isolation {
                    "Tor circuit established (strict per-domain isolation)".into()
                } else {
                    "Tor circuit established (preheated circuit pool ready)".into()
                };
                s.exit_ip = Some(exit_ip.clone());
                s.bootstrap_percent = Some(100);
                s.last_error = None;
            });
            let ms_str = test
                .latency_ms
                .map(|v| format!("{v:.0} ms"))
                .unwrap_or_else(|| "—".into());
            state.logs.info(format!(
                "Tor circuit established, exit IP: {exit_ip} (verified in {ms_str})"
            ));
            state.db.insert_event("connected", &exit_ip);
            state.reset_reconnect();
            return;
        }
        if let Some(e) = test.error {
            if last_error.as_deref() != Some(e.as_str()) {
                state.logs.info(format!("Circuit not ready yet: {e}"));
                last_error = Some(e);
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }

    let message = "Tor bootstrap timed out (3 min). Check your network or run Diagnostics.".to_string();
    state.set_state(TorState::Failed, message.clone());
    state.update_status(|s| s.last_error = Some(message.clone()));
    state.logs.error(message);
    state.db.insert_event("bootstrap_timeout", "");
}

pub fn stop_internal(app: &AppHandle) -> Result<StatusSnapshot, String> {
    let state = app.state::<AppState>();
    // 先恢复系统代理，避免停止后浏览器无法上网。
    state.restore_system_proxy();
    if let Ok(mut guard) = state.proxy.lock() {
        if let Some(mut handle) = guard.take() {
            handle.stop();
        }
    }
    {
        let mut arti = state.arti.lock().map_err(map_lock_err)?;
        arti.stop()?;
    }
    state.set_state(TorState::Stopped, "Disconnected");
    state.update_status(|s| {
        s.proxy_listening = false;
        s.pid = None;
        s.exit_ip = None;
        s.uptime_secs = 0;
        s.bootstrap_percent = None;
        s.last_error = None;
        s.started_at = None;
    });
    state.reset_reconnect();
    state.logs.info("Tor disconnected; local SOCKS5/HTTP proxies stopped (direct fallback blocked)");
    state.db.insert_event("stop", "");
    Ok(snapshot(&state))
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    state.settings_clone()
}

#[tauri::command]
pub fn save_settings(state: State<'_, AppState>, settings: Settings) -> CmdResult<Settings> {
    settings.validate()?;
    let old = state.settings_clone();
    config::save_settings(&state.paths.config, &settings)?;
    if let Ok(mut guard) = state.settings.lock() {
        *guard = settings.clone();
    }
    state.update_status(|s| {
        s.auto_reconnect = settings.auto_reconnect;
        s.proxy_address = format!("{}:{}", settings.proxy_host, settings.proxy_port);
        s.arti_socks_address = format!("127.0.0.1:{}", settings.arti_socks_port);
    });
    if old.proxy_port != settings.proxy_port || old.proxy_host != settings.proxy_host {
        let running = state.proxy.lock().map(|g| g.is_some()).unwrap_or(false);
        if running {
            state.logs.warn("Proxy address/port changed; will take effect on next connect");
        }
    }
    if old.log_level != settings.log_level {
        state.logs.warn("Log level change will take effect after restarting TorFlow");
    }
    if old.preferred_exit_countries != settings.preferred_exit_countries
        || old.excluded_exit_countries != settings.excluded_exit_countries
    {
        tor_circmgr::set_exit_country_policy(
            settings.preferred_exit_countries.clone(),
            settings.excluded_exit_countries.clone(),
        );
        if let Ok(arti) = state.arti.lock() {
            if let Ok(mut sb) = arti.shared_standby().write() {
                *sb = None;
            }
            tor_circmgr::set_standby_ready(false);
        }
        state.logs.info("Exit country policy updated; click \"New Exit\" to apply immediately");
    }
    state.logs.info("Settings saved");
    state.db.insert_event("settings_saved", "");
    Ok(settings)
}

#[tauri::command]
pub fn list_perf_profiles() -> Vec<PerfProfile> {
    crate::types::perf_profiles()
}

/// 应用某个性能档位：仅更新连接/请求超时，不改动电路与加密（遵守需求书红线）。
#[tauri::command]
pub fn apply_perf_profile(state: State<'_, AppState>, profile_id: String) -> CmdResult<Settings> {
    let profile = crate::types::perf_profiles()
        .into_iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| format!("Unknown timeout profile: {profile_id}"))?;
    let mut settings = state.settings_clone();
    settings.perf_profile = profile.id.clone();
    settings.connect_timeout_ms = profile.connect_timeout_ms;
    settings.request_timeout_ms = profile.request_timeout_ms;
    save_settings(state, settings)
}

#[tauri::command]
pub async fn start_arti(app: AppHandle) -> CmdResult<StatusSnapshot> {
    start_internal(&app, true).await
}

#[tauri::command]
pub fn stop_arti(app: AppHandle) -> CmdResult<StatusSnapshot> {
    stop_internal(&app)
}

#[tauri::command]
pub async fn restart_arti(app: AppHandle) -> CmdResult<StatusSnapshot> {
    stop_internal(&app)?;
    tokio::time::sleep(Duration::from_millis(600)).await;
    start_internal(&app, true).await
}

/// 零重启瞬间切换全新隔离电路与出口 IP（基于 `TorClient::isolated_client()`）。
#[tauri::command]
pub async fn rotate_circuit(app: AppHandle) -> CmdResult<StatusSnapshot> {
    let state = app.state::<AppState>();
    let settings = state.settings_clone();
    let (shared_client, shared_standby, shared_isolator, shared_gen) = {
        let arti = state.arti.lock().map_err(map_lock_err)?;
        (
            arti.shared_client(),
            arti.shared_standby(),
            arti.shared_isolator(),
            arti.shared_circuit_gen(),
        )
    };
    state.update_status(|s| {
        s.stage_text = "Switching hot-standby / parallel racing new exit…".into();
    });
    let (gen, race_ms, from_standby) = crate::arti::race_rotate_shared_client(
        &shared_client,
        &shared_standby,
        &shared_isolator,
        &shared_gen,
        &state.logs,
    )
    .await?;
    state.update_status(|s| {
        s.stage_text = if from_standby {
            format!("Hot-standby switched in 0ms; verifying exit IP (gen #{gen})…")
        } else if let Some(ms) = race_ms {
            format!("Dual-circuit race won ({ms} ms); verifying exit IP (gen #{gen})…")
        } else {
            format!("Switched to isolated circuit gen #{gen}; verifying exit IP…")
        };
    });
    let test = perf::check_connection(settings.proxy_port, 25_000).await;
    if test.ok && test.is_tor != Some(false) {
        let new_ip = test.exit_ip.clone().unwrap_or_default();
        state.update_status(|s| {
            s.exit_ip = Some(new_ip.clone());
            s.stage_text = format!("Switched to new exit circuit (gen #{gen})");
        });
        let ms_str = test
            .latency_ms
            .map(|v| format!("{v:.0} ms"))
            .unwrap_or_else(|| "—".into());
        state.logs.info(format!(
            "New circuit ready, exit IP: {new_ip} (verified in {ms_str})"
        ));
        state.db.insert_event("rotate_circuit", &new_ip);
    } else {
        let err = test.error.unwrap_or_else(|| "exit verification timed out".into());
        state.update_status(|s| {
            s.stage_text = format!("Isolated circuit gen #{gen} active (probe: {err})");
        });
        state.logs.warn(format!("Switched to isolated circuit, but exit probe did not return immediately: {err}"));
    }
    Ok(snapshot(&state))
}

#[tauri::command]
pub fn get_status(state: State<'_, AppState>) -> StatusSnapshot {
    snapshot(&state)
}

#[tauri::command]
pub fn get_stats(state: State<'_, AppState>) -> StatsSnapshot {
    state.latest_stats.lock().map(|s| s.clone()).unwrap_or_default()
}

/// 一键清空 V2.2 内核坏出口冷却隔离表，立即恢复全部共识出口节点候选。
#[tauri::command]
pub fn clear_exit_quarantine(state: State<'_, AppState>) -> CmdResult<usize> {
    let before = tor_circmgr::kernel_health_snapshot().active_quarantined_exits;
    tor_circmgr::clear_quarantine();
    state.logs.info(format!(
        "Manually cleared exit quarantine table ({before} quarantined exit(s) restored)"
    ));
    Ok(before)
}

#[tauri::command]
pub fn get_logs(state: State<'_, AppState>, limit: Option<u32>) -> Vec<crate::types::LogEntry> {
    state.logs.snapshot(limit.unwrap_or(300) as usize)
}

#[tauri::command]
pub fn export_logs(state: State<'_, AppState>) -> CmdResult<String> {
    let path = state.logs.export(&state.paths.logs)?;
    state.logs.info(format!("Logs exported to {path}"));
    Ok(path)
}

#[tauri::command]
pub async fn test_connection(state: State<'_, AppState>) -> CmdResult<ConnectionTest> {
    let settings = state.settings_clone();
    let running = state.proxy.lock().map(|g| g.is_some()).unwrap_or(false);
    if !running {
        return Ok(ConnectionTest {
            ok: false,
            exit_ip: None,
            is_tor: None,
            latency_ms: None,
            checked_at: now_rfc3339(),
            error: Some("Local SOCKS5 proxy is not running; connect to Tor first".into()),
        });
    }
    Ok(perf::check_connection(settings.proxy_port, settings.request_timeout_ms).await)
}

#[tauri::command]
pub async fn run_perf(app: AppHandle, request: PerfRequest) -> CmdResult<PerfReport> {
    let state = app.state::<AppState>();
    {
        let running = state.proxy.lock().map(|g| g.is_some()).unwrap_or(false);
        if !running {
            return Err("Local SOCKS5 proxy is not running; connect to Tor first".into());
        }
    }
    if state
        .perf_running
        .compare_exchange(
            false,
            true,
            std::sync::atomic::Ordering::SeqCst,
            std::sync::atomic::Ordering::SeqCst,
        )
        .is_err()
    {
        return Err("A benchmark is already running".into());
    }
    let settings = state.settings_clone();
    let logs = state.logs.clone();
    let result = perf::run_perf(&settings, &state.db, &logs, &request).await;
    state
        .perf_running
        .store(false, std::sync::atomic::Ordering::SeqCst);
    let report = result?;
    let _ = app.emit("torflow://perf", &report);
    Ok(report)
}

#[tauri::command]
pub fn get_perf_history(state: State<'_, AppState>, limit: Option<u32>) -> CmdResult<Vec<PerfReport>> {
    state.db.list_perf(limit.unwrap_or(30))
}

#[tauri::command]
pub fn clear_perf_history(state: State<'_, AppState>) -> CmdResult<usize> {
    let deleted = state.db.clear_perf()?;
    state.logs.info(format!("Cleared {deleted} benchmark history record(s)"));
    Ok(deleted)
}

#[tauri::command]
pub async fn security_audit(state: State<'_, AppState>) -> CmdResult<SecurityAudit> {
    let settings = state.settings_clone();
    let proxy_running = state.proxy.lock().map(|g| g.is_some()).unwrap_or(false);
    let mut notes = Vec::new();
    let mut exit_ip = None;
    let mut differs = None;

    if proxy_running {
        let conn = perf::check_connection(settings.proxy_port, 25_000).await;
        exit_ip = conn.exit_ip.clone();
        if !conn.ok {
            notes.push(format!("Tor check failed: {}", conn.error.unwrap_or_default()));
        }
    } else {
        notes.push("Proxy is not running; unable to compare exit IP.".into());
    }

    // 仅在用户主动执行安全审计时才发起直连请求，用于证明出口 IP 不同。
    let direct = perf::direct_ip().await;
    if let (Some(d), Some(e)) = (&direct, &exit_ip) {
        differs = Some(d != e);
        if d == e {
            notes.push("Warning: Direct IP matches Tor exit IP — traffic may be bypassing Tor.".into());
        }
    }

    notes.push(
        "TorFlow forwards domain names via SOCKS5 ATYP=DOMAIN directly to Arti so DNS resolves inside Tor; TorFlow itself never issues local OS DNS lookups for target hosts."
            .into(),
    );
    notes.push("When Tor is disconnected, local proxies immediately refuse connections with no direct fallback.".into());
    if !proxy_running {
        notes.push("Connect to Tor first to run a complete exit IP comparison.".into());
    }

    Ok(SecurityAudit {
        direct_ip: direct,
        exit_ip,
        exit_ip_differs: differs,
        proxy_only: proxy_running,
        dns_mode: "SOCKS5 Domain Forwarding (Remote DNS inside Tor)".into(),
        notes,
        checked_at: now_rfc3339(),
    })
}

/// 一键链路分段诊断：逐段检查本机代理、前置代理/网桥、Arti 内部握手与 Tor 出口速度。
#[tauri::command]
pub async fn diagnose_link(state: State<'_, AppState>) -> CmdResult<DiagnosticReport> {
    let settings = state.settings_clone();
    let (arti_running, boot, note) = state
        .arti
        .lock()
        .map(|mut g| (g.is_running(), g.bootstrap_percent(), g.stage_note()))
        .unwrap_or((false, None, None));
    let proxy_running = state.proxy.lock().map(|g| g.is_some()).unwrap_or(false);
    let report = diag::run(&settings, arti_running, boot, note, proxy_running).await;
    state
        .logs
        .info(format!("Diagnostics finished: {}", report.summary));
    Ok(report)
}

#[tauri::command]
pub fn check_port(state: State<'_, AppState>, port: u16) -> bool {
    let settings = state.settings_clone();
    proxy::is_port_free(&settings.proxy_host, port)
}

#[tauri::command]
pub fn open_data_dir(state: State<'_, AppState>) -> CmdResult<String> {
    let path = state.paths.root.display().to_string();
    std::process::Command::new("explorer")
        .arg(&path)
        .spawn()
        .map_err(|e| format!("Failed to open data directory: {e}"))?;
    Ok(path)
}

/// 一键开启/关闭 Windows 系统代理（指向 TorFlow 的 SOCKS5 端口）。
/// 开启时保存原始系统代理值，便于关闭/退出时恢复；这是便利功能，非强匿名保证。
#[tauri::command]
pub fn set_system_proxy(state: State<'_, AppState>, enable: bool) -> CmdResult<bool> {
    let settings = state.settings_clone();
    if enable {
        let prev = crate::sysproxy::enable(settings.proxy_port)?;
        if let Ok(mut g) = state.sysproxy_prev.lock() {
            *g = Some(prev);
        }
        state.sysproxy_active.store(true, Ordering::Relaxed);
        state.logs.info(format!(
            "System proxy enabled -> socks=127.0.0.1:{} (convenience only, not strong anonymity)",
            settings.proxy_port
        ));
        state.db.insert_event("sysproxy_on", &settings.proxy_port.to_string());
    } else {
        let prev = state.sysproxy_prev.lock().ok().and_then(|g| g.clone());
        crate::sysproxy::disable(prev)?;
        if let Ok(mut g) = state.sysproxy_prev.lock() {
            *g = None;
        }
        state.sysproxy_active.store(false, Ordering::Relaxed);
        state.logs.info("System proxy disabled");
        state.db.insert_event("sysproxy_off", "");
    }
    Ok(state.sysproxy_active.load(Ordering::Relaxed))
}

#[tauri::command]
pub fn get_system_proxy(state: State<'_, AppState>) -> bool {
    let settings = state.settings_clone();
    crate::sysproxy::is_torflow_active(settings.proxy_port)
}

/// 打开内置浏览器（优先 Mullvad Browser，回退 Chrome/Edge 无痕，经 Tor 代理）。
/// 使用 spawn_blocking 避免首次静默安装/预热 profile 时阻塞 Tauri 主线程。
#[tauri::command]
pub async fn open_tor_browser(state: State<'_, AppState>) -> CmdResult<()> {
    let settings = state.settings_clone();
    let running = state.proxy.lock().map(|g| g.is_some()).unwrap_or(false);
    if !running {
        return Err("Connect to Tor before launching the private browser".into());
    }
    let profile_dir = state.paths.root.join("browser-profile");
    std::fs::create_dir_all(&profile_dir)
        .map_err(|e| format!("Failed to create browser profile directory: {e}"))?;
    let proxy_port = settings.proxy_port;
    tokio::task::spawn_blocking(move || crate::browser::open_tor_browser(proxy_port, &profile_dir))
        .await
        .map_err(|e| format!("Browser launch task failed: {e}"))??;
    state.logs.info("Private browser launched (preferring Mullvad Browser over Tor)");
    state.db.insert_event("browser_open", "");
    Ok(())
}

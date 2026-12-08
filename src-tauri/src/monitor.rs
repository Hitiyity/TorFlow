//! 网络监控与进程守护：每秒采样真实代理流量、推送事件、处理 Arti 意外退出与自动重连。

use std::{
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use tauri::{AppHandle, Emitter, Manager};

use crate::{
    commands,
    state::AppState,
    types::{StatsSnapshot, TorState},
};

pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut last_up = 0u64;
        let mut last_down = 0u64;
        let mut last_instant = Instant::now();
        let mut tick: u64 = 0;
        let mut last_status_json = String::new();
        let mut last_tray_key: Option<(TorState, Option<String>)> = None;

        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            tick += 1;

            let state = app.state::<AppState>();
            let (up, down, active, total, errors, reused, listening, uptime) = {
                match state.proxy.lock() {
                    Ok(guard) => match guard.as_ref() {
                        Some(h) => (
                            h.stats.upload.load(Ordering::Relaxed),
                            h.stats.download.load(Ordering::Relaxed),
                            h.stats.active.load(Ordering::Relaxed),
                            h.stats.total.load(Ordering::Relaxed),
                            h.stats.errors.load(Ordering::Relaxed),
                            h.stats.reused.load(Ordering::Relaxed),
                            h.listening.load(Ordering::Relaxed),
                            h.stats.uptime_secs(),
                        ),
                        None => (0, 0, 0, 0, 0, 0, false, 0),
                    },
                    Err(_) => (0, 0, 0, 0, 0, 0, false, 0),
                }
            };

            let now = Instant::now();
            let secs = now.duration_since(last_instant).as_secs_f64().max(0.001);
            let upload_bps = up.saturating_sub(last_up) as f64 * 8.0 / secs;
            let download_bps = down.saturating_sub(last_down) as f64 * 8.0 / secs;
            last_up = up;
            last_down = down;
            last_instant = now;

            let kernel = tor_circmgr::kernel_health_snapshot();
            let circuit_hops = if listening {
                tor_circmgr::active_circuit_hops()
                    .into_iter()
                    .map(|h| crate::types::CircuitHop {
                        role: h.role,
                        ip: h.ip,
                        fingerprint: h.fingerprint,
                        country: h.country,
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let quarantined_list = tor_circmgr::quarantined_exit_list()
                .into_iter()
                .map(|q| crate::types::QuarantinedExit {
                    fingerprint: q.fingerprint,
                    remaining_secs: q.remaining_secs,
                })
                .collect();
            let stats = StatsSnapshot {
                ts: crate::logging::now_ts(),
                active_connections: active,
                total_connections: total,
                upload_bps,
                download_bps,
                upload_total: up,
                download_total: down,
                errors,
                uptime_secs: uptime,
                reused_connections: reused,
                quarantined_exits: kernel.active_quarantined_exits,
                retired_bad_tunnels: kernel.retired_bad_tunnels,
                kernel_retry_attempts: kernel.transparent_retry_attempts,
                kernel_retry_successes: kernel.transparent_retry_successes,
                parallel_races: kernel.parallel_races,
                last_race_winner_ms: kernel.last_race_winner_ms,
                standby_ready: kernel.standby_ready,
                standby_hits: kernel.standby_hits,
                circuit_hops,
                quarantined_list,
            };
            if let Ok(mut g) = state.latest_stats.lock() {
                *g = stats.clone();
            }
            let _ = app.emit("torflow://stats", &stats);
            if tick % 10 == 0 && listening {
                state.db.insert_net_sample(&stats);
            }

            let (running, pid, bootstrap) = match state.arti.lock() {
                Ok(mut guard) => {
                    let running = guard.is_running();
                    (running, guard.pid(), guard.bootstrap_percent())
                }
                Err(_) => (false, None, None),
            };

            let mut died = false;
            let mut tray_update: Option<(TorState, Option<String>)> = None;
            if let Ok(mut s) = state.status.lock() {
                s.proxy_listening = listening;
                s.uptime_secs = uptime;
                s.pid = pid;
                if let Some(b) = bootstrap {
                    s.bootstrap_percent = Some(b);
                }
                if !running
                    && matches!(s.state, TorState::Starting | TorState::Bootstrapping | TorState::Connected)
                {
                    died = true;
                }
                let tray_key = (s.state, s.exit_ip.clone());
                if last_tray_key.as_ref() != Some(&tray_key) {
                    last_tray_key = Some(tray_key.clone());
                    tray_update = Some(tray_key);
                }
                if let Ok(json) = serde_json::to_string(&*s) {
                    if json != last_status_json {
                        last_status_json = json;
                        if let Some(handle) = state.app_handle.get() {
                            let _ = handle.emit("torflow://status", &*s);
                        }
                    }
                }
            }

            if let Some((st, ip)) = tray_update {
                crate::tray::sync_status(&app, st, ip.as_deref());
            }

            if died {
                handle_arti_exit(&app).await;
            }
        }
    });
}

async fn handle_arti_exit(app: &AppHandle) {
    let state = app.state::<AppState>();
    let was_connected = state
        .status
        .lock()
        .map(|s| matches!(s.state, TorState::Connected | TorState::Bootstrapping))
        .unwrap_or(false);

    if let Ok(mut guard) = state.proxy.lock() {
        if let Some(mut handle) = guard.take() {
            handle.stop();
        }
    }
    state.set_state(TorState::Failed, "Arti engine stopped unexpectedly");
    state.update_status(|s| {
        s.pid = None;
        s.proxy_listening = false;
        s.last_error = Some("Arti engine stopped unexpectedly".into());
    });
    state.logs.error("Arti engine stopped unexpectedly; local proxy stopped (no direct fallback)");
    state.db.insert_event("arti_exit", if was_connected { "connected" } else { "bootstrapping" });

    let settings = state.settings_clone();
    if !settings.auto_reconnect {
        return;
    }
    if state.restarting.swap(true, Ordering::SeqCst) {
        return;
    }
    let attempt = state.next_reconnect_attempt();
    if attempt > 3 {
        state.logs.error("Auto-reconnect failed 3 times in a row; stopping automatic retries");
        state.restarting.store(false, Ordering::SeqCst);
        return;
    }
    let delay = Duration::from_secs(5 * attempt as u64);
    state.logs.warn(format!(
        "Auto-reconnecting in {}s (attempt {})",
        delay.as_secs(),
        attempt
    ));
    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(delay).await;
        let result = commands::start_internal(&app2, false).await;
        let st = app2.state::<AppState>();
        match result {
            Ok(_) => st.logs.info("Auto-reconnect restarted Arti"),
            Err(e) => st.logs.error(format!("Auto-reconnect failed: {e}")),
        }
        st.restarting.store(false, Ordering::SeqCst);
    });
}

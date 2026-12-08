//! 内嵌 Arti 引擎管理（基于官方 `arti-client` Rust 库，进程内直连，无独立子进程和 9151 回环中转）。
//!
//! 核心能力：
//! - 通过 `TorClient::bootstrap_events()` 实时获取精确引导百分比、就绪信号与卡点诊断；
//! - 通过 `TorClient::isolated_client()` 实现毫秒级零重启「换新出口 / 电路隔离」；
//! - 通过 `DomainIsolator`（`IsolationToken`）实现按主域名自动流隔离：不同网站自动走不同 Tor 电路，
//!   同站内复用电路不降速（对齐 Tor Browser 级防跨站关联保护）。

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, RwLock,
    },
};

use arti_client::{config::TorClientConfigBuilder, IsolationToken, TorClient};
use futures::StreamExt;
use tor_rtcompat::PreferredRuntime;

use crate::{
    config::{render_arti_client_toml, Paths},
    logging::LogBuffer,
    types::Settings,
};

pub type SharedTorClient = Arc<RwLock<Option<Arc<TorClient<PreferredRuntime>>>>>;

/// 按主域名自动分配 `IsolationToken`，确保不同网站使用独立 Tor 电路，同站内复用电路。
#[derive(Default)]
pub struct DomainIsolator {
    tokens: Mutex<HashMap<String, IsolationToken>>,
}

impl DomainIsolator {
    pub fn token_for(&self, host: &str) -> IsolationToken {
        let key = site_isolation_key(host);
        if let Ok(mut map) = self.tokens.lock() {
            if map.len() > 512 {
                map.clear();
            }
            return *map.entry(key).or_insert_with(IsolationToken::new);
        }
        IsolationToken::new()
    }

    pub fn clear(&self) {
        if let Ok(mut map) = self.tokens.lock() {
            map.clear();
        }
    }
}

/// 从主机名提取用于流隔离的站点键：
/// - `.onion`：保留完整洋葱地址（每个洋葱服务独立隔离）；
/// - IP 地址：按 IP 本身隔离；
/// - 普通域名：按末尾两段主域名（如 `api.github.com` → `github.com`）分组，同站复用、跨站隔离。
pub fn site_isolation_key(host: &str) -> String {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if h.ends_with(".onion") || h.parse::<std::net::IpAddr>().is_ok() {
        return h;
    }
    let parts: Vec<&str> = h.split('.').filter(|s| !s.is_empty()).collect();
    if parts.len() <= 2 {
        return h;
    }
    format!("{}.{}", parts[parts.len() - 2], parts[parts.len() - 1])
}

pub struct ArtiManager {
    client: SharedTorClient,
    standby: SharedTorClient,
    isolator: Arc<DomainIsolator>,
    running: Arc<AtomicBool>,
    ready_for_traffic: Arc<AtomicBool>,
    bootstrap: Arc<Mutex<Option<u8>>>,
    stage_note: Arc<Mutex<Option<String>>>,
    circuit_gen: Arc<AtomicU64>,
    bootstrap_task: Option<tokio::task::JoinHandle<()>>,
    events_task: Option<tokio::task::JoinHandle<()>>,
}

impl ArtiManager {
    pub fn new(_paths: &Paths) -> Self {
        Self {
            client: Arc::new(RwLock::new(None)),
            standby: Arc::new(RwLock::new(None)),
            isolator: Arc::new(DomainIsolator::default()),
            running: Arc::new(AtomicBool::new(false)),
            ready_for_traffic: Arc::new(AtomicBool::new(false)),
            bootstrap: Arc::new(Mutex::new(None)),
            stage_note: Arc::new(Mutex::new(None)),
            circuit_gen: Arc::new(AtomicU64::new(0)),
            bootstrap_task: None,
            events_task: None,
        }
    }

    pub fn shared_client(&self) -> SharedTorClient {
        self.client.clone()
    }

    pub fn shared_standby(&self) -> SharedTorClient {
        self.standby.clone()
    }

    pub fn shared_isolator(&self) -> Arc<DomainIsolator> {
        self.isolator.clone()
    }

    pub fn shared_circuit_gen(&self) -> Arc<AtomicU64> {
        self.circuit_gen.clone()
    }

    pub fn pid(&self) -> Option<u32> {
        if self.running.load(Ordering::Relaxed) {
            Some(std::process::id())
        } else {
            None
        }
    }

    pub fn is_ready_for_traffic(&self) -> bool {
        self.ready_for_traffic.load(Ordering::Relaxed)
    }

    pub fn bootstrap_percent(&self) -> Option<u8> {
        self.bootstrap.lock().ok().and_then(|g| *g)
    }

    pub fn stage_note(&self) -> Option<String> {
        self.stage_note.lock().ok().and_then(|g| g.clone())
    }

    pub fn is_running(&mut self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    /// 解析可插拔传输（PT）二进制（如 lyrebird）路径。
    /// 优先用户配置，否则自动查找打包资源目录内的 lyrebird.exe。
    pub fn resolve_pt_path(settings: &Settings) -> String {
        if !settings.bridge_pt_path.trim().is_empty() {
            return settings.bridge_pt_path.clone();
        }
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_default();
        let candidates = [
            exe_dir.join("resources").join("lyrebird.exe"),
            exe_dir.join("lyrebird.exe"),
        ];
        for c in candidates {
            if c.is_file() {
                return c.to_string_lossy().to_string();
            }
        }
        #[cfg(debug_assertions)]
        {
            let dev = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("resources")
                .join("lyrebird.exe");
            if dev.is_file() {
                return dev.to_string_lossy().to_string();
            }
        }
        String::new()
    }

    /// 启动内嵌 Arti 客户端并异步开始引导。
    pub fn start(
        &mut self,
        settings: &Settings,
        paths: &Paths,
        logs: Arc<LogBuffer>,
    ) -> Result<u32, String> {
        if self.is_running() {
            return Err("Embedded Arti engine is already running".into());
        }

        let outbound = settings.outbound_proxy.trim().to_string();
        if !outbound.is_empty() {
            logs.info(format!("Embedded Arti will connect via upstream proxy: {outbound}"));
        }
        let pt_path = Self::resolve_pt_path(settings);
        // V2.0 内核流超时设为 15s（较官方 10s 更宽容，同时能及时触发内核淘汰坏电路 + 热备透明重试）。
        let stream_timeout_secs = 15u64;
        let toml_text = render_arti_client_toml(
            paths,
            &outbound,
            &settings.bridge_lines,
            &pt_path,
            settings.preheat_enabled,
            &settings.preheat_ports,
            settings.preheat_min_exit_circs,
            stream_timeout_secs,
        )?;

        let builder: TorClientConfigBuilder = toml::from_str(&toml_text)
            .map_err(|e| format!("Failed to parse Arti config: {e}"))?;
        let cfg = builder
            .build()
            .map_err(|e| format!("Failed to build Arti client config: {e}"))?;

        let runtime = PreferredRuntime::current()
            .map_err(|e| format!("Failed to initialize Arti async runtime: {e}"))?;
        let tor_client = TorClient::with_runtime(runtime)
            .config(cfg)
            .create_unbootstrapped()
            .map_err(|e| format!("Failed to create embedded Arti client: {e}"))?;

        self.isolator.clear();
        if let Ok(mut g) = self.standby.write() {
            *g = None;
        }
        tor_circmgr::set_standby_ready(false);
        tor_circmgr::set_exit_country_policy(
            settings.preferred_exit_countries.clone(),
            settings.excluded_exit_countries.clone(),
        );
        self.ready_for_traffic.store(false, Ordering::SeqCst);
        if let Ok(mut g) = self.bootstrap.lock() {
            *g = Some(0);
        }
        if let Ok(mut g) = self.stage_note.lock() {
            *g = Some("Initializing embedded Arti circuit…".into());
        }
        if let Ok(mut g) = self.client.write() {
            *g = Some(tor_client.clone());
        }
        self.running.store(true, Ordering::SeqCst);
        self.circuit_gen.store(1, Ordering::Relaxed);

        // 1. 订阅原生引导进度流，实时反馈百分比、就绪状态与阻塞原因。
        let mut events = tor_client.bootstrap_events();
        let boot_slot = self.bootstrap.clone();
        let note_slot = self.stage_note.clone();
        let ready_ev = self.ready_for_traffic.clone();
        let logs_ev = logs.clone();
        let events_task = tokio::spawn(async move {
            let mut last_blocked: Option<String> = None;
            while let Some(status) = events.next().await {
                let pct = (status.as_frac().clamp(0.0, 1.0) * 100.0).round() as u8;
                if let Ok(mut g) = boot_slot.lock() {
                    *g = Some(pct);
                }
                if let Some(blockage) = status.blocked() {
                    let msg = blockage.to_string();
                    if last_blocked.as_deref() != Some(msg.as_str()) {
                        logs_ev.warn(format!("Arti bootstrap blocked: {msg}"));
                        last_blocked = Some(msg.clone());
                    }
                    if let Ok(mut g) = note_slot.lock() {
                        *g = Some(format!("Bootstrap blocked: {msg}"));
                    }
                } else if let Ok(mut g) = note_slot.lock() {
                    *g = Some(status.to_string());
                }
                if status.ready_for_traffic() {
                    if let Ok(mut g) = boot_slot.lock() {
                        *g = Some(100);
                    }
                    ready_ev.store(true, Ordering::SeqCst);
                    logs_ev.info("Embedded Arti ready for traffic");
                    break;
                }
            }
        });

        // 2. 启动后台引导任务。
        let boot_client = tor_client.clone();
        let logs_boot = logs.clone();
        let note_boot = self.stage_note.clone();
        let ready_boot = self.ready_for_traffic.clone();
        let bootstrap_task = tokio::spawn(async move {
            match boot_client.bootstrap().await {
                Ok(()) => {
                    ready_boot.store(true, Ordering::SeqCst);
                    logs_boot.info("Embedded Arti bootstrap complete");
                }
                Err(e) => {
                    let msg = format!("Embedded Arti bootstrap failed: {e}");
                    logs_boot.error(msg.clone());
                    if let Ok(mut g) = note_boot.lock() {
                        *g = Some(msg);
                    }
                }
            }
        });

        self.events_task = Some(events_task);
        self.bootstrap_task = Some(bootstrap_task);

        let pid = std::process::id();
        let mode_label = if settings.domain_isolation {
            "strict per-domain isolation"
        } else {
            "shared preheated pool"
        };
        logs.info(format!(
            "Started embedded Arti engine (in-process, {mode_label}, stream timeout {}s, PID {pid})",
            stream_timeout_secs.clamp(15, 45)
        ));
        Ok(pid)
    }

    /// 零重启瞬间切换新电路与出口 IP：清空域名隔离缓存并调用 `TorClient::isolated_client()`。
    #[allow(dead_code)]
    pub fn rotate_circuit(&self, logs: &LogBuffer) -> Result<u64, String> {
        rotate_shared_client(&self.client, &self.isolator, &self.circuit_gen, logs, None)
    }

    pub fn stop(&mut self) -> Result<(), String> {
        if let Some(t) = self.events_task.take() {
            t.abort();
        }
        if let Some(t) = self.bootstrap_task.take() {
            t.abort();
        }
        if let Ok(mut g) = self.client.write() {
            *g = None;
        }
        if let Ok(mut g) = self.standby.write() {
            *g = None;
        }
        tor_circmgr::set_standby_ready(false);
        self.isolator.clear();
        self.running.store(false, Ordering::SeqCst);
        self.ready_for_traffic.store(false, Ordering::SeqCst);
        if let Ok(mut g) = self.bootstrap.lock() {
            *g = None;
        }
        if let Ok(mut g) = self.stage_note.lock() {
            *g = None;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_isolation_groups_subdomains_and_keeps_onion_distinct() {
        assert_eq!(site_isolation_key("api.github.com"), "github.com");
        assert_eq!(site_isolation_key("www.github.com"), "github.com");
        assert_eq!(site_isolation_key("example.com"), "example.com");
        assert_eq!(site_isolation_key("1.2.3.4"), "1.2.3.4");
        assert_eq!(
            site_isolation_key("abc12345.onion"),
            "abc12345.onion"
        );
    }

    #[test]
    fn domain_isolator_reuses_same_site_and_separates_different_sites() {
        let iso = DomainIsolator::default();
        let t1 = iso.token_for("www.example.com");
        let t2 = iso.token_for("cdn.example.com");
        let t3 = iso.token_for("other.org");
        assert_eq!(t1, t2, "同主域名应复用同一隔离令牌");
        assert_ne!(t1, t3, "不同主域名应分配独立隔离令牌");

        iso.clear();
        let t4 = iso.token_for("www.example.com");
        assert_ne!(t1, t4, "换新出口清空缓存后应生成新令牌");
    }

    #[test]
    fn arti_config_with_stream_timeouts_parses_cleanly() {
        let tmp = std::env::temp_dir().join("torflow-arti-cfg-test");
        let _ = std::fs::create_dir_all(&tmp);
        let paths = Paths {
            root: tmp.clone(),
            config: tmp.join("config.toml"),
            db: tmp.join("torflow.db"),
            logs: tmp.clone(),
            arti_cache: tmp.join("cache"),
            arti_state: tmp.join("state"),
            arti_config: tmp.join("arti.toml"),
            portable: false,
        };
        let toml_text = render_arti_client_toml(&paths, "", &[], "", true, &[80, 443], 2, 20)
            .expect("render arti.toml");
        assert!(toml_text.contains("[stream_timeouts]"));
        assert!(toml_text.contains("connect_timeout = \"20 sec\""));
        let builder: TorClientConfigBuilder =
            toml::from_str(&toml_text).expect("TorClientConfigBuilder parse");
        builder.build().expect("TorClientConfig build");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn kernel_exit_quarantine_tracks_and_resets_telemetry() {
        tor_circmgr::clear_quarantine();
        let before = tor_circmgr::kernel_health_snapshot();
        tor_circmgr::record_transparent_retry(true);
        tor_circmgr::record_transparent_retry(false);
        let after = tor_circmgr::kernel_health_snapshot();
        assert_eq!(after.transparent_retry_attempts, before.transparent_retry_attempts + 2);
        assert_eq!(after.transparent_retry_successes, before.transparent_retry_successes + 1);
    }

    #[test]
    fn geoip_embedded_db_resolves_known_countries() {
        let ip: std::net::IpAddr = "8.8.8.8".parse().expect("valid ip");
        assert_eq!(tor_circmgr::lookup_ip_country(ip).as_deref(), Some("US"));
    }

    #[test]
    fn exit_country_policy_normalizes_and_persists() {
        tor_circmgr::set_exit_country_policy(
            vec!["ch".into(), " NL ".into(), "invalid".into(), "CH".into()],
            vec!["de".into()],
        );
        let (pref, excl) = tor_circmgr::get_exit_country_policy();
        assert_eq!(pref, vec!["CH".to_string(), "NL".to_string()]);
        assert_eq!(excl, vec!["DE".to_string()]);
        tor_circmgr::set_exit_country_policy(Vec::new(), Vec::new());
    }
}

/// 将竞速慢路接收端挂到后台任务：静默建完后存入热备槽位，供下次 0ms 瞬切使用。
fn spawn_standby_catcher(
    standby: SharedTorClient,
    rx: futures::channel::oneshot::Receiver<Arc<TorClient<PreferredRuntime>>>,
    logs: Arc<LogBuffer>,
) {
    tokio::spawn(async move {
        if let Ok(backup) = rx.await {
            if let Ok(mut g) = standby.write() {
                *g = Some(backup);
            }
            tor_circmgr::set_standby_ready(true);
            logs.info("Hot-standby circuit ready (next exit rotation will switch in 0ms)");
        }
    });
}

/// 后台静默补建 1 条全新隔离热备电路，填回 `standby` 槽位。
fn spawn_standby_replenish(
    base_client: Arc<TorClient<PreferredRuntime>>,
    standby: SharedTorClient,
    logs: Arc<LogBuffer>,
) {
    tokio::spawn(async move {
        if let Ok(Ok(backup)) = tokio::time::timeout(
            std::time::Duration::from_secs(20),
            base_client.warm_single_isolated_client(443),
        )
        .await
        {
            if let Ok(mut g) = standby.write() {
                *g = Some(backup);
            }
            tor_circmgr::set_standby_ready(true);
            logs.info("Background hot-standby circuit replenished and ready");
        }
    });
}

/// V2.3 冷启动双路并行竞速：Arti 刚就绪时并行构建 2 条 443 出口电路，
/// 胜出者立即接管主流量，慢路保留在后台静默完成并进入热备槽。
pub async fn prime_cold_start_race(
    client: &SharedTorClient,
    standby: &SharedTorClient,
    logs: &Arc<LogBuffer>,
) -> Option<u64> {
    let current = client.read().ok().and_then(|g| g.clone())?;
    match tokio::time::timeout(
        std::time::Duration::from_secs(10),
        current.race_isolated_client_with_standby(443),
    )
    .await
    {
        Ok(Ok((winner, elapsed_ms, standby_rx))) => {
            if let Ok(mut g) = client.write() {
                *g = Some(winner);
            }
            logs.info(format!(
                "Cold-start dual-circuit race won ({elapsed_ms} ms); slower circuit retained as hot-standby"
            ));
            spawn_standby_catcher(standby.clone(), standby_rx, logs.clone());
            Some(elapsed_ms)
        }
        _ => None,
    }
}

/// 原子切换共享 `TorClient` 至全新隔离电路（供手动「换新出口」和代理层自动自愈共用）。
pub fn rotate_shared_client(
    client: &SharedTorClient,
    isolator: &Arc<DomainIsolator>,
    circuit_gen: &Arc<AtomicU64>,
    logs: &LogBuffer,
    auto_reason: Option<&str>,
) -> Result<u64, String> {
    let mut guard = client
        .write()
        .map_err(|_| "Embedded Arti state lock error".to_string())?;
    let current = guard
        .as_ref()
        .ok_or_else(|| "Embedded Arti is not running; cannot rotate circuit".to_string())?;
    let isolated = current.isolated_client();
    *guard = Some(isolated);
    isolator.clear();
    let gen = circuit_gen.fetch_add(1, Ordering::Relaxed) + 1;
    if let Some(reason) = auto_reason {
        logs.warn(format!(
            "{reason}; auto-rotated to fresh isolated circuit gen #{gen}"
        ));
    } else {
        logs.info(format!(
            "Switched to fresh isolated circuit gen #{gen} (new exit for subsequent connections)"
        ));
    }
    Ok(gen)
}

/// V2.3 内核换出口（热备 0ms 瞬切优先 + 双路并行竞速留备）：
/// 1. 若热备槽已有建好的电路，直接 0ms 上位并在后台补充下一条热备；
/// 2. 否则并行竞速建 2 条全新隔离电路，胜出者上位、慢路保留为热备。
pub async fn race_rotate_shared_client(
    client: &SharedTorClient,
    standby: &SharedTorClient,
    isolator: &Arc<DomainIsolator>,
    circuit_gen: &Arc<AtomicU64>,
    logs: &Arc<LogBuffer>,
) -> Result<(u64, Option<u64>, bool), String> {
    // 1. 热备槽命中：0ms 瞬切上线！
    let warm_standby = standby.write().ok().and_then(|mut g| g.take());
    if let Some(backup) = warm_standby {
        tor_circmgr::set_standby_ready(false);
        tor_circmgr::record_standby_hit();
        if let Ok(mut guard) = client.write() {
            *guard = Some(backup.clone());
        }
        isolator.clear();
        let gen = circuit_gen.fetch_add(1, Ordering::Relaxed) + 1;
        logs.info(format!(
            "Hot-standby circuit promoted in 0ms (gen #{gen}); replenishing next standby in background"
        ));
        spawn_standby_replenish(backup, standby.clone(), logs.clone());
        return Ok((gen, Some(0), true));
    }

    // 2. 热备槽暂空：双路并行竞速建路，并保留慢路转为热备
    let current = client
        .read()
        .map_err(|_| "Embedded Arti state lock error".to_string())?
        .as_ref()
        .cloned()
        .ok_or_else(|| "Embedded Arti is not running; cannot rotate circuit".to_string())?;

    match tokio::time::timeout(
        std::time::Duration::from_secs(12),
        current.race_isolated_client_with_standby(443),
    )
    .await
    {
        Ok(Ok((winner, elapsed_ms, standby_rx))) => {
            if let Ok(mut guard) = client.write() {
                *guard = Some(winner);
            }
            isolator.clear();
            let gen = circuit_gen.fetch_add(1, Ordering::Relaxed) + 1;
            logs.info(format!(
                "Dual-circuit race won ({elapsed_ms} ms), switched to gen #{gen} (slower circuit retained as standby)"
            ));
            spawn_standby_catcher(standby.clone(), standby_rx, logs.clone());
            Ok((gen, Some(elapsed_ms), false))
        }
        _ => {
            let gen = rotate_shared_client(client, isolator, circuit_gen, logs, None)?;
            Ok((gen, None, false))
        }
    }
}

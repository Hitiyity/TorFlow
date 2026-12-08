//! 前后端共享的数据结构。所有结构使用 camelCase 序列化，便于 TypeScript 直接消费。

use serde::{Deserialize, Serialize};

/// Tor 连接状态机。Arti 进程启动成功不等于 Tor 网络已连接。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TorState {
    Stopped,
    Starting,
    Bootstrapping,
    Connected,
    Failed,
}

impl TorState {
    pub fn label(&self) -> &'static str {
        match self {
            TorState::Stopped => "Stopped",
            TorState::Starting => "Starting",
            TorState::Bootstrapping => "Bootstrapping Tor Circuit",
            TorState::Connected => "Connected to Tor",
            TorState::Failed => "Connection Failed",
        }
    }
}

fn default_host() -> String {
    "127.0.0.1".into()
}
fn default_proxy_port() -> u16 {
    9150
}
fn default_arti_port() -> u16 {
    9151
}
fn default_log_level() -> String {
    "info".into()
}
fn default_timeout() -> u64 {
    30_000
}
fn default_request_timeout() -> u64 {
    120_000
}
fn default_perf_target() -> String {
    "https://speed.cloudflare.com/__down?bytes=1048576".into()
}
fn default_theme() -> String {
    "dark".into()
}
fn default_true() -> bool {
    true
}
fn default_preheat_ports() -> Vec<u16> {
    vec![80, 443]
}
fn default_preheat_min_exit_circs() -> usize {
    3
}

/// 用户配置，保存为 `%APPDATA%/TorFlow/config.toml`。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Arti 可执行文件路径；留空时自动在程序目录 / PATH 中查找 arti.exe。
    pub arti_path: String,
    /// 本地 SOCKS5 监听地址，安全策略要求只能是 127.0.0.1 或 localhost。
    pub proxy_host: String,
    /// TorFlow 对应用暴露的 SOCKS5 端口。
    pub proxy_port: u16,
    /// Arti 内部 SOCKS 端口（仅本机回环，TorFlow 转发到它）。
    pub arti_socks_port: u16,
    pub auto_reconnect: bool,
    pub auto_start: bool,
    pub allow_lan: bool,
    pub log_level: String,
    pub connect_timeout_ms: u64,
    pub request_timeout_ms: u64,
    pub perf_target: String,
    pub theme: String,
    pub start_minimized: bool,
    /// Arti 连接 Tor 网络时使用的上游代理（socks5://或 http://）；留空则直连。
    pub outbound_proxy: String,
    /// 性能配置档位（conservative / balanced / aggressive），仅调整超时，不动电路与加密。
    pub perf_profile: String,
    /// 网桥地址行（如 "obfs4 host:port <fingerprint> ed25519:... iat-mode=1"），每行一个；非空则通过网桥连接 Tor。
    pub bridge_lines: Vec<String>,
    /// 可插拔传输（PT）二进制路径（如 lyrebird.exe）；留空则由 Arti 从 PATH 查找。
    pub bridge_pt_path: String,
    /// 是否开启电路预热（Arti 的 preemptive circuit construction）。
    pub preheat_enabled: bool,
    /// 启动时预建电路的出口端口（默认 80、443，覆盖常见 HTTP/HTTPS 出口）。
    pub preheat_ports: Vec<u16>,
    /// 每个预测端口至少保持的可用电路数。
    pub preheat_min_exit_circs: usize,
    /// 是否按主域名强制流隔离（默认关闭以复用 Arti 预热电路；开启后不同站点各自新建独立电路）。
    pub domain_isolation: bool,
    /// V2.3：偏好出口国家 ISO 2 字母代码列表（如 ["CH", "NL"]），为空表示全球自动选路。
    pub preferred_exit_countries: Vec<String>,
    /// V2.3：排除出口国家 ISO 2 字母代码列表（如 ["DE"]），在内核选路时避开。
    pub excluded_exit_countries: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            arti_path: String::new(),
            proxy_host: default_host(),
            proxy_port: default_proxy_port(),
            arti_socks_port: default_arti_port(),
            auto_reconnect: default_true(),
            auto_start: false,
            allow_lan: false,
            log_level: default_log_level(),
            connect_timeout_ms: default_timeout(),
            request_timeout_ms: default_request_timeout(),
            perf_target: default_perf_target(),
            theme: default_theme(),
            start_minimized: false,
            outbound_proxy: String::new(),
            perf_profile: "balanced".into(),
            bridge_lines: Vec::new(),
            bridge_pt_path: String::new(),
            preheat_enabled: default_true(),
            preheat_ports: default_preheat_ports(),
            preheat_min_exit_circs: default_preheat_min_exit_circs(),
            domain_isolation: false,
            preferred_exit_countries: Vec::new(),
            excluded_exit_countries: Vec::new(),
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        if !(self.proxy_host == "127.0.0.1" || self.proxy_host.eq_ignore_ascii_case("localhost")) {
            return Err("安全限制：SOCKS5 监听地址只能是 127.0.0.1 或 localhost".into());
        }
        if self.proxy_port < 1024 {
            return Err("代理端口必须大于 1023".into());
        }
        if self.arti_socks_port < 1024 {
            return Err("Arti 内部端口必须大于 1023".into());
        }
        if self.proxy_port == self.arti_socks_port {
            return Err("代理端口与 Arti 内部端口不能相同".into());
        }
        if !self.allow_lan && !(self.proxy_host == "127.0.0.1" || self.proxy_host.eq_ignore_ascii_case("localhost")) {
            return Err("未确认开放局域网访问时，只能监听本机".into());
        }
        if !self.allow_lan && self.proxy_host.eq_ignore_ascii_case("localhost") {
            // localhost 仍然只解析到回环地址，允许。
        }
        if self.connect_timeout_ms < 1_000 || self.connect_timeout_ms > 300_000 {
            return Err("连接超时应在 1000~300000 毫秒之间".into());
        }
        if self.request_timeout_ms < 5_000 || self.request_timeout_ms > 600_000 {
            return Err("请求超时应在 5000~600000 毫秒之间".into());
        }
        if self.preheat_min_exit_circs > 16 {
            return Err("每个预测端口的预热电路数不能超过 16".into());
        }
        Ok(())
    }
}

/// 性能配置档位（需求 3.5-F 配置优化）。
///
/// 诚实说明：档位只调整「连接/请求超时」，不改变 Tor 电路跳数、加密强度或匿名性边界，
/// 因此不会（也不能）以牺牲匿名性换取速度。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PerfProfile {
    pub id: String,
    pub label: String,
    pub description: String,
    pub connect_timeout_ms: u64,
    pub request_timeout_ms: u64,
}

/// 返回可选的性能档位列表。
pub fn perf_profiles() -> Vec<PerfProfile> {
    vec![
        PerfProfile {
            id: "conservative".into(),
            label: "Stability First".into(),
            description: "Longer timeouts for unstable or high-latency circuits".into(),
            connect_timeout_ms: 60_000,
            request_timeout_ms: 180_000,
        },
        PerfProfile {
            id: "balanced".into(),
            label: "Balanced (Default)".into(),
            description: "Default timeouts balancing stability and responsiveness".into(),
            connect_timeout_ms: 30_000,
            request_timeout_ms: 120_000,
        },
        PerfProfile {
            id: "aggressive".into(),
            label: "Low Latency".into(),
            description: "Shorter timeouts, fail fast on stable circuits".into(),
            connect_timeout_ms: 10_000,
            request_timeout_ms: 45_000,
        },
    ]
}

/// 界面展示的实时状态快照。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusSnapshot {
    pub state: TorState,
    pub state_label: String,
    pub stage_text: String,
    pub pid: Option<u32>,
    pub proxy_address: String,
    pub proxy_listening: bool,
    pub arti_socks_address: String,
    pub bootstrap_percent: Option<u8>,
    pub exit_ip: Option<String>,
    pub last_error: Option<String>,
    pub started_at: Option<String>,
    pub uptime_secs: u64,
    pub auto_reconnect: bool,
    pub direct_fallback_blocked: bool,
    #[serde(default)]
    pub portable_mode: bool,
    #[serde(default)]
    pub data_dir: String,
}

impl Default for StatusSnapshot {
    fn default() -> Self {
        Self {
            state: TorState::Stopped,
            state_label: TorState::Stopped.label().into(),
            stage_text: "Not started".into(),
            pid: None,
            proxy_address: "127.0.0.1:9150".into(),
            proxy_listening: false,
            arti_socks_address: "127.0.0.1:9151".into(),
            bootstrap_percent: None,
            exit_ip: None,
            last_error: None,
            started_at: None,
            uptime_secs: 0,
            auto_reconnect: true,
            direct_fallback_blocked: true,
            portable_mode: false,
            data_dir: String::new(),
        }
    }
}

/// 真实三跳 Tor 电路单跳信息（来自本地增强 `tor-circmgr` 内核）。
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CircuitHop {
    pub role: String,
    pub ip: String,
    pub fingerprint: String,
    #[serde(default)]
    pub country: Option<String>,
}

/// 当前处于内核冷却隔离中的坏出口摘要。
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct QuarantinedExit {
    pub fingerprint: String,
    pub remaining_secs: u64,
}

/// 每秒采样的网络统计。全部来自 TorFlow 内置 SOCKS5 代理的真实字节计数。
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StatsSnapshot {
    pub ts: i64,
    pub active_connections: u64,
    pub total_connections: u64,
    pub upload_bps: f64,
    pub download_bps: f64,
    pub upload_total: u64,
    pub download_total: u64,
    pub errors: u64,
    pub uptime_secs: u64,
    /// 复用到 Arti 的连接数（连接复用统计）。
    pub reused_connections: u64,
    /// TorFlow 2.0 内核：当前处于冷却隔离中的故障出口数量。
    #[serde(default)]
    pub quarantined_exits: usize,
    /// TorFlow 2.0 内核：累计主动淘汰的假死电路数。
    #[serde(default)]
    pub retired_bad_tunnels: u64,
    /// TorFlow 2.0 内核：累计触发透明热备重试的次数。
    #[serde(default)]
    pub kernel_retry_attempts: u64,
    /// TorFlow 2.0 内核：透明热备重试成功挽救的请求次数。
    #[serde(default)]
    pub kernel_retry_successes: u64,
    /// TorFlow 2.1 内核：双路并行竞速建路累计次数。
    #[serde(default)]
    pub parallel_races: u64,
    /// TorFlow 2.1 内核：最近一次并行竞速胜出耗时（毫秒）。
    #[serde(default)]
    pub last_race_winner_ms: u64,
    /// TorFlow 2.3 内核：后台热备电路是否已就绪（0ms 瞬切待命）。
    #[serde(default)]
    pub standby_ready: bool,
    /// TorFlow 2.3 内核：热备电路 0ms 瞬切累计命中次数。
    #[serde(default)]
    pub standby_hits: u64,
    /// TorFlow 2.2 内核：最近建立的真实 3 跳电路拓扑（Guard → Middle → Exit）。
    #[serde(default)]
    pub circuit_hops: Vec<CircuitHop>,
    /// TorFlow 2.2 内核：当前冷却隔离中的坏出口列表。
    #[serde(default)]
    pub quarantined_list: Vec<QuarantinedExit>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub ts: String,
    pub level: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionTest {
    pub ok: bool,
    pub exit_ip: Option<String>,
    pub is_tor: Option<bool>,
    pub latency_ms: Option<f64>,
    pub checked_at: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PerfRequest {
    pub rounds: u32,
    pub target_url: String,
    pub include_download: bool,
    pub include_upload: bool,
    pub download_bytes: u64,
    pub upload_bytes: u64,
}

impl Default for PerfRequest {
    fn default() -> Self {
        Self {
            rounds: 3,
            target_url: "https://check.torproject.org/api/ip".into(),
            include_download: true,
            include_upload: false,
            download_bytes: 1_048_576,
            upload_bytes: 262_144,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PerfRound {
    pub index: u32,
    pub ok: bool,
    pub connect_ms: Option<f64>,
    pub ttfb_ms: Option<f64>,
    pub total_ms: Option<f64>,
    pub bytes: u64,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PerfReport {
    pub id: i64,
    pub started_at: String,
    pub target: String,
    pub rounds: u32,
    pub success_count: u32,
    pub avg_ms: Option<f64>,
    pub p50_ms: Option<f64>,
    pub p95_ms: Option<f64>,
    pub min_ms: Option<f64>,
    pub max_ms: Option<f64>,
    pub download_bps: Option<f64>,
    pub upload_bps: Option<f64>,
    pub total_bytes: u64,
    pub exit_ip: Option<String>,
    pub notes: String,
    pub details: Vec<PerfRound>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecurityAudit {
    pub direct_ip: Option<String>,
    pub exit_ip: Option<String>,
    pub exit_ip_differs: Option<bool>,
    pub proxy_only: bool,
    pub dns_mode: String,
    pub notes: Vec<String>,
    pub checked_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticStep {
    pub id: String,
    pub title: String,
    /// "ok" | "warn" | "fail"
    pub status: String,
    pub latency_ms: Option<f64>,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticReport {
    pub ok: bool,
    pub slow_circuit: bool,
    pub exit_ip: Option<String>,
    pub summary: String,
    pub steps: Vec<DiagnosticStep>,
    pub checked_at: String,
}

/// 供前端调用的命令错误统一为字符串。
pub type CmdResult<T> = Result<T, String>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_loopback_only() {
        let s = Settings::default();
        assert!(s.validate().is_ok());
        assert_eq!(s.proxy_host, "127.0.0.1");
        assert!(!s.allow_lan);
        assert_ne!(s.proxy_port, s.arti_socks_port);
    }

    #[test]
    fn rejects_public_listener() {
        let mut s = Settings::default();
        s.proxy_host = "0.0.0.0".into();
        assert!(s.validate().is_err(), "默认不允许监听非回环地址");
    }

    #[test]
    fn rejects_privileged_or_equal_ports() {
        let mut s = Settings::default();
        s.proxy_port = 80;
        assert!(s.validate().is_err());

        let mut s = Settings::default();
        s.arti_socks_port = s.proxy_port;
        assert!(s.validate().is_err());
    }

    #[test]
    fn settings_serialize_as_camel_case() {
        let json = serde_json::to_string(&Settings::default()).unwrap();
        assert!(json.contains("\"proxyPort\""));
        assert!(json.contains("\"artiSocksPort\""));
        assert!(!json.contains("proxy_port"));
    }
}

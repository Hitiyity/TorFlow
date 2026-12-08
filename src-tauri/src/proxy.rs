//! 内置 SOCKS5 代理服务。
//!
//! 设计要点（安全与性能）：
//! - 只监听回环地址，拒绝非本机连接；
//! - 生产模式直接经内嵌 `arti-client` 的 `TorClient::connect((host, port))` 转发至 Tor，
//!   零本地回环中转，绝不存在直连回退路径；
//! - 域名以原始字符串交由 Arti 在 Tor 内部完成远程 DNS 解析，本机不做目标域名解析；
//! - 按块实时累加真实上下行字节计数，供监控面板每秒刷新。

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
    time::timeout,
};

use arti_client::StreamPrefs;

use crate::{
    arti::{rotate_shared_client, DomainIsolator, SharedTorClient},
    logging::LogBuffer,
};

/// 代理上游目标：生产环境使用内嵌 `arti-client` 直连（可选按域名流隔离 + 出口超时自愈）；单元测试可注入模拟 SOCKS5 端口。
#[derive(Clone)]
pub enum ProxyUpstream {
    EmbeddedArti {
        client: SharedTorClient,
        isolator: Arc<DomainIsolator>,
        circuit_gen: Arc<AtomicU64>,
        domain_isolation: bool,
    },
    #[allow(dead_code)]
    Socks5Port(u16),
}

/// 出口节点健康守卫：检测普通站点的连续出口超时，带滑动窗口与冷却防抖，
/// 触发时自动静默切换到全新 Tor 出口电路，避免假死出口拖垮后续所有请求。
#[derive(Default)]
struct ExitHealthState {
    consecutive_timeouts: u32,
    window_started: Option<Instant>,
    last_auto_rotate: Option<Instant>,
}

pub(crate) struct ExitHealthGuard {
    state: Mutex<ExitHealthState>,
    threshold: u32,
    window: Duration,
    cooldown: Duration,
}

impl Default for ExitHealthGuard {
    fn default() -> Self {
        Self::new(2, Duration::from_secs(60), Duration::from_secs(45))
    }
}

impl ExitHealthGuard {
    fn new(threshold: u32, window: Duration, cooldown: Duration) -> Self {
        Self {
            state: Mutex::new(ExitHealthState::default()),
            threshold: threshold.max(1),
            window,
            cooldown,
        }
    }

    fn record_success(&self) {
        if let Ok(mut g) = self.state.lock() {
            g.consecutive_timeouts = 0;
            g.window_started = None;
        }
    }

    fn record_exit_timeout(&self, now: Instant) -> bool {
        let Ok(mut g) = self.state.lock() else {
            return false;
        };
        if let Some(start) = g.window_started {
            if now.saturating_duration_since(start) > self.window {
                g.consecutive_timeouts = 0;
                g.window_started = Some(now);
            }
        } else {
            g.window_started = Some(now);
        }
        g.consecutive_timeouts += 1;
        if g.consecutive_timeouts < self.threshold {
            return false;
        }
        if let Some(last) = g.last_auto_rotate {
            if now.saturating_duration_since(last) < self.cooldown {
                return false;
            }
        }
        g.consecutive_timeouts = 0;
        g.window_started = None;
        g.last_auto_rotate = Some(now);
        true
    }
}

fn is_exit_timeout_error(err_text: &str) -> bool {
    let lower = err_text.to_ascii_lowercase();
    lower.contains("operation timed out at exit")
        || lower.contains("timed out while waiting for answer from exit")
}

pub struct ProxyStats {
    pub active: AtomicU64,
    pub total: AtomicU64,
    pub upload: AtomicU64,
    pub download: AtomicU64,
    pub errors: AtomicU64,
    /// 复用电路/连接数统计。
    pub reused: AtomicU64,
    started: Mutex<Option<Instant>>,
}

impl Default for ProxyStats {
    fn default() -> Self {
        Self {
            active: AtomicU64::new(0),
            total: AtomicU64::new(0),
            upload: AtomicU64::new(0),
            download: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            reused: AtomicU64::new(0),
            started: Mutex::new(None),
        }
    }
}

impl ProxyStats {
    pub fn new() -> Self {
        let s = Self::default();
        if let Ok(mut g) = s.started.lock() {
            *g = Some(Instant::now());
        }
        s
    }

    pub fn uptime_secs(&self) -> u64 {
        self.started
            .lock()
            .ok()
            .and_then(|g| *g)
            .map(|t| t.elapsed().as_secs())
            .unwrap_or(0)
    }
}

pub struct ProxyHandle {
    pub stats: Arc<ProxyStats>,
    pub listening: Arc<AtomicBool>,
    #[allow(dead_code)]
    pub http_port: Option<u16>,
    shutdown: Option<oneshot::Sender<()>>,
    task: Option<tokio::task::JoinHandle<()>>,
    http_shutdown: Option<oneshot::Sender<()>>,
    http_task: Option<tokio::task::JoinHandle<()>>,
}

impl ProxyHandle {
    pub fn stop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(task) = self.task.take() {
            task.abort();
        }
        if let Some(tx) = self.http_shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(task) = self.http_task.take() {
            task.abort();
        }
        self.listening.store(false, Ordering::Relaxed);
    }
}

impl Drop for ProxyHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 检查端口是否可绑定（用于端口占用检测）。
pub fn is_port_free(host: &str, port: u16) -> bool {
    let host = if host.eq_ignore_ascii_case("localhost") { "127.0.0.1" } else { host };
    std::net::TcpListener::bind((host, port)).is_ok()
}

pub fn start(
    port: u16,
    upstream: ProxyUpstream,
    connect_timeout_ms: u64,
    logs: Arc<LogBuffer>,
) -> Result<ProxyHandle, String> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let std_listener = std::net::TcpListener::bind(addr)
        .map_err(|e| format!("Failed to listen on 127.0.0.1:{port} (port may be in use): {e}"))?;
    std_listener
        .set_nonblocking(true)
        .map_err(|e| format!("Failed to configure listener socket: {e}"))?;
    let listener = TcpListener::from_std(std_listener).map_err(|e| format!("Failed to create async listener: {e}"))?;

    let stats = Arc::new(ProxyStats::new());
    let listening = Arc::new(AtomicBool::new(true));
    let exit_health = Arc::new(ExitHealthGuard::default());
    let (tx, rx) = oneshot::channel();
    let connect_timeout = Duration::from_millis(connect_timeout_ms.clamp(1_000, 300_000));

    let mode_desc = match &upstream {
        ProxyUpstream::EmbeddedArti {
            domain_isolation: true,
            ..
        } => "Embedded Arti kernel (in-process + per-domain isolation + parallel race self-healing)".to_string(),
        ProxyUpstream::EmbeddedArti {
            domain_isolation: false,
            ..
        } => "Embedded Arti kernel (in-process + preheated pool + parallel race self-healing)".to_string(),
        ProxyUpstream::Socks5Port(p) => format!("SOCKS5 upstream 127.0.0.1:{p}"),
    };

    let task = tokio::spawn(run(
        listener,
        upstream.clone(),
        connect_timeout,
        stats.clone(),
        logs.clone(),
        listening.clone(),
        exit_health.clone(),
        rx,
    ));

    logs.info(format!("SOCKS5 proxy listening on 127.0.0.1:{port} ({mode_desc})"));

    // V2.1：同步启动本地 HTTP CONNECT 代理入口（默认 SOCKS5 端口 + 8，如 9158），
    // 共享内嵌 Arti 内核与远程 DNS，便于 git / npm / pip / curl 等工具直接使用。
    let candidate_http_port = port.checked_add(8).filter(|&p| p >= 1024);
    let (http_port, http_shutdown, http_task) = match candidate_http_port {
        Some(hp) => match std::net::TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, hp)))
            .and_then(|l| {
                l.set_nonblocking(true)?;
                TcpListener::from_std(l)
            }) {
            Ok(http_listener) => {
                let (htx, hrx) = oneshot::channel();
                let htask = tokio::spawn(run_http_connect(
                    http_listener,
                    upstream,
                    connect_timeout,
                    stats.clone(),
                    logs.clone(),
                    exit_health,
                    hrx,
                ));
                logs.info(format!(
                    "HTTP CONNECT proxy listening on 127.0.0.1:{hp} (shared embedded Arti kernel, remote DNS)"
                ));
                (Some(hp), Some(htx), Some(htask))
            }
            Err(e) => {
                logs.warn(format!(
                    "HTTP CONNECT port 127.0.0.1:{hp} unavailable, falling back to SOCKS5 only: {e}"
                ));
                (None, None, None)
            }
        },
        None => (None, None, None),
    };

    Ok(ProxyHandle {
        stats,
        listening,
        http_port,
        shutdown: Some(tx),
        task: Some(task),
        http_shutdown,
        http_task,
    })
}

#[allow(clippy::too_many_arguments)]
async fn run(
    listener: TcpListener,
    upstream: ProxyUpstream,
    connect_timeout: Duration,
    stats: Arc<ProxyStats>,
    logs: Arc<LogBuffer>,
    listening: Arc<AtomicBool>,
    exit_health: Arc<ExitHealthGuard>,
    mut shutdown: oneshot::Receiver<()>,
) {
    loop {
        tokio::select! {
            _ = &mut shutdown => break,
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, peer)) => {
                        if !peer.ip().is_loopback() {
                            logs.warn(format!("Rejected non-loopback connection: {peer}"));
                            continue;
                        }
                        stats.total.fetch_add(1, Ordering::Relaxed);
                        let stats2 = stats.clone();
                        let logs2 = logs.clone();
                        let up2 = upstream.clone();
                        let health2 = exit_health.clone();
                        tokio::spawn(async move {
                            handle(stream, up2, connect_timeout, stats2, logs2, health2).await;
                        });
                    }
                    Err(e) => {
                        logs.warn(format!("Proxy accept failed: {e}"));
                        tokio::time::sleep(Duration::from_millis(80)).await;
                    }
                }
            }
        }
    }
    listening.store(false, Ordering::Relaxed);
    logs.info("SOCKS5 proxy listener closed");
}

async fn handle(
    mut client: TcpStream,
    upstream: ProxyUpstream,
    connect_timeout: Duration,
    stats: Arc<ProxyStats>,
    logs: Arc<LogBuffer>,
    exit_health: Arc<ExitHealthGuard>,
) {
    stats.active.fetch_add(1, Ordering::Relaxed);
    let result = handle_inner(&mut client, &upstream, connect_timeout, &stats, &logs, &exit_health).await;
    if let Err(e) = result {
        stats.errors.fetch_add(1, Ordering::Relaxed);
        logs.warn(format!("Proxy connection failed: {e}"));
    }
    stats.active.fetch_sub(1, Ordering::Relaxed);
}

struct TargetAddr {
    host: String,
    port: u16,
    raw_request: Vec<u8>,
}

async fn handle_inner(
    client: &mut TcpStream,
    upstream: &ProxyUpstream,
    connect_timeout: Duration,
    stats: &Arc<ProxyStats>,
    logs: &Arc<LogBuffer>,
    exit_health: &Arc<ExitHealthGuard>,
) -> Result<(), String> {
    client
        .set_nodelay(true)
        .map_err(|e| format!("设置 TCP_NODELAY 失败: {e}"))?;

    // ---- SOCKS5 握手：仅支持无认证 ----
    let mut head = [0u8; 2];
    timeout(Duration::from_secs(10), client.read_exact(&mut head))
        .await
        .map_err(|_| "读取握手超时".to_string())?
        .map_err(|e| format!("读取握手失败: {e}"))?;
    if head[0] != 0x05 {
        return Err(format!("不支持的 SOCKS 版本：{}", head[0]));
    }
    let mut methods = vec![0u8; head[1] as usize];
    client
        .read_exact(&mut methods)
        .await
        .map_err(|e| format!("读取认证方法失败: {e}"))?;
    if !methods.contains(&0x00) {
        let _ = client.write_all(&[0x05, 0xFF]).await;
        return Err("客户端不支持无认证方式".into());
    }
    client
        .write_all(&[0x05, 0x00])
        .await
        .map_err(|e| format!("写握手响应失败: {e}"))?;

    // ---- 读取 CONNECT 请求 ----
    let mut req_head = [0u8; 4];
    client
        .read_exact(&mut req_head)
        .await
        .map_err(|e| format!("读取请求失败: {e}"))?;
    if req_head[0] != 0x05 {
        return Err("请求版本错误".into());
    }
    if req_head[1] != 0x01 {
        let _ = send_reply(client, 0x07).await;
        return Err("仅支持 SOCKS5 CONNECT".into());
    }

    let target = match req_head[3] {
        0x01 => {
            let mut addr = [0u8; 4];
            let mut port_b = [0u8; 2];
            client.read_exact(&mut addr).await.map_err(|e| e.to_string())?;
            client.read_exact(&mut port_b).await.map_err(|e| e.to_string())?;
            let port = u16::from_be_bytes(port_b);
            let mut raw = vec![0x05, 0x01, 0x00, 0x01];
            raw.extend_from_slice(&addr);
            raw.extend_from_slice(&port_b);
            TargetAddr {
                host: Ipv4Addr::new(addr[0], addr[1], addr[2], addr[3]).to_string(),
                port,
                raw_request: raw,
            }
        }
        0x04 => {
            let mut addr = [0u8; 16];
            let mut port_b = [0u8; 2];
            client.read_exact(&mut addr).await.map_err(|e| e.to_string())?;
            client.read_exact(&mut port_b).await.map_err(|e| e.to_string())?;
            let port = u16::from_be_bytes(port_b);
            let mut raw = vec![0x05, 0x01, 0x00, 0x04];
            raw.extend_from_slice(&addr);
            raw.extend_from_slice(&port_b);
            TargetAddr {
                host: IpAddr::V6(Ipv6Addr::from(addr)).to_string(),
                port,
                raw_request: raw,
            }
        }
        0x03 => {
            let mut len = [0u8; 1];
            client.read_exact(&mut len).await.map_err(|e| e.to_string())?;
            let mut domain = vec![0u8; len[0] as usize];
            client.read_exact(&mut domain).await.map_err(|e| e.to_string())?;
            let mut port_b = [0u8; 2];
            client.read_exact(&mut port_b).await.map_err(|e| e.to_string())?;
            let port = u16::from_be_bytes(port_b);
            let mut raw = vec![0x05, 0x01, 0x00, 0x03, len[0]];
            raw.extend_from_slice(&domain);
            raw.extend_from_slice(&port_b);
            TargetAddr {
                host: String::from_utf8_lossy(&domain).to_string(),
                port,
                raw_request: raw,
            }
        }
        other => {
            let _ = send_reply(client, 0x08).await;
            return Err(format!("不支持的地址类型：{other}"));
        }
    };

    match upstream {
        ProxyUpstream::EmbeddedArti {
            client: shared,
            isolator,
            circuit_gen,
            domain_isolation,
        } => {
            forward_via_embedded_arti(
                client,
                shared,
                isolator,
                circuit_gen,
                *domain_isolation,
                &target,
                connect_timeout,
                stats,
                logs,
                exit_health,
            )
            .await
        }
        ProxyUpstream::Socks5Port(port) => {
            forward_via_socks5(client, *port, &target, connect_timeout, stats).await
        }
    }
}

/// HTTP CONNECT 本地回环代理主循环（共享内嵌 Arti 内核，绝不直连回退）。
async fn run_http_connect(
    listener: TcpListener,
    upstream: ProxyUpstream,
    connect_timeout: Duration,
    stats: Arc<ProxyStats>,
    logs: Arc<LogBuffer>,
    exit_health: Arc<ExitHealthGuard>,
    mut shutdown: oneshot::Receiver<()>,
) {
    loop {
        tokio::select! {
            _ = &mut shutdown => break,
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, peer)) => {
                        if !peer.ip().is_loopback() {
                            logs.warn(format!("HTTP proxy rejected non-loopback connection: {peer}"));
                            continue;
                        }
                        stats.total.fetch_add(1, Ordering::Relaxed);
                        let stats2 = stats.clone();
                        let logs2 = logs.clone();
                        let up2 = upstream.clone();
                        let health2 = exit_health.clone();
                        tokio::spawn(async move {
                            handle_http(stream, up2, connect_timeout, stats2, logs2, health2).await;
                        });
                    }
                    Err(e) => {
                        logs.warn(format!("HTTP proxy accept failed: {e}"));
                        tokio::time::sleep(Duration::from_millis(80)).await;
                    }
                }
            }
        }
    }
}

async fn handle_http(
    mut client: TcpStream,
    upstream: ProxyUpstream,
    connect_timeout: Duration,
    stats: Arc<ProxyStats>,
    logs: Arc<LogBuffer>,
    exit_health: Arc<ExitHealthGuard>,
) {
    stats.active.fetch_add(1, Ordering::Relaxed);
    let result = handle_http_inner(&mut client, &upstream, connect_timeout, &stats, &logs, &exit_health).await;
    if let Err(e) = result {
        stats.errors.fetch_add(1, Ordering::Relaxed);
        logs.warn(format!("HTTP proxy connection failed: {e}"));
    }
    stats.active.fetch_sub(1, Ordering::Relaxed);
}

fn parse_connect_host_port(authority: &str) -> Result<(String, u16), String> {
    let trimmed = authority.trim();
    if let Some(rest) = trimmed.strip_prefix('[') {
        let (host, port_part) = rest
            .split_once("]:")
            .ok_or_else(|| format!("无效的 IPv6 CONNECT 目标：{trimmed}"))?;
        let port: u16 = port_part
            .parse()
            .map_err(|_| format!("无效端口：{port_part}"))?;
        return Ok((host.to_string(), port));
    }
    let (host, port_part) = trimmed
        .rsplit_once(':')
        .ok_or_else(|| format!("CONNECT 目标缺少端口：{trimmed}"))?;
    if host.is_empty() {
        return Err("CONNECT 目标主机为空".into());
    }
    let port: u16 = port_part
        .parse()
        .map_err(|_| format!("无效端口：{port_part}"))?;
    Ok((host.to_string(), port))
}

async fn handle_http_inner(
    client: &mut TcpStream,
    upstream: &ProxyUpstream,
    connect_timeout: Duration,
    stats: &Arc<ProxyStats>,
    logs: &Arc<LogBuffer>,
    exit_health: &Arc<ExitHealthGuard>,
) -> Result<(), String> {
    client
        .set_nodelay(true)
        .map_err(|e| format!("设置 TCP_NODELAY 失败: {e}"))?;

    // 读取 HTTP 请求头直到 \r\n\r\n（上限 8 KiB）
    let mut buf = Vec::with_capacity(512);
    let mut chunk = [0u8; 512];
    loop {
        let n = timeout(Duration::from_secs(10), client.read(&mut chunk))
            .await
            .map_err(|_| "读取 HTTP 代理请求超时".to_string())?
            .map_err(|e| format!("读取 HTTP 代理请求失败: {e}"))?;
        if n == 0 {
            return Err("客户端提前关闭连接".into());
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
        if buf.len() > 8192 {
            let _ = client
                .write_all(b"HTTP/1.1 431 Request Header Fields Too Large\r\n\r\n")
                .await;
            return Err("HTTP 请求头过大".into());
        }
    }

    let req_text = String::from_utf8_lossy(&buf);
    let first_line = req_text.lines().next().unwrap_or_default().trim();
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let authority = parts.next().unwrap_or_default();
    if !method.eq_ignore_ascii_case("CONNECT") {
        let _ = client
            .write_all(
                b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await;
        return Err(format!("HTTP 代理仅支持 CONNECT 隧道，收到：{method}"));
    }

    let (host, port) = match parse_connect_host_port(authority) {
        Ok(hp) => hp,
        Err(e) => {
            let _ = client
                .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n")
                .await;
            return Err(e);
        }
    };

    match upstream {
        ProxyUpstream::EmbeddedArti {
            client: shared,
            isolator,
            circuit_gen,
            domain_isolation,
        } => {
            let tor_stream = match connect_embedded_arti(
                shared,
                isolator,
                circuit_gen,
                *domain_isolation,
                &host,
                port,
                connect_timeout,
                logs,
                exit_health,
            )
            .await
            {
                Ok(s) => s,
                Err((timed_out, msg)) => {
                    let resp = if timed_out {
                        b"HTTP/1.1 504 Gateway Timeout\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .as_slice()
                    } else {
                        b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .as_slice()
                    };
                    let _ = client.write_all(resp).await;
                    return Err(msg);
                }
            };
            stats.reused.fetch_add(1, Ordering::Relaxed);
            client
                .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .await
                .map_err(|e| format!("写 HTTP 200 隧道响应失败: {e}"))?;
            let (tor_read, tor_write) = tor_stream.split();
            relay_streams(client, tor_read, tor_write, stats).await
        }
        ProxyUpstream::Socks5Port(_) => {
            let _ = client
                .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
                .await;
            Err("HTTP CONNECT 仅支持内嵌 Arti 模式".into())
        }
    }
}

/// 共享的内嵌 Arti 建连逻辑（供 SOCKS5 与 HTTP CONNECT 共同调用，返回 `(是否超时, 错误说明)`）。
#[allow(clippy::too_many_arguments)]
async fn connect_embedded_arti(
    shared: &SharedTorClient,
    isolator: &Arc<DomainIsolator>,
    circuit_gen: &Arc<AtomicU64>,
    domain_isolation: bool,
    host: &str,
    port: u16,
    connect_timeout: Duration,
    logs: &Arc<LogBuffer>,
    exit_health: &Arc<ExitHealthGuard>,
) -> Result<arti_client::DataStream, (bool, String)> {
    let tor = shared.read().ok().and_then(|g| g.clone());
    let Some(tor) = tor else {
        return Err((
            false,
            format!("Embedded Arti not ready ({host}:{port}); direct fallback blocked"),
        ));
    };

    let is_onion = host.to_ascii_lowercase().ends_with(".onion");
    let effective_timeout = if is_onion {
        connect_timeout.max(Duration::from_secs(60))
    } else {
        connect_timeout.max(Duration::from_secs(38))
    };

    let connect_fut = async {
        if domain_isolation {
            let mut prefs = StreamPrefs::new();
            prefs.set_isolation(isolator.token_for(host));
            tor.connect_with_prefs((host, port), &prefs).await
        } else {
            tor.connect((host, port)).await
        }
    };

    match timeout(effective_timeout, connect_fut).await {
        Ok(Ok(s)) => {
            if !is_onion {
                exit_health.record_success();
            }
            Ok(s)
        }
        Ok(Err(e)) => {
            let err_str = e.to_string();
            if !is_onion
                && is_exit_timeout_error(&err_str)
                && exit_health.record_exit_timeout(Instant::now())
            {
                let _ = rotate_shared_client(
                    shared,
                    isolator,
                    circuit_gen,
                    logs,
                    Some("Detected consecutive Tor exit timeouts"),
                );
            }
            if is_onion && port == 443 {
                return Err((
                    false,
                    format!(
                        "Onion service connect failed ({host}:443; note many .onion sites only listen on HTTP port 80): {err_str}"
                    ),
                ));
            }
            Err((false, format!("Tor connect failed ({host}:{port}): {err_str}")))
        }
        Err(_) => {
            if !is_onion && exit_health.record_exit_timeout(Instant::now()) {
                let _ = rotate_shared_client(
                    shared,
                    isolator,
                    circuit_gen,
                    logs,
                    Some("Detected consecutive Tor exit connect timeouts"),
                );
            }
            if is_onion {
                return Err((
                    true,
                    format!(
                        "Onion service connect timed out ({host}:{port}, waited {}s; site may be offline or HTTP-only on port 80)",
                        effective_timeout.as_secs()
                    ),
                ));
            }
            Err((true, format!("Tor connect timed out ({host}:{port})")))
        }
    }
}

/// 生产路径：直接通过内嵌 `arti-client` 建立 Tor `DataStream`（绝不直连目标地址）。
#[allow(clippy::too_many_arguments)]
async fn forward_via_embedded_arti(
    client: &mut TcpStream,
    shared: &SharedTorClient,
    isolator: &Arc<DomainIsolator>,
    circuit_gen: &Arc<AtomicU64>,
    domain_isolation: bool,
    target: &TargetAddr,
    connect_timeout: Duration,
    stats: &Arc<ProxyStats>,
    logs: &Arc<LogBuffer>,
    exit_health: &Arc<ExitHealthGuard>,
) -> Result<(), String> {
    let tor_stream = match connect_embedded_arti(
        shared,
        isolator,
        circuit_gen,
        domain_isolation,
        &target.host,
        target.port,
        connect_timeout,
        logs,
        exit_health,
    )
    .await
    {
        Ok(s) => s,
        Err((timed_out, msg)) => {
            let _ = send_reply(client, if timed_out { 0x04 } else { 0x01 }).await;
            return Err(msg);
        }
    };

    stats.reused.fetch_add(1, Ordering::Relaxed);
    send_reply(client, 0x00)
        .await
        .map_err(|e| format!("发送 CONNECT 成功响应失败: {e}"))?;

    let (tor_read, tor_write) = tor_stream.split();
    relay_streams(client, tor_read, tor_write, stats).await
}

/// 测试/兼容路径：转发给本机 SOCKS5 端口（原样转发 ATYP=0x03 域名，绝不直连）。
async fn forward_via_socks5(
    client: &mut TcpStream,
    arti_port: u16,
    target: &TargetAddr,
    connect_timeout: Duration,
    stats: &Arc<ProxyStats>,
) -> Result<(), String> {
    let mut arti = match timeout(connect_timeout, TcpStream::connect((Ipv4Addr::LOCALHOST, arti_port))).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => {
            let _ = send_reply(client, 0x01).await;
            return Err(format!("上游 SOCKS 端口不可用（{}:{}）：{e}", target.host, target.port));
        }
        Err(_) => {
            let _ = send_reply(client, 0x04).await;
            return Err(format!("连接上游 SOCKS 超时（{}:{}）", target.host, target.port));
        }
    };
    arti.set_nodelay(true).ok();

    if let Err(e) = timeout(Duration::from_secs(5), arti.write_all(&[0x05, 0x01, 0x00])).await {
        let _ = send_reply(client, 0x01).await;
        return Err(format!("上游握手超时: {e}"));
    }
    let mut greeting = [0u8; 2];
    match timeout(Duration::from_secs(5), arti.read_exact(&mut greeting)).await {
        Ok(Ok(_)) if greeting == [0x05, 0x00] => {}
        _ => {
            let _ = send_reply(client, 0x01).await;
            return Err("上游拒绝无认证 SOCKS5 连接".into());
        }
    }
    if let Err(e) = arti.write_all(&target.raw_request).await {
        let _ = send_reply(client, 0x01).await;
        return Err(format!("发送 CONNECT 失败: {e}"));
    }

    let mut reply_head = [0u8; 4];
    match timeout(connect_timeout.max(Duration::from_secs(10)), arti.read_exact(&mut reply_head)).await {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => {
            let _ = send_reply(client, 0x01).await;
            return Err(format!("读取上游 CONNECT 回复失败: {e}"));
        }
        Err(_) => {
            let _ = send_reply(client, 0x04).await;
            return Err("上游 CONNECT 回复超时".into());
        }
    }
    if reply_head[0] != 0x05 || reply_head[1] != 0x00 {
        let _ = send_reply(client, reply_head[1].max(0x01)).await;
        return Err(format!("上游拒绝连接（回复码 {}）", reply_head[1]));
    }
    let rest_len = match reply_head[3] {
        0x01 => 6,
        0x04 => 18,
        0x03 => {
            let mut len = [0u8; 1];
            arti.read_exact(&mut len).await.map_err(|e| e.to_string())?;
            let mut tail = vec![0u8; len[0] as usize + 2];
            arti.read_exact(&mut tail).await.map_err(|e| e.to_string())?;
            let mut full = vec![0x05, 0x00, 0x00, 0x03, len[0]];
            full.extend_from_slice(&tail);
            client.write_all(&full).await.map_err(|e| e.to_string())?;
            let (ar, aw) = arti.into_split();
            return relay_streams(client, ar, aw, stats).await;
        }
        other => {
            let _ = send_reply(client, 0x08).await;
            return Err(format!("未知地址类型：{other}"));
        }
    };
    let mut tail = vec![0u8; rest_len];
    arti.read_exact(&mut tail).await.map_err(|e| e.to_string())?;
    let mut full = vec![0x05, 0x00, 0x00, reply_head[3]];
    full.extend_from_slice(&tail);
    client.write_all(&full).await.map_err(|e| e.to_string())?;

    let (ar, aw) = arti.into_split();
    relay_streams(client, ar, aw, stats).await
}

/// 双向转发并按块实时累加字节计数到 `ProxyStats`，确保长连接期间监控速率实时刷新。
async fn relay_streams<R, W>(
    client: &mut TcpStream,
    mut up_read: R,
    mut up_write: W,
    stats: &Arc<ProxyStats>,
) -> Result<(), String>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let (mut client_read, mut client_write) = client.split();
    let stats_up = stats.clone();
    let stats_down = stats.clone();

    let c2a = async move {
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            match client_read.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    stats_up.upload.fetch_add(n as u64, Ordering::Relaxed);
                    if up_write.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                    // 关键：arti_client::DataStream 会将不满一个 Tor Cell（498B）的数据
                    // （如 TLS ClientHello）缓冲在内存中，必须显式 flush 才会立即发往 Tor 电路！
                    if up_write.flush().await.is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        let _ = up_write.shutdown().await;
    };
    let a2c = async move {
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            match up_read.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    stats_down.download.fetch_add(n as u64, Ordering::Relaxed);
                    if client_write.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                    if client_write.flush().await.is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        let _ = client_write.shutdown().await;
    };
    tokio::join!(c2a, a2c);
    Ok(())
}

async fn send_reply(stream: &mut TcpStream, code: u8) -> std::io::Result<()> {
    stream.write_all(&[0x05, code, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await
}

/// 由单元测试使用：建立到本地代理的 SOCKS5 CONNECT，并返回读取到的回复码。
#[cfg(test)]
pub async fn socks5_connect_test(proxy_port: u16, host: &str, port: u16) -> Result<u8, String> {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, proxy_port))
        .await
        .map_err(|e| e.to_string())?;
    stream.write_all(&[0x05, 0x01, 0x00]).await.map_err(|e| e.to_string())?;
    let mut greeting = [0u8; 2];
    stream.read_exact(&mut greeting).await.map_err(|e| e.to_string())?;
    if greeting != [0x05, 0x00] {
        return Err("greeting 失败".into());
    }
    let mut req = vec![0x05, 0x01, 0x00, 0x03, host.len() as u8];
    req.extend_from_slice(host.as_bytes());
    req.extend_from_slice(&port.to_be_bytes());
    stream.write_all(&req).await.map_err(|e| e.to_string())?;
    let mut reply = [0u8; 4];
    stream.read_exact(&mut reply).await.map_err(|e| e.to_string())?;
    Ok(reply[1])
}

#[cfg(test)]
mod tests {
    use std::sync::RwLock;

    use super::*;

    fn free_port() -> u16 {
        std::net::TcpListener::bind(("127.0.0.1", 0))
            .expect("bind ephemeral")
            .local_addr()
            .expect("addr")
            .port()
    }

    /// 内嵌 Arti 未就绪时必须明确拒绝客户端，绝不能直连目标站点。
    #[tokio::test]
    async fn refuses_when_embedded_arti_not_ready() {
        let port = free_port();
        let empty: SharedTorClient = Arc::new(RwLock::new(None));
        let isolator = Arc::new(DomainIsolator::default());
        let circuit_gen = Arc::new(AtomicU64::new(1));
        let logs = Arc::new(LogBuffer::default());
        let mut handle = start(
            port,
            ProxyUpstream::EmbeddedArti {
                client: empty,
                isolator,
                circuit_gen,
                domain_isolation: false,
            },
            5_000,
            logs,
        )
        .expect("启动测试代理");
        tokio::time::sleep(Duration::from_millis(60)).await;

        let code = socks5_connect_test(port, "example.com", 80)
            .await
            .expect("客户端应收到 SOCKS5 回复");
        assert_ne!(code, 0x00, "内嵌 Arti 未就绪时绝不能直连回退");
        assert!(handle.stats.errors.load(Ordering::Relaxed) >= 1);
        handle.stop();
    }

    /// 上游不可用时必须明确拒绝客户端，绝不能改为直连目标站点。
    #[tokio::test]
    async fn refuses_when_arti_unavailable() {
        let port = free_port();
        let dead_arti = free_port();
        let logs = Arc::new(LogBuffer::default());
        let mut handle = start(port, ProxyUpstream::Socks5Port(dead_arti), 5_000, logs).expect("启动测试代理");
        tokio::time::sleep(Duration::from_millis(60)).await;

        let code = socks5_connect_test(port, "example.com", 80)
            .await
            .expect("客户端应收到 SOCKS5 回复");
        assert_ne!(code, 0x00, "Arti 不可用时不能报告成功（否则就是直连回退）");
        assert!(handle.stats.errors.load(Ordering::Relaxed) >= 1);
        handle.stop();
    }

    /// 域名必须以 ATYP=0x03 原样转发给 Arti，本机不做 DNS 解析。
    #[tokio::test]
    async fn forwards_domain_to_arti_without_local_dns() {
        let arti_listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("mock arti bind");
        let arti_port = arti_listener.local_addr().expect("addr").port();
        let seen: Arc<Mutex<Option<(u8, Vec<u8>, u16)>>> = Arc::new(Mutex::new(None));
        let seen2 = seen.clone();
        tokio::spawn(async move {
            let (mut s, _) = arti_listener.accept().await.expect("accept");
            let mut greeting = [0u8; 3];
            s.read_exact(&mut greeting).await.expect("greeting");
            s.write_all(&[0x05, 0x00]).await.expect("greeting reply");
            let mut head = [0u8; 4];
            s.read_exact(&mut head).await.expect("request head");
            let mut name = Vec::new();
            if head[3] == 0x03 {
                let mut len = [0u8; 1];
                s.read_exact(&mut len).await.expect("domain len");
                name = vec![0u8; len[0] as usize];
                s.read_exact(&mut name).await.expect("domain");
            }
            let mut port = [0u8; 2];
            s.read_exact(&mut port).await.expect("port");
            *seen2.lock().expect("lock") = Some((head[3], name, u16::from_be_bytes(port)));
            s.write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 80])
                .await
                .expect("connect reply");
            let mut buf = [0u8; 16];
            let n = s.read(&mut buf).await.expect("echo read");
            s.write_all(&buf[..n]).await.expect("echo write");
        });

        let port = free_port();
        let logs = Arc::new(LogBuffer::default());
        let mut handle = start(port, ProxyUpstream::Socks5Port(arti_port), 5_000, logs).expect("启动测试代理");
        tokio::time::sleep(Duration::from_millis(60)).await;

        let mut client = TcpStream::connect(("127.0.0.1", port)).await.expect("连接代理");
        client.write_all(&[0x05, 0x01, 0x00]).await.expect("hello");
        let mut greeting = [0u8; 2];
        client.read_exact(&mut greeting).await.expect("hello reply");
        assert_eq!(greeting, [0x05, 0x00]);

        let host = b"example.com";
        let mut req = vec![0x05, 0x01, 0x00, 0x03, host.len() as u8];
        req.extend_from_slice(host);
        req.extend_from_slice(&80u16.to_be_bytes());
        client.write_all(&req).await.expect("connect req");
        let mut reply = [0u8; 10];
        client.read_exact(&mut reply).await.expect("connect reply");
        assert_eq!(reply[1], 0x00);

        client.write_all(b"ping").await.expect("write payload");
        let mut echo = [0u8; 4];
        client.read_exact(&mut echo).await.expect("read echo");
        assert_eq!(&echo, b"ping");

        let (atyp, name, target_port) = seen.lock().expect("lock").clone().expect("Arti 应收到请求");
        assert_eq!(atyp, 0x03, "必须使用域名地址类型转发");
        assert_eq!(name, host.to_vec());
        assert_eq!(target_port, 80);
        handle.stop();
    }

    #[test]
    fn exit_health_guard_triggers_rotation_with_cooldown_and_reset() {
        let guard = ExitHealthGuard::new(2, Duration::from_secs(60), Duration::from_secs(45));
        let t0 = Instant::now();

        // 单次超时不触发，成功后应清零计数
        assert!(!guard.record_exit_timeout(t0));
        guard.record_success();
        assert!(!guard.record_exit_timeout(t0 + Duration::from_secs(5)));

        // 窗口内连续 2 次超时触发自动换路
        assert!(guard.record_exit_timeout(t0 + Duration::from_secs(10)));

        // 冷却期内（<45s）再次连续超时不重复触发
        assert!(!guard.record_exit_timeout(t0 + Duration::from_secs(20)));
        assert!(!guard.record_exit_timeout(t0 + Duration::from_secs(25)));

        // 冷却期过后（>=45s）再次超时应重新触发
        assert!(guard.record_exit_timeout(t0 + Duration::from_secs(60)));
    }

    #[tokio::test]
    async fn http_connect_refuses_when_embedded_arti_not_ready_and_rejects_get() {
        let port = free_port();
        let empty: SharedTorClient = Arc::new(RwLock::new(None));
        let isolator = Arc::new(DomainIsolator::default());
        let circuit_gen = Arc::new(AtomicU64::new(1));
        let logs = Arc::new(LogBuffer::default());
        let mut handle = start(
            port,
            ProxyUpstream::EmbeddedArti {
                client: empty,
                isolator,
                circuit_gen,
                domain_isolation: false,
            },
            5_000,
            logs,
        )
        .expect("启动双协议测试代理");
        let http_port = handle.http_port.expect("应同时监听 HTTP CONNECT 端口");
        tokio::time::sleep(Duration::from_millis(60)).await;

        // 1. CONNECT 请求在内嵌 Arti 未就绪时必须返回 502，绝不直连回退
        let mut c1 = TcpStream::connect(("127.0.0.1", http_port)).await.expect("连 HTTP 代理");
        c1.write_all(b"CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\n\r\n")
            .await
            .expect("send CONNECT");
        let mut resp1 = [0u8; 64];
        let n1 = c1.read(&mut resp1).await.expect("read 502");
        assert!(String::from_utf8_lossy(&resp1[..n1]).starts_with("HTTP/1.1 502"));

        // 2. 非 CONNECT 明文方法必须返回 405
        let mut c2 = TcpStream::connect(("127.0.0.1", http_port)).await.expect("连 HTTP 代理");
        c2.write_all(b"GET http://example.com/ HTTP/1.1\r\nHost: example.com\r\n\r\n")
            .await
            .expect("send GET");
        let mut resp2 = [0u8; 64];
        let n2 = c2.read(&mut resp2).await.expect("read 405");
        assert!(String::from_utf8_lossy(&resp2[..n2]).starts_with("HTTP/1.1 405"));

        handle.stop();
    }
}

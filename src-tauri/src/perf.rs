//! 真实网络测试与性能测试。
//! 所有测试流量都必须经过 TorFlow 的本地 SOCKS5（socks5h），不存在直连回退。

use std::time::{Duration, Instant};

use reqwest::Proxy;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

use crate::{
    database::Db,
    logging::LogBuffer,
    types::{
        ConnectionTest, PerfReport, PerfRequest, PerfRound, Settings,
    },
};

fn proxy_url(port: u16) -> String {
    format!("socks5h://127.0.0.1:{port}")
}

fn build_client(port: u16, timeout_ms: u64) -> Result<reqwest::Client, String> {
    let proxy = Proxy::all(proxy_url(port)).map_err(|e| format!("Failed to configure SOCKS5 proxy: {e}"))?;
    reqwest::Client::builder()
        .proxy(proxy)
        .timeout(Duration::from_millis(timeout_ms))
        .user_agent("TorFlow/2.4 (Arti client)")
        .build()
        .map_err(|e| format!("Failed to create HTTP client: {e}"))
}

/// 通过 Tor 访问 check.torproject.org，验证电路并获取出口 IP。
pub async fn check_connection(port: u16, timeout_ms: u64) -> ConnectionTest {
    let started = Instant::now();
    let client = match build_client(port, timeout_ms.min(60_000)) {
        Ok(c) => c,
        Err(e) => {
            return ConnectionTest {
                ok: false,
                exit_ip: None,
                is_tor: None,
                latency_ms: None,
                checked_at: chrono::Local::now().to_rfc3339(),
                error: Some(e),
            }
        }
    };
    match client.get("https://check.torproject.org/api/ip").send().await {
        Ok(resp) => {
            let latency = started.elapsed().as_secs_f64() * 1000.0;
            match resp.json::<serde_json::Value>().await {
                Ok(json) => {
                    let ip = json.get("IP").and_then(|v| v.as_str()).map(|s| s.to_string());
                    let is_tor = json.get("IsTor").and_then(|v| v.as_bool());
                    ConnectionTest {
                        ok: ip.is_some(),
                        exit_ip: ip,
                        is_tor,
                        latency_ms: Some(round2(latency)),
                        checked_at: chrono::Local::now().to_rfc3339(),
                        error: if is_tor == Some(false) {
                            Some("Exit was not confirmed by Tor Project (IsTor=false)".into())
                        } else {
                            None
                        },
                    }
                }
                Err(e) => ConnectionTest {
                    ok: false,
                    exit_ip: None,
                    is_tor: None,
                    latency_ms: Some(round2(latency)),
                    checked_at: chrono::Local::now().to_rfc3339(),
                    error: Some(format!("Failed to parse Tor check response: {e}")),
                },
            }
        }
        Err(e) => ConnectionTest {
            ok: false,
            exit_ip: None,
            is_tor: None,
            latency_ms: None,
            checked_at: chrono::Local::now().to_rfc3339(),
            error: Some(format!("Tor verification request failed: {e}")),
        },
    }
}

/// 直连出口 IP —— 仅用于用户主动触发的安全审计对比，不参与任何代理链路。
pub async fn direct_ip() -> Option<String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .ok()?;
    let resp = client.get("https://api.ipify.org?format=json").send().await.ok()?;
    let json: serde_json::Value = resp.json().await.ok()?;
    json.get("ip").and_then(|v| v.as_str()).map(|s| s.to_string())
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn percentile(sorted: &[f64], p: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let idx = (p / 100.0) * (sorted.len() as f64 - 1.0);
    let lo = idx.floor() as usize;
    let hi = idx.ceil() as usize;
    if lo == hi {
        Some(sorted[lo])
    } else {
        let w = idx - lo as f64;
        Some(sorted[lo] * (1.0 - w) + sorted[hi] * w)
    }
}

/// 测量经本地代理建立 Tor 流的耗时（SOCKS5 握手 + CONNECT）。
async fn socks_connect_latency(
    proxy_port: u16,
    host: &str,
    port: u16,
    connect_timeout_ms: u64,
) -> Result<f64, String> {
    let started = Instant::now();
    let timeout_dur = Duration::from_millis(connect_timeout_ms.clamp(1_000, 300_000));
    let mut stream = tokio::time::timeout(
        timeout_dur.min(Duration::from_secs(30)),
        TcpStream::connect(("127.0.0.1", proxy_port)),
    )
    .await
    .map_err(|_| "Local proxy connection timed out".to_string())?
    .map_err(|e| format!("Failed to connect to local proxy: {e}"))?;
    stream
        .write_all(&[0x05, 0x01, 0x00])
        .await
        .map_err(|e| e.to_string())?;
    let mut greeting = [0u8; 2];
    stream.read_exact(&mut greeting).await.map_err(|e| e.to_string())?;
    let mut req = vec![0x05, 0x01, 0x00, 0x03, host.len() as u8];
    req.extend_from_slice(host.as_bytes());
    req.extend_from_slice(&port.to_be_bytes());
    stream.write_all(&req).await.map_err(|e| e.to_string())?;
    let mut reply = [0u8; 4];
    tokio::time::timeout(timeout_dur, stream.read_exact(&mut reply))
        .await
        .map_err(|_| "SOCKS CONNECT timed out".to_string())?
        .map_err(|e| e.to_string())?;
    if reply[1] != 0x00 {
        return Err(format!("SOCKS CONNECT rejected (code {})", reply[1]));
    }
    Ok(round2(started.elapsed().as_secs_f64() * 1000.0))
}

/// 执行一轮真实性能测试，写入 SQLite 并返回报告。
pub async fn run_perf(
    settings: &Settings,
    db: &Db,
    logs: &LogBuffer,
    req: &PerfRequest,
) -> Result<PerfReport, String> {
    let rounds = req.rounds.clamp(1, 20);
    let client = build_client(settings.proxy_port, settings.request_timeout_ms)?;
    let target_url = if req.target_url.trim().is_empty() {
        "https://check.torproject.org/api/ip".to_string()
    } else {
        req.target_url.trim().to_string()
    };
    let parsed = url::Url::parse(&target_url).map_err(|e| format!("Invalid target URL: {e}"))?;
    let target_host = parsed.host_str().ok_or("Target URL is missing a hostname")?.to_string();
    let target_port = parsed.port_or_known_default().unwrap_or(443);

    logs.info(format!("Starting benchmark: {rounds} round(s), target {target_host}:{target_port}"));

    let mut details: Vec<PerfRound> = Vec::new();
    let mut total_bytes: u64 = 0;

    for i in 0..rounds {
        let connect =
            socks_connect_latency(settings.proxy_port, &target_host, target_port, settings.connect_timeout_ms).await;
        let started = Instant::now();
        let mut round = PerfRound {
            index: i + 1,
            ok: false,
            connect_ms: connect.as_ref().ok().copied(),
            ttfb_ms: None,
            total_ms: None,
            bytes: 0,
            error: connect.err(),
        };

        match client.get(&target_url).send().await {
            Ok(resp) => {
                let ttfb = started.elapsed().as_secs_f64() * 1000.0;
                round.ttfb_ms = Some(round2(ttfb));
                match resp.bytes().await {
                    Ok(body) => {
                        let total = started.elapsed().as_secs_f64() * 1000.0;
                        round.total_ms = Some(round2(total));
                        round.bytes = body.len() as u64;
                        round.ok = true;
                        total_bytes += body.len() as u64;
                    }
                    Err(e) => round.error = Some(format!("Failed to read response: {e}")),
                }
            }
            Err(e) => {
                if round.error.is_none() {
                    round.error = Some(format!("HTTPS request failed: {e}"));
                }
            }
        }
        details.push(round);
    }

    let mut latencies: Vec<f64> = details
        .iter()
        .filter(|r| r.ok)
        .filter_map(|r| r.total_ms)
        .collect();
    latencies.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

    let success_count = details.iter().filter(|r| r.ok).count() as u32;
    let avg = if latencies.is_empty() {
        None
    } else {
        Some(round2(latencies.iter().sum::<f64>() / latencies.len() as f64))
    };
    let min = latencies.first().copied().map(round2);
    let max = latencies.last().copied().map(round2);
    let p50 = percentile(&latencies, 50.0).map(round2);
    let p95 = percentile(&latencies, 95.0).map(round2);

    // 下载吞吐：通过 Tor 下载固定大小的数据（Cloudflare 测速端点）。
    let mut download_bps = None;
    let mut notes: Vec<String> = Vec::new();
    if req.include_download {
        let bytes = req.download_bytes.clamp(65_536, 20 * 1024 * 1024);
        let dl_url = format!("https://speed.cloudflare.com/__down?bytes={bytes}");
        let started = Instant::now();
        match client.get(&dl_url).send().await {
            Ok(resp) => match resp.bytes().await {
                Ok(body) => {
                    let secs = started.elapsed().as_secs_f64();
                    if secs > 0.0 {
                        download_bps = Some(round2(body.len() as f64 * 8.0 / secs));
                    }
                    total_bytes += body.len() as u64;
                }
                Err(e) => notes.push(format!("Download benchmark read failed: {e}")),
            },
            Err(e) => notes.push(format!("Download benchmark request failed: {e}")),
        }
    }

    let mut upload_bps = None;
    if req.include_upload {
        let bytes = req.upload_bytes.clamp(16_384, 5 * 1024 * 1024);
        let payload = vec![0u8; bytes as usize];
        let started = Instant::now();
        match client
            .post("https://speed.cloudflare.com/__up")
            .body(payload)
            .send()
            .await
        {
            Ok(resp) => {
                let secs = started.elapsed().as_secs_f64();
                let _ = resp.bytes().await;
                if secs > 0.0 {
                    upload_bps = Some(round2(bytes as f64 * 8.0 / secs));
                }
            }
            Err(e) => notes.push(format!("Upload benchmark request failed: {e}")),
        }
    }

    let conn = check_connection(settings.proxy_port, settings.request_timeout_ms).await;
    notes.push("Latency and throughput are measured via real Tor requests; DNS resolution happens inside Tor and is not timed separately.".into());
    if success_count == 0 {
        notes.push("All benchmark rounds failed — please confirm Arti has finished bootstrapping.".into());
    }

    let report = PerfReport {
        id: 0,
        started_at: chrono::Local::now().to_rfc3339(),
        target: target_url,
        rounds,
        success_count,
        avg_ms: avg,
        p50_ms: p50,
        p95_ms: p95,
        min_ms: min,
        max_ms: max,
        download_bps,
        upload_bps,
        total_bytes,
        exit_ip: conn.exit_ip.clone(),
        notes: notes.join(" "),
        details,
    };
    let id = db.insert_perf(&report)?;
    let mut report = report;
    report.id = id;
    logs.info(format!(
        "Benchmark complete: {}/{} passed, P50 {} ms, download {} bps",
        report.success_count,
        report.rounds,
        report.p50_ms.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into()),
        report.download_bps.map(|v| format!("{v:.0}")).unwrap_or_else(|| "—".into())
    ));
    Ok(report)
}

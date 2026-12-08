//! 一键链路分段诊断：逐段核验本机代理、前置代理/网桥、Arti 内部握手与 Tor 出口速度，
//! 帮助用户直接定位卡顿或连不上的具体环节，而无需手动翻日志。

use std::time::{Duration, Instant};

use tokio::{net::TcpStream, time::timeout};

use crate::{
    arti::ArtiManager,
    perf,
    types::{DiagnosticReport, DiagnosticStep, Settings},
};

/// 超过该阈值（毫秒）认为当前 Tor 电路偏慢，建议换出口。
const SLOW_CIRCUIT_MS: f64 = 3_500.0;

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// 从 `outbound_proxy`（如 `socks5://127.0.0.1:7897` 或 `http://127.0.0.1:7890`）解析出 `(host, port)`。
pub fn parse_proxy_host_port(raw: &str) -> Result<(String, u16), String> {
    let trimmed = raw.trim();
    let parsed = url::Url::parse(trimmed)
        .map_err(|_| format!("Invalid upstream proxy URL (must include scheme, e.g. socks5://127.0.0.1:7897): {trimmed}"))?;
    let host = parsed
        .host_str()
        .ok_or_else(|| "Upstream proxy URL is missing a hostname".to_string())?
        .to_string();
    let port = parsed
        .port_or_known_default()
        .ok_or_else(|| "Upstream proxy URL is missing a port".to_string())?;
    Ok((host, port))
}

async fn check_tcp(host: &str, port: u16, timeout_ms: u64) -> Result<f64, String> {
    let started = Instant::now();
    timeout(Duration::from_millis(timeout_ms), TcpStream::connect((host, port)))
        .await
        .map_err(|_| format!("Timed out connecting to {host}:{port} ({timeout_ms} ms)"))?
        .map_err(|e| format!("Unable to connect to {host}:{port}: {e}"))?;
    Ok(round1(started.elapsed().as_secs_f64() * 1000.0))
}

/// 执行完整 4 段链路诊断。
pub async fn run(
    settings: &Settings,
    arti_running: bool,
    bootstrap_percent: Option<u8>,
    arti_note: Option<String>,
    proxy_running: bool,
) -> DiagnosticReport {
    let mut steps: Vec<DiagnosticStep> = Vec::new();

    // 1. Local proxy & Arti engine status
    if arti_running && proxy_running {
        steps.push(DiagnosticStep {
            id: "local".into(),
            title: "Local Proxy & Arti Engine".into(),
            status: "ok".into(),
            latency_ms: None,
            detail: format!(
                "Arti is running; local SOCKS5 listening on {}:{}",
                settings.proxy_host, settings.proxy_port
            ),
        });
    } else {
        steps.push(DiagnosticStep {
            id: "local".into(),
            title: "Local Proxy & Arti Engine".into(),
            status: "fail".into(),
            latency_ms: None,
            detail: "Arti or local SOCKS5 proxy is not running. Click \"Connect to Tor\" first.".into(),
        });
    }

    // 2. Upstream proxy / Bridge reachability
    let outbound = settings.outbound_proxy.trim();
    if !outbound.is_empty() {
        match parse_proxy_host_port(outbound) {
            Ok((host, port)) => match check_tcp(&host, port, 3_000).await {
                Ok(ms) => steps.push(DiagnosticStep {
                    id: "upstream".into(),
                    title: "Upstream Proxy Reachability".into(),
                    status: "ok".into(),
                    latency_ms: Some(ms),
                    detail: format!("Upstream proxy {host}:{port} is reachable (TCP handshake {ms} ms)."),
                }),
                Err(e) => steps.push(DiagnosticStep {
                    id: "upstream".into(),
                    title: "Upstream Proxy Reachability".into(),
                    status: "fail".into(),
                    latency_ms: None,
                    detail: format!("{e}. Confirm your local proxy app is running and listening on the configured port."),
                }),
            },
            Err(e) => steps.push(DiagnosticStep {
                id: "upstream".into(),
                title: "Upstream Proxy Reachability".into(),
                status: "fail".into(),
                latency_ms: None,
                detail: e,
            }),
        }
    } else if !settings.bridge_lines.is_empty() {
        let pt = ArtiManager::resolve_pt_path(settings);
        if pt.is_empty() {
            steps.push(DiagnosticStep {
                id: "upstream".into(),
                title: "Tor Bridge Configuration".into(),
                status: "warn".into(),
                latency_ms: None,
                detail: format!(
                    "{} bridge line(s) configured, but no pluggable transport binary (e.g. lyrebird.exe) was found; falling back to PATH.",
                    settings.bridge_lines.len()
                ),
            });
        } else {
            steps.push(DiagnosticStep {
                id: "upstream".into(),
                title: "Tor Bridge Configuration".into(),
                status: "ok".into(),
                latency_ms: None,
                detail: format!(
                    "{} bridge line(s) configured; pluggable transport binary ready ({pt}).",
                    settings.bridge_lines.len()
                ),
            });
        }
    } else {
        steps.push(DiagnosticStep {
            id: "upstream".into(),
            title: "Upstream Mode".into(),
            status: "ok".into(),
            latency_ms: None,
            detail: "Direct Tor mode (if your network blocks Tor, configure an upstream proxy or bridge under Settings).".into(),
        });
    }

    // 3. Embedded Arti bootstrap status
    if arti_running {
        let pct = bootstrap_percent.unwrap_or(0);
        let note = arti_note.unwrap_or_else(|| "Embedded Arti running normally".into());
        steps.push(DiagnosticStep {
            id: "arti_engine".into(),
            title: "Embedded Arti Engine".into(),
            status: if pct >= 100 { "ok".into() } else { "warn".into() },
            latency_ms: None,
            detail: format!("Embedded arti-client bootstrap progress: {pct}% ({note})."),
        });
    } else {
        steps.push(DiagnosticStep {
            id: "arti_engine".into(),
            title: "Embedded Arti Engine".into(),
            status: "warn".into(),
            latency_ms: None,
            detail: "Embedded Arti is not running; skipped bootstrap check.".into(),
        });
    }

    // 4. Real Tor exit verification & latency check
    let mut exit_ip = None;
    let mut slow_circuit = false;
    if arti_running && proxy_running {
        let timeout_ms = settings.connect_timeout_ms.clamp(10_000, 30_000);
        let test = perf::check_connection(settings.proxy_port, timeout_ms).await;
        if test.ok && test.is_tor != Some(false) {
            exit_ip = test.exit_ip.clone();
            let ms = test.latency_ms.unwrap_or(0.0);
            if ms > SLOW_CIRCUIT_MS {
                slow_circuit = true;
                steps.push(DiagnosticStep {
                    id: "tor_exit".into(),
                    title: "Tor Exit & Circuit Latency".into(),
                    status: "warn".into(),
                    latency_ms: Some(ms),
                    detail: format!(
                        "Tor exit {} is reachable, but verification took {:.0} ms (slow). Click \"New Exit\" to switch to a faster circuit.",
                        exit_ip.as_deref().unwrap_or("—"),
                        ms
                    ),
                });
            } else {
                steps.push(DiagnosticStep {
                    id: "tor_exit".into(),
                    title: "Tor Exit & Circuit Latency".into(),
                    status: "ok".into(),
                    latency_ms: Some(ms),
                    detail: format!(
                        "Verified via Tor Project (IsTor=true), exit IP {}, latency {:.0} ms.",
                        exit_ip.as_deref().unwrap_or("—"),
                        ms
                    ),
                });
            }
        } else {
            steps.push(DiagnosticStep {
                id: "tor_exit".into(),
                title: "Tor Exit & Circuit Latency".into(),
                status: "fail".into(),
                latency_ms: test.latency_ms,
                detail: format!(
                    "Tor exit verification failed: {}. If the upstream proxy is reachable, the relay may have timed out or bootstrap is still in progress.",
                    test.error.unwrap_or_else(|| "unknown error".into())
                ),
            });
        }
    } else {
        steps.push(DiagnosticStep {
            id: "tor_exit".into(),
            title: "Tor Exit & Circuit Latency".into(),
            status: "warn".into(),
            latency_ms: None,
            detail: "Local proxy is not running; skipped Tor exit verification.".into(),
        });
    }

    let has_fail = steps.iter().any(|s| s.status == "fail");
    let ok = !has_fail && exit_ip.is_some();
    let summary = if ok && !slow_circuit {
        "All segments healthy — Tor circuit is operating normally.".into()
    } else if ok && slow_circuit {
        "Tor circuit is connected, but the current exit is slow. Click \"New Exit\" to rotate.".into()
    } else if let Some(first_fail) = steps.iter().find(|s| s.status == "fail") {
        format!("Issue detected at {}: {}", first_fail.title, first_fail.detail)
    } else {
        "Not connected to Tor. Connect first to run a full diagnostic.".into()
    };

    DiagnosticReport {
        ok,
        slow_circuit,
        exit_ip,
        summary,
        steps,
        checked_at: chrono::Local::now().to_rfc3339(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_outbound_proxy_urls() {
        let (h, p) = parse_proxy_host_port("socks5://127.0.0.1:7897").unwrap();
        assert_eq!(h, "127.0.0.1");
        assert_eq!(p, 7897);

        let (h2, p2) = parse_proxy_host_port("http://localhost:8080").unwrap();
        assert_eq!(h2, "localhost");
        assert_eq!(p2, 8080);

        assert!(parse_proxy_host_port("127.0.0.1:7897").is_err());
    }

    #[tokio::test]
    async fn diagnoses_stopped_state_honestly() {
        let s = Settings::default();
        let report = run(&s, false, None, None, false).await;
        assert!(!report.ok);
        assert_eq!(report.steps.len(), 4);
        assert_eq!(report.steps[0].status, "fail");
    }
}

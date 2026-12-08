import { useState } from "react";
import type { TorFlowStore } from "../hooks/useTorFlow";
import { api, formatBps, formatBytes } from "../services/api";
import { useI18n } from "../i18n";
import { LogConsole } from "../components/LogConsole";
import { SpeedReadout, TrafficChart } from "../components/TrafficChart";
import { Section, StatCard } from "../components/ui";

export function MonitorPage({ flow }: { flow: TorFlowStore }) {
  const { status, stats, samples, logs } = flow;
  const { tr, fmtDuration } = useI18n();
  const [logFilter, setLogFilter] = useState<"all" | "warn">("all");
  const [clearingQ, setClearingQ] = useState(false);

  const clearQuarantine = async () => {
    setClearingQ(true);
    try {
      await api.clearExitQuarantine();
    } finally {
      setClearingQ(false);
    }
  };

  const warnings = logs.filter((l) => ["warn", "error"].includes(l.level.toLowerCase()));
  const displayedLogs = logFilter === "warn" ? warnings.slice(-100) : logs.slice(-200);

  return (
    <div className="space-y-5">
      <div className="grid gap-3.5 sm:grid-cols-2 xl:grid-cols-4">
        <StatCard
          label={tr("Download Speed", "实时下行速率")}
          value={formatBps(stats?.downloadBps ?? 0)}
          hint={tr("Real 1s sample", "最近一秒真实采样")}
          tone="text-okHi"
        />
        <StatCard
          label={tr("Upload Speed", "实时上行速率")}
          value={formatBps(stats?.uploadBps ?? 0)}
          hint={tr("Real 1s sample", "最近一秒真实采样")}
          tone="text-gold"
        />
        <StatCard
          label={tr("Active Streams", "活动连接")}
          value={String(stats?.activeConnections ?? 0)}
          hint={tr(
            `Total ${stats?.totalConnections ?? 0} · Reused ${stats?.reusedConnections ?? 0}`,
            `累计 ${stats?.totalConnections ?? 0} · 复用 ${stats?.reusedConnections ?? 0}`,
          )}
        />
        <StatCard
          label={tr("Session Uptime", "会话时长")}
          value={fmtDuration(status?.uptimeSecs ?? 0)}
          hint={
            status?.proxyListening
              ? tr("SOCKS5 listening (loopback only)", "SOCKS5 正在监听（仅回环）")
              : tr("SOCKS5 stopped", "SOCKS5 未监听")
          }
          tone={status?.proxyListening ? "text-okHi" : "text-muted"}
        />
      </div>

      <Section
        title={tr("Live Throughput", "实时吞吐曲线")}
        desc={tr(
          "Measured directly from the local SOCKS5/HTTP proxy byte counters. Zero simulated data.",
          "数据全部来自内置 SOCKS5 代理的真实字节计数，不使用任何模拟数据。",
        )}
        actions={<SpeedReadout stats={stats} />}
      >
        <TrafficChart samples={samples} height={260} />

        <div className="mt-5 grid gap-3.5 md:grid-cols-3">
          <div className="card-inset">
            <div className="label">{tr("Cumulative Traffic", "累计流量")}</div>
            <div className="mt-2.5 space-y-1.5 text-xs">
              <div className="flex justify-between">
                <span className="text-muted">{tr("Downloaded", "下载")}</span>
                <span className="mono text-ink">{formatBytes(stats?.downloadTotal ?? 0)}</span>
              </div>
              <div className="flex justify-between">
                <span className="text-muted">{tr("Uploaded", "上传")}</span>
                <span className="mono text-ink">{formatBytes(stats?.uploadTotal ?? 0)}</span>
              </div>
              <div className="flex justify-between border-t border-white/[0.06] pt-1.5">
                <span className="text-muted">{tr("Total", "总计")}</span>
                <span className="mono font-semibold text-okHi">
                  {formatBytes((stats?.downloadTotal ?? 0) + (stats?.uploadTotal ?? 0))}
                </span>
              </div>
            </div>
          </div>

          <div className="card-inset">
            <div className="flex items-center justify-between gap-2">
              <div className="label">{tr("Kernel Self-Healing & Standby", "V2.3 内核自愈与热备")}</div>
              {(stats?.quarantinedExits ?? 0) > 0 ? (
                <button
                  type="button"
                  disabled={clearingQ}
                  onClick={() => void clearQuarantine()}
                  className="rounded border border-white/[0.12] bg-white/[0.05] px-2 py-0.5 text-[10px] text-ink2 transition hover:border-white/[0.25] hover:text-white disabled:opacity-50"
                >
                  {clearingQ ? tr("Clearing…", "清空中…") : tr("Clear Cooldown", "清空冷却")}
                </button>
              ) : null}
            </div>
            <div className="mt-2.5 space-y-1.5 text-xs">
              <div className="flex justify-between">
                <span className="text-muted">{tr("Quarantined Exits", "冷却隔离坏出口")}</span>
                <span className="mono text-gold">
                  {stats?.quarantinedExits ?? 0} {tr("relays", "个")}
                </span>
              </div>
              <div className="flex justify-between">
                <span className="text-muted">{tr("Hot-Standby Circuit", "热备电路状态")}</span>
                <span className={`mono ${stats?.standbyReady ? "text-okHi" : "text-muted"}`}>
                  {stats?.standbyReady
                    ? tr("Ready (0ms)", "已就绪 (0ms)")
                    : tr("Warming", "预热/待机")}{" "}
                  · {tr(`Hits ${stats?.standbyHits ?? 0}`, `命中 ${stats?.standbyHits ?? 0} 次`)}
                </span>
              </div>
              <div className="flex justify-between border-t border-white/[0.06] pt-1.5">
                <span className="text-muted">{tr("Races / Retries", "竞速 / 透明重试")}</span>
                <span className="mono text-ink">
                  {stats?.parallelRaces ?? 0}
                  {stats?.lastRaceWinnerMs ? ` (${stats.lastRaceWinnerMs}ms)` : ""} ·{" "}
                  {tr("Saved", "救回")} {stats?.kernelRetrySuccesses ?? 0}/{stats?.kernelRetryAttempts ?? 0}
                </span>
              </div>
            </div>
          </div>

          <div className="card-inset">
            <div className="label">{tr("Proxy Endpoints", "代理链路")}</div>
            <div className="mt-2.5 space-y-1.5 text-xs">
              <div className="flex justify-between gap-2">
                <span className="text-muted">SOCKS5</span>
                <span className="mono truncate text-ink">{status?.proxyAddress ?? "—"}</span>
              </div>
              <div className="flex justify-between gap-2">
                <span className="text-muted">HTTP CONNECT</span>
                <span className="mono truncate text-ink">127.0.0.1:9158</span>
              </div>
              <div className="flex justify-between gap-2 border-t border-white/[0.06] pt-1.5">
                <span className="text-muted">{tr("Exit IP", "出口 IP")}</span>
                <span className={`mono truncate ${status?.exitIp ? "text-okHi" : "text-muted"}`}>
                  {status?.exitIp ?? "—"}
                </span>
              </div>
            </div>
          </div>
        </div>
      </Section>

      <Section
        title={tr("Runtime Event Log", "运行日志流")}
        desc={tr(
          "Records only connection states and kernel events—never browsing contents or URLs. Keeps the latest 500 entries.",
          "仅记录连接状态与运行事件，不记录访问内容与完整 URL；界面保留最近 500 条。",
        )}
        actions={
          <div className="flex rounded-lg border border-white/[0.08] bg-inset p-0.5 text-xs">
            <button
              type="button"
              onClick={() => setLogFilter("all")}
              className={`rounded-md px-3 py-1 font-medium transition ${
                logFilter === "all" ? "bg-panel2 text-white" : "text-muted hover:text-ink2"
              }`}
            >
              {tr("All", "全部")} ({logs.length})
            </button>
            <button
              type="button"
              onClick={() => setLogFilter("warn")}
              className={`rounded-md px-3 py-1 font-medium transition ${
                logFilter === "warn" ? "bg-warn/20 text-warn" : "text-muted hover:text-ink2"
              }`}
            >
              {tr("Warn/Error", "警告/错误")} ({warnings.length})
            </button>
          </div>
        }
      >
        <LogConsole logs={displayedLogs} height={320} autoScroll={logFilter === "all"} />
      </Section>
    </div>
  );
}

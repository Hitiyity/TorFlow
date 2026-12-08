import { useState } from "react";
import type { TorFlowStore } from "../hooks/useTorFlow";
import { formatBps, formatBytes } from "../services/api";
import { useI18n } from "../i18n";
import { LogConsole } from "../components/LogConsole";
import { SpeedReadout, TrafficChart } from "../components/TrafficChart";
import { Banner, KeyValue, Progress, Section, StatCard } from "../components/ui";

export function DashboardPage({ flow }: { flow: TorFlowStore }) {
  const { lang, tr, fmtDuration } = useI18n();
  const {
    settings,
    status,
    stats,
    samples,
    logs,
    history,
    busy,
    start,
    stop,
    rotateCircuit,
    diagnoseLink,
    diagnostic,
    setDiagnostic,
    openBrowser,
    systemProxy,
    toggleSystemProxy,
  } = flow;
  const [copied, setCopied] = useState<"proxy" | "cli" | null>(null);
  const [sideTab, setSideTab] = useState<"logs" | "details">("logs");

  const state = status?.state ?? "stopped";
  const running = state !== "stopped";
  const connected = state === "connected";
  const connecting = state === "starting" || state === "bootstrapping";
  const failed = state === "failed";
  const percent = status?.bootstrapPercent ?? null;

  const upstreamLabel = settings?.bridgeLines?.length
    ? tr(`Tor Bridges (${settings.bridgeLines.length})`, `Tor 网桥 (${settings.bridgeLines.length} 条)`)
    : settings?.outboundProxy?.trim()
      ? settings.outboundProxy.trim()
      : tr("Direct Tor Network", "直连 Tor 网络");

  const copyProxy = async () => {
    if (!status) return;
    try {
      await navigator.clipboard.writeText(`socks5://${status.proxyAddress}`);
      setCopied("proxy");
      window.setTimeout(() => setCopied(null), 1600);
    } catch {
      setCopied(null);
    }
  };

  const copyCliEnv = async () => {
    if (!status) return;
    try {
      const [hostPart, portPart] = status.proxyAddress.split(":");
      const httpPort = Number(portPart) ? Number(portPart) + 8 : 9158;
      const httpAddr = `${hostPart || "127.0.0.1"}:${httpPort}`;
      await navigator.clipboard.writeText(
        `$env:ALL_PROXY="socks5h://${status.proxyAddress}"; $env:HTTP_PROXY="http://${httpAddr}"; $env:HTTPS_PROXY="http://${httpAddr}"`
      );
      setCopied("cli");
      window.setTimeout(() => setCopied(null), 1800);
    } catch {
      setCopied(null);
    }
  };

  const latestPerfSlow =
    connected &&
    history.length > 0 &&
    history[0].exitIp &&
    history[0].exitIp === status?.exitIp &&
    history[0].downloadBps !== null &&
    history[0].downloadBps < 180 * 8 * 1024;
  const isSlowCircuit = Boolean(diagnostic?.slowCircuit || latestPerfSlow);

  const stripColor = connected
    ? "bg-ok"
    : connecting
      ? "bg-warn"
      : "bg-danger";

  const statusTag = connected
    ? { en: "SECURE CONNECTION", text: "text-okHi" }
    : connecting
      ? { en: "CREATING CIRCUIT", text: "text-warn" }
      : failed
        ? { en: "CONNECTION FAILED", text: "text-dangerHi" }
        : { en: "UNSECURED CONNECTION", text: "text-dangerHi" };

  return (
    <div className="space-y-6">
      {/* Mullvad 风格核心保护状态卡片 */}
      <section className="overflow-hidden rounded-2xl border border-white/[0.09] bg-panel shadow-card">
        <div className={`h-1.5 w-full transition-colors duration-300 ${stripColor}`} />

        <div className="grid gap-7 p-6 lg:grid-cols-[1.15fr_1fr] lg:items-center">
          {/* 左侧：清晰状态宣言 + 高辨识实色主按钮 */}
          <div className="space-y-4">
            <div>
              <div className={`text-[11px] font-bold tracking-[0.14em] uppercase ${statusTag.text}`}>
                {statusTag.en}
              </div>
              <h2 className="mt-1.5 text-2xl font-bold tracking-tight text-white">
                {connected
                  ? tr("Connected to the Tor Network", "已安全连接至 Tor 网络")
                  : connecting
                    ? tr("Building Encrypted Tor Circuit…", "正在建立 Tor 加密电路…")
                    : failed
                      ? tr("Tor Circuit Interrupted", "Tor 电路连接中断")
                      : tr("Tor Protection Disconnected", "尚未开启 Tor 匿名保护")}
              </h2>
              <p className="mt-1.5 text-xs leading-relaxed text-muted">
                {status?.stageText ?? tr("Reading kernel status…", "正在读取后端状态…")}
              </p>
            </div>

            {(connecting || percent !== null) ? (
              <div className="max-w-md space-y-1.5">
                <div className="flex items-center justify-between text-xs text-muted">
                  <span>{tr("Arti Bootstrap Progress", "Arti 电路引导进度")}</span>
                  <span className="font-mono font-semibold text-white">
                    {percent === null ? tr("Initializing", "初始化中") : `${percent}%`}
                  </span>
                </div>
                <Progress percent={percent ?? 15} />
              </div>
            ) : null}

            <div className="flex flex-wrap items-center gap-3 pt-1">
              {running ? (
                <button
                  className="btn-danger min-w-[148px]"
                  disabled={busy !== null}
                  onClick={() => void stop()}
                >
                  {busy === "stop" ? tr("Disconnecting…", "正在断开…") : tr("Disconnect Tor", "断开 Tor 连接")}
                </button>
              ) : (
                <button
                  className="btn-ok min-w-[148px]"
                  disabled={busy !== null}
                  onClick={() => void start()}
                >
                  {busy === "start" ? tr("Connecting…", "正在连接…") : tr("Connect to Tor", "连接 Tor 网络")}
                </button>
              )}

              <button
                className="btn-ghost"
                disabled={busy !== null || !running}
                onClick={() => void rotateCircuit()}
                title={tr(
                  "Switch to a fresh isolated Tor exit circuit with zero restart (0ms if hot-standby ready)",
                  "基于内嵌 arti-client 零重启分配全新隔离电路与出口 IP",
                )}
              >
                {busy === "rotate" ? tr("Switching…", "切换电路中…") : tr("New Exit", "换新出口")}
              </button>

              <button
                className="btn-ghost"
                disabled={!status}
                onClick={() => void copyProxy()}
              >
                {copied === "proxy" ? tr("Copied SOCKS5", "已复制 SOCKS5") : tr("Copy SOCKS5", "复制 SOCKS5")}
              </button>

              <button
                className="btn-ghost"
                disabled={!status}
                onClick={() => void copyCliEnv()}
                title={tr(
                  "Copy PowerShell proxy env vars (ALL_PROXY / HTTP_PROXY / HTTPS_PROXY)",
                  '复制 PowerShell 代理变量：$env:ALL_PROXY="socks5h://..."',
                )}
              >
                {copied === "cli" ? tr("Copied CLI Env", "已复制终端命令") : tr("CLI Proxy Env", "终端代理命令")}
              </button>
            </div>
          </div>

          {/* 右侧：干净的链路与出口信息面板 */}
          <div className="card-inset space-y-1">
            <div className="flex items-center justify-between border-b border-white/[0.08] pb-3">
              <div>
                <div className="text-[11px] font-medium text-muted">{tr("Tor Exit IP", "Tor 匿名出口 IP")}</div>
                <div
                  className={`mt-0.5 font-mono text-lg font-bold tracking-tight ${
                    status?.exitIp ? "text-okHi" : "text-muted"
                  }`}
                >
                  {status?.exitIp ?? tr("Waiting for circuit", "等待电路建立")}
                </div>
              </div>
              <span className="rounded-lg bg-white/[0.06] px-2.5 py-1 font-mono text-xs text-ink2">
                {fmtDuration(status?.uptimeSecs ?? 0)}
              </span>
            </div>

            <KeyValue
              k={tr("Local SOCKS5", "本机 SOCKS5 入口")}
              v={
                <span className="inline-flex items-center gap-2 font-mono text-white">
                  <span
                    className={`h-2 w-2 rounded-full ${
                      status?.proxyListening ? "bg-okHi" : "bg-muted/50"
                    }`}
                  />
                  {status?.proxyAddress ?? "127.0.0.1:9150"}
                </span>
              }
            />
            <KeyValue
              k={tr("Upstream", "上游通道")}
              v={
                <span className="max-w-[220px] truncate text-ink2" title={upstreamLabel}>
                  {upstreamLabel}
                </span>
              }
            />
            <KeyValue
              k={tr("Safety Boundary", "安全边界")}
              v={<span className="text-okHi">{tr("Remote DNS · Fail-Closed", "远程 DNS · 禁止直连回退")}</span>}
            />

            {status?.lastError ? (
              <div className="pt-2">
                <Banner tone="error">{status.lastError}</Banner>
              </div>
            ) : null}
          </div>
        </div>
      </section>

      {/* 慢电路主动提醒条 */}
      {isSlowCircuit ? (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-warn/45 bg-warn/[0.12] px-4 py-3 text-xs text-amber-100">
          <div className="flex items-center gap-2.5">
            <span className="h-2 w-2 shrink-0 rounded-full bg-warn" />
            <span>
              {tr(
                `Current Tor exit (${status?.exitIp ?? "relay"}) appears slow. Switching to a fresh exit circuit is recommended.`,
                `检测到当前 Tor 出口电路偏慢（${status?.exitIp ?? "当前节点"}），建议切换至更空闲的新出口电路。`,
              )}
            </span>
          </div>
          <button
            className="btn-ghost btn-sm shrink-0"
            disabled={busy !== null || !running}
            onClick={() => void rotateCircuit()}
          >
            {busy === "rotate" ? tr("Switching…", "切换中…") : tr("Switch Exit Now", "立即换新出口")}
          </button>
        </div>
      ) : null}

      {/* V2.3 真实三跳 Tor 电路拓扑（直接来自本地增强 tor-circmgr + tor-geoip 内核） */}
      {running && stats?.circuitHops && stats.circuitHops.length >= 3 ? (
        <section className="rounded-xl border border-white/[0.08] bg-panel px-4 py-3.5 shadow-card">
          <div className="flex flex-wrap items-center justify-between gap-2 pb-2.5">
            <div className="flex items-center gap-2">
              <span className="h-2 w-2 rounded-full bg-okHi" />
              <span className="text-xs font-semibold tracking-wide text-white">
                {tr("Active 3-Hop Tor Circuit", "真实三跳匿名电路拓扑")}
              </span>
              <span className="rounded bg-white/[0.06] px-1.5 py-0.5 font-mono text-[10px] text-muted">
                {tr("Live GeoIP Kernel", "V2.3 GeoIP 内核直读")}
              </span>
              {stats.standbyReady ? (
                <span className="rounded bg-ok/15 px-1.5 py-0.5 text-[10px] font-medium text-okHi">
                  {tr("Hot-Standby 0ms Ready", "热备 0ms 待命")}
                </span>
              ) : null}
            </div>
            <span className="text-[11px] text-muted">
              {tr("Endpoints:", "双协议入口：")} SOCKS5 {status?.proxyAddress ?? "127.0.0.1:9150"} · HTTP 127.0.0.1:9158
            </span>
          </div>
          <div className="grid gap-2.5 sm:grid-cols-3">
            {stats.circuitHops.slice(0, 3).map((hop, idx) => {
              const roleLabel =
                hop.role === "Guard"
                  ? tr("Hop 1 · Guard", "第 1 跳 · 入口 Guard")
                  : hop.role === "Exit"
                    ? tr("Hop 3 · Exit", "第 3 跳 · 出口 Exit")
                    : tr("Hop 2 · Middle", "第 2 跳 · 中继 Middle");
              const tone =
                hop.role === "Guard"
                  ? "text-accentHi"
                  : hop.role === "Exit"
                    ? "text-okHi"
                    : "text-gold";
              const ccMapZh: Record<string, string> = {
                CH: "瑞士", NL: "荷兰", DE: "德国", SE: "瑞典", US: "美国",
                JP: "日本", SG: "新加坡", GB: "英国", FR: "法国", CA: "加拿大",
                FI: "芬兰", LU: "卢森堡", AT: "奥地利", NO: "挪威", RO: "罗马尼亚",
                PL: "波兰", CZ: "捷克", IS: "冰岛", DK: "丹麦", BE: "比利时",
              };
              const countryBadge = hop.country
                ? lang === "zh" && ccMapZh[hop.country]
                  ? `${hop.country} ${ccMapZh[hop.country]}`
                  : hop.country
                : null;
              return (
                <div
                  key={`${hop.role}-${idx}`}
                  className="rounded-lg border border-white/[0.06] bg-sidebar/60 px-3 py-2.5"
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className={`text-[11px] font-semibold ${tone}`}>{roleLabel}</div>
                    {countryBadge ? (
                      <span className="rounded bg-white/[0.07] px-1.5 py-0.5 font-mono text-[10px] text-ink2">
                        {countryBadge}
                      </span>
                    ) : null}
                  </div>
                  <div className="mono mt-1 text-xs font-medium text-white">{hop.ip}</div>
                  <div
                    className="mono mt-0.5 truncate text-[10px] text-muted"
                    title={hop.fingerprint}
                  >
                    ID {hop.fingerprint}
                  </div>
                </div>
              );
            })}
          </div>
        </section>
      ) : null}

      {/* 快捷操作条 */}
      <div className="grid gap-4 md:grid-cols-3">
        <button
          type="button"
          disabled={busy !== null || !running}
          onClick={() => void openBrowser()}
          className="group flex items-center justify-between gap-3 rounded-xl border border-white/[0.08] bg-panel px-4 py-4 text-left shadow-card transition hover:border-white/[0.18] hover:bg-panel2 disabled:opacity-45"
        >
          <div className="flex min-w-0 items-center gap-3.5">
            <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-gold/15 text-gold">
              <svg viewBox="0 0 24 24" className="h-5 w-5" fill="none" stroke="currentColor" strokeWidth="1.8">
                <circle cx="12" cy="12" r="9" />
                <path d="M3.6 9h16.8M3.6 15h16.8M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18" />
              </svg>
            </div>
            <div className="min-w-0">
              <div className="text-sm font-semibold text-white">
                {busy === "browser" ? tr("Launching Browser…", "正在启动浏览器…") : tr("Launch Privacy Browser", "打开抗指纹浏览器")}
              </div>
              <div className="mt-0.5 truncate text-xs text-muted">
                {tr("Prefers Mullvad Browser via TorFlow", "优先 Mullvad Browser 直连 TorFlow")}
              </div>
            </div>
          </div>
          <span className="text-sm text-muted transition group-hover:translate-x-0.5 group-hover:text-white">→</span>
        </button>

        <button
          type="button"
          disabled={busy !== null}
          onClick={() => void toggleSystemProxy()}
          className={`group flex items-center justify-between gap-3 rounded-xl border px-4 py-4 text-left shadow-card transition disabled:opacity-45 ${
            systemProxy
              ? "border-ok/45 bg-ok/[0.12] hover:border-ok/60"
              : "border-white/[0.08] bg-panel hover:border-white/[0.18] hover:bg-panel2"
          }`}
        >
          <div className="flex min-w-0 items-center gap-3.5">
            <div
              className={`flex h-10 w-10 shrink-0 items-center justify-center rounded-xl ${
                systemProxy ? "bg-ok/25 text-okHi" : "bg-accent/20 text-accentHi"
              }`}
            >
              <svg viewBox="0 0 24 24" className="h-5 w-5" fill="none" stroke="currentColor" strokeWidth="1.8">
                <path d="M12 3l7.5 3v5.5c0 4.8-3.2 8-7.5 9.5-4.3-1.5-7.5-4.7-7.5-9.5V6L12 3z" />
              </svg>
            </div>
            <div className="min-w-0">
              <div className="text-sm font-semibold text-white">
                {busy === "sysproxy"
                  ? tr("Toggling…", "切换中…")
                  : systemProxy
                    ? tr("System Proxy Enabled", "系统代理已开启")
                    : tr("Enable System Proxy", "一键开启系统代理")}
              </div>
              <div className="mt-0.5 truncate text-xs text-muted">
                {systemProxy
                  ? tr("Auto-restored on exit", "退出 TorFlow 自动恢复原代理")
                  : tr("Convenient for desktop apps (not strong anonymity)", "便利接管常规应用（非强匿名）")}
              </div>
            </div>
          </div>
          <span
            className={`shrink-0 rounded-full px-2.5 py-0.5 text-[11px] font-bold ${
              systemProxy ? "bg-ok text-white" : "bg-inset text-muted"
            }`}
          >
            {systemProxy ? tr("ON", "已开") : tr("OFF", "关闭")}
          </span>
        </button>

        <button
          type="button"
          disabled={busy !== null}
          onClick={() => void diagnoseLink()}
          className="group flex items-center justify-between gap-3 rounded-xl border border-white/[0.08] bg-panel px-4 py-4 text-left shadow-card transition hover:border-white/[0.18] hover:bg-panel2 disabled:opacity-45"
        >
          <div className="flex min-w-0 items-center gap-3.5">
            <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-ok/20 text-okHi">
              <svg viewBox="0 0 24 24" className="h-5 w-5" fill="none" stroke="currentColor" strokeWidth="2">
                <path d="M20 6L9 17l-5-5" strokeLinecap="round" strokeLinejoin="round" />
              </svg>
            </div>
            <div className="min-w-0">
              <div className="text-sm font-semibold text-white">
                {busy === "diag" ? tr("Diagnosing…", "正在分段诊断…") : tr("4-Hop Diagnostics", "一键链路诊断")}
              </div>
              <div className="mt-0.5 truncate text-xs text-muted">
                {diagnostic
                  ? diagnostic.summary
                  : tr("Verify local proxy, upstream & Tor exit speed", "逐段检查本机代理、前置网络与 Tor 出口速度")}
              </div>
            </div>
          </div>
          <span className="text-sm text-muted transition group-hover:translate-x-0.5 group-hover:text-white">→</span>
        </button>
      </div>

      {/* 一键链路分段诊断结果面板 */}
      {diagnostic ? (
        <Section
          title={tr("Link Diagnostic Report", "链路分段诊断报告")}
          desc={`${diagnostic.summary} · ${new Date(diagnostic.checkedAt).toLocaleTimeString(lang === "en" ? "en-US" : "zh-CN")}`}
          actions={
            <>
              <button
                className="btn-ghost btn-sm"
                disabled={busy !== null}
                onClick={() => void diagnoseLink()}
              >
                {busy === "diag" ? tr("Running…", "诊断中…") : tr("Re-run", "重新诊断")}
              </button>
              <button
                className="btn-ghost btn-sm"
                onClick={() => setDiagnostic(null)}
              >
                {tr("Hide", "收起")}
              </button>
            </>
          }
        >
          <div className="grid gap-3 md:grid-cols-2">
            {diagnostic.steps.map((step) => (
              <div key={step.id} className="card-inset flex items-start justify-between gap-3">
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span
                      className={`h-2 w-2 shrink-0 rounded-full ${
                        step.status === "ok"
                          ? "bg-okHi"
                          : step.status === "warn"
                            ? "bg-warn"
                            : "bg-dangerHi"
                      }`}
                    />
                    <span className="text-xs font-semibold text-white">{step.title}</span>
                  </div>
                  <p className="mt-1.5 text-xs leading-relaxed text-muted">{step.detail}</p>
                </div>
                {step.latencyMs !== null ? (
                  <span className="shrink-0 rounded-md bg-white/[0.06] px-2 py-0.5 font-mono text-[11px] text-ink2">
                    {Math.round(step.latencyMs)} ms
                  </span>
                ) : null}
              </div>
            ))}
          </div>
        </Section>
      ) : null}

      {/* 均衡信息型：4 项核心实时指标 */}
      <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
        <StatCard
          label={tr("Downloaded", "累计下载")}
          value={formatBytes(stats?.downloadTotal ?? 0)}
          hint={`${tr("Down", "实时下行")} ${formatBps(stats?.downloadBps ?? 0)}`}
          tone="text-okHi"
        />
        <StatCard
          label={tr("Uploaded", "累计上传")}
          value={formatBytes(stats?.uploadTotal ?? 0)}
          hint={`${tr("Up", "实时上行")} ${formatBps(stats?.uploadBps ?? 0)}`}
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
          label={tr("Proxy Errors", "代理错误")}
          value={String(stats?.errors ?? 0)}
          hint={tr("Failures return explicit SOCKS5/HTTP codes", "失败均返回 SOCKS5 错误码")}
          tone={stats && stats.errors > 0 ? "text-warn" : "text-okHi"}
        />
      </div>

      {/* 实时折线图 + 紧凑日志/运行详情 */}
      <div className="grid gap-6 lg:grid-cols-5">
        <Section
          className="lg:col-span-3"
          title={tr("Live Throughput", "实时流量速率")}
          desc={tr(
            `Real 1s samples (last ${samples.length}s retained)`,
            `每秒真实采样（保留最近 ${samples.length} 秒）`,
          )}
          actions={<SpeedReadout stats={stats} />}
        >
          <TrafficChart samples={samples} height={245} />
        </Section>

        <Section
          className="lg:col-span-2"
          title={sideTab === "logs" ? tr("Recent Event Log", "最近运行日志") : tr("Kernel Parameters", "引擎参数")}
          actions={
            <div className="flex rounded-lg border border-white/[0.08] bg-inset p-0.5 text-xs">
              <button
                type="button"
                onClick={() => setSideTab("logs")}
                className={`rounded-md px-2.5 py-1 font-medium transition ${
                  sideTab === "logs" ? "bg-panel2 text-white" : "text-muted hover:text-ink2"
                }`}
              >
                {tr("Logs", "日志")}
              </button>
              <button
                type="button"
                onClick={() => setSideTab("details")}
                className={`rounded-md px-2.5 py-1 font-medium transition ${
                  sideTab === "details" ? "bg-panel2 text-white" : "text-muted hover:text-ink2"
                }`}
              >
                {tr("Info", "参数")}
              </button>
            </div>
          }
        >
          {sideTab === "logs" ? (
            <LogConsole logs={logs.slice(-16)} height={245} autoScroll />
          ) : (
            <div className="card-inset">
              <KeyValue k={tr("Tor Kernel", "Tor 内核")} v="Embedded Arti 0.48 (Rust)" />
              <KeyValue k={tr("Process PID", "进程 PID")} v={<span className="mono">{status?.pid ?? "—"}</span>} />
              <KeyValue k={tr("Proxy Mode", "代理模式")} v={tr("In-process direct", "进程内直连")} />
              <KeyValue
                k={tr("Auto-Reconnect", "自动重连")}
                v={status?.autoReconnect ? tr("Enabled (max 3)", "开启（最多 3 次）") : tr("Disabled", "关闭")}
              />
              <KeyValue
                k={tr("Preemptive Circuits", "电路预热")}
                v={
                  settings?.preheatEnabled
                    ? tr(`On (${(settings.preheatPorts ?? []).join(",")})`, `已开启 (${(settings.preheatPorts ?? []).join(",")})`)
                    : tr("Off", "关闭")
                }
              />
              <KeyValue
                k={tr("Direct Fallback", "直连回退")}
                v={status?.directFallbackBlocked ? <span className="text-okHi">{tr("Blocked", "已禁用")}</span> : "—"}
              />
            </div>
          )}
        </Section>
      </div>
    </div>
  );
}

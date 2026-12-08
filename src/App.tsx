import { useEffect, useMemo, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { useTorFlow } from "./hooks/useTorFlow";
import { DashboardPage } from "./pages/DashboardPage";
import { MonitorPage } from "./pages/MonitorPage";
import { PerfPage } from "./pages/PerfPage";
import { SecurityPage } from "./pages/SecurityPage";
import { SettingsPage } from "./pages/SettingsPage";
import { Banner, StatusBadge } from "./components/ui";
import { useI18n } from "./i18n";

type PageKey = "dashboard" | "monitor" | "perf" | "security" | "settings";

interface NavDef {
  key: PageKey;
  labelEn: string;
  labelZh: string;
  subtitleEn: string;
  subtitleZh: string;
  icon: JSX.Element;
}

const NAV: NavDef[] = [
  {
    key: "dashboard",
    labelEn: "Overview",
    labelZh: "连接总览",
    subtitleEn: "Tor circuit status, exit node & live throughput",
    subtitleZh: "Tor 保护状态、出口信息与实时速率",
    icon: (
      <>
        <path d="M12 3l7.5 3v5.5c0 4.8-3.2 8-7.5 9.5-4.3-1.5-7.5-4.7-7.5-9.5V6L12 3z" />
        <path d="M9.5 12.2l1.8 1.8 3.5-3.8" />
      </>
    ),
  },
  {
    key: "monitor",
    labelEn: "Network Monitor",
    labelZh: "网络监控",
    subtitleEn: "Real SOCKS5/HTTP traffic telemetry & kernel logs",
    subtitleZh: "真实 SOCKS5 流量统计与运行日志",
    icon: <path d="M3 12h4l2.8 7 4.4-14 2.8 7H21" />,
  },
  {
    key: "perf",
    labelEn: "Benchmarks",
    labelZh: "性能测试",
    subtitleEn: "Real Tor latency, throughput tests & SQLite history",
    subtitleZh: "经 Tor 真实延迟、吞吐测速与历史记录",
    icon: (
      <>
        <path d="M12 20a8 8 0 1 1 8-8" />
        <path d="M12 12l4.5-4.5" />
        <circle cx="12" cy="12" r="1.5" />
      </>
    ),
  },
  {
    key: "security",
    labelEn: "Security Audit",
    labelZh: "安全审计",
    subtitleEn: "Exit IP isolation check, system proxy & leak boundaries",
    subtitleZh: "出口 IP 隔离验证、系统代理与安全边界",
    icon: (
      <>
        <rect x="4" y="11" width="16" height="10" rx="2" />
        <path d="M8 11V7a4 4 0 0 1 8 0v4" />
      </>
    ),
  },
  {
    key: "settings",
    labelEn: "Settings",
    labelZh: "设置",
    subtitleEn: "Arti kernel, bridges, exit country policy & logs",
    subtitleZh: "Arti 引擎、上游代理、网桥与出口国家策略",
    icon: (
      <>
        <circle cx="12" cy="12" r="3" />
        <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.08a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.08a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
      </>
    ),
  },
];

export default function App() {
  const flow = useTorFlow();
  const { lang, toggleLang, tr, stateLabel } = useI18n();
  const [page, setPage] = useState<PageKey>("dashboard");
  const [version, setVersion] = useState("");
  const { status, busy, start, stop, error, notice, setError, systemProxy } = flow;

  useEffect(() => {
    getVersion().then(setVersion).catch(() => setVersion(""));
  }, []);

  const currentNav = useMemo(() => NAV.find((n) => n.key === page) ?? NAV[0], [page]);
  const running = status ? status.state !== "stopped" : false;
  const connected = status?.state === "connected";

  return (
    <div className="flex h-full min-h-0">
      {/* 左侧北欧深海蓝侧边栏 */}
      <aside className="flex w-[226px] shrink-0 flex-col border-r border-white/[0.08] bg-sidebar">
        <div className="flex items-center gap-3 px-5 py-6">
          <div className="h-9 w-9 shrink-0 overflow-hidden rounded-xl shadow-sm">
            <svg viewBox="0 0 256 256" className="h-full w-full" xmlns="http://www.w3.org/2000/svg">
              <defs>
                <linearGradient id="sb_bg" x1="0" y1="0" x2="1" y2="1">
                  <stop offset="0%" stopColor="#191030" />
                  <stop offset="100%" stopColor="#090714" />
                </linearGradient>
                <linearGradient id="sb_n1" x1="0" y1="1" x2="1" y2="0">
                  <stop offset="0%" stopColor="#9333EA" />
                  <stop offset="48%" stopColor="#D946EF" />
                  <stop offset="100%" stopColor="#10B981" />
                </linearGradient>
                <linearGradient id="sb_n2" x1="0" y1="1" x2="1" y2="0">
                  <stop offset="0%" stopColor="#A855F7" />
                  <stop offset="100%" stopColor="#34D399" />
                </linearGradient>
              </defs>
              <rect x="6" y="6" width="244" height="244" rx="54" fill="url(#sb_bg)" stroke="#A855F7" strokeOpacity="0.45" strokeWidth="4" />
              <path d="M112 52 C158 52, 196 86, 196 128 C196 170, 158 204, 112 204" fill="none" stroke="url(#sb_n1)" strokeWidth="20" strokeLinecap="round" />
              <path d="M112 82 C140 82, 164 102, 164 128 C164 154, 140 174, 112 174" fill="none" stroke="url(#sb_n2)" strokeWidth="17" strokeLinecap="round" />
              <path d="M112 110 C124 110, 134 118, 134 128 C134 138, 124 146, 112 146" fill="none" stroke="#FFFFFF" strokeWidth="13" strokeLinecap="round" />
              <circle cx="80" cy="128" r="22" fill="#9333EA" />
              <circle cx="80" cy="128" r="11" fill="#34D399" />
            </svg>
          </div>
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <span className="text-[15px] font-bold tracking-tight text-white">TorFlow</span>
              <span className="rounded-md bg-white/[0.08] px-1.5 py-0.5 font-mono text-[10px] font-medium text-ink2">
                {version ? `v${version}` : "Arti"}
              </span>
            </div>
            <div className="truncate text-[11px] text-muted">
              {tr("Arti Privacy Client", "Arti 隐私匿名客户端")}
            </div>
          </div>
        </div>

        <nav className="flex-1 space-y-1 px-3">
          {NAV.map((item) => {
            const active = page === item.key;
            return (
              <button
                key={item.key}
                type="button"
                onClick={() => setPage(item.key)}
                className={`group relative flex w-full items-center gap-3 rounded-xl px-3.5 py-2.5 text-left text-[13px] font-semibold transition-colors ${
                  active
                    ? "bg-panel2 text-white"
                    : "text-muted hover:bg-white/[0.05] hover:text-ink2"
                }`}
              >
                {active ? (
                  <span className="absolute left-0 top-2 bottom-2 w-[3px] rounded-r-full bg-gold" />
                ) : null}
                <svg
                  viewBox="0 0 24 24"
                  className={`h-[17px] w-[17px] shrink-0 transition-colors ${
                    active ? "text-gold" : "text-muted group-hover:text-ink2"
                  }`}
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.8"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                >
                  {item.icon}
                </svg>
                <span className="truncate">{tr(item.labelEn, item.labelZh)}</span>
              </button>
            );
          })}
        </nav>

        {/* 底部保护状态卡片 + 语言切换 */}
        <div className="space-y-2.5 p-3.5">
          <div className="rounded-xl border border-white/[0.08] bg-base/90 p-3.5">
            <div className="flex items-center justify-between gap-2">
              <span className="flex items-center gap-2 text-xs font-semibold text-white">
                <span
                  className={`h-2.5 w-2.5 rounded-full ${
                    connected
                      ? "bg-okHi"
                      : running
                        ? "bg-warn animate-pulse"
                        : "bg-danger"
                  }`}
                />
                {connected ? tr("Protected", "受保护") : running ? tr("Connecting", "连接中") : tr("Disconnected", "未连接")}
              </span>
              <span className="rounded bg-white/[0.07] px-1.5 py-0.5 text-[10px] text-ink2">
                Arti
              </span>
            </div>
            <div className="mt-3 space-y-1.5 border-t border-white/[0.07] pt-2.5 text-[11px]">
              <div className="flex items-center justify-between">
                <span className="text-muted">SOCKS5</span>
                <span className="font-mono text-ink2">{status?.proxyAddress ?? "127.0.0.1:9150"}</span>
              </div>
              <div className="flex items-center justify-between">
                <span className="text-muted">{tr("Leak Guard", "防泄漏保护")}</span>
                <span className="font-medium text-okHi">Fail-Closed</span>
              </div>
            </div>
          </div>

          <button
            type="button"
            onClick={toggleLang}
            className="flex w-full items-center justify-between rounded-xl border border-white/[0.08] bg-base/60 px-3.5 py-2 text-[11px] font-medium text-ink2 transition hover:border-white/[0.18] hover:text-white"
            title="Switch interface language (English / 中文)"
          >
            <span className="text-muted">{tr("Language", "界面语言")}</span>
            <span className="font-mono font-semibold text-gold">
              {lang === "en" ? "EN / 中文" : "中文 / EN"}
            </span>
          </button>
        </div>
      </aside>

      {/* 右侧内容区 */}
      <div className="flex min-w-0 flex-1 flex-col">
        <header className="flex h-[64px] shrink-0 items-center justify-between gap-4 border-b border-white/[0.08] bg-base/90 px-7">
          <div className="min-w-0">
            <div className="flex items-center gap-2.5">
              <h1 className="text-base font-bold tracking-tight text-white">
                {tr(currentNav.labelEn, currentNav.labelZh)}
              </h1>
              <span className="hidden text-xs text-muted/60 sm:inline">/</span>
              <p className="hidden truncate text-xs text-muted sm:inline">
                {tr(currentNav.subtitleEn, currentNav.subtitleZh)}
              </p>
            </div>
          </div>

          <div className="flex shrink-0 items-center gap-2.5">
            {systemProxy ? (
              <span className="badge border-accentHi/40 bg-accent/20 text-sky-100">
                <span className="h-1.5 w-1.5 rounded-full bg-accentHi" />
                {tr("System Proxy On", "系统代理已开")}
              </span>
            ) : null}
            {status ? <StatusBadge state={status.state} label={stateLabel(status.state)} /> : null}
            {page !== "dashboard" ? (
              running ? (
                <button
                  className="btn-danger btn-sm"
                  disabled={busy !== null}
                  onClick={() => void stop()}
                >
                  {busy === "stop" ? tr("Stopping…", "停止中…") : tr("Disconnect", "断开连接")}
                </button>
              ) : (
                <button
                  className="btn-ok btn-sm"
                  disabled={busy !== null}
                  onClick={() => void start()}
                >
                  {busy === "start" ? tr("Starting…", "启动中…") : tr("Connect Tor", "连接 Tor")}
                </button>
              )
            ) : null}
          </div>
        </header>

        <main className="min-h-0 flex-1 overflow-y-auto px-7 py-6">
          <div className="mx-auto max-w-[1320px] space-y-6">
            {error ? (
              <Banner tone="error" onClose={() => setError(null)}>
                {error}
              </Banner>
            ) : null}
            {notice ? <Banner tone="ok">{notice}</Banner> : null}

            {page === "dashboard" ? <DashboardPage flow={flow} /> : null}
            {page === "monitor" ? <MonitorPage flow={flow} /> : null}
            {page === "perf" ? <PerfPage flow={flow} /> : null}
            {page === "security" ? <SecurityPage flow={flow} /> : null}
            {page === "settings" ? <SettingsPage flow={flow} /> : null}
          </div>
        </main>
      </div>
    </div>
  );
}

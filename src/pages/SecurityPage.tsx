import { useState } from "react";
import type { TorFlowStore } from "../hooks/useTorFlow";
import { api, errorMessage } from "../services/api";
import { useI18n } from "../i18n";
import { Banner, KeyValue, Section } from "../components/ui";

export function SecurityPage({ flow }: { flow: TorFlowStore }) {
  const { status, settings, audit, busy, securityAudit, systemProxy, toggleSystemProxy } = flow;
  const { lang, tr } = useI18n();
  const [port, setPort] = useState(String(settings?.proxyPort ?? 9150));
  const [portFree, setPortFree] = useState<boolean | null>(null);
  const [portError, setPortError] = useState<string | null>(null);

  const boundaryItems = [
    {
      ok: true,
      partial: false,
      status: tr("Implemented", "已实现"),
      title: tr("Strict Fail-Closed (No Direct Fallback)", "无直连回退（Fail-Closed）"),
      detail: tr(
        "All target traffic is routed solely into embedded Arti. If Tor is unavailable, explicit SOCKS5/HTTP errors are returned with zero direct fallback.",
        "目标流量只发往本机 Arti；Arti 不可用时直接返回 SOCKS5 错误码，绝不降级直连。",
      ),
    },
    {
      ok: true,
      partial: false,
      status: tr("Implemented", "已实现"),
      title: tr("Remote DNS Resolution Inside Tor", "Tor 内部远程 DNS 解析"),
      detail: tr(
        "Domain names are forwarded verbatim to Arti and resolved at the Tor exit relay—never via local host DNS.",
        "域名以 SOCKS5 ATYP=0x03 原样转发给 Arti，在 Tor 网络内解析，本机不查目标域名。",
      ),
    },
    {
      ok: true,
      partial: false,
      status: tr("Implemented", "已实现"),
      title: tr("Loopback-Only Listeners", "仅本机回环监听"),
      detail: tr(
        "SOCKS5 (9150) and HTTP CONNECT (9158) bind strictly to 127.0.0.1 and reject non-loopback peers.",
        "默认绑定 127.0.0.1，代理服务显式校验并拒绝非本机来源连接。",
      ),
    },
    {
      ok: false,
      partial: true,
      status: tr("Partial", "部分实现"),
      title: tr("Pluggable Transports (obfs4 / webtunnel / snowflake)", "网桥接入（obfs4 / webtunnel / snowflake）"),
      detail: tr(
        "Supported in config with bundled lyrebird.exe; bridge lines must be supplied by the user.",
        "配置层已支持，可插拔传输依赖对应外部二进制（安装包已内置 lyrebird.exe）。",
      ),
    },
    {
      ok: false,
      partial: false,
      status: tr("Not Planned", "未实现"),
      title: tr("OS-Level TUN Virtual NIC Routing", "系统级 TUN 虚拟网卡全局路由"),
      detail: tr(
        "Provides local SOCKS5/HTTP proxies and an optional WinINET toggle; apps ignoring system proxy are not captured.",
        "当前仅提供本机 SOCKS5/HTTP 端点与 WinINET 系统代理开关，不覆盖忽略系统代理的底层应用。",
      ),
    },
  ];

  const checkPort = async () => {
    setPortError(null);
    setPortFree(null);
    try {
      const value = Number(port);
      if (!Number.isFinite(value) || value < 1 || value > 65535) {
        setPortError(tr("Port must be between 1 and 65535", "端口必须在 1–65535 之间"));
        return;
      }
      setPortFree(await api.checkPort(value));
    } catch (e) {
      setPortError(errorMessage(e));
    }
  };

  return (
    <div className="space-y-5">
      <Section
        title={tr("Exit IP Isolation Audit", "出口 IP 隔离审计")}
        desc={tr(
          "Compares direct host IP against the Tor exit IP only when you explicitly click Run Audit.",
          "仅在点击「执行审计」时对比一次本机直连 IP 与 Tor 出口 IP，验证流量是否真正隔离。",
        )}
        actions={
          <button className="btn-ok btn-sm" disabled={busy !== null} onClick={() => void securityAudit()}>
            {busy === "audit" ? tr("Auditing…", "审计中…") : tr("Run Security Audit", "执行安全审计")}
          </button>
        }
      >
        {audit ? (
          <div className="space-y-4">
            <div className="grid gap-3.5 md:grid-cols-[1fr_auto_1fr] md:items-center">
              <div className="card-inset">
                <div className="label">{tr("Direct Host IP (Baseline)", "本机直连 IP（对照）")}</div>
                <div className="mt-1.5 font-mono text-lg font-semibold text-ink">
                  {audit.directIp ?? tr("Failed", "获取失败")}
                </div>
                <div className="mt-1 text-[11px] text-muted">
                  {tr("Public IP probed directly bypassing Tor", "绕过代理直接探测的本机公网出口")}
                </div>
              </div>

              <div className="flex justify-center">
                <span
                  className={`badge px-3.5 py-1.5 ${
                    audit.exitIpDiffers === true
                      ? "border-ok/50 bg-ok/20 text-okHi"
                      : audit.exitIpDiffers === false
                        ? "border-danger/50 bg-danger/20 text-dangerHi"
                        : "border-white/[0.1] bg-inset text-muted"
                  }`}
                >
                  {audit.exitIpDiffers === true
                    ? tr("Isolated", "已完全隔离")
                    : audit.exitIpDiffers === false
                      ? tr("Warning: Same IP", "警告：出口相同")
                      : tr("Inconclusive", "无法比对")}
                </span>
              </div>

              <div className="card-inset">
                <div className="label">{tr("Tor Exit IP", "Tor 匿名出口 IP")}</div>
                <div className="mt-1.5 font-mono text-lg font-bold text-okHi">
                  {audit.exitIp ?? tr("Disconnected", "未连接")}
                </div>
                <div className="mt-1 text-[11px] text-muted">{audit.dnsMode}</div>
              </div>
            </div>

            <div className="card-inset">
              <div className="flex items-center justify-between">
                <span className="label">{tr("Audit Notes", "审计结论")}</span>
                <span className="text-[11px] text-muted">
                  {new Date(audit.checkedAt).toLocaleString(lang === "en" ? "en-US" : "zh-CN")}
                </span>
              </div>
              <ul className="mt-2.5 space-y-1.5 text-xs leading-relaxed text-ink2">
                {audit.notes.map((n, i) => (
                  <li key={i} className="flex items-start gap-2">
                    <span className="mt-1.5 h-1.5 w-1.5 shrink-0 rounded-full bg-gold" />
                    <span>{n}</span>
                  </li>
                ))}
              </ul>
            </div>
          </div>
        ) : (
          <div className="flex h-24 items-center justify-center rounded-xl border border-dashed border-white/[0.12] bg-inset/60 px-4 text-center text-xs text-muted">
            {tr(
              "No audit run yet · Click 'Run Security Audit' above to compare your direct IP against the Tor exit IP.",
              "尚未执行审计 · 点击右上角「执行安全审计」发起真实的直连与 Tor 出口对照检测",
            )}
          </div>
        )}
      </Section>

      <Section
        title={tr("Windows System Proxy (Convenience)", "Windows 系统代理（便利开关）")}
        desc={tr(
          "Points WinINET system proxy to TorFlow's local SOCKS5 port for quick desktop routing.",
          "将系统 WinINET 代理指向 TorFlow 的 SOCKS5 端口，让浏览器与常见桌面程序快速走 Tor。",
        )}
        actions={
          <button
            className={systemProxy ? "btn-danger btn-sm" : "btn-ok btn-sm"}
            disabled={busy !== null}
            onClick={() => void toggleSystemProxy()}
          >
            {busy === "sysproxy"
              ? tr("Applying…", "处理中…")
              : systemProxy
                ? tr("Disable System Proxy", "关闭系统代理")
                : tr("Enable System Proxy", "一键开启系统代理")}
          </button>
        }
      >
        <div className="space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-white/[0.08] bg-inset/80 px-4 py-3 text-xs">
            <span className="text-muted">{tr("Registry State", "当前注册表状态")}</span>
            <span className={`font-mono font-semibold ${systemProxy ? "text-okHi" : "text-muted"}`}>
              {systemProxy
                ? `${tr("Active", "已开启")} → socks=127.0.0.1:${settings?.proxyPort ?? 9150}`
                : tr("Disabled", "未开启")}
            </span>
          </div>
          <Banner tone="warn">
            {tr(
              "Convenience only (not strong anonymity): apps ignoring WinINET may still connect directly or leak local DNS. Original proxy settings are automatically restored when disconnecting or exiting TorFlow.",
              "便利功能，非强匿名：1) 部分应用不读取系统代理，仍可能直连；2) 部分程序可能在本地发起 DNS 查询；3) 断开 Tor 或退出 TorFlow 时会自动恢复原始系统代理，避免断网。",
            )}
          </Banner>
        </div>
      </Section>

      <div className="grid gap-5 lg:grid-cols-2">
        <Section
          title={tr("Active Runtime Security", "运行时安全配置")}
          desc={tr("Live effective parameters of the current process.", "展示当前进程实际生效的参数。")}
        >
          <div className="card-inset">
            <KeyValue k={tr("Bind Host", "监听地址")} v={<span className="mono">{settings?.proxyHost ?? "—"}</span>} />
            <KeyValue k={tr("SOCKS5 Port", "监听端口")} v={<span className="mono">{settings?.proxyPort ?? "—"}</span>} />
            <KeyValue
              k={tr("LAN Exposure", "局域网访问")}
              v={
                settings?.allowLan ? (
                  <span className="text-dangerHi">{tr("Enabled (Not Recommended)", "已开启（不推荐）")}</span>
                ) : (
                  <span className="text-okHi">{tr("Disabled (Loopback Only)", "已关闭（仅本机）")}</span>
                )
              }
            />
            <KeyValue
              k={tr("Direct Fallback", "直连回退")}
              v={status?.directFallbackBlocked ? <span className="text-okHi">{tr("Blocked", "已禁用")}</span> : "—"}
            />
            <KeyValue k={tr("DNS Resolution", "DNS 模式")} v={tr("Remote DNS inside Tor", "SOCKS5 域名原样转发（Tor 内解析）")} />
            <KeyValue k={tr("Log Hygiene", "日志脱敏")} v={tr("Events only, never URLs", "仅记录运行事件，不记录访问内容")} />
          </div>
        </Section>

        <Section
          title={tr("Local Port Availability Check", "本地端口占用检测")}
          desc={tr("Verify whether a local port is free before binding.", "启动代理前可验证端口是否空闲，冲突时会明确拒绝启动。")}
        >
          <div className="space-y-3">
            <div className="flex items-center gap-2">
              <input
                className="input font-mono"
                value={port}
                onChange={(e) => setPort(e.target.value)}
                placeholder="9150"
              />
              <button className="btn-ghost shrink-0" onClick={() => void checkPort()}>
                {tr("Check Port", "检测端口")}
              </button>
            </div>
            <div className="rounded-xl border border-white/[0.08] bg-inset/80 px-4 py-3 text-xs">
              {portError ? (
                <span className="text-dangerHi">{portError}</span>
              ) : portFree === null ? (
                <span className="text-muted">
                  {tr("Enter a port (1–65535) and click Check Port.", "输入 1–65535 范围内的端口后点击「检测端口」。")}
                </span>
              ) : portFree ? (
                <span className="text-okHi">
                  {tr(`Port ${port} is free and safe to bind.`, `端口 ${port} 当前空闲，可安全绑定。`)}
                </span>
              ) : (
                <span className="text-warn">
                  {tr(`Port ${port} is currently in use by another process.`, `端口 ${port} 已被其他进程占用，请更换端口或先关闭占用程序。`)}
                </span>
              )}
            </div>
            <p className="text-[11px] leading-relaxed text-muted">
              {tr(
                "On port conflict, TorFlow aborts proxy startup explicitly instead of silently falling back.",
                "若端口已被占用，TorFlow 会立即中止代理启动并报错，不会静默放行或回退直连。",
              )}
            </p>
          </div>
        </Section>
      </div>

      <Section
        title={tr("Security & Privacy Boundaries", "安全与防护边界")}
        desc={tr("Honest breakdown of what is implemented, partial, or out of scope.", "如实列出已实现、部分实现与未实现的能力，不夸大匿名承诺。")}
      >
        <div className="divide-y divide-white/[0.07] rounded-xl border border-white/[0.08] bg-inset/75">
          {boundaryItems.map((item) => (
            <div key={item.title} className="flex items-start justify-between gap-4 px-4 py-3.5">
              <div className="min-w-0">
                <div className="text-xs font-semibold text-white">{item.title}</div>
                <p className="mt-0.5 text-xs leading-relaxed text-muted">{item.detail}</p>
              </div>
              <span
                className={`shrink-0 rounded-full px-2.5 py-0.5 text-[11px] font-semibold ${
                  item.ok
                    ? "bg-ok/20 text-okHi"
                    : item.partial
                      ? "bg-warn/20 text-warn"
                      : "bg-white/[0.08] text-muted"
                }`}
              >
                {item.status}
              </span>
            </div>
          ))}
        </div>
      </Section>
    </div>
  );
}

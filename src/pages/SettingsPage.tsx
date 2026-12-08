import { useEffect, useState } from "react";
import type { PerfProfile, Settings } from "../types";
import type { TorFlowStore } from "../hooks/useTorFlow";
import { api } from "../services/api";
import { useI18n } from "../i18n";
import { LogConsole } from "../components/LogConsole";
import { Banner, Field, Section, Toggle } from "../components/ui";

type SettingsTab = "general" | "bridge" | "logs";

export function SettingsPage({ flow }: { flow: TorFlowStore }) {
  const { settings, logs, busy, saveSettings, exportLogs, openDataDir, refreshLogs } = flow;
  const { tr } = useI18n();
  const tabs: { key: SettingsTab; label: string }[] = [
    { key: "general", label: tr("General & Proxy", "基础与代理") },
    { key: "bridge", label: tr("Bridges & Exit Policy", "网桥与出口策略") },
    { key: "logs", label: tr("Logs & About", "日志与关于") },
  ];
  const [tab, setTab] = useState<SettingsTab>("general");
  const [draft, setDraft] = useState<Settings | null>(settings);
  const [dirty, setDirty] = useState(false);
  const [profiles, setProfiles] = useState<PerfProfile[]>([]);

  useEffect(() => {
    if (settings && !dirty) setDraft(settings);
  }, [settings, dirty]);

  useEffect(() => {
    api.listPerfProfiles().then(setProfiles).catch(() => setProfiles([]));
  }, []);

  const applyProfile = (id: string) => {
    const p = profiles.find((x) => x.id === id);
    if (!p || !draft) return;
    setDraft({
      ...draft,
      perfProfile: id,
      connectTimeoutMs: p.connectTimeoutMs,
      requestTimeoutMs: p.requestTimeoutMs,
    });
    setDirty(true);
  };

  if (!draft) {
    return <p className="text-xs text-muted">{tr("Loading settings…", "正在读取设置…")}</p>;
  }

  const patch = <K extends keyof Settings>(key: K, value: Settings[K]) => {
    setDraft({ ...draft, [key]: value });
    setDirty(true);
  };

  const resetDraft = () => {
    setDraft(settings);
    setDirty(false);
  };

  const save = async () => {
    const cleaned: Settings = {
      ...draft,
      outboundProxy: draft.outboundProxy.trim(),
      bridgeLines: (draft.bridgeLines ?? []).map((s) => s.trim()).filter(Boolean),
    };
    const saved = await saveSettings(cleaned);
    if (saved) {
      setDraft(saved);
      setDirty(false);
    }
  };

  return (
    <div className="space-y-5 pb-6">
      {/* 顶部子标签栏 + 保存按钮 */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="inline-flex rounded-xl border border-white/[0.09] bg-inset p-1">
          {tabs.map((t) => {
            const active = tab === t.key;
            return (
              <button
                key={t.key}
                type="button"
                onClick={() => setTab(t.key)}
                className={`rounded-lg px-3.5 py-1.5 text-xs font-semibold transition ${
                  active ? "bg-panel2 text-white" : "text-muted hover:text-ink2"
                }`}
              >
                {t.label}
              </button>
            );
          })}
        </div>

        <div className="flex items-center gap-2">
          {dirty ? (
            <button className="btn-ghost btn-sm" disabled={busy !== null} onClick={resetDraft}>
              {tr("Discard", "撤销修改")}
            </button>
          ) : null}
          <button
            className="btn-ok btn-sm"
            disabled={!dirty || busy !== null}
            onClick={() => void save()}
          >
            {busy === "save" ? tr("Saving…", "保存中…") : dirty ? tr("Save Settings", "保存设置") : tr("Saved", "已保存")}
          </button>
        </div>
      </div>

      {/* 标签 1：基础与代理 */}
      {tab === "general" ? (
        <div className="space-y-5">
          <Section
            title={tr("Proxy & Embedded Arti Engine", "代理与 Arti 引擎")}
            desc={tr(
              "Changes to ports or upstream proxy are saved to config.toml and apply on reconnect.",
              "端口与上游代理修改保存后写入 config.toml，重启 Arti 后生效。",
            )}
          >
            <div className="grid gap-4 md:grid-cols-2">
              <Field
                label={tr("Upstream Proxy (Optional)", "前置代理（可选，由用户自行配置）")}
                hint={tr(
                  "Optional socks5:// or http:// proxy for Arti outbound channels; leave blank for direct Tor.",
                  "如本地网络需要经自有代理访问 Tor，可手动填写 socks5:// 或 http:// 地址；留空则直连 Tor",
                )}
              >
                <input
                  className="input font-mono text-xs"
                  placeholder={tr("Leave blank for direct, e.g. socks5://127.0.0.1:1080", "留空直连，例如 socks5://127.0.0.1:1080")}
                  value={draft.outboundProxy}
                  onChange={(e) => patch("outboundProxy", e.target.value)}
                />
              </Field>
              <Field
                label={tr("Listen Address", "代理监听地址")}
                hint={tr("Restricted to 127.0.0.1 or localhost for safety", "安全限制仅允许 127.0.0.1 或 localhost")}
              >
                <input
                  className="input font-mono text-xs"
                  value={draft.proxyHost}
                  onChange={(e) => patch("proxyHost", e.target.value)}
                />
              </Field>
              <Field
                label={tr("SOCKS5 Listen Port", "代理监听端口")}
                hint={tr("Local SOCKS5 port (default 9150; HTTP CONNECT uses port + 8)", "本机应用连接的 SOCKS5 端口（默认 9150；HTTP CONNECT 使用端口 + 8）")}
              >
                <input
                  className="input font-mono"
                  type="number"
                  value={draft.proxyPort}
                  onChange={(e) => patch("proxyPort", Number(e.target.value) || 0)}
                />
              </Field>
              <Field label={tr("Log Level", "日志级别")} hint={tr("Applies after restarting TorFlow", "修改后将在重启 TorFlow 时生效")}>
                <select
                  className="input"
                  value={draft.logLevel}
                  onChange={(e) => patch("logLevel", e.target.value)}
                >
                  {["trace", "debug", "info", "warn", "error"].map((l) => (
                    <option key={l} value={l}>
                      {l}
                    </option>
                  ))}
                </select>
              </Field>
              <div className="md:col-span-2">
                <Field label={tr("Default Benchmark Target", "默认测速地址")}>
                  <input
                    className="input font-mono text-xs"
                    value={draft.perfTarget}
                    onChange={(e) => patch("perfTarget", e.target.value)}
                  />
                </Field>
              </div>
            </div>
          </Section>

          <Section
            title={tr("Timeout Profiles & Behavior", "超时档位与运行行为")}
            desc={tr(
              "Profiles only adjust connect/request timeouts—never Tor hop count or encryption.",
              "性能档位仅调整连接/请求超时，绝不削减 Tor 跳数或加密强度。",
            )}
          >
            {profiles.length > 0 ? (
              <div className="mb-4 grid gap-3 sm:grid-cols-3">
                {profiles.map((p) => {
                  const active = (draft.perfProfile ?? "balanced") === p.id;
                  const label =
                    p.id === "conservative"
                      ? tr("Stability First", "稳定优先")
                      : p.id === "balanced"
                        ? tr("Balanced (Default)", "均衡（默认）")
                        : p.id === "aggressive"
                          ? tr("Low Latency", "低延迟")
                          : p.label;
                  const desc =
                    p.id === "conservative"
                      ? tr("Longer timeouts for unstable or high-latency circuits", "较长超时，适合不稳定或高延迟电路，减少误判超时")
                      : p.id === "balanced"
                        ? tr("Default timeouts balancing stability and responsiveness", "默认超时，兼顾稳定性与响应速度")
                        : p.id === "aggressive"
                          ? tr("Shorter timeouts, fail fast on stable circuits", "较短超时，快速失败，适合较稳定的电路")
                          : p.description;
                  return (
                    <button
                      key={p.id}
                      type="button"
                      onClick={() => applyProfile(p.id)}
                      className={`rounded-xl border p-3.5 text-left transition ${
                        active
                          ? "border-ok/50 bg-ok/[0.12]"
                          : "border-white/[0.08] bg-inset/75 hover:border-white/[0.18]"
                      }`}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="text-xs font-semibold text-white">{label}</span>
                        {active ? (
                          <span className="rounded-full bg-ok px-2 py-0.5 text-[10px] font-semibold text-white">
                            {tr("Active", "已选")}
                          </span>
                        ) : null}
                      </div>
                      <p className="mt-1 text-[11px] leading-relaxed text-muted">{desc}</p>
                      <div className="mt-2 font-mono text-[10px] text-ink2">
                        {tr("Connect", "连接")} {p.connectTimeoutMs / 1000}s · {tr("Request", "请求")} {p.requestTimeoutMs / 1000}s
                      </div>
                    </button>
                  );
                })}
              </div>
            ) : null}

            <div className="grid gap-4 md:grid-cols-2">
              <Field label={tr("Connect Timeout (ms)", "连接超时 (ms)")} hint="1000–300000 ms">
                <input
                  className="input font-mono"
                  type="number"
                  value={draft.connectTimeoutMs}
                  onChange={(e) => patch("connectTimeoutMs", Number(e.target.value) || 0)}
                />
              </Field>
              <Field label={tr("Request Timeout (ms)", "请求超时 (ms)")} hint="5000–600000 ms">
                <input
                  className="input font-mono"
                  type="number"
                  value={draft.requestTimeoutMs}
                  onChange={(e) => patch("requestTimeoutMs", Number(e.target.value) || 0)}
                />
              </Field>
            </div>

            <div className="mt-4 grid gap-3 md:grid-cols-2">
              <Toggle
                checked={draft.autoReconnect}
                onChange={(v) => patch("autoReconnect", v)}
                label={tr("Auto-Reconnect", "自动重连")}
                desc={tr("Automatically restart Arti if the circuit stops unexpectedly", "Arti 意外退出时尝试自动重启")}
              />
              <Toggle
                checked={draft.autoStart}
                onChange={(v) => patch("autoStart", v)}
                label={tr("Connect on Launch", "启动时自动连接")}
                desc={tr("Start Arti and local proxies immediately on app startup", "打开 TorFlow 后立即启动 Arti 与代理")}
              />
              <Toggle
                checked={draft.allowLan}
                onChange={(v) => patch("allowLan", v)}
                label={tr("Allow LAN Access", "允许局域网访问")}
                desc={tr("Off by default; enabling widens local network exposure", "默认关闭；开启会扩大局域网暴露面")}
              />
              <Toggle
                checked={draft.startMinimized}
                onChange={(v) => patch("startMinimized", v)}
                label={tr("Start Minimized to Tray", "启动时最小化到托盘")}
                desc={tr("Closing the window minimizes to system tray automatically", "关闭窗口默认缩入系统托盘；开启后启动直接驻留托盘")}
              />
            </div>
          </Section>
        </div>
      ) : null}

      {/* 标签 2：网桥、电路预热与出口国家 */}
      {tab === "bridge" ? (
        <div className="space-y-5">
          <Section
            title={tr("Tor Bridges", "网桥（Bridge）")}
            desc={tr(
              "Supports standard obfs4 / webtunnel / snowflake transports with user-supplied bridge lines.",
              "支持 obfs4 / webtunnel / snowflake 等标准 Tor 网桥协议，由用户自行配置网桥地址。",
            )}
          >
            <div className="space-y-4">
              <Field
                label={tr("Bridge Lines", "网桥地址列表")}
                hint={tr(
                  "One per line (e.g. obfs4 1.2.3.4:80 <fingerprint> ed25519:xxx iat-mode=1); leave blank to disable",
                  "每行一条，例如 obfs4 1.2.3.4:80 <指纹> ed25519:xxx iat-mode=1；留空表示不使用网桥",
                )}
              >
                <textarea
                  className="input min-h-[108px] font-mono text-xs"
                  placeholder="obfs4 1.2.3.4:80 ABCDEF... ed25519:xxx iat-mode=1"
                  value={(draft.bridgeLines ?? []).join("\n")}
                  onChange={(e) => patch("bridgeLines", e.target.value.split("\n"))}
                />
              </Field>
              <Field
                label={tr("Pluggable Transport Binary Path", "可插拔传输二进制路径")}
                hint={tr(
                  "Leave blank to auto-detect bundled lyrebird.exe or PATH",
                  "留空自动查找内置 lyrebird.exe 或 PATH；webtunnel 需指定 webtunnel.exe 路径",
                )}
              >
                <input
                  className="input font-mono text-xs"
                  placeholder={tr("Auto-detect bundled lyrebird.exe", "留空自动查找内置 lyrebird.exe")}
                  value={draft.bridgePtPath ?? ""}
                  onChange={(e) => patch("bridgePtPath", e.target.value)}
                />
              </Field>
            </div>
          </Section>

          <Section
            title={tr("Preemptive Circuits & Stream Isolation", "电路预热与流隔离")}
            desc={tr(
              "Pre-builds exit circuits for common ports to reduce first-byte latency without weakening anonymity.",
              "让 Arti 在共识就绪后预先建立常用出口端口电路，降低建立连接后的首包等待。",
            )}
          >
            <div className="space-y-4">
              <Toggle
                checked={draft.preheatEnabled ?? true}
                onChange={(v) => patch("preheatEnabled", v)}
                label={tr("Enable Preemptive Circuits", "开启电路预热")}
                desc={tr("Recommended: noticeably improves first-byte latency once consensus is ready", "推荐开启：在不削弱匿名性的前提下显著改善日常访问首包响应")}
              />
              <Toggle
                checked={draft.domainIsolation ?? false}
                onChange={(v) => patch("domainIsolation", v)}
                label={tr("Strict Per-Domain Stream Isolation", "按主域名严格流隔离（高隐私模式）")}
                desc={tr(
                  "Off by default to reuse preemptive circuits; when enabled, each site gets its own isolated circuit (stronger anti-correlation, slower first load).",
                  "默认关闭以复用预热电路；开启后不同站点强制各自新建独立 Tor 电路（防跨站关联更强，但新站首开较慢，保存后需重连生效）",
                )}
              />
              <div className="grid gap-4 md:grid-cols-2">
                <Field label={tr("Predicted Exit Ports", "预热出口端口")} hint={tr("Comma-separated, default 80,443", "逗号分隔，默认 80,443；.onion 洋葱服务不受此配置影响")}>
                  <input
                    className="input font-mono"
                    value={(draft.preheatPorts ?? [80, 443]).join(",")}
                    onChange={(e) =>
                      patch(
                        "preheatPorts",
                        e.target.value
                          .split(",")
                          .map((s) => Number(s.trim()))
                          .filter((n) => Number.isInteger(n) && n >= 1 && n <= 65535)
                      )
                    }
                  />
                </Field>
                <Field label={tr("Min Preemptive Circuits per Port", "每端口最小预热电路数")} hint={tr("Range 1–16, default 3", "范围 1–16，默认 3")}>
                  <input
                    className="input font-mono"
                    type="number"
                    min={1}
                    max={16}
                    value={draft.preheatMinExitCircs ?? 3}
                    onChange={(e) => patch("preheatMinExitCircs", Number(e.target.value) || 1)}
                  />
                </Field>
              </div>
            </div>
          </Section>

          <Section
            title={tr("Exit Country Policy (Embedded Tor GeoIP)", "出口国家 / 地区策略（V2.3 GeoIP 内核选路）")}
            desc={tr(
              "Filters exit relays inside the kernel using the embedded official Tor GeoIP database. Save and click 'New Exit' to apply.",
              "基于内嵌 Tor 官方 GeoIP 数据库，在内核选路阶段按国家偏好或排除列表筛选出口节点；保存后点击「换新出口」即可生效。",
            )}
          >
            <div className="space-y-4">
              {(() => {
                const COUNTRIES: { code: string; en: string; zh: string }[] = [
                  { code: "CH", en: "Switzerland", zh: "瑞士" },
                  { code: "NL", en: "Netherlands", zh: "荷兰" },
                  { code: "DE", en: "Germany", zh: "德国" },
                  { code: "SE", en: "Sweden", zh: "瑞典" },
                  { code: "US", en: "United States", zh: "美国" },
                  { code: "JP", en: "Japan", zh: "日本" },
                  { code: "SG", en: "Singapore", zh: "新加坡" },
                  { code: "GB", en: "UK", zh: "英国" },
                  { code: "FR", en: "France", zh: "法国" },
                  { code: "CA", en: "Canada", zh: "加拿大" },
                  { code: "FI", en: "Finland", zh: "芬兰" },
                  { code: "LU", en: "Luxembourg", zh: "卢森堡" },
                ];
                const pref = draft.preferredExitCountries ?? [];
                const excl = draft.excludedExitCountries ?? [];
                const togglePref = (code: string) => {
                  const next = pref.includes(code)
                    ? pref.filter((c) => c !== code)
                    : [...pref, code];
                  patch("preferredExitCountries", next);
                  if (!pref.includes(code) && excl.includes(code)) {
                    patch("excludedExitCountries", excl.filter((c) => c !== code));
                  }
                };
                const toggleExcl = (code: string) => {
                  const next = excl.includes(code)
                    ? excl.filter((c) => c !== code)
                    : [...excl, code];
                  patch("excludedExitCountries", next);
                  if (!excl.includes(code) && pref.includes(code)) {
                    patch("preferredExitCountries", pref.filter((c) => c !== code));
                  }
                };
                return (
                  <>
                    <div>
                      <div className="mb-2 flex items-center justify-between text-xs">
                        <span className="font-medium text-ink">
                          {tr("Preferred Exit Countries (empty = Global Auto)", "偏好出口国家（可多选，不选 = 全球自动）")}
                        </span>
                        {pref.length > 0 ? (
                          <button
                            type="button"
                            className="text-[11px] text-accentHi hover:underline"
                            onClick={() => patch("preferredExitCountries", [])}
                          >
                            {tr("Reset to Global", "恢复全球自动")}
                          </button>
                        ) : null}
                      </div>
                      <div className="flex flex-wrap gap-2">
                        {COUNTRIES.map((c) => {
                          const active = pref.includes(c.code);
                          return (
                            <button
                              key={`pref-${c.code}`}
                              type="button"
                              onClick={() => togglePref(c.code)}
                              className={`rounded-lg border px-2.5 py-1.5 text-xs transition ${
                                active
                                  ? "border-ok/60 bg-ok/20 font-semibold text-okHi"
                                  : "border-white/[0.08] bg-inset/75 text-ink2 hover:border-white/[0.2]"
                              }`}
                            >
                              {tr(c.en, c.zh)} <span className="mono opacity-75">{c.code}</span>
                            </button>
                          );
                        })}
                      </div>
                    </div>

                    <div>
                      <div className="mb-2 flex items-center justify-between text-xs">
                        <span className="font-medium text-ink">
                          {tr("Excluded Exit Countries (Optional)", "排除 / 避开出口国家（可选）")}
                        </span>
                        {excl.length > 0 ? (
                          <button
                            type="button"
                            className="text-[11px] text-accentHi hover:underline"
                            onClick={() => patch("excludedExitCountries", [])}
                          >
                            {tr("Clear Exclusions", "清空排除")}
                          </button>
                        ) : null}
                      </div>
                      <div className="flex flex-wrap gap-2">
                        {COUNTRIES.map((c) => {
                          const active = excl.includes(c.code);
                          return (
                            <button
                              key={`excl-${c.code}`}
                              type="button"
                              onClick={() => toggleExcl(c.code)}
                              className={`rounded-lg border px-2.5 py-1.5 text-xs transition ${
                                active
                                  ? "border-bad/60 bg-bad/20 font-semibold text-red-200"
                                  : "border-white/[0.08] bg-inset/75 text-muted hover:border-white/[0.2] hover:text-ink2"
                              }`}
                            >
                              {tr("Avoid", "避开")} {tr(c.en, c.zh)} <span className="mono opacity-75">{c.code}</span>
                            </button>
                          );
                        })}
                      </div>
                    </div>
                  </>
                );
              })()}
              <Banner tone="warn">
                {tr(
                  "Anonymity note: restricting exits to a single country narrows your anonymity set. If no eligible relay supports the target port, the kernel automatically falls back to the global pool.",
                  "匿名性提示：锁定单一国家会缩小可选出口集合；若目标国家当前无支持该端口的出口节点，内核将自动安全回退全球出口池，保证不断网。",
                )}
              </Banner>
            </div>
          </Section>
        </div>
      ) : null}

      {/* 标签 3：日志与关于 */}
      {tab === "logs" ? (
        <div className="space-y-5">
          <Section
            title={tr("Runtime Logs & Data Directory", "运行日志与数据目录")}
            desc={tr(
              "Config, SQLite history, and rotating logs live in your data directory. Browsing content is never logged.",
              "配置文件、SQLite 历史库与滚动日志保存在数据目录；日志不记录任何访问内容。",
            )}
            actions={
              <>
                <button className="btn-ghost btn-sm" onClick={() => void refreshLogs()} disabled={busy !== null}>
                  {busy === "logs" ? tr("Refreshing…", "刷新中…") : tr("Refresh", "刷新日志")}
                </button>
                <button className="btn-ghost btn-sm" onClick={() => void exportLogs()} disabled={busy !== null}>
                  {busy === "export" ? tr("Exporting…", "导出中…") : tr("Export", "导出日志")}
                </button>
                <button className="btn-ghost btn-sm" onClick={() => void openDataDir()} disabled={busy !== null}>
                  {tr("Open Data Dir", "打开数据目录")}
                </button>
              </>
            }
          >
            <LogConsole logs={logs.slice(-300)} height={340} />
          </Section>

          <Section
            title={tr("About TorFlow", "关于 TorFlow")}
            desc={tr(
              "Windows anonymous network desktop client built with an enhanced Rust Arti kernel, Tauri 2, and React.",
              "基于增强版 Arti 内核（Tor 官方 Rust 实现）+ Tauri 2 + React 构建的 Windows 匿名网络客户端。",
            )}
          >
            <div className="space-y-2.5">
              <Banner tone="info">
                {tr("Run Mode: ", "当前运行模式：")}
                <strong>
                  {flow.status?.portableMode
                    ? tr("Portable Mode (all data kept beside executable)", "便携绿色模式（Portable Mode，不写宿主机 AppData）")
                    : tr("Standard Installed Mode", "标准安装模式")}
                </strong>
                {flow.status?.dataDir ? ` · ${flow.status.dataDir}` : ""}
              </Banner>
              <Banner tone="info">
                {tr(
                  "Powered by embedded Arti (Rust Tor implementation). No built-in VPN nodes or subscriptions. Users are responsible for complying with local laws.",
                  "Tor 网络核心由本地增强 Arti 内核提供；请遵守所在地法律法规，网络前置环境由用户自行配置。",
                )}
              </Banner>
            </div>
          </Section>
        </div>
      ) : null}

      {/* 底部未保存悬浮提示栏 */}
      {dirty ? (
        <div className="sticky bottom-3 z-20 flex items-center justify-between gap-4 rounded-2xl border border-gold/45 bg-sidebar/95 px-4 py-3 shadow-card backdrop-blur-md">
          <div className="flex items-center gap-2.5 text-xs font-medium text-white">
            <span className="h-2 w-2 rounded-full bg-gold animate-pulse" />
            <span>{tr("You have unsaved configuration changes", "你有尚未保存的配置修改")}</span>
          </div>
          <div className="flex items-center gap-2">
            <button className="btn-ghost btn-sm" disabled={busy !== null} onClick={resetDraft}>
              {tr("Discard", "撤销修改")}
            </button>
            <button className="btn-ok btn-sm" disabled={busy !== null} onClick={() => void save()}>
              {busy === "save" ? tr("Saving…", "保存中…") : tr("Save Changes", "保存生效")}
            </button>
          </div>
        </div>
      ) : null}
    </div>
  );
}

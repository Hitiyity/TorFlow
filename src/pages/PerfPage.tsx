import { useEffect, useState } from "react";
import type { PerfReport, PerfRequest } from "../types";
import type { TorFlowStore } from "../hooks/useTorFlow";
import { formatBps, formatBytes } from "../services/api";
import { useI18n } from "../i18n";
import { Banner, Field, Section, StatCard } from "../components/ui";

export function PerfPage({ flow }: { flow: TorFlowStore }) {
  const { settings, status, history, busy, runPerf, clearPerfHistory } = flow;
  const { lang, tr } = useI18n();
  const [rounds, setRounds] = useState(3);
  const [targetUrl, setTargetUrl] = useState("");
  const [includeDownload, setIncludeDownload] = useState(true);
  const [includeUpload, setIncludeUpload] = useState(true);
  const [downloadKb, setDownloadKb] = useState(1024);
  const [uploadKb, setUploadKb] = useState(256);
  const [report, setReport] = useState<PerfReport | null>(null);

  useEffect(() => {
    if (settings && !targetUrl) setTargetUrl(settings.perfTarget);
  }, [settings, targetUrl]);

  useEffect(() => {
    if (history.length > 0 && !report) setReport(history[0]);
    if (history.length === 0 && report) setReport(null);
  }, [history, report]);

  const connected = status?.state === "connected";
  const running = busy === "perf";

  const submit = async () => {
    const request: PerfRequest = {
      rounds,
      targetUrl,
      includeDownload,
      includeUpload,
      downloadBytes: Math.max(16, downloadKb) * 1024,
      uploadBytes: Math.max(16, uploadKb) * 1024,
    };
    const res = await runPerf(request);
    if (res) setReport(res);
  };

  return (
    <div className="space-y-5">
      <Section
        title={tr("Benchmark Configuration", "测速配置")}
        desc={tr(
          "Runs real HTTPS requests over Tor to measure connect, TTFB, and throughput. Results are stored in local SQLite.",
          "通过 Tor 电路发起真实 HTTPS 请求，统计建连、首字节与上下行吞吐，结果自动写入本地 SQLite。",
        )}
        actions={
          <button
            className="btn-ok"
            disabled={!connected || busy !== null}
            onClick={() => void submit()}
          >
            {running ? tr("Benchmarking…", "测速运行中…") : tr("Run Benchmark", "开始性能测试")}
          </button>
        }
      >
        <div className="grid gap-4 md:grid-cols-2 lg:grid-cols-4">
          <Field label={tr("Rounds", "测试轮数")} hint={tr("1–10 rounds for Avg / P50 / P95", "1–10 轮，用于计算平均与 P50/P95")}>
            <input
              className="input"
              type="number"
              min={1}
              max={10}
              value={rounds}
              onChange={(e) => setRounds(Math.max(1, Math.min(10, Number(e.target.value) || 1)))}
            />
          </Field>
          <div className="md:col-span-2">
            <Field label={tr("Target URL", "测速目标 URL")} hint={tr("Must be an https:// endpoint", "必须为 https:// 地址")}>
              <input className="input font-mono text-xs" value={targetUrl} onChange={(e) => setTargetUrl(e.target.value)} />
            </Field>
          </div>
          <Field label={tr("Throughput", "吞吐选项")} hint={tr("Toggle directions to test", "勾选需要测量的方向")}>
            <div className="flex h-[38px] items-center gap-2">
              <button
                type="button"
                onClick={() => setIncludeDownload(!includeDownload)}
                className={`flex-1 rounded-xl border px-3 py-2 text-xs font-semibold transition ${
                  includeDownload
                    ? "border-ok/50 bg-ok/20 text-okHi"
                    : "border-white/[0.1] bg-inset/80 text-muted hover:text-ink2"
                }`}
              >
                {tr("Download", "下载测速")}
              </button>
              <button
                type="button"
                onClick={() => setIncludeUpload(!includeUpload)}
                className={`flex-1 rounded-xl border px-3 py-2 text-xs font-semibold transition ${
                  includeUpload
                    ? "border-gold/50 bg-gold/20 text-gold"
                    : "border-white/[0.1] bg-inset/80 text-muted hover:text-ink2"
                }`}
              >
                {tr("Upload", "上传测速")}
              </button>
            </div>
          </Field>
        </div>

        {(includeDownload || includeUpload) ? (
          <div className="mt-4 grid gap-4 md:grid-cols-2">
            {includeDownload ? (
              <Field label={tr("Download Size (KB)", "下载测试大小 (KB)")} hint={tr("Default 1024 KB (1 MB), range 64–20480", "默认 1024 KB（1 MB），范围 64–20480 KB")}>
                <input
                  className="input"
                  type="number"
                  min={64}
                  value={downloadKb}
                  onChange={(e) => setDownloadKb(Math.max(0, Number(e.target.value) || 0))}
                />
              </Field>
            ) : null}
            {includeUpload ? (
              <Field label={tr("Upload Size (KB)", "上传测试大小 (KB)")} hint={tr("Default 256 KB, range 16–5120", "默认 256 KB，范围 16–5120 KB")}>
                <input
                  className="input"
                  type="number"
                  min={16}
                  value={uploadKb}
                  onChange={(e) => setUploadKb(Math.max(0, Number(e.target.value) || 0))}
                />
              </Field>
            ) : null}
          </div>
        ) : null}

        {!connected ? (
          <div className="mt-4">
            <Banner tone="warn">{tr("Connect to the Tor network first before running a benchmark.", "请先在「总览」或右上角连接 Tor 网络后再执行性能测试。")}</Banner>
          </div>
        ) : null}
        {running ? (
          <div className="mt-4">
            <Banner tone="info">{tr(`Running ${rounds} real Tor benchmark rounds… keep the circuit active.`, `正在经 Tor 网络执行 ${rounds} 轮真实测速，请保持电路连接…`)}</Banner>
          </div>
        ) : null}
      </Section>

      {report ? (
        <>
          <Section
            title={tr(`Benchmark Report #${report.id}`, `测试报告 #${report.id}`)}
            desc={`${new Date(report.startedAt).toLocaleString(lang === "en" ? "en-US" : "zh-CN")} · ${tr("Target", "目标")} ${report.target}`}
            actions={
              <button
                className="btn-ghost btn-sm"
                onClick={() => void submit()}
                disabled={!connected || busy !== null}
              >
                {tr("Run Again", "再次测试")}
              </button>
            }
          >
            <div className="grid gap-3.5 sm:grid-cols-2 xl:grid-cols-4">
              <StatCard
                label={tr("P50 Latency", "P50 延迟")}
                value={report.p50Ms === null ? "—" : `${report.p50Ms} ms`}
                hint={`${tr("Avg", "平均")} ${report.avgMs ?? "—"} ms`}
                tone="text-accentHi"
              />
              <StatCard
                label={tr("P95 Latency", "P95 延迟")}
                value={report.p95Ms === null ? "—" : `${report.p95Ms} ms`}
                hint={`${tr("Min", "最小")} ${report.minMs ?? "—"} / ${tr("Max", "最大")} ${report.maxMs ?? "—"} ms`}
                tone="text-warn"
              />
              <StatCard
                label={tr("Download", "下载吞吐")}
                value={report.downloadBps === null ? "—" : formatBps(report.downloadBps)}
                hint={`${tr("Upload", "上传")} ${report.uploadBps === null ? "—" : formatBps(report.uploadBps)}`}
                tone="text-okHi"
              />
              <StatCard
                label={tr("Success Rate", "成功率")}
                value={`${report.successCount} / ${report.rounds}`}
                hint={`${tr("Exit", "出口")} ${report.exitIp ?? "—"} · ${formatBytes(report.totalBytes)}`}
                tone={report.successCount === report.rounds ? "text-okHi" : "text-warn"}
              />
            </div>

            {report.notes ? (
              <p className="mt-4 rounded-xl border border-white/[0.07] bg-inset/80 px-4 py-3 text-xs leading-relaxed text-muted">
                {report.notes}
              </p>
            ) : null}

            <div className="mt-4 overflow-x-auto rounded-xl border border-white/[0.08] bg-inset/75">
              <table className="w-full text-xs">
                <thead>
                  <tr className="border-b border-white/[0.06] bg-white/[0.02]">
                    <th className="table-head px-3.5 py-2.5">{tr("Round", "轮次")}</th>
                    <th className="table-head px-3.5 py-2.5">{tr("Status", "状态")}</th>
                    <th className="table-head px-3.5 py-2.5">{tr("Connect (ms)", "建连 (ms)")}</th>
                    <th className="table-head px-3.5 py-2.5">{tr("TTFB (ms)", "首字节 (ms)")}</th>
                    <th className="table-head px-3.5 py-2.5">{tr("Total (ms)", "总耗时 (ms)")}</th>
                    <th className="table-head px-3.5 py-2.5">{tr("Bytes", "传输量")}</th>
                    <th className="table-head px-3.5 py-2.5">{tr("Error", "错误信息")}</th>
                  </tr>
                </thead>
                <tbody>
                  {report.details.map((r) => (
                    <tr
                      key={r.index}
                      className="border-b border-white/[0.04] transition-colors last:border-0 hover:bg-white/[0.02]"
                    >
                      <td className="px-3.5 py-2.5 mono text-muted">#{r.index}</td>
                      <td className="px-3.5 py-2.5">
                        <span
                          className={`inline-flex rounded-full px-2.5 py-0.5 text-[11px] font-semibold ${
                            r.ok ? "bg-ok/20 text-okHi" : "bg-danger/20 text-dangerHi"
                          }`}
                        >
                          {r.ok ? tr("OK", "成功") : tr("Failed", "失败")}
                        </span>
                      </td>
                      <td className="px-3.5 py-2.5 mono text-ink2">{r.connectMs ?? "—"}</td>
                      <td className="px-3.5 py-2.5 mono text-ink2">{r.ttfbMs ?? "—"}</td>
                      <td className="px-3.5 py-2.5 mono font-medium text-ink">{r.totalMs ?? "—"}</td>
                      <td className="px-3.5 py-2.5 mono text-ink2">{formatBytes(r.bytes)}</td>
                      <td className="px-3.5 py-2.5 text-danger">{r.error ?? "—"}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </Section>

          <Section
            title={tr("Benchmark History", "历史记录")}
            desc={tr("Real history persisted in local SQLite. Click any row to inspect.", "来自本地 SQLite 的真实历史测试记录，点击任意行查看详情。")}
            actions={
              history.length > 0 ? (
                <button
                  className="btn-ghost btn-sm"
                  disabled={busy !== null}
                  onClick={() => void clearPerfHistory()}
                >
                  {tr("Clear History", "清空历史")}
                </button>
              ) : null
            }
          >
            {history.length === 0 ? (
              <p className="text-xs text-muted">{tr("No records yet.", "暂无历史记录。")}</p>
            ) : (
              <div className="overflow-x-auto rounded-xl border border-white/[0.08] bg-inset/75">
                <table className="w-full text-xs">
                  <thead>
                    <tr className="border-b border-white/[0.06] bg-white/[0.02]">
                      <th className="table-head px-3.5 py-2.5">{tr("Time", "时间")}</th>
                      <th className="table-head px-3.5 py-2.5">{tr("Pass", "轮数")}</th>
                      <th className="table-head px-3.5 py-2.5">P50</th>
                      <th className="table-head px-3.5 py-2.5">P95</th>
                      <th className="table-head px-3.5 py-2.5">{tr("Down", "下载")}</th>
                      <th className="table-head px-3.5 py-2.5">{tr("Up", "上传")}</th>
                      <th className="table-head px-3.5 py-2.5">{tr("Exit IP", "出口 IP")}</th>
                      <th className="table-head px-3.5 py-2.5 text-right">{tr("Action", "操作")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {history.map((h) => {
                      const active = report.id === h.id;
                      return (
                        <tr
                          key={h.id}
                          onClick={() => setReport(h)}
                          className={`cursor-pointer border-b border-white/[0.05] transition-colors last:border-0 ${
                            active ? "bg-panel2/90" : "hover:bg-white/[0.03]"
                          }`}
                        >
                          <td className="px-3.5 py-2.5 mono text-ink2">
                            {new Date(h.startedAt).toLocaleString(lang === "en" ? "en-US" : "zh-CN")}
                          </td>
                          <td className="px-3.5 py-2.5 mono text-muted">
                            {h.successCount}/{h.rounds}
                          </td>
                          <td className="px-3.5 py-2.5 mono text-accentHi">
                            {h.p50Ms === null ? "—" : `${h.p50Ms} ms`}
                          </td>
                          <td className="px-3.5 py-2.5 mono text-ink2">
                            {h.p95Ms === null ? "—" : `${h.p95Ms} ms`}
                          </td>
                          <td className="px-3.5 py-2.5 mono text-okHi">
                            {h.downloadBps === null ? "—" : formatBps(h.downloadBps)}
                          </td>
                          <td className="px-3.5 py-2.5 mono text-ink2">
                            {h.uploadBps === null ? "—" : formatBps(h.uploadBps)}
                          </td>
                          <td className="px-3.5 py-2.5 mono text-muted">{h.exitIp ?? "—"}</td>
                          <td className="px-3.5 py-2.5 text-right">
                            <span className={`font-semibold ${active ? "text-gold" : "text-muted"}`}>
                              {active ? tr("Viewing", "当前查看") : tr("Inspect", "查看")}
                            </span>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            )}
          </Section>
        </>
      ) : (
        <Section
          title={tr("Benchmark Results", "测试结果")}
          desc={tr("Latency percentiles, throughput, and history will appear here after a run.", "完成一次真实测速后，这里会展示延迟分布、吞吐与历史对比。")}
        >
          <div className="flex h-28 items-center justify-center rounded-xl border border-dashed border-white/[0.12] bg-inset/60 text-xs text-muted">
            {tr("No benchmark executed yet", "尚未执行性能测试")}
          </div>
        </Section>
      )}
    </div>
  );
}

import { useCallback, useEffect, useRef, useState } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { api, errorMessage, events } from "../services/api";
import { useI18n } from "../i18n";
import type {
  ConnectionTest,
  DiagnosticReport,
  LogEntry,
  PerfReport,
  PerfRequest,
  SecurityAudit,
  Settings,
  StatsSnapshot,
  StatusSnapshot,
} from "../types";

const SAMPLE_LIMIT = 90;

/** 前端唯一的全局状态入口：设置、状态、实时流量、日志与性能历史。 */
export function useTorFlow() {
  const { tr } = useI18n();
  const [settings, setSettings] = useState<Settings | null>(null);
  const [status, setStatus] = useState<StatusSnapshot | null>(null);
  const [stats, setStats] = useState<StatsSnapshot | null>(null);
  const [samples, setSamples] = useState<StatsSnapshot[]>([]);
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [history, setHistory] = useState<PerfReport[]>([]);
  const [lastTest, setLastTest] = useState<ConnectionTest | null>(null);
  const [audit, setAudit] = useState<SecurityAudit | null>(null);
  const [diagnostic, setDiagnostic] = useState<DiagnosticReport | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [systemProxy, setSystemProxyState] = useState(false);
  const ready = useRef(false);

  useEffect(() => {
    let alive = true;
    (async () => {
      try {
        const [s, st, sta, lg, h] = await Promise.all([
          api.getSettings(),
          api.getStatus(),
          api.getStats(),
          api.getLogs(300),
          api.getPerfHistory(20),
        ]);
        if (!alive) return;
        setSettings(s);
        setStatus(st);
        setStats(sta);
        setLogs(lg);
        setHistory(h);
        ready.current = true;
        // 系统代理状态单独读取（可能与设置加载并行失败，不影响主流程）。
        api
          .getSystemProxy()
          .then(setSystemProxyState)
          .catch(() => setSystemProxyState(false));
      } catch (e) {
        if (alive) setError(errorMessage(e));
      }
    })();
    return () => {
      alive = false;
    };
  }, []);

  useEffect(() => {
    const subs: UnlistenFn[] = [];
    let cancelled = false;
    (async () => {
      const s1 = await events.onStatus((s) => setStatus(s));
      const s2 = await events.onStats((s) => {
        setStats(s);
        setSamples((prev) => [...prev.slice(-(SAMPLE_LIMIT - 1)), s]);
      });
      const s3 = await events.onLog((l) =>
        setLogs((prev) => [...prev.slice(-(500 - 1)), l]),
      );
      const s4 = await events.onPerf((r) =>
        setHistory((prev) => [r, ...prev].slice(0, 50)),
      );
      if (cancelled) {
        s1();
        s2();
        s3();
        s4();
      } else {
        subs.push(s1, s2, s3, s4);
      }
    })().catch((e) => setError(errorMessage(e)));
    return () => {
      cancelled = true;
      subs.forEach((fn) => fn());
    };
  }, []);

  const run = useCallback(
    async <T,>(key: string, fn: () => Promise<T>): Promise<T | undefined> => {
      setBusy(key);
      setError(null);
      try {
        return await fn();
      } catch (e) {
        setError(errorMessage(e));
        return undefined;
      } finally {
        setBusy(null);
      }
    },
    [],
  );

  const start = useCallback(async () => {
    const st = await run("start", api.start);
    if (st) setStatus(st);
  }, [run]);

  const stop = useCallback(async () => {
    const st = await run("stop", api.stop);
    if (st) setStatus(st);
  }, [run]);

  const restart = useCallback(async () => {
    const st = await run("restart", api.restart);
    if (st) setStatus(st);
  }, [run]);

  const rotateCircuit = useCallback(async () => {
    const st = await run("rotate", api.rotateCircuit);
    if (st) {
      setStatus(st);
      setNotice(
        st.exitIp
          ? tr(`Switched to new exit: ${st.exitIp}`, `已零重启切换至新出口：${st.exitIp}`)
          : tr("Switched to a fresh isolated circuit", "已切换至全新隔离电路"),
      );
    }
  }, [run, tr]);

  const saveSettings = useCallback(
    async (next: Settings) => {
      const saved = await run("save", () => api.saveSettings(next));
      if (saved) {
        setSettings(saved);
        setNotice(tr("Settings saved", "设置已保存"));
      }
      return saved;
    },
    [run, tr],
  );

  const testConnection = useCallback(async () => {
    const res = await run("test", api.testConnection);
    if (res) setLastTest(res);
    return res;
  }, [run]);

  const runPerf = useCallback(
    async (request: PerfRequest) => {
      const report = await run("perf", () => api.runPerf(request));
      return report;
    },
    [run],
  );

  const clearPerfHistory = useCallback(async () => {
    const deleted = await run("clearPerf", api.clearPerfHistory);
    if (deleted !== undefined) {
      setHistory([]);
      setNotice(tr(`Cleared ${deleted} benchmark record(s)`, `已清空 ${deleted} 条测速历史记录`));
    }
    return deleted;
  }, [run, tr]);

  const securityAudit = useCallback(async () => {
    const res = await run("audit", api.securityAudit);
    if (res) setAudit(res);
    return res;
  }, [run]);

  const diagnoseLink = useCallback(async () => {
    const res = await run("diag", api.diagnoseLink);
    if (res) setDiagnostic(res);
    return res;
  }, [run]);

  const refreshLogs = useCallback(async () => {
    const lg = await run("logs", () => api.getLogs(500));
    if (lg) setLogs(lg);
  }, [run]);

  const exportLogs = useCallback(async () => {
    const path = await run("export", api.exportLogs);
    if (path) setNotice(tr(`Logs exported: ${path}`, `日志已导出：${path}`));
    return path;
  }, [run, tr]);

  const openDataDir = useCallback(async () => {
    const path = await run("open", api.openDataDir);
    if (path) setNotice(tr(`Data directory: ${path}`, `数据目录：${path}`));
  }, [run, tr]);

  const toggleSystemProxy = useCallback(async () => {
    const next = !systemProxy;
    const res = await run("sysproxy", () => api.setSystemProxy(next));
    if (res !== undefined) {
      setSystemProxyState(res);
      setNotice(
        res
          ? tr("System proxy enabled (convenience only, not strong anonymity)", "已开启系统代理（便利功能，非强匿名）")
          : tr("System proxy disabled", "已关闭系统代理"),
      );
    }
    return res;
  }, [run, systemProxy, tr]);

  const openBrowser = useCallback(async () => {
    await run("browser", api.openTorBrowser);
    setNotice(tr("Private browser launched (routed over Tor)", "已打开内置浏览器（经 Tor 代理）"));
  }, [run, tr]);

  useEffect(() => {
    if (!notice) return;
    const timer = window.setTimeout(() => setNotice(null), 4000);
    return () => window.clearTimeout(timer);
  }, [notice]);

  return {
    ready: ready.current,
    settings,
    status,
    stats,
    samples,
    logs,
    history,
    lastTest,
    audit,
    diagnostic,
    setDiagnostic,
    busy,
    error,
    notice,
    setError,
    setNotice,
    start,
    stop,
    restart,
    rotateCircuit,
    saveSettings,
    testConnection,
    runPerf,
    clearPerfHistory,
    securityAudit,
    diagnoseLink,
    refreshLogs,
    exportLogs,
    openDataDir,
    systemProxy,
    toggleSystemProxy,
    openBrowser,
  };
}

export type TorFlowStore = ReturnType<typeof useTorFlow>;

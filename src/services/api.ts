import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  ConnectionTest,
  DiagnosticReport,
  LogEntry,
  PerfProfile,
  PerfReport,
  PerfRequest,
  SecurityAudit,
  Settings,
  StatsSnapshot,
  StatusSnapshot,
} from "../types";

/** 所有后端调用都在这里集中定义，页面不直接使用 invoke。 */
export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
  listPerfProfiles: () => invoke<PerfProfile[]>("list_perf_profiles"),
  applyPerfProfile: (profileId: string) => invoke<Settings>("apply_perf_profile", { profileId }),
  start: () => invoke<StatusSnapshot>("start_arti"),
  stop: () => invoke<StatusSnapshot>("stop_arti"),
  restart: () => invoke<StatusSnapshot>("restart_arti"),
  rotateCircuit: () => invoke<StatusSnapshot>("rotate_circuit"),
  getStatus: () => invoke<StatusSnapshot>("get_status"),
  getStats: () => invoke<StatsSnapshot>("get_stats"),
  clearExitQuarantine: () => invoke<number>("clear_exit_quarantine"),
  getLogs: (limit = 300) => invoke<LogEntry[]>("get_logs", { limit }),
  exportLogs: () => invoke<string>("export_logs"),
  testConnection: () => invoke<ConnectionTest>("test_connection"),
  runPerf: (request: PerfRequest) => invoke<PerfReport>("run_perf", { request }),
  getPerfHistory: (limit = 30) => invoke<PerfReport[]>("get_perf_history", { limit }),
  clearPerfHistory: () => invoke<number>("clear_perf_history"),
  securityAudit: () => invoke<SecurityAudit>("security_audit"),
  diagnoseLink: () => invoke<DiagnosticReport>("diagnose_link"),
  checkPort: (port: number) => invoke<boolean>("check_port", { port }),
  openDataDir: () => invoke<string>("open_data_dir"),
  setSystemProxy: (enable: boolean) => invoke<boolean>("set_system_proxy", { enable }),
  getSystemProxy: () => invoke<boolean>("get_system_proxy"),
  openTorBrowser: () => invoke<void>("open_tor_browser"),
};

export const events = {
  onStatus: (cb: (s: StatusSnapshot) => void): Promise<UnlistenFn> =>
    listen<StatusSnapshot>("torflow://status", (e) => cb(e.payload)),
  onStats: (cb: (s: StatsSnapshot) => void): Promise<UnlistenFn> =>
    listen<StatsSnapshot>("torflow://stats", (e) => cb(e.payload)),
  onLog: (cb: (l: LogEntry) => void): Promise<UnlistenFn> =>
    listen<LogEntry>("torflow://log", (e) => cb(e.payload)),
  onPerf: (cb: (r: PerfReport) => void): Promise<UnlistenFn> =>
    listen<PerfReport>("torflow://perf", (e) => cb(e.payload)),
};

export function errorMessage(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let i = 0;
  while (value >= 1024 && i < units.length - 1) {
    value /= 1024;
    i += 1;
  }
  return `${value.toFixed(value >= 100 ? 0 : value >= 10 ? 1 : 2)} ${units[i]}`;
}

export function formatBps(bps: number): string {
  return `${formatBytes(bps / 8)}/s`;
}

export function formatDuration(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  if (h > 0) return `${h}h ${m}m`;
  if (m > 0) return `${m}m ${r}s`;
  return `${r}s`;
}

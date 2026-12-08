export type TorState = "stopped" | "starting" | "bootstrapping" | "connected" | "failed";

export interface Settings {
  artiPath: string;
  proxyHost: string;
  proxyPort: number;
  artiSocksPort: number;
  autoReconnect: boolean;
  autoStart: boolean;
  allowLan: boolean;
  logLevel: string;
  connectTimeoutMs: number;
  requestTimeoutMs: number;
  perfTarget: string;
  theme: string;
  startMinimized: boolean;
  outboundProxy: string;
  perfProfile: string;
  bridgeLines: string[];
  bridgePtPath: string;
  preheatEnabled: boolean;
  preheatPorts: number[];
  preheatMinExitCircs: number;
  domainIsolation: boolean;
  preferredExitCountries?: string[];
  excludedExitCountries?: string[];
}

export interface PerfProfile {
  id: string;
  label: string;
  description: string;
  connectTimeoutMs: number;
  requestTimeoutMs: number;
}

export interface StatusSnapshot {
  state: TorState;
  stateLabel: string;
  stageText: string;
  pid: number | null;
  proxyAddress: string;
  proxyListening: boolean;
  artiSocksAddress: string;
  bootstrapPercent: number | null;
  exitIp: string | null;
  lastError: string | null;
  startedAt: string | null;
  uptimeSecs: number;
  autoReconnect: boolean;
  directFallbackBlocked: boolean;
  portableMode?: boolean;
  dataDir?: string;
}

export interface CircuitHop {
  role: string;
  ip: string;
  fingerprint: string;
  country?: string | null;
}

export interface QuarantinedExit {
  fingerprint: string;
  remainingSecs: number;
}

export interface StatsSnapshot {
  ts: number;
  activeConnections: number;
  totalConnections: number;
  uploadBps: number;
  downloadBps: number;
  uploadTotal: number;
  downloadTotal: number;
  errors: number;
  uptimeSecs: number;
  reusedConnections: number;
  quarantinedExits?: number;
  retiredBadTunnels?: number;
  kernelRetryAttempts?: number;
  kernelRetrySuccesses?: number;
  parallelRaces?: number;
  lastRaceWinnerMs?: number;
  standbyReady?: boolean;
  standbyHits?: number;
  circuitHops?: CircuitHop[];
  quarantinedList?: QuarantinedExit[];
}

export interface LogEntry {
  ts: string;
  level: string;
  message: string;
}

export interface ConnectionTest {
  ok: boolean;
  exitIp: string | null;
  isTor: boolean | null;
  latencyMs: number | null;
  checkedAt: string;
  error: string | null;
}

export interface PerfRequest {
  rounds: number;
  targetUrl: string;
  includeDownload: boolean;
  includeUpload: boolean;
  downloadBytes: number;
  uploadBytes: number;
}

export interface PerfRound {
  index: number;
  ok: boolean;
  connectMs: number | null;
  ttfbMs: number | null;
  totalMs: number | null;
  bytes: number;
  error: string | null;
}

export interface PerfReport {
  id: number;
  startedAt: string;
  target: string;
  rounds: number;
  successCount: number;
  avgMs: number | null;
  p50Ms: number | null;
  p95Ms: number | null;
  minMs: number | null;
  maxMs: number | null;
  downloadBps: number | null;
  uploadBps: number | null;
  totalBytes: number;
  exitIp: string | null;
  notes: string;
  details: PerfRound[];
}

export interface SecurityAudit {
  directIp: string | null;
  exitIp: string | null;
  exitIpDiffers: boolean | null;
  proxyOnly: boolean;
  dnsMode: string;
  notes: string[];
  checkedAt: string;
}

export interface DiagnosticStep {
  id: string;
  title: string;
  status: "ok" | "warn" | "fail";
  latencyMs: number | null;
  detail: string;
}

export interface DiagnosticReport {
  ok: boolean;
  slowCircuit: boolean;
  exitIp: string | null;
  summary: string;
  steps: DiagnosticStep[];
  checkedAt: string;
}

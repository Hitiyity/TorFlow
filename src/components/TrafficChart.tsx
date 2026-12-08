import {
  Area,
  AreaChart,
  CartesianGrid,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";
import type { StatsSnapshot } from "../types";
import { formatBps } from "../services/api";
import { useI18n } from "../i18n";

/** 实时上下行速率（KB/s），后端 bps 为 bit/s，换算为 KB/s 除以 8192。 */
export function TrafficChart({
  samples,
  height = 240,
}: {
  samples: StatsSnapshot[];
  height?: number;
}) {
  const { lang, tr } = useI18n();
  const data = samples.map((s, i) => ({
    i,
    time: new Date(s.ts * 1000).toLocaleTimeString(lang === "en" ? "en-US" : "zh-CN", { hour12: false }),
    down: Number((s.downloadBps / 8192).toFixed(2)),
    up: Number((s.uploadBps / 8192).toFixed(2)),
  }));

  if (data.length === 0) {
    return (
      <div
        className="flex flex-col items-center justify-center gap-2 rounded-xl border border-dashed border-white/[0.12] bg-inset/60 text-xs text-muted"
        style={{ height }}
      >
        <svg viewBox="0 0 24 24" className="h-6 w-6 text-muted/60" fill="none" stroke="currentColor" strokeWidth="1.6">
          <path d="M3 12h4l3 7 4-14 3 7h4" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
        <span>{tr("Real-time traffic curve appears once Tor is connected", "连接 Tor 后将在此显示实时流量曲线")}</span>
      </div>
    );
  }

  return (
    <div className="w-full" style={{ height }}>
      <ResponsiveContainer width="100%" height="100%">
        <AreaChart data={data} margin={{ top: 8, right: 8, left: -10, bottom: 0 }}>
          <defs>
            <linearGradient id="nordicDownFill" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor="#5CD066" stopOpacity={0.35} />
              <stop offset="100%" stopColor="#5CD066" stopOpacity={0.0} />
            </linearGradient>
            <linearGradient id="nordicUpFill" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor="#F0B93A" stopOpacity={0.28} />
              <stop offset="100%" stopColor="#F0B93A" stopOpacity={0.0} />
            </linearGradient>
          </defs>
          <CartesianGrid stroke="rgba(255,255,255,0.07)" strokeDasharray="3 4" vertical={false} />
          <XAxis
            dataKey="time"
            stroke="#8BA6C2"
            axisLine={false}
            tickLine={false}
            tick={{ fontSize: 11, fill: "#8BA6C2" }}
            minTickGap={44}
          />
          <YAxis
            stroke="#8BA6C2"
            axisLine={false}
            tickLine={false}
            tick={{ fontSize: 11, fill: "#8BA6C2" }}
            unit="K"
            width={52}
          />
          <Tooltip
            contentStyle={{
              background: "#132336",
              border: "1px solid rgba(255,255,255,0.14)",
              borderRadius: 10,
              boxShadow: "0 10px 24px rgba(0,0,0,0.4)",
              color: "#FFFFFF",
              fontSize: 12,
            }}
            labelStyle={{ color: "#8BA6C2", marginBottom: 4 }}
            formatter={(value: number, name) => [
              `${value} KB/s`,
              name === "down" ? tr("Down", "下行") : tr("Up", "上行"),
            ]}
          />
          <Area
            type="monotone"
            dataKey="down"
            stroke="#5CD066"
            strokeWidth={2.2}
            fill="url(#nordicDownFill)"
            isAnimationActive={false}
          />
          <Area
            type="monotone"
            dataKey="up"
            stroke="#F0B93A"
            strokeWidth={1.9}
            fill="url(#nordicUpFill)"
            isAnimationActive={false}
          />
        </AreaChart>
      </ResponsiveContainer>
    </div>
  );
}

export function SpeedReadout({ stats }: { stats: StatsSnapshot | null }) {
  const { tr } = useI18n();
  return (
    <div className="flex flex-wrap items-center gap-2.5 text-xs">
      <span className="inline-flex items-center gap-1.5 rounded-full border border-white/[0.1] bg-inset/80 px-3 py-1 text-muted">
        <span className="h-2 w-2 rounded-full bg-okHi" />
        {tr("Down", "下行")} <b className="font-mono font-semibold text-white">{formatBps(stats?.downloadBps ?? 0)}</b>
      </span>
      <span className="inline-flex items-center gap-1.5 rounded-full border border-white/[0.1] bg-inset/80 px-3 py-1 text-muted">
        <span className="h-2 w-2 rounded-full bg-gold" />
        {tr("Up", "上行")} <b className="font-mono font-semibold text-white">{formatBps(stats?.uploadBps ?? 0)}</b>
      </span>
    </div>
  );
}

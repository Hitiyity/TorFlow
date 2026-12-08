import { useEffect, useRef } from "react";
import type { LogEntry } from "../types";
import { useI18n } from "../i18n";

const levelStyle: Record<string, string> = {
  trace: "bg-white/[0.06] text-muted",
  debug: "bg-accent/20 text-accentHi",
  arti: "bg-ok/20 text-okHi",
  info: "bg-white/[0.08] text-ink2",
  warn: "bg-warn/20 text-warn",
  error: "bg-danger/20 text-dangerHi",
};

export function LogConsole({
  logs,
  height = 260,
  autoScroll = true,
}: {
  logs: LogEntry[];
  height?: number;
  autoScroll?: boolean;
}) {
  const boxRef = useRef<HTMLDivElement>(null);
  const { tr } = useI18n();

  useEffect(() => {
    if (!autoScroll) return;
    const el = boxRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [logs, autoScroll]);

  return (
    <div
      ref={boxRef}
      className="mono overflow-y-auto rounded-xl border border-white/[0.08] bg-inset/90 p-3.5 text-xs leading-relaxed"
      style={{ height }}
    >
      {logs.length === 0 ? (
        <div className="flex h-full items-center justify-center text-muted">{tr("No log entries yet", "暂无日志记录")}</div>
      ) : (
        <div className="space-y-1">
          {logs.map((l, i) => {
            const lvl = l.level.toLowerCase();
            return (
              <div
                key={`${l.ts}-${i}`}
                className="flex items-start gap-2 rounded px-1.5 py-0.5 hover:bg-white/[0.035]"
              >
                <span className="shrink-0 select-none text-[11px] text-muted/75">
                  {l.ts.slice(11, 19)}
                </span>
                <span
                  className={`mt-0.5 shrink-0 rounded px-1.5 py-0 text-[10px] font-semibold uppercase leading-4 ${
                    levelStyle[lvl] ?? "bg-white/[0.08] text-ink2"
                  }`}
                >
                  {l.level}
                </span>
                <span className="min-w-0 break-all whitespace-pre-wrap text-ink2">{l.message}</span>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

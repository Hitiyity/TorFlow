import type { ReactNode } from "react";
import type { TorState } from "../types";
import { useI18n } from "../i18n";

const stateTone: Record<TorState, string> = {
  stopped: "border-white/[0.12] bg-inset/80 text-ink2",
  starting: "border-warn/45 bg-warn/15 text-warn",
  bootstrapping: "border-warn/45 bg-warn/15 text-warn",
  connected: "border-ok/45 bg-ok/20 text-okHi",
  failed: "border-danger/50 bg-danger/20 text-dangerHi",
};

const dotTone: Record<TorState, string> = {
  stopped: "bg-danger",
  starting: "bg-warn animate-pulse",
  bootstrapping: "bg-warn animate-pulse",
  connected: "bg-okHi",
  failed: "bg-dangerHi",
};

export function StatusBadge({ state, label }: { state: TorState; label: string }) {
  return (
    <span className={`badge ${stateTone[state]}`}>
      <span className={`h-2 w-2 rounded-full ${dotTone[state]}`} />
      <span>{label}</span>
    </span>
  );
}

export function Section({
  title,
  desc,
  actions,
  children,
  className = "",
}: {
  title: string;
  desc?: string;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={`card ${className}`}>
      <div className="mb-5 flex flex-wrap items-start justify-between gap-4">
        <div className="min-w-0">
          <h2 className="text-[16px] font-semibold tracking-tight text-white">{title}</h2>
          {desc ? <p className="mt-1 text-xs leading-relaxed text-muted">{desc}</p> : null}
        </div>
        {actions ? <div className="flex shrink-0 flex-wrap items-center gap-2">{actions}</div> : null}
      </div>
      {children}
    </section>
  );
}

export function StatCard({
  label,
  value,
  hint,
  tone = "text-white",
  icon,
  mono = false,
}: {
  label: string;
  value: string;
  hint?: string;
  tone?: string;
  icon?: ReactNode;
  mono?: boolean;
}) {
  return (
    <div className="card-tight hover:border-white/[0.14]">
      <div className="flex items-center justify-between gap-2">
        <span className="label">{label}</span>
        {icon ? <span className="text-muted">{icon}</span> : null}
      </div>
      <div
        className={`mt-2 truncate font-semibold tracking-tight tabular-nums ${
          mono ? "font-mono text-base" : "text-2xl"
        } ${tone}`}
        title={value}
      >
        {value}
      </div>
      {hint ? <div className="mt-1.5 truncate text-xs text-muted">{hint}</div> : null}
    </div>
  );
}

export function Field({
  label,
  hint,
  children,
}: {
  label: string;
  hint?: string;
  children: ReactNode;
}) {
  return (
    <label className="block">
      <span className="text-xs font-semibold text-ink2">{label}</span>
      <div className="mt-1.5">{children}</div>
      {hint ? <p className="mt-1.5 text-xs leading-relaxed text-muted">{hint}</p> : null}
    </label>
  );
}

export function Toggle({
  checked,
  onChange,
  label,
  desc,
  disabled,
}: {
  checked: boolean;
  onChange: (value: boolean) => void;
  label: string;
  desc?: string;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`flex w-full items-center justify-between gap-4 rounded-xl border px-4 py-3.5 text-left transition-colors disabled:opacity-40 ${
        checked
          ? "border-ok/40 bg-ok/[0.1] hover:border-ok/55"
          : "border-white/[0.08] bg-inset/75 hover:border-white/[0.16]"
      }`}
    >
      <span className="min-w-0">
        <span className="block text-sm font-semibold text-white">{label}</span>
        {desc ? <span className="mt-0.5 block text-xs leading-relaxed text-muted">{desc}</span> : null}
      </span>
      <span
        className={`relative h-6 w-11 shrink-0 rounded-full transition-colors ${
          checked ? "bg-ok" : "bg-panel3"
        }`}
      >
        <span
          className="absolute top-0.5 h-5 w-5 rounded-full bg-white shadow-sm transition-transform duration-150"
          style={{ transform: checked ? "translateX(22px)" : "translateX(2px)" }}
        />
      </span>
    </button>
  );
}

export function Banner({
  tone,
  children,
  onClose,
}: {
  tone: "error" | "warn" | "ok" | "info";
  children: ReactNode;
  onClose?: () => void;
}) {
  const { tr } = useI18n();
  const tones: Record<string, string> = {
    error: "border-danger/45 bg-danger/[0.14] text-red-100",
    warn: "border-warn/40 bg-warn/[0.12] text-amber-100",
    ok: "border-ok/40 bg-ok/[0.14] text-emerald-100",
    info: "border-accent/40 bg-accent/[0.14] text-sky-100",
  };
  const dots: Record<string, string> = {
    error: "bg-dangerHi",
    warn: "bg-warn",
    ok: "bg-okHi",
    info: "bg-accentHi",
  };
  return (
    <div
      className={`flex items-start justify-between gap-3 rounded-xl border px-4 py-3 text-xs leading-relaxed ${tones[tone]}`}
    >
      <div className="flex items-start gap-2.5">
        <span className={`mt-1.5 h-2 w-2 shrink-0 rounded-full ${dots[tone]}`} />
        <span>{children}</span>
      </div>
      {onClose ? (
        <button
          type="button"
          onClick={onClose}
          className="shrink-0 rounded-md px-2 py-0.5 text-xs font-medium opacity-80 transition hover:bg-white/10 hover:opacity-100"
        >
          {tr("Dismiss", "关闭")}
        </button>
      ) : null}
    </div>
  );
}

export function Progress({ percent }: { percent: number | null }) {
  if (percent === null) return null;
  const value = Math.max(0, Math.min(100, percent));
  return (
    <div className="h-2 w-full overflow-hidden rounded-full bg-inset">
      <div
        className="h-full rounded-full bg-gradient-to-r from-warn to-okHi transition-all duration-300"
        style={{ width: `${value}%` }}
      />
    </div>
  );
}

export function KeyValue({ k, v }: { k: string; v: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-4 border-b border-white/[0.07] py-2.5 last:border-0">
      <span className="text-xs text-muted">{k}</span>
      <span className="text-right text-xs font-medium text-white">{v}</span>
    </div>
  );
}

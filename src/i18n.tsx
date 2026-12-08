import React, { createContext, useContext, useEffect, useMemo, useState } from "react";
import type { TorState } from "./types";

export type Lang = "en" | "zh";

const STORAGE_KEY = "torflow_lang";

interface I18nContextValue {
  lang: Lang;
  setLang: (lang: Lang) => void;
  toggleLang: () => void;
  /** Concise inline bilingual helper: returns English when `lang === "en"`, Chinese otherwise. */
  tr: (en: string, zh: string) => string;
  stateLabel: (state: TorState) => string;
  fmtDuration: (secs: number) => string;
}

const I18nContext = createContext<I18nContextValue | null>(null);

function detectInitialLang(): Lang {
  try {
    const saved = localStorage.getItem(STORAGE_KEY);
    if (saved === "en" || saved === "zh") return saved;
  } catch {
    // ignore storage errors
  }
  return "en";
}

export function I18nProvider({ children }: { children: React.ReactNode }) {
  const [lang, setLangState] = useState<Lang>(detectInitialLang);

  const setLang = (next: Lang) => {
    setLangState(next);
    try {
      localStorage.setItem(STORAGE_KEY, next);
    } catch {
      // ignore
    }
  };

  useEffect(() => {
    document.documentElement.lang = lang === "en" ? "en" : "zh-CN";
  }, [lang]);

  const value = useMemo<I18nContextValue>(
    () => ({
      lang,
      setLang,
      toggleLang: () => setLang(lang === "en" ? "zh" : "en"),
      tr: (en: string, zh: string) => (lang === "en" ? en : zh),
      stateLabel: (state: TorState) => {
        if (lang === "zh") {
          switch (state) {
            case "stopped":
              return "已停止";
            case "starting":
              return "正在启动";
            case "bootstrapping":
              return "正在建立电路";
            case "connected":
              return "已连接 Tor";
            case "failed":
              return "连接失败";
          }
        }
        switch (state) {
          case "stopped":
            return "Disconnected";
          case "starting":
            return "Starting";
          case "bootstrapping":
            return "Bootstrapping";
          case "connected":
            return "Protected";
          case "failed":
            return "Failed";
        }
      },
      fmtDuration: (secs: number) => {
        const s = Math.max(0, Math.floor(secs));
        const h = Math.floor(s / 3600);
        const m = Math.floor((s % 3600) / 60);
        const r = s % 60;
        if (lang === "zh") {
          if (h > 0) return `${h} 小时 ${m} 分`;
          if (m > 0) return `${m} 分 ${r} 秒`;
          return `${r} 秒`;
        }
        if (h > 0) return `${h}h ${m}m`;
        if (m > 0) return `${m}m ${r}s`;
        return `${r}s`;
      },
    }),
    [lang],
  );

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n(): I18nContextValue {
  const ctx = useContext(I18nContext);
  if (!ctx) {
    throw new Error("useI18n must be used within I18nProvider");
  }
  return ctx;
}

/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: {
        /* 北欧安全客户端（Mullvad / Proton 风格）深石板蓝与高辨识功能色 */
        base: "#192E45",
        sidebar: "#132436",
        panel: "#203854",
        panel2: "#284566",
        panel3: "#31537A",
        inset: "#132336",
        line: "#2E4C6E",
        ink: "#FFFFFF",
        ink2: "#D2E0EE",
        muted: "#8BA6C2",
        accent: "#3B82C4",
        accentHi: "#64A8E8",
        accent2: "#2B669E",
        gold: "#F0B93A",
        ok: "#44AD4D",
        okHi: "#5CD066",
        warn: "#F0B93A",
        danger: "#E34039",
        dangerHi: "#F2635D",
      },
      fontFamily: {
        sans: [
          "Segoe UI Variable",
          "Segoe UI",
          "Microsoft YaHei UI",
          "Microsoft YaHei",
          "system-ui",
          "sans-serif",
        ],
        mono: ["Cascadia Mono", "Cascadia Code", "Consolas", "monospace"],
      },
      boxShadow: {
        card: "0 1px 0 0 rgba(255,255,255,0.06) inset, 0 8px 24px -10px rgba(8,18,30,0.5)",
        "btn-ok": "0 4px 14px -2px rgba(68,173,77,0.4)",
        "btn-danger": "0 4px 14px -2px rgba(227,64,57,0.38)",
        "btn-brand": "0 4px 14px -2px rgba(59,130,196,0.35)",
      },
    },
  },
  plugins: [],
};

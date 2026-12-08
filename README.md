<div align="center">

<img src="src-tauri/icons/torflow-10e.svg" width="96" height="96" alt="TorFlow Logo" />

# TorFlow

**A lightweight, native Windows desktop Tor client powered by an embedded, enhanced [Arti](https://gitlab.torproject.org/tpo/core/arti) kernel.**

[![Release](https://img.shields.io/github/v/release/Hitiyity/TorFlow?color=22c55e&style=flat-square)](https://github.com/Hitiyity/TorFlow/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%20x64-0078d4?style=flat-square)](https://github.com/Hitiyity/TorFlow/releases/latest)
[![Engine](https://img.shields.io/badge/engine-Arti%200.48%20(Rust)-f97316?style=flat-square)](https://gitlab.torproject.org/tpo/core/arti)
[![Framework](https://img.shields.io/badge/UI-Tauri%202%20%2B%20React-38bdf8?style=flat-square)](https://v2.tauri.app/)
[![License](https://img.shields.io/badge/license-MIT-a855f7?style=flat-square)](LICENSE)

</div>

---

Instead of wrapping an external `tor.exe` or `arti.exe` child process over a double loopback hop, **TorFlow** embeds `arti-client`, `tor-circmgr`, and `tor-geoip` directly in-process and adds kernel-level circuit resilience, exit country policy control, and dual-protocol local proxying—all while strictly preserving Tor's **3-hop anonymity model** and **fail-closed** safety guarantees.

---

## Screenshots

<p align="center">
  <img src="docs/screenshots/overview.jpg" alt="TorFlow Overview — Live 3-Hop Circuit Topology, Hot-Standby 0ms Ready, and 4-Hop Diagnostics" width="100%" />
</p>
<p align="center">
  <em>Overview dashboard: Live 3-Hop GeoIP circuit topology (Guard → Middle → Exit), 0ms hot-standby indicator, and 4-segment link diagnostics.</em>
</p>

<p align="center">
  <img src="docs/screenshots/exit-country-policy.jpg" alt="TorFlow Settings — Preemptive Circuits, Stream Isolation, and Embedded Tor GeoIP Exit Country Policy" width="100%" />
</p>
<p align="center">
  <em>Settings: Preemptive circuit pool, per-domain stream isolation, and kernel-level Exit Country Policy powered by the embedded official Tor GeoIP database.</em>
</p>

---

## Quick Download (Windows x64)

Get the latest binaries from [**Releases**](https://github.com/Hitiyity/TorFlow/releases/latest) (all packages include `SHA256SUMS.txt`):

| Package | Size | Best For |
| --- | --- | --- |
| **`TorFlow_2.4.1_x64-setup.exe`** | ~17 MB | **Slim Installer (Recommended)** — auto-detects Mullvad Browser or isolated Chrome/Edge with remote-DNS guard |
| **`TorFlow_2.4.1_x64-portable.zip`** | ~25 MB | **Portable Mode** — extract & run; stores all config, logs, SQLite history & consensus cache in `TorFlowData/` |
| **`TorFlow_2.4.1_x64-full-setup.exe`** | ~123 MB | **Full Installer** — bundles the anti-fingerprinting **Mullvad Browser** for out-of-the-box setup |

---

## Key Features

- **In-Process Embedded Arti Engine**: Zero child-process overhead and zero double-loopback forwarding; streams relay directly over `arti_client::DataStream` with immediate cell flushing.
- **Kernel-Level Self-Healing (`tor-circmgr` / `arti-client` enhancements)**:
  - **Exit Quarantine Cooldown**: Automatically quarantines stalled/timed-out exit relays for 20 minutes (capped to protect pool diversity) so subsequent paths avoid recently failed exits.
  - **Bad-Tunnel Eviction & Parallel Circuit Racing**: On `ExitTimeout`, immediately terminates the stalled tunnel and races two fresh isolated circuits in parallel for transparent single-attempt recovery.
  - **Cold-Start Racing & True 0ms Hot-Standby**: Races two circuits on startup and keeps the runner-up warming in the background—subsequent **New Exit** rotations switch in **0ms** and automatically replenish the standby slot.
- **Embedded Official Tor GeoIP Country Policy**:
  - Uses the official embedded IPv4/IPv6 `tor-geoip` + `tor-geoip-db` database.
  - Supports multi-select **Preferred Exit Countries** and **Excluded Exit Countries** with safe multi-tier fallback (never causes `NoRelay` outages).
  - Displays the live **3-Hop Circuit Topology** (`Guard → Middle → Exit`) with real relay IPs, fingerprints, and country codes directly from the kernel.
- **Dual-Protocol Loopback Proxy**:
  - **SOCKS5** on `127.0.0.1:9150` and **HTTP CONNECT** on `127.0.0.1:9158` sharing the same embedded Arti engine.
  - Strict **Fail-Closed** design (never falls back to direct connections) and **Remote DNS** inside Tor.
  - One-click PowerShell proxy environment copy (`ALL_PROXY`, `HTTP_PROXY`, `HTTPS_PROXY`) for `git`, `curl`, `pip`, `npm`, and CLI workflows.
- **Desktop Polish**:
  - Bilingual UI (**English / 中文**) with instant switching.
  - Single-instance wake guard (prevents duplicate launch port conflicts).
  - Dynamic system tray status badge (Emerald = Protected, Gold = Bootstrapping, Coral = Failed, Gray = Stopped).
  - Privacy browser launcher (prefers Mullvad Browser; falls back to isolated Chrome/Edge incognito with `--host-resolver-rules` remote-DNS protection).

---

## Architecture Overview

```mermaid
flowchart LR
  Apps["Desktop Apps / CLI / Browser"] -->|"SOCKS5 127.0.0.1:9150<br/>HTTP CONNECT 127.0.0.1:9158"| Proxy["TorFlow Local Proxy<br/>(Fail-Closed · Remote DNS)"]
  Proxy -->|"In-Process DataStream"| Arti["Embedded Arti Kernel<br/>(arti-client + tor-circmgr + tor-geoip)"]
  Arti -->|"3-Hop Onion Routing"| Tor["Tor Network<br/>(Guard → Middle → Exit)"]
```

---

## Comparison with Stock `arti` CLI

| Capability | Stock `arti` CLI | TorFlow |
| --- | --- | --- |
| Windows Desktop UI & Tray | CLI only | Native Tauri 2 UI + Dynamic Tray Badge |
| Local Proxy Protocols | SOCKS5 | SOCKS5 (`9150`) + HTTP CONNECT (`9158`) |
| Stalled Exit Recovery | Returns error after 10s; may reuse bad circuit | Quarantines bad exit + terminates tunnel + parallel race retry |
| Switch Exit Circuit | Manual / restart | 0ms Hot-Standby switch + background replenishment |
| Exit Country Filtering | Experimental config | Built-in official GeoIP UI (prefer / exclude + safe fallback) |
| Live 3-Hop Topology | Not displayed | Live Guard / Middle / Exit IP, fingerprint & country |
| Portable Mode | Manual CLI flags | Drop-in `portable.flag` / `--portable` |

---

## Building from Source (Windows x64)

### Prerequisites
- Rust toolchain (`x86_64-pc-windows-msvc` or `x86_64-pc-windows-gnu`)
- Node.js 20+ & npm
- WebView2 Runtime (pre-installed on Windows 11)

### Run Tests & Build

```powershell
# 1. Run Rust unit tests (19 tests)
cd src-tauri
cargo test --lib

# 2. Build frontend + Tauri desktop app & NSIS installer
cd ..
npm install
npm run tauri build
```

> **Note on Pluggable Transports**: Place `lyrebird.exe` in `src-tauri/resources/lyrebird.exe` if you wish to bundle obfs4/webtunnel transport support.

---

## Security & Anonymity Boundaries

TorFlow is transparent about what it does and does **not** guarantee:

1. **Anonymity over Speed**: TorFlow never reduces Tor's 3-hop path length or weakens encryption. Throughput remains bounded by Tor volunteer relays.
2. **No Built-in VPN or Nodes**: TorFlow contains zero third-party proxy nodes, subscriptions, or circumvention services. Standard Tor bridges (`obfs4`, `webtunnel`, `snowflake`) and optional user-configured outbound proxies are supported.
3. **Exit Country Policy Trade-off**: Restricting exits to a single country narrows your anonymity set. Use global auto-selection when maximum anonymity is required.
4. **System Proxy Convenience Toggle**: WinINET system proxy is a convenience feature; apps that ignore Windows proxy settings may bypass it. For strong browser anonymity, use Mullvad Browser or Tor Browser.
5. **Legal Compliance**: This software is an open-source privacy and network research client. Users are solely responsible for complying with all applicable local laws and regulations.

---

## License

Licensed under **MIT** (bundles and patches Arti crates licensed under **MIT OR Apache-2.0**).

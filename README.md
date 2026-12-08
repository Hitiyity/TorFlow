# TorFlow

**TorFlow** is a lightweight, native Windows desktop privacy client powered by an embedded, enhanced **Arti** (the official Rust implementation of Tor), built with **Tauri 2**, **Rust**, and **React**.

Instead of wrapping an external `tor.exe` or `arti.exe` child process over a double loopback hop, TorFlow embeds `arti-client` and `tor-circmgr` directly in-process and adds kernel-level circuit resilience, exit country policy control, and dual-protocol local proxying—all while strictly preserving Tor's 3-hop anonymity model and fail-closed safety guarantees.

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
- **Slim, Portable & Full Distribution**:
  - **~17 MB NSIS Installer** (slim), **~25 MB Portable ZIP** (`portable.flag` or `--portable` keeps all config, logs, SQLite history, and Arti consensus cache inside `TorFlowData/` beside the executable), and an optional **~123 MB Full Installer** bundling the anti-fingerprinting **Mullvad Browser**.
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

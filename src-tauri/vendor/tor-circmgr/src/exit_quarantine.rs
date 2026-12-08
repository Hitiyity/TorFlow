//! TorFlow V2.0 kernel enhancement: temporary quarantine for slow/stalled exit relays.
//!
//! Tracks recently built multi-hop tunnel exit identities (`UniqId -> RelayIds`) and
//! temporarily excludes exit relays that repeatedly stall or time out on stream open,
//! without altering Tor's 3-hop anonymity guarantees or cryptographic protocol.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use tor_linkspec::{HasRelayIds, RelayId, RelayIdSet, RelayIds};
use tor_proto::circuit::UniqId;

/// Default cooldown window for a quarantined exit relay (20 minutes).
const DEFAULT_QUARANTINE_TTL: Duration = Duration::from_secs(20 * 60);
/// Upper bound on concurrently quarantined exit identities so we never starve relay selection.
const MAX_QUARANTINED_IDS: usize = 64;
/// Upper bound on tracked `tunnel_id -> exit_ids` entries to keep memory strictly bounded.
const MAX_TRACKED_TUNNELS: usize = 512;

/// Summary of a single real relay hop in an active 3-hop Tor circuit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct CircuitHopInfo {
    /// Logical role in the circuit ("Guard", "Middle", or "Exit").
    pub role: String,
    /// Relay IP address from the Tor consensus / link specifier.
    pub ip: String,
    /// Short relay identity fingerprint for display.
    pub fingerprint: String,
    /// ISO 3166-1 alpha-2 country code resolved from the official Tor GeoIP DB.
    pub country: Option<String>,
}

impl CircuitHopInfo {
    /// Construct a hop summary.
    pub fn new(
        role: impl Into<String>,
        ip: impl Into<String>,
        fingerprint: impl Into<String>,
        country: Option<String>,
    ) -> Self {
        Self {
            role: role.into(),
            ip: ip.into(),
            fingerprint: fingerprint.into(),
            country,
        }
    }
}

/// Summary of an exit relay currently in quarantine cooldown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct QuarantinedExitInfo {
    /// Short relay identity fingerprint.
    pub fingerprint: String,
    /// Remaining cooldown seconds.
    pub remaining_secs: u64,
}

/// Real-time telemetry snapshot from the TorFlow-enhanced Arti circuit kernel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct KernelHealthSnapshot {
    /// Number of exit relay identities currently quarantined in cooldown.
    pub active_quarantined_exits: usize,
    /// Cumulative number of exit quarantine events since process start.
    pub total_quarantined_exits: u64,
    /// Cumulative number of stalled/bad tunnels actively terminated by the kernel.
    pub retired_bad_tunnels: u64,
    /// Cumulative number of transparent kernel stream retries after an exit timeout.
    pub transparent_retry_attempts: u64,
    /// Cumulative number of transparent kernel stream retries that succeeded.
    pub transparent_retry_successes: u64,
    /// Cumulative number of parallel circuit racing launches (V2.1 kernel).
    pub parallel_races: u64,
    /// Latency in milliseconds of the most recent parallel race winner.
    pub last_race_winner_ms: u64,
    /// Whether a pre-built hot-standby circuit is currently ready for 0ms failover (V2.3).
    pub standby_ready: bool,
    /// Cumulative number of 0ms instant switches served by the hot-standby circuit (V2.3).
    pub standby_hits: u64,
}

/// Internal mutable state protected by a mutex.
#[derive(Default)]
struct QuarantineState {
    /// Recent tunnel ID (formatted) -> (exit RelayIds, registered timestamp).
    tunnels: HashMap<String, (RelayIds, Instant)>,
    /// Quarantined exit RelayId -> expiration instant.
    quarantined: HashMap<RelayId, Instant>,
    /// Tunnel ID of the most recently built 3-hop circuit.
    latest_tunnel_id: Option<String>,
    /// Real 3-hop topology of the most recently built 3-hop circuit.
    latest_hops: Vec<CircuitHopInfo>,
    /// Preferred exit ISO country codes (uppercase, empty = any country).
    preferred_exit_countries: Vec<String>,
    /// Excluded exit ISO country codes (uppercase).
    excluded_exit_countries: Vec<String>,
}

/// Global kernel quarantine manager.
struct ExitQuarantine {
    /// Protected lookup tables.
    state: Mutex<QuarantineState>,
    /// Cumulative exit quarantine count.
    total_quarantined: AtomicU64,
    /// Cumulative terminated bad tunnel count.
    retired_bad_tunnels: AtomicU64,
    /// Cumulative transparent retry attempts.
    retry_attempts: AtomicU64,
    /// Cumulative transparent retry successes.
    retry_successes: AtomicU64,
    /// Cumulative parallel circuit races.
    parallel_races: AtomicU64,
    /// Most recent parallel race winner duration in milliseconds.
    last_race_winner_ms: AtomicU64,
    /// Hot-standby circuit ready flag (0 or 1).
    standby_ready: std::sync::atomic::AtomicBool,
    /// Cumulative hot-standby instant switch count.
    standby_hits: AtomicU64,
}

impl ExitQuarantine {
    /// Construct a fresh quarantine tracker.
    fn new() -> Self {
        Self {
            state: Mutex::new(QuarantineState::default()),
            total_quarantined: AtomicU64::new(0),
            retired_bad_tunnels: AtomicU64::new(0),
            retry_attempts: AtomicU64::new(0),
            retry_successes: AtomicU64::new(0),
            parallel_races: AtomicU64::new(0),
            last_race_winner_ms: AtomicU64::new(0),
            standby_ready: std::sync::atomic::AtomicBool::new(false),
            standby_hits: AtomicU64::new(0),
        }
    }

    /// Prune expired quarantine entries and cap tunnel tracking size.
    fn prune_locked(state: &mut QuarantineState, now: Instant) {
        state.quarantined.retain(|_, exp| *exp > now);
        if state.tunnels.len() > MAX_TRACKED_TUNNELS {
            let cutoff = now
                .checked_sub(Duration::from_secs(30 * 60))
                .unwrap_or(now);
            state.tunnels.retain(|_, (_, ts)| *ts >= cutoff);
            while state.tunnels.len() > MAX_TRACKED_TUNNELS {
                if let Some(oldest_key) = state
                    .tunnels
                    .iter()
                    .min_by_key(|(_, (_, ts))| *ts)
                    .map(|(k, _)| k.clone())
                {
                    state.tunnels.remove(&oldest_key);
                } else {
                    break;
                }
            }
        }
    }
}

/// Return the global `ExitQuarantine` singleton.
fn global() -> &'static ExitQuarantine {
    static INSTANCE: OnceLock<ExitQuarantine> = OnceLock::new();
    INSTANCE.get_or_init(ExitQuarantine::new)
}

/// Register the exit relay identities and real hop topology for a newly built multi-hop tunnel.
pub fn register_tunnel_path(tunnel_id: UniqId, exit_ids: RelayIds, hops: Vec<CircuitHopInfo>) {
    let now = Instant::now();
    let key = tunnel_id.to_string();
    if let Ok(mut state) = global().state.lock() {
        ExitQuarantine::prune_locked(&mut state, now);
        state.tunnels.insert(key.clone(), (exit_ids, now));
        if hops.len() >= 3 {
            state.latest_tunnel_id = Some(key);
            state.latest_hops = hops;
        }
    }
}

/// Register the exit relay identities for a newly built multi-hop tunnel.
pub fn register_tunnel_exit(tunnel_id: UniqId, exit_ids: RelayIds) {
    register_tunnel_path(tunnel_id, exit_ids, Vec::new());
}

/// Quarantine the exit relay of a stalled/timed-out tunnel and record its retirement.
///
/// Returns `true` if the tunnel's exit identity was known and added to the cooldown set.
pub fn quarantine_tunnel_exit(tunnel_id: UniqId) -> bool {
    let q = global();
    q.retired_bad_tunnels.fetch_add(1, Ordering::Relaxed);
    let now = Instant::now();
    let Ok(mut state) = q.state.lock() else {
        return false;
    };
    ExitQuarantine::prune_locked(&mut state, now);
    let key = tunnel_id.to_string();
    if state.latest_tunnel_id.as_deref() == Some(key.as_str()) {
        state.latest_tunnel_id = None;
        state.latest_hops.clear();
    }
    let Some((exit_ids, _)) = state.tunnels.remove(&key) else {
        return false;
    };

    // Enforce an upper cap so extreme local outages never exhaust the consensus exit pool.
    while state.quarantined.len() >= MAX_QUARANTINED_IDS {
        if let Some(oldest) = state
            .quarantined
            .iter()
            .min_by_key(|(_, exp)| *exp)
            .map(|(id, _)| id.clone())
        {
            state.quarantined.remove(&oldest);
        } else {
            break;
        }
    }

    let expiry = now + DEFAULT_QUARANTINE_TTL;
    let mut added_any = false;
    for id in exit_ids.identities() {
        state.quarantined.insert(id.to_owned(), expiry);
        added_any = true;
    }
    if added_any {
        q.total_quarantined.fetch_add(1, Ordering::Relaxed);
    }
    added_any
}

/// Record the outcome of a kernel-level transparent retry on a fresh circuit.
pub fn record_transparent_retry(succeeded: bool) {
    let q = global();
    q.retry_attempts.fetch_add(1, Ordering::Relaxed);
    if succeeded {
        q.retry_successes.fetch_add(1, Ordering::Relaxed);
    }
}

/// Record a completed parallel circuit race and the winning tunnel build time in milliseconds.
pub fn record_parallel_race(winner_ms: u64) {
    let q = global();
    q.parallel_races.fetch_add(1, Ordering::Relaxed);
    q.last_race_winner_ms.store(winner_ms, Ordering::Relaxed);
}

/// Update whether a warm hot-standby circuit is ready in the kernel slot.
pub fn set_standby_ready(ready: bool) {
    global().standby_ready.store(ready, Ordering::Relaxed);
}

/// Record a 0ms instant switch served from the hot-standby circuit.
pub fn record_standby_hit() {
    global().standby_hits.fetch_add(1, Ordering::Relaxed);
}

/// Look up the ISO 3166-1 alpha-2 country code for an IP using the embedded Tor GeoIP DB.
pub fn lookup_ip_country(ip: std::net::IpAddr) -> Option<String> {
    tor_geoip::GeoipDb::new_embedded()
        .lookup_country_code(ip)
        .map(|cc| cc.to_string())
}

/// Normalize a list of ISO 2-letter country codes (uppercase ASCII letters only).
fn normalize_countries(codes: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for raw in codes {
        let cc = raw.trim().to_ascii_uppercase();
        if cc.len() == 2 && cc.bytes().all(|b| b.is_ascii_uppercase()) && !out.contains(&cc) {
            out.push(cc);
        }
    }
    out
}

/// Configure preferred and excluded exit country policies for kernel relay selection.
pub fn set_exit_country_policy(preferred: Vec<String>, excluded: Vec<String>) {
    let pref = normalize_countries(preferred);
    let excl = normalize_countries(excluded);
    if let Ok(mut state) = global().state.lock() {
        state.preferred_exit_countries = pref;
        state.excluded_exit_countries = excl;
    }
}

/// Return the currently active `(preferred_countries, excluded_countries)` policy.
pub fn get_exit_country_policy() -> (Vec<String>, Vec<String>) {
    if let Ok(state) = global().state.lock() {
        (
            state.preferred_exit_countries.clone(),
            state.excluded_exit_countries.clone(),
        )
    } else {
        (Vec::new(), Vec::new())
    }
}

/// Return the currently active set of quarantined exit relay identities.
pub fn active_quarantined_ids() -> RelayIdSet {
    let now = Instant::now();
    let mut set = RelayIdSet::new();
    if let Ok(mut state) = global().state.lock() {
        ExitQuarantine::prune_locked(&mut state, now);
        for id in state.quarantined.keys() {
            set.insert(id.clone());
        }
    }
    set
}

/// Return a snapshot of real-time kernel health and self-healing telemetry.
pub fn kernel_health_snapshot() -> KernelHealthSnapshot {
    let q = global();
    let now = Instant::now();
    let active_quarantined_exits = if let Ok(mut state) = q.state.lock() {
        ExitQuarantine::prune_locked(&mut state, now);
        state.quarantined.len()
    } else {
        0
    };
    KernelHealthSnapshot {
        active_quarantined_exits,
        total_quarantined_exits: q.total_quarantined.load(Ordering::Relaxed),
        retired_bad_tunnels: q.retired_bad_tunnels.load(Ordering::Relaxed),
        transparent_retry_attempts: q.retry_attempts.load(Ordering::Relaxed),
        transparent_retry_successes: q.retry_successes.load(Ordering::Relaxed),
        parallel_races: q.parallel_races.load(Ordering::Relaxed),
        last_race_winner_ms: q.last_race_winner_ms.load(Ordering::Relaxed),
        standby_ready: q.standby_ready.load(Ordering::Relaxed),
        standby_hits: q.standby_hits.load(Ordering::Relaxed),
    }
}

/// Return the real 3-hop topology of the most recently built multi-hop circuit.
pub fn active_circuit_hops() -> Vec<CircuitHopInfo> {
    if let Ok(state) = global().state.lock() {
        state.latest_hops.clone()
    } else {
        Vec::new()
    }
}

/// Return a list of exit relays currently held in cooldown quarantine.
pub fn quarantined_exit_list() -> Vec<QuarantinedExitInfo> {
    let now = Instant::now();
    let Ok(mut state) = global().state.lock() else {
        return Vec::new();
    };
    ExitQuarantine::prune_locked(&mut state, now);
    let mut items: Vec<QuarantinedExitInfo> = state
        .quarantined
        .iter()
        .map(|(id, exp)| {
            let fp: String = id.to_string().chars().take(16).collect();
            let remaining_secs = exp.saturating_duration_since(now).as_secs();
            QuarantinedExitInfo {
                fingerprint: fp,
                remaining_secs,
            }
        })
        .collect();
    items.sort_by(|a, b| b.remaining_secs.cmp(&a.remaining_secs));
    items
}

/// Clear all quarantined exit entries (e.g. when the user explicitly resets state or in tests).
pub fn clear_quarantine() {
    if let Ok(mut state) = global().state.lock() {
        state.quarantined.clear();
    }
}

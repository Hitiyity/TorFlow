//! SQLite 持久化：性能测试历史、网络采样、运行事件。
//! 数据库位置：%APPDATA%/TorFlow/torflow.db

use std::{
    path::Path,
    sync::Mutex,
};

use rusqlite::{params, Connection};

use crate::{
    logging::now_ts,
    types::{PerfReport, PerfRound, StatsSnapshot},
};

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|e| format!("Failed to open database: {e}"))?;
        let db = Self { conn: Mutex::new(conn) };
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "Database lock poisoned".to_string())?;
        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            CREATE TABLE IF NOT EXISTS perf_runs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                started_at TEXT NOT NULL,
                target TEXT NOT NULL,
                rounds INTEGER NOT NULL,
                success_count INTEGER NOT NULL,
                avg_ms REAL, p50_ms REAL, p95_ms REAL, min_ms REAL, max_ms REAL,
                download_bps REAL, upload_bps REAL, total_bytes INTEGER NOT NULL DEFAULT 0,
                exit_ip TEXT, notes TEXT NOT NULL DEFAULT '', details TEXT NOT NULL DEFAULT '[]'
            );
            CREATE TABLE IF NOT EXISTS app_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                ts TEXT NOT NULL,
                kind TEXT NOT NULL,
                message TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS net_samples (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                ts INTEGER NOT NULL,
                active INTEGER NOT NULL,
                total_connections INTEGER NOT NULL,
                up_total INTEGER NOT NULL,
                down_total INTEGER NOT NULL,
                errors INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_perf_started ON perf_runs(started_at DESC);
            CREATE INDEX IF NOT EXISTS idx_net_ts ON net_samples(ts DESC);
            "#,
        )
        .map_err(|e| format!("Failed to initialize database: {e}"))
    }

    pub fn insert_event(&self, kind: &str, message: &str) {
        if let Ok(conn) = self.conn.lock() {
            let ts = chrono::Local::now().to_rfc3339();
            let _ = conn.execute(
                "INSERT INTO app_events (ts, kind, message) VALUES (?1, ?2, ?3)",
                params![ts, kind, message],
            );
        }
    }

    pub fn insert_perf(&self, report: &PerfReport) -> Result<i64, String> {
        let conn = self.conn.lock().map_err(|_| "Database lock poisoned".to_string())?;
        let details = serde_json::to_string(&report.details).unwrap_or_else(|_| "[]".into());
        conn.execute(
            "INSERT INTO perf_runs
             (started_at, target, rounds, success_count, avg_ms, p50_ms, p95_ms, min_ms, max_ms,
              download_bps, upload_bps, total_bytes, exit_ip, notes, details)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
            params![
                report.started_at,
                report.target,
                report.rounds,
                report.success_count,
                report.avg_ms,
                report.p50_ms,
                report.p95_ms,
                report.min_ms,
                report.max_ms,
                report.download_bps,
                report.upload_bps,
                report.total_bytes as i64,
                report.exit_ip,
                report.notes,
                details,
            ],
        )
        .map_err(|e| format!("Failed to save benchmark record: {e}"))?;
        Ok(conn.last_insert_rowid())
    }

    pub fn clear_perf(&self) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(|_| "Database lock poisoned".to_string())?;
        conn.execute("DELETE FROM perf_runs", [])
            .map_err(|e| format!("Failed to clear benchmark history: {e}"))
    }

    pub fn list_perf(&self, limit: u32) -> Result<Vec<PerfReport>, String> {
        let conn = self.conn.lock().map_err(|_| "Database lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, started_at, target, rounds, success_count, avg_ms, p50_ms, p95_ms,
                        min_ms, max_ms, download_bps, upload_bps, total_bytes, exit_ip, notes, details
                 FROM perf_runs ORDER BY id DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![limit as i64], |row| {
                let details_text: String = row.get(15)?;
                let details: Vec<PerfRound> = serde_json::from_str(&details_text).unwrap_or_default();
                Ok(PerfReport {
                    id: row.get(0)?,
                    started_at: row.get(1)?,
                    target: row.get(2)?,
                    rounds: row.get(3)?,
                    success_count: row.get(4)?,
                    avg_ms: row.get(5)?,
                    p50_ms: row.get(6)?,
                    p95_ms: row.get(7)?,
                    min_ms: row.get(8)?,
                    max_ms: row.get(9)?,
                    download_bps: row.get(10)?,
                    upload_bps: row.get(11)?,
                    total_bytes: row.get::<_, i64>(12)? as u64,
                    exit_ip: row.get(13)?,
                    notes: row.get(14)?,
                    details,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn insert_net_sample(&self, stats: &StatsSnapshot) {
        if let Ok(conn) = self.conn.lock() {
            let _ = conn.execute(
                "INSERT INTO net_samples (ts, active, total_connections, up_total, down_total, errors)
                 VALUES (?1,?2,?3,?4,?5,?6)",
                params![
                    now_ts(),
                    stats.active_connections as i64,
                    stats.total_connections as i64,
                    stats.upload_total as i64,
                    stats.download_total as i64,
                    stats.errors as i64
                ],
            );
        }
    }
}

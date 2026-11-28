//! History in SQLite, schema 4, migrated in place so a 0.2.1 or 0.3.0 database upgrades without data loss.
//! App usage is accumulated in memory and written once per flush interval (B8); schema migrations are explicit,
//! damaged files are quarantined, and a database written by a newer version is left untouched (B9).
//!
//! Schema 4 (1.0) adds minute and hour roll-ups of the system readings (`readings_minute`, `readings_hour`), each
//! row holding time-weighted sums and the observed seconds behind them, so any range is read from at most a few
//! thousand rows. Raw readings are kept for 24 hours, minute roll-ups for up to 31 days, hour roll-ups and per-app
//! hours for the retention period.

use crate::accounting::MAX_INTERVAL_SECONDS;
use crate::model::{AppHistory, HistoryPoint, Snapshot};
use crate::time::Timestamp;
use rusqlite::{Connection, OpenFlags, params};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const SCHEMA_VERSION: i32 = 4;

/// 2100-01-01: the open end of a range.
const FAR_FUTURE_MS: i64 = 4_102_444_800_000;

/// Raw readings older than this are deleted (their roll-ups remain).
pub const RAW_KEEP_HOURS: f64 = 24.0;
/// Minute roll-ups are kept this long at most (or for the retention period, when shorter).
pub const MINUTE_KEEP_DAYS: i32 = 31;
/// Longest retention the settings allow.
pub const MAX_RETENTION_DAYS: i32 = 365;

const ROLLUP_COLUMNS: &str = "at INTEGER PRIMARY KEY,cpu_sum REAL NOT NULL DEFAULT 0,cpu_obs REAL NOT NULL DEFAULT 0,mem_sum REAL NOT NULL DEFAULT 0,mem_obs REAL NOT NULL DEFAULT 0,rx_sum REAL NOT NULL DEFAULT 0,rx_obs REAL NOT NULL DEFAULT 0,tx_sum REAL NOT NULL DEFAULT 0,tx_obs REAL NOT NULL DEFAULT 0,observed REAL NOT NULL DEFAULT 0";

/// Builds a roll-up of the raw readings with buckets of `width` milliseconds.
fn rollup_from_raw(table: &str, width: i64) -> String {
    format!(
        "INSERT OR REPLACE INTO {table} SELECT (at/{width})*{width},SUM(COALESCE(cpu*interval,0)),SUM(CASE WHEN cpu IS NOT NULL THEN interval ELSE 0 END),SUM(COALESCE(memory*interval,0)),SUM(CASE WHEN memory IS NOT NULL THEN interval ELSE 0 END),SUM(COALESCE(rx*interval,0)),SUM(CASE WHEN rx IS NOT NULL THEN interval ELSE 0 END),SUM(COALESCE(tx*interval,0)),SUM(CASE WHEN tx IS NOT NULL THEN interval ELSE 0 END),SUM(interval) FROM readings GROUP BY at/{width};"
    )
}

fn migration_four() -> String {
    format!(
        "CREATE TABLE IF NOT EXISTS readings_minute({ROLLUP_COLUMNS}); CREATE TABLE IF NOT EXISTS readings_hour({ROLLUP_COLUMNS}); {} {}",
        rollup_from_raw("readings_minute", 60_000),
        rollup_from_raw("readings_hour", 3_600_000)
    )
}

fn upsert_rollup(table: &str) -> String {
    format!(
        "INSERT INTO {table}(at,cpu_sum,cpu_obs,mem_sum,mem_obs,rx_sum,rx_obs,tx_sum,tx_obs,observed) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10) ON CONFLICT(at) DO UPDATE SET cpu_sum=cpu_sum+excluded.cpu_sum,cpu_obs=cpu_obs+excluded.cpu_obs,mem_sum=mem_sum+excluded.mem_sum,mem_obs=mem_obs+excluded.mem_obs,rx_sum=rx_sum+excluded.rx_sum,rx_obs=rx_obs+excluded.rx_obs,tx_sum=tx_sum+excluded.tx_sum,tx_obs=tx_obs+excluded.tx_obs,observed=observed+excluded.observed;"
    )
}

/// Ordered migrations keyed on `PRAGMA user_version`; entry `i` upgrades version `i` to `i + 1`.
/// Versions 0 and 1 both mean "base tables may or may not exist" (0.2.0 used `IF NOT EXISTS`).
const MIGRATIONS: [&str; 3] = [
    "CREATE TABLE IF NOT EXISTS readings(at INTEGER PRIMARY KEY,cpu REAL,memory REAL,rx REAL,tx REAL,interval REAL); CREATE TABLE IF NOT EXISTS app_hours(hour INTEGER,identity TEXT,name TEXT,cpu_sum REAL,cpu_observed REAL,memory_sum REAL,observed REAL,PRIMARY KEY(hour,identity));",
    "CREATE TABLE IF NOT EXISTS readings(at INTEGER PRIMARY KEY,cpu REAL,memory REAL,rx REAL,tx REAL,interval REAL); CREATE TABLE IF NOT EXISTS app_hours(hour INTEGER,identity TEXT,name TEXT,cpu_sum REAL,cpu_observed REAL,memory_sum REAL,observed REAL,PRIMARY KEY(hour,identity));",
    // 3: seconds of CPU coverage where some member processes had no reading (B3).
    "ALTER TABLE app_hours ADD COLUMN cpu_partial REAL NOT NULL DEFAULT 0;",
];

/// The SQL that upgrades `version` to `version + 1`.
fn migration(version: i32) -> String {
    match version {
        0..=2 => MIGRATIONS[version as usize].to_owned(),
        // 4: minute and hour roll-ups, filled from the raw readings already stored.
        3 => migration_four(),
        _ => String::new(),
    }
}

const INSERT_READING: &str = "INSERT OR REPLACE INTO readings VALUES(?1,?2,?3,?4,?5,?6);";
const UPSERT_APP: &str = "INSERT INTO app_hours(hour,identity,name,cpu_sum,cpu_observed,memory_sum,observed,cpu_partial) VALUES(?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT(hour,identity) DO UPDATE SET name=excluded.name,cpu_sum=cpu_sum+excluded.cpu_sum,cpu_observed=cpu_observed+excluded.cpu_observed,memory_sum=memory_sum+excluded.memory_sum,observed=observed+excluded.observed,cpu_partial=cpu_partial+excluded.cpu_partial;";

/// A history failure with its SQLite primary code. `corrupt` marks a file to quarantine; `newer` a file to leave alone.
#[derive(Debug, Clone)]
pub struct HistoryError {
    pub message: String,
    pub code: i32,
    pub newer: bool,
}

impl HistoryError {
    fn new(message: impl Into<String>, code: i32) -> Self {
        Self {
            message: message.into(),
            code,
            newer: false,
        }
    }

    /// SQLITE_CORRUPT (11) or SQLITE_NOTADB (26).
    pub fn corrupt(&self) -> bool {
        matches!(self.code & 0xFF, 11 | 26)
    }
}

impl std::fmt::Display for HistoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for HistoryError {}

impl From<rusqlite::Error> for HistoryError {
    fn from(e: rusqlite::Error) -> Self {
        let code = match &e {
            rusqlite::Error::SqliteFailure(f, _) => f.extended_code,
            _ => 1,
        };
        let message = match &e {
            rusqlite::Error::SqliteFailure(_, Some(m)) => m.clone(),
            other => other.to_string(),
        };
        Self::new(message, code)
    }
}

impl From<std::io::Error> for HistoryError {
    fn from(e: std::io::Error) -> Self {
        Self::new(e.to_string(), 10) // SQLITE_IOERR
    }
}

pub type Result<T> = std::result::Result<T, HistoryError>;

#[derive(Default, Clone)]
struct AppUsage {
    name: String,
    cpu_sum: f64,
    cpu_observed: f64,
    cpu_partial: f64,
    memory_sum: f64,
    memory_observed: f64,
}

pub struct History {
    db: Connection,
    writer: bool,
    schema: i32,
    writes: u64,
    last_flush: Instant,
    pending: HashMap<(i64, String), AppUsage>,
    /// How long app usage is held in memory before it is written. Zero writes on every append.
    pub flush_interval: Duration,
}

/// Bucket width grows with the range so a reply never exceeds about 1440 rows. Beyond the 31 days kept at minute
/// resolution, buckets are whole hours.
pub fn bucket_minutes(hours: f64) -> i32 {
    let minutes = ((hours * 60.0 / 1440.0).ceil() as i32).max(1);
    if hours > (MINUTE_KEEP_DAYS * 24) as f64 {
        ((minutes + 59) / 60) * 60
    } else {
        minutes
    }
}

fn finite(v: Option<f64>) -> Option<f64> {
    v.filter(|x| x.is_finite())
}

impl History {
    /// Opens the writer: creates the file if needed, checks integrity and migrates. Only the sampling host writes.
    pub fn open_writer_direct(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Self::open(path, false)
    }

    fn open(path: &Path, read_only: bool) -> Result<Self> {
        let flags = if read_only {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        } else {
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
        };
        let db = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        db.busy_timeout(Duration::from_secs(1))?;
        let version: i32 = db.query_row("PRAGMA user_version;", [], |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(HistoryError {
                message: format!(
                    "History schema {version} is newer than this application ({SCHEMA_VERSION})"
                ),
                code: 1,
                newer: true,
            });
        }
        let mut h = Self {
            db,
            writer: !read_only,
            schema: version,
            writes: 0,
            last_flush: Instant::now(),
            pending: HashMap::new(),
            flush_interval: Duration::from_secs(60),
        };
        if read_only {
            return Ok(h);
        }
        // A damaged file is detected up front so the host can quarantine it instead of failing on every sample.
        let check: String = h.db.query_row("PRAGMA quick_check(1);", [], |r| r.get(0))?;
        if check != "ok" {
            return Err(HistoryError::new(
                "History database failed its integrity check",
                11,
            ));
        }
        // WAL with synchronous=NORMAL stays crash-consistent and avoids an fsync on every sample.
        h.db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")?;
        h.migrate(version)?;
        h.schema = SCHEMA_VERSION;
        Ok(h)
    }

    /// Applies each pending step in its own transaction, so an interrupted upgrade resumes at the last completed version.
    fn migrate(&mut self, from: i32) -> Result<()> {
        for version in from.max(0)..SCHEMA_VERSION {
            let tx = self
                .db
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            tx.execute_batch(&format!(
                "{} PRAGMA user_version={};",
                migration(version),
                version + 1
            ))?;
            tx.commit()?;
        }
        Ok(())
    }

    /// Reader: never creates, migrates or writes. `None` when no history has been recorded yet.
    pub fn open_reader(path: &Path) -> Result<Option<Self>> {
        if !path.exists() {
            return Ok(None);
        }
        Self::open(path, true).map(Some)
    }

    /// Opens the writer. A corrupt file (and its WAL/SHM side files) is renamed aside and a fresh database is
    /// started; the second value is the new name of the damaged file.
    pub fn open_writer(path: &Path, flush_interval: Duration) -> Result<(Self, Option<PathBuf>)> {
        match Self::open_writer_direct(path) {
            Ok(mut h) => {
                h.flush_interval = flush_interval;
                Ok((h, None))
            }
            Err(e) if e.corrupt() => {
                let moved = quarantine(path)?;
                let mut h = Self::open_writer_direct(path)?;
                h.flush_interval = flush_interval;
                Ok((h, Some(moved)))
            }
            Err(e) => Err(e),
        }
    }

    pub fn pending_apps(&self) -> usize {
        self.pending.len()
    }

    pub fn append(&mut self, s: &Snapshot, days: i32) -> Result<()> {
        if !self.writer {
            return Err(HistoryError::new("History reader cannot append", 1));
        }
        let valid =
            !s.wall_clock_discontinuity && s.interval > 0.0 && s.interval <= MAX_INTERVAL_SECONDS;
        if valid {
            // Split intervals at UTC hour boundaries; wall-clock gaps have no invented coverage.
            let mut start = s.at.add_seconds(-s.interval);
            while start < s.at {
                let hour = start.unix_seconds().div_euclid(3600);
                let mut end = Timestamp::from_unix_millis((hour + 1) * 3_600_000);
                if end > s.at {
                    end = s.at;
                }
                let seconds = end.seconds_since(start);
                for a in &s.apps {
                    let usage = self.pending.entry((hour, a.identity.clone())).or_default();
                    let private = if a.memory_unavailable == 0 {
                        a.private_bytes.map(|b| b as f64)
                    } else {
                        None
                    };
                    usage.name = a.name.clone();
                    usage.cpu_sum += a.cpu.unwrap_or(0.0) * seconds;
                    usage.cpu_observed += if a.cpu.is_some() { seconds } else { 0.0 };
                    usage.cpu_partial += if a.cpu_partial { seconds } else { 0.0 };
                    usage.memory_sum += private.unwrap_or(0.0) * seconds;
                    usage.memory_observed += if private.is_some() { seconds } else { 0.0 };
                }
                start = end;
            }
        }

        let flush = self.last_flush.elapsed() >= self.flush_interval || self.pending.len() > 20_000;
        let prune = self.writes.is_multiple_of(30);
        self.writes += 1;
        let tx = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let interval = if valid { s.interval } else { 0.0 };
        let (cpu, memory, rx, tx_rate) = (
            finite(s.cpu.value),
            finite(s.memory_used.value),
            finite(s.download.value),
            finite(s.upload.value),
        );
        tx.prepare_cached(INSERT_READING)?.execute(params![
            s.at.unix_millis(),
            cpu,
            memory,
            rx,
            tx_rate,
            interval,
        ])?;
        let sum = |v: Option<f64>| v.map_or(0.0, |x| x * interval);
        let obs = |v: Option<f64>| if v.is_some() { interval } else { 0.0 };
        for (table, width) in [("readings_minute", 60_000i64), ("readings_hour", 3_600_000)] {
            tx.prepare_cached(&upsert_rollup(table))?.execute(params![
                s.at.unix_millis().div_euclid(width) * width,
                sum(cpu),
                obs(cpu),
                sum(memory),
                obs(memory),
                sum(rx),
                obs(rx),
                sum(tx_rate),
                obs(tx_rate),
                interval,
            ])?;
        }
        if flush {
            Self::write_pending(&tx, &self.pending)?;
        }
        if prune {
            let days = days.clamp(1, MAX_RETENTION_DAYS);
            let cutoff = s.at.add_seconds(-(days as f64) * 86_400.0).unix_millis();
            let raw = s.at.add_seconds(-RAW_KEEP_HOURS * 3600.0).unix_millis();
            let minutes =
                s.at.add_seconds(-(days.min(MINUTE_KEEP_DAYS) as f64) * 86_400.0)
                    .unix_millis();
            tx.execute_batch(&format!("DELETE FROM readings WHERE at IN (SELECT at FROM readings WHERE at<{raw} LIMIT 5000);DELETE FROM readings_minute WHERE at IN (SELECT at FROM readings_minute WHERE at<{minutes} LIMIT 5000);DELETE FROM readings_hour WHERE at<{cutoff};DELETE FROM app_hours WHERE hour<{};", cutoff / 3_600_000))?;
        }
        tx.commit()?;
        if flush {
            self.pending.clear();
            self.last_flush = Instant::now();
        }
        Ok(())
    }

    fn write_pending(
        tx: &rusqlite::Transaction<'_>,
        pending: &HashMap<(i64, String), AppUsage>,
    ) -> Result<()> {
        let mut statement = tx.prepare_cached(UPSERT_APP)?;
        for ((hour, identity), u) in pending {
            statement.execute(params![
                hour,
                identity,
                u.name,
                finite(Some(u.cpu_sum)),
                finite(Some(u.cpu_observed)),
                finite(Some(u.memory_sum)),
                finite(Some(u.memory_observed)),
                finite(Some(u.cpu_partial))
            ])?;
        }
        Ok(())
    }

    /// Writes accumulated app usage now. Called on shutdown and before the writer reads its own app history.
    pub fn flush(&mut self) -> Result<()> {
        if !self.writer || self.pending.is_empty() {
            return Ok(());
        }
        let tx = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        Self::write_pending(&tx, &self.pending)?;
        tx.commit()?;
        self.pending.clear();
        self.last_flush = Instant::now();
        Ok(())
    }

    /// System readings since `since` in buckets of `bucket_minutes`, time-weighted.
    pub fn read_system(&self, since: Timestamp, bucket_minutes: i32) -> Result<Vec<HistoryPoint>> {
        self.read_system_between(
            since,
            Timestamp::from_unix_millis(FAR_FUTURE_MS),
            bucket_minutes,
        )
    }

    /// System readings in `[from, to]`. Whole-hour buckets read the hour roll-ups, others the minute roll-ups
    /// (schema 4) or the raw readings (older schemas, read-only).
    pub fn read_system_between(
        &self,
        from: Timestamp,
        to: Timestamp,
        bucket_minutes: i32,
    ) -> Result<Vec<HistoryPoint>> {
        let width = bucket_minutes.clamp(1, 1440) as i64 * 60_000;
        let (from, to) = (from.unix_millis(), to.unix_millis());
        let sql = if self.schema >= 4 {
            let table = if width % 3_600_000 == 0 {
                "readings_hour"
            } else {
                "readings_minute"
            };
            format!(
                "SELECT (at/{width})*{width}, SUM(cpu_sum)/NULLIF(SUM(cpu_obs),0), SUM(mem_sum)/NULLIF(SUM(mem_obs),0), SUM(rx_sum)/NULLIF(SUM(rx_obs),0), SUM(tx_sum)/NULLIF(SUM(tx_obs),0), SUM(observed) FROM {table} WHERE at>={from} AND at<={to} GROUP BY at/{width} ORDER BY at/{width} LIMIT 10000;"
            )
        } else {
            format!(
                "SELECT (at/{width})*{width}, SUM(cpu*interval)/NULLIF(SUM(CASE WHEN cpu IS NOT NULL THEN interval ELSE 0 END),0), SUM(memory*interval)/NULLIF(SUM(CASE WHEN memory IS NOT NULL THEN interval ELSE 0 END),0), SUM(rx*interval)/NULLIF(SUM(CASE WHEN rx IS NOT NULL THEN interval ELSE 0 END),0), SUM(tx*interval)/NULLIF(SUM(CASE WHEN tx IS NOT NULL THEN interval ELSE 0 END),0),SUM(interval) FROM readings WHERE at>={from} AND at<={to} GROUP BY at/{width} ORDER BY at/{width} LIMIT 10000;"
            )
        };
        let mut statement = self.db.prepare(&sql)?;
        let rows = statement.query_map([], |r| {
            Ok(HistoryPoint {
                at: r.get(0)?,
                cpu: r.get(1)?,
                memory: r.get(2)?,
                download: r.get(3)?,
                upload: r.get(4)?,
                observed_seconds: r.get::<_, Option<f64>>(5)?.unwrap_or(0.0),
            })
        })?;
        rows.collect::<std::result::Result<_, _>>()
            .map_err(Into::into)
    }

    pub fn read_apps(&mut self, since: Timestamp, limit: i32) -> Result<Vec<AppHistory>> {
        self.read_apps_between(since, Timestamp::from_unix_millis(FAR_FUTURE_MS), limit)
    }

    /// Per-app averages over the whole UTC hours that intersect `[from, to]`, busiest first.
    pub fn read_apps_between(
        &mut self,
        from: Timestamp,
        to: Timestamp,
        limit: i32,
    ) -> Result<Vec<AppHistory>> {
        self.flush()?;
        let partial = if self.schema >= 3 {
            "SUM(cpu_partial)"
        } else {
            "0"
        };
        let sql = format!(
            "SELECT identity,name,SUM(cpu_sum)/NULLIF(SUM(cpu_observed),0),SUM(memory_sum)/NULLIF(SUM(observed),0),SUM(observed),SUM(cpu_observed),{partial} FROM app_hours WHERE hour>={} AND hour<={} GROUP BY identity ORDER BY SUM(cpu_sum) DESC LIMIT {};",
            from.unix_seconds().div_euclid(3600),
            to.unix_seconds().div_euclid(3600),
            limit.clamp(1, 1000)
        );
        let mut statement = self.db.prepare(&sql)?;
        let rows = statement.query_map([], |r| {
            Ok(AppHistory {
                identity: r.get(0)?,
                name: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                average_cpu: r.get(2)?,
                average_private_bytes: r.get(3)?,
                memory_observed_seconds: r.get::<_, Option<f64>>(4)?.unwrap_or(0.0),
                cpu_observed_seconds: r.get::<_, Option<f64>>(5)?.unwrap_or(0.0),
                cpu_partial_seconds: r.get::<_, Option<f64>>(6)?.unwrap_or(0.0),
            })
        })?;
        rows.collect::<std::result::Result<_, _>>()
            .map_err(Into::into)
    }

    /// One app's hourly averages in `[from, to]` (CPU percent of the machine and private bytes).
    pub fn read_app_series(
        &mut self,
        identity: &str,
        from: Timestamp,
        to: Timestamp,
    ) -> Result<Vec<AppHourPoint>> {
        self.flush()?;
        let mut statement = self.db.prepare(
            "SELECT hour*3600000, cpu_sum/NULLIF(cpu_observed,0), memory_sum/NULLIF(observed,0), cpu_observed FROM app_hours WHERE identity=?1 AND hour>=?2 AND hour<=?3 ORDER BY hour LIMIT 10000;",
        )?;
        let rows = statement.query_map(
            params![
                identity,
                from.unix_seconds().div_euclid(3600),
                to.unix_seconds().div_euclid(3600)
            ],
            |r| {
                Ok(AppHourPoint {
                    at: r.get(0)?,
                    cpu: r.get(1)?,
                    private_bytes: r.get(2)?,
                    observed_seconds: r.get::<_, Option<f64>>(3)?.unwrap_or(0.0),
                })
            },
        )?;
        rows.collect::<std::result::Result<_, _>>()
            .map_err(Into::into)
    }
}

/// One hour of one app's history.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppHourPoint {
    pub at: i64,
    pub cpu: Option<f64>,
    pub private_bytes: Option<f64>,
    pub observed_seconds: f64,
}

impl Drop for History {
    fn drop(&mut self) {
        // Losing at most one flush interval of app usage is preferable to failing shutdown.
        let _ = self.flush();
    }
}

/// Moves a damaged database (and its WAL/SHM side files) aside. Returns the new name of the main file.
pub fn quarantine(path: &Path) -> Result<PathBuf> {
    let stamp = Timestamp::now().compact_stamp();
    let name = |i: u32| {
        let mut p = path.as_os_str().to_owned();
        p.push(if i == 0 {
            format!(".corrupt-{stamp}")
        } else {
            format!(".corrupt-{stamp}-{i}")
        });
        PathBuf::from(p)
    };
    let mut i = 0;
    let mut target = name(0);
    while target.exists() {
        i += 1;
        target = name(i);
    }
    if path.exists() {
        std::fs::rename(path, &target)?;
    }
    for suffix in ["-wal", "-shm"] {
        let mut side = path.as_os_str().to_owned();
        side.push(suffix);
        let side = PathBuf::from(side);
        if side.exists() {
            let mut moved = target.as_os_str().to_owned();
            moved.push(suffix);
            let moved = PathBuf::from(moved);
            let _ = std::fs::remove_file(&moved);
            std::fs::rename(&side, &moved)?;
        }
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AppRow;
    use crate::samples;

    fn db() -> PathBuf {
        crate::settings::temp_root("history").join("history.db")
    }

    fn app(cpu: Option<f64>, memory: Option<i64>, cpu_unavailable: i32) -> AppRow {
        AppRow {
            identity: r"C:\O'Reilly\app.exe".into(),
            name: "fixture".into(),
            cpu,
            private_bytes: memory,
            processes: 1 + cpu_unavailable,
            memory_unavailable: 0,
            cpu_unavailable,
            cpu_partial: cpu.is_some() && cpu_unavailable > 0,
        }
    }

    fn writer(path: &Path, flush: Duration) -> History {
        let mut h = History::open_writer_direct(path).unwrap();
        h.flush_interval = flush;
        h
    }

    fn snap(offset: f64, interval: f64, apps: Vec<AppRow>) -> Snapshot {
        samples::snapshot(
            Some(samples::at().add_seconds(offset)),
            interval,
            Some(12.5),
            Some(apps),
            None,
            false,
        )
    }

    fn minute_ago() -> Timestamp {
        samples::at().add_seconds(-60.0)
    }

    fn user_version(path: &Path) -> i32 {
        Connection::open(path)
            .unwrap()
            .query_row("PRAGMA user_version;", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn app_averages_are_time_weighted() {
        let path = db();
        let mut h = writer(&path, Duration::ZERO);
        h.append(&snap(0.0, 2.0, vec![app(Some(20.0), Some(100), 0)]), 90)
            .unwrap();
        h.append(&snap(4.0, 4.0, vec![app(Some(60.0), Some(200), 0)]), 90)
            .unwrap();
        let all = h.read_apps(minute_ago(), 1000).unwrap();
        assert_eq!(all.len(), 1);
        assert!((all[0].average_cpu.unwrap() - 46.6666666667).abs() < 1e-6);
        assert!((all[0].average_private_bytes.unwrap() - 166.6666666667).abs() < 1e-6);
        assert!((all[0].cpu_observed_seconds - 6.0).abs() < 1e-9);
    }

    #[test]
    fn intervals_split_at_utc_hour_boundaries() {
        let path = db();
        let mut h = writer(&path, Duration::ZERO);
        h.append(&snap(0.0, 2.0, vec![app(Some(20.0), Some(100), 0)]), 90)
            .unwrap();
        h.append(&snap(4.0, 4.0, vec![app(Some(60.0), Some(200), 0)]), 90)
            .unwrap();
        assert!(
            (h.read_apps(samples::at(), 1000).unwrap()[0]
                .average_cpu
                .unwrap()
                - 52.0)
                .abs()
                < 1e-6
        );
    }

    #[test]
    fn clock_discontinuity_adds_no_coverage() {
        let path = db();
        let mut h = writer(&path, Duration::ZERO);
        h.append(&snap(0.0, 2.0, vec![app(Some(20.0), Some(100), 0)]), 90)
            .unwrap();
        let mut gap = snap(10.0, 2.0, vec![app(Some(20.0), Some(100), 0)]);
        gap.wall_clock_discontinuity = true;
        h.append(&gap, 90).unwrap();
        assert!(
            (h.read_apps(minute_ago(), 1000).unwrap()[0].cpu_observed_seconds - 2.0).abs() < 1e-9
        );
        let system: f64 = h
            .read_system(minute_ago(), 1)
            .unwrap()
            .iter()
            .map(|p| p.observed_seconds)
            .sum();
        assert!((system - 2.0).abs() < 1e-9);
    }

    #[test]
    fn partial_cpu_is_recorded_honestly() {
        let path = db();
        let mut h = writer(&path, Duration::ZERO);
        h.append(&snap(10.0, 2.0, vec![app(Some(10.0), Some(100), 1)]), 90)
            .unwrap();
        h.append(&snap(12.0, 2.0, vec![app(Some(30.0), Some(100), 0)]), 90)
            .unwrap();
        let a = &h.read_apps(minute_ago(), 1000).unwrap()[0];
        assert!((a.cpu_observed_seconds - 4.0).abs() < 1e-9);
        assert!((a.cpu_partial_seconds - 2.0).abs() < 1e-9);
        assert!((a.average_cpu.unwrap() - 20.0).abs() < 1e-9);
        h.append(&snap(14.0, 2.0, vec![app(None, Some(100), 1)]), 90)
            .unwrap();
        assert!(
            (h.read_apps(minute_ago(), 1000).unwrap()[0].cpu_observed_seconds - 4.0).abs() < 1e-9
        );
    }

    #[test]
    fn system_buckets_are_time_weighted() {
        let path = db();
        let mut h = writer(&path, Duration::ZERO);
        let mk = |offset: f64, interval: f64, cpu: Option<f64>| {
            samples::snapshot(
                Some(samples::at().add_seconds(offset)),
                interval,
                cpu,
                None,
                None,
                false,
            )
        };
        h.append(&mk(10.0, 2.0, Some(10.0)), 90).unwrap();
        h.append(&mk(16.0, 6.0, Some(50.0)), 90).unwrap();
        h.append(&mk(18.0, 2.0, None), 90).unwrap();
        let points = h.read_system(minute_ago(), 1).unwrap();
        assert_eq!(points.len(), 1);
        assert!((points[0].cpu.unwrap() - 40.0).abs() < 1e-9);
        assert!((points[0].observed_seconds - 10.0).abs() < 1e-9);
    }

    #[test]
    fn bucket_sizing_keeps_replies_near_1440_rows() {
        assert_eq!(bucket_minutes(1.0), 1);
        assert_eq!(bucket_minutes(24.0), 1);
        assert_eq!(bucket_minutes(25.0), 2);
        assert_eq!(bucket_minutes(720.0), 30);
    }

    #[test]
    fn app_usage_is_batched_until_the_flush_interval() {
        let path = db();
        {
            let mut h = writer(&path, Duration::from_secs(3600));
            for i in 0..5 {
                h.append(
                    &snap(
                        10.0 + 2.0 * i as f64,
                        2.0,
                        vec![app(Some(10.0), Some(100), 0)],
                    ),
                    90,
                )
                .unwrap();
            }
            assert_eq!(h.pending_apps(), 1, "one pending row per app and hour");
            let mut reader = History::open_reader(&path).unwrap().unwrap();
            assert!(
                reader.read_apps(minute_ago(), 1000).unwrap().is_empty(),
                "nothing written before the flush"
            );
            let system: f64 = reader
                .read_system(minute_ago(), 1)
                .unwrap()
                .iter()
                .map(|p| p.observed_seconds)
                .sum();
            assert!(
                (system - 10.0).abs() < 1e-9,
                "system readings are written each sample"
            );
        }
        let mut after = History::open_reader(&path).unwrap().unwrap();
        assert!(
            (after.read_apps(minute_ago(), 1000).unwrap()[0].cpu_observed_seconds - 10.0).abs()
                < 1e-9,
            "drop flushes pending usage"
        );
    }

    #[test]
    fn reader_never_creates_a_database() {
        let path = db();
        assert!(History::open_reader(&path).unwrap().is_none());
        assert!(!path.exists());
    }

    #[test]
    fn fresh_database_is_at_current_schema() {
        let path = db();
        drop(writer(&path, Duration::ZERO));
        assert_eq!(user_version(&path), SCHEMA_VERSION);
    }

    #[test]
    fn schema_two_migrates_and_keeps_data() {
        let path = db();
        let hour = samples::at().unix_seconds() / 3600;
        Connection::open(&path)
            .unwrap()
            .execute_batch(&format!("CREATE TABLE readings(at INTEGER PRIMARY KEY,cpu REAL,memory REAL,rx REAL,tx REAL,interval REAL); CREATE TABLE app_hours(hour INTEGER,identity TEXT,name TEXT,cpu_sum REAL,cpu_observed REAL,memory_sum REAL,observed REAL,PRIMARY KEY(hour,identity)); INSERT INTO app_hours VALUES({hour},'X','old',100,10,0,0); PRAGMA user_version=2;"))
            .unwrap();
        let mut h = writer(&path, Duration::ZERO);
        assert_eq!(user_version(&path), SCHEMA_VERSION);
        let old = &h.read_apps(minute_ago(), 1000).unwrap()[0];
        assert!((old.average_cpu.unwrap() - 10.0).abs() < 1e-9);
        assert_eq!(old.cpu_partial_seconds, 0.0);
    }

    #[test]
    fn schema_three_written_by_0_2_1_is_read_and_appended_in_place() {
        let path = db();
        let hour = samples::at().unix_seconds() / 3600;
        Connection::open(&path)
            .unwrap()
            .execute_batch(&format!("{} {} {} PRAGMA user_version=3; INSERT INTO app_hours VALUES({hour},'X','old',100,10,0,0,4); INSERT INTO readings VALUES({},50,1,2,3,2);", MIGRATIONS[0], MIGRATIONS[1], MIGRATIONS[2], samples::at().unix_millis() - 1000))
            .unwrap();
        let mut h = writer(&path, Duration::ZERO);
        h.append(&snap(0.0, 2.0, vec![app(Some(20.0), Some(100), 0)]), 90)
            .unwrap();
        let apps = h.read_apps(minute_ago(), 1000).unwrap();
        assert_eq!(apps.len(), 2);
        assert_eq!(
            apps.iter()
                .find(|a| a.identity == "X")
                .unwrap()
                .cpu_partial_seconds,
            4.0
        );
        assert_eq!(h.read_system(minute_ago(), 1).unwrap().len(), 1);
    }

    fn fixture_copy() -> PathBuf {
        let path = db();
        std::fs::copy(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tests/fixtures/history-schema3.db"
            ),
            &path,
        )
        .unwrap();
        path
    }

    /// 2026-11-28T00:00:00Z, the last reading in the fixture.
    const FIXTURE_END: i64 = 1_795_824_000_000;

    #[test]
    fn schema_three_file_from_the_0_3_engine_migrates_to_rollups_without_loss() {
        let path = fixture_copy();
        assert_eq!(user_version(&path), 3);
        let raw = Connection::open(&path).unwrap();
        let (n, observed, cpu_weighted): (i64, f64, f64) = raw
            .query_row(
                "SELECT COUNT(*), SUM(interval), SUM(cpu*interval)/SUM(interval) FROM readings",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        let app_seconds: f64 = raw
            .query_row("SELECT SUM(observed) FROM app_hours", [], |r| r.get(0))
            .unwrap();
        drop(raw);
        assert_eq!(n, 12960);
        // Reading it before the upgrade (read-only, as `pulse history` does) uses the raw readings.
        let old = History::open_reader(&path).unwrap().unwrap();
        let from = Timestamp::from_unix_millis(FIXTURE_END - 40 * 3_600_000);
        let to = Timestamp::from_unix_millis(FIXTURE_END);
        let before = old.read_system_between(from, to, 60).unwrap();
        drop(old);
        assert_eq!(user_version(&path), 3, "readers never migrate");

        let mut h = writer(&path, Duration::ZERO);
        assert_eq!(user_version(&path), 4);
        let after = h.read_system_between(from, to, 60).unwrap();
        assert_eq!(before.len(), after.len());
        for (b, a) in before.iter().zip(&after) {
            assert_eq!(a.at, b.at);
            assert!((a.observed_seconds - b.observed_seconds).abs() < 1e-6);
            assert!((a.cpu.unwrap() - b.cpu.unwrap()).abs() < 1e-9);
            assert!((a.memory.unwrap() - b.memory.unwrap()).abs() < 1e-3);
        }
        let total: f64 = after.iter().map(|p| p.observed_seconds).sum();
        assert!((total - observed).abs() < 1e-6);
        let weighted: f64 = after
            .iter()
            .map(|p| p.cpu.unwrap() * p.observed_seconds)
            .sum::<f64>()
            / total;
        assert!((weighted - cpu_weighted).abs() < 1e-9);
        // Minute roll-ups give the same totals at minute resolution.
        let minutes = h.read_system_between(from, to, 1).unwrap();
        assert_eq!(minutes.len(), 36 * 60 + 1);
        let apps = h.read_apps_between(from, to, 100).unwrap();
        assert_eq!(apps.len(), 3);
        let kept: f64 = apps.iter().map(|a| a.memory_observed_seconds).sum();
        assert!((kept - app_seconds).abs() < 1e-6);
        let series = h
            .read_app_series(r"C:\PROGRAM FILES\NODEJS\NODE.EXE", from, to)
            .unwrap();
        assert_eq!(series.len(), 36);
        assert!(
            series
                .iter()
                .all(|p| p.cpu.is_some() && p.private_bytes == Some((400u64 << 20) as f64))
        );
    }

    #[test]
    fn raw_readings_are_pruned_after_a_day_and_rollups_remain() {
        let path = fixture_copy();
        let mut h = writer(&path, Duration::ZERO);
        let count = |h: &History, table: &str| -> i64 {
            h.db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap()
        };
        let minutes = count(&h, "readings_minute");
        let hours = count(&h, "readings_hour");
        // Two days after the last reading: everything raw is older than 24 hours.
        let later = Timestamp::from_unix_millis(FIXTURE_END + 2 * 86_400_000);
        for i in 0..61 {
            let s = samples::snapshot(
                Some(later.add_seconds(2.0 * i as f64)),
                2.0,
                Some(1.0),
                None,
                None,
                false,
            );
            h.append(&s, 365).unwrap();
        }
        // Three prune passes of at most 5000 rows remove all 12960 old raw readings.
        assert_eq!(count(&h, "readings"), 61);
        assert_eq!(count(&h, "readings_minute"), minutes + 3);
        assert_eq!(count(&h, "readings_hour"), hours + 1);
        let from = Timestamp::from_unix_millis(FIXTURE_END - 40 * 3_600_000);
        let old: f64 = h
            .read_system_between(from, Timestamp::from_unix_millis(FIXTURE_END), 60)
            .unwrap()
            .iter()
            .map(|p| p.observed_seconds)
            .sum();
        assert!(
            (old - 129_600.0).abs() < 1e-6,
            "roll-ups keep the old readings"
        );
    }

    #[test]
    fn minute_rollups_expire_after_31_days_and_hours_after_retention() {
        let path = db();
        let mut h = writer(&path, Duration::ZERO);
        let mk = |offset_days: f64| {
            samples::snapshot(
                Some(samples::at().add_seconds(offset_days * 86_400.0)),
                2.0,
                Some(5.0),
                None,
                None,
                false,
            )
        };
        h.append(&mk(-200.0), 90).unwrap();
        h.append(&mk(-40.0), 90).unwrap();
        for i in 0..29 {
            h.append(&mk(-1.0 + i as f64 * 1e-4), 90).unwrap();
        }
        h.append(&mk(0.0), 90).unwrap();
        let years = h
            .read_system_between(
                samples::at().add_seconds(-400.0 * 86_400.0),
                samples::at(),
                60,
            )
            .unwrap();
        assert!(
            years
                .iter()
                .all(|p| p.at > samples::at().add_seconds(-91.0 * 86_400.0).unix_millis()),
            "hours older than retention removed"
        );
        assert!(
            years
                .iter()
                .any(|p| p.at < samples::at().add_seconds(-39.0 * 86_400.0).unix_millis()),
            "40-day-old hour kept"
        );
        let minutes = h
            .read_system_between(
                samples::at().add_seconds(-400.0 * 86_400.0),
                samples::at(),
                1,
            )
            .unwrap();
        assert!(
            minutes
                .iter()
                .all(|p| p.at > samples::at().add_seconds(-32.0 * 86_400.0).unix_millis()),
            "minutes kept 31 days"
        );
    }

    #[test]
    fn long_ranges_use_whole_hour_buckets() {
        assert_eq!(bucket_minutes(31.0 * 24.0), 31);
        assert_eq!(bucket_minutes(90.0 * 24.0), 120);
        assert_eq!(bucket_minutes(365.0 * 24.0), 420);
    }

    #[test]
    fn newer_schema_is_rejected_without_changes() {
        let path = db();
        Connection::open(&path)
            .unwrap()
            .execute_batch(&format!(
                "CREATE TABLE marker(x); PRAGMA user_version={};",
                SCHEMA_VERSION + 1
            ))
            .unwrap();
        let e = History::open_writer_direct(&path).err().unwrap();
        assert!(e.newer && !e.corrupt());
        assert_eq!(user_version(&path), SCHEMA_VERSION + 1);
    }

    #[test]
    fn corrupt_database_is_quarantined() {
        let path = db();
        std::fs::write(&path, "this is not a database, just some bytes that are long enough to look like a header....").unwrap();
        assert!(History::open_writer_direct(&path).err().unwrap().corrupt());
        let (mut h, quarantined) = History::open_writer(&path, Duration::ZERO).unwrap();
        let moved = quarantined.unwrap();
        assert!(
            std::fs::read_to_string(&moved)
                .unwrap()
                .starts_with("this is not")
        );
        h.append(&samples::default_snapshot(), 7).unwrap();
        assert_eq!(h.read_system(minute_ago(), 1).unwrap().len(), 1);
    }

    #[test]
    fn healthy_database_is_not_quarantined() {
        let path = db();
        drop(writer(&path, Duration::ZERO));
        assert!(
            History::open_writer(&path, Duration::from_secs(60))
                .unwrap()
                .1
                .is_none()
        );
    }

    #[test]
    fn retention_prunes_old_readings() {
        let path = db();
        let mut h = writer(&path, Duration::ZERO);
        let mk = |offset: f64| {
            samples::snapshot(
                Some(samples::at().add_seconds(offset)),
                2.0,
                Some(1.0),
                None,
                None,
                false,
            )
        };
        h.append(&mk(-10.0 * 86400.0), 7).unwrap();
        h.append(&mk(0.0), 7).unwrap();
        for i in 1..30 {
            h.append(&mk(2.0 * i as f64), 7).unwrap();
        }
        h.append(&mk(100.0), 7).unwrap();
        let cutoff = samples::at().add_seconds(-7.0 * 86400.0).unix_millis();
        assert_eq!(
            h.read_system(samples::at().add_seconds(-30.0 * 86400.0), 1)
                .unwrap()
                .iter()
                .filter(|p| p.at < cutoff)
                .count(),
            0
        );
    }
}

/// How `tests/fixtures/history-schema3.db` was made: this generator, run on the 0.3.0 engine (commit bdbaf71, still
/// schema 3) with `PULSE_FIXTURE_OUT=... cargo test -p pulse-engine -- --ignored write_schema_three_fixture`.
/// Run on this version it writes a schema 4 file, so it is kept only as the record of the fixture's contents.
#[cfg(test)]
mod fixture_writer {
    use super::*;
    use crate::model::AppRow;
    use crate::samples;

    #[test]
    #[ignore]
    fn write_schema_three_fixture() {
        let out = PathBuf::from(std::env::var("PULSE_FIXTURE_OUT").expect("PULSE_FIXTURE_OUT"));
        let _ = std::fs::remove_file(&out);
        let mut h = History::open_writer_direct(&out).unwrap();
        h.flush_interval = Duration::from_secs(60);
        // 36 hours ending 2026-11-28T00:00:00Z, one reading every 10 s, three apps.
        let end = Timestamp::from_unix_millis(1_795_824_000_000);
        let n = 36 * 360;
        for i in 0..n {
            let at = end.add_seconds(-10.0 * (n - 1 - i) as f64);
            let cpu = 10.0 + (i % 120) as f64 / 4.0;
            let apps = vec![
                AppRow {
                    identity: r"C:\PROGRAM FILES\NODEJS\NODE.EXE".into(),
                    name: "node.exe".into(),
                    cpu: Some(cpu / 2.0),
                    private_bytes: Some(400 << 20),
                    processes: 3,
                    memory_unavailable: 0,
                    cpu_unavailable: 0,
                    cpu_partial: false,
                },
                AppRow {
                    identity: r"C:\WINDOWS\EXPLORER.EXE".into(),
                    name: "explorer.exe".into(),
                    cpu: Some(1.5),
                    private_bytes: Some(120 << 20),
                    processes: 1,
                    memory_unavailable: 0,
                    cpu_unavailable: 0,
                    cpu_partial: false,
                },
                AppRow {
                    identity: r"C:\TOOLS\BUILD.EXE".into(),
                    name: "build.exe".into(),
                    cpu: if i % 7 == 0 { None } else { Some(5.0) },
                    private_bytes: Some(64 << 20),
                    processes: 2,
                    memory_unavailable: 0,
                    cpu_unavailable: i32::from(i % 5 == 0),
                    cpu_partial: i % 5 == 0,
                },
            ];
            let mut s = samples::snapshot(Some(at), 10.0, Some(cpu), Some(apps), None, false);
            s.memory_used = samples::metric(Some(8e9 + (i % 50) as f64 * 1e7), "bytes");
            s.download = samples::metric(Some(1000.0 * (i % 13) as f64), "bytes/s");
            s.upload = samples::metric(Some(200.0 * (i % 7) as f64), "bytes/s");
            // Retention of 90 days keeps every row; flush each hour of samples.
            h.append(&s, 90).unwrap();
            if i % 360 == 0 {
                h.flush().unwrap();
            }
        }
        drop(h);
        let db = Connection::open(&out).unwrap();
        db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode=DELETE; VACUUM;")
            .unwrap();
    }
}

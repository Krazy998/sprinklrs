use std::path::Path;

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::model::{
    AnalyticsSummary, DailyAnalytics, Program, RunLogEntry, SystemSettings, ZoneAnalytics,
    ZoneConfig, ZoneId, ZoneRole,
};
use crate::weather::WeatherSnapshot;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRecord {
    pub id: i64,
    pub username: String,
    pub password_hash: String,
    pub created_at: DateTime<Utc>,
}

/// SQLite-backed persistence configured with WAL mode and strict foreign keys.
pub struct Store {
    conn: Connection,
}

impl Store {
    /// Opens (or creates) the SQLite database at `path` and applies schema migrations.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        let conn = Connection::open(path)?;
        let store = Self { conn };
        store.configure_pragmas()?;
        store.migrate()?;
        Ok(store)
    }

    /// Opens an in-memory SQLite database for tests and dry-run previews.
    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    fn configure_pragmas(&self) -> Result<(), StorageError> {
        self.conn.pragma_update(None, "journal_mode", "WAL")?;
        self.conn.pragma_update(None, "synchronous", "NORMAL")?;
        self.conn.pragma_update(None, "foreign_keys", "ON")?;
        self.conn.pragma_update(None, "busy_timeout", 5000)?;
        Ok(())
    }

    fn migrate(&self) -> Result<(), StorageError> {
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS zones (
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                role TEXT NOT NULL DEFAULT 'standard',
                group_id INTEGER NOT NULL DEFAULT 0,
                max_runtime_secs INTEGER NOT NULL DEFAULT 3600,
                master_on_offset_secs INTEGER NOT NULL DEFAULT 0,
                master_off_offset_secs INTEGER NOT NULL DEFAULT 0,
                ignore_weather INTEGER NOT NULL DEFAULT 0,
                ignore_rain_sensor INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS programs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                cadence_json TEXT NOT NULL,
                start_json TEXT NOT NULL,
                cycle_soak_json TEXT,
                use_weather INTEGER NOT NULL DEFAULT 1,
                steps_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS kv_settings (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS run_log (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                zone_id INTEGER NOT NULL,
                zone_name TEXT NOT NULL DEFAULT '',
                started_at TEXT NOT NULL,
                ended_at TEXT NOT NULL,
                duration_secs INTEGER NOT NULL,
                flow_liters REAL NOT NULL DEFAULT 0.0,
                source TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_run_log_started_at ON run_log(started_at);

            CREATE TABLE IF NOT EXISTS users (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                username TEXT NOT NULL UNIQUE,
                password_hash TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS sessions (
                token_hash TEXT PRIMARY KEY,
                user_id INTEGER NOT NULL,
                expires_at TEXT NOT NULL,
                FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS api_tokens (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                prefix TEXT NOT NULL,
                token_hash TEXT NOT NULL UNIQUE,
                created_at TEXT NOT NULL,
                last_used_at TEXT
            );
            "#,
        )?;

        // Idempotent column migrations for databases created by earlier versions.
        self.ensure_column("zones", "ignore_weather", "INTEGER NOT NULL DEFAULT 0")?;
        self.ensure_column("zones", "ignore_rain_sensor", "INTEGER NOT NULL DEFAULT 0")?;
        self.ensure_column("run_log", "zone_name", "TEXT NOT NULL DEFAULT ''")?;
        Ok(())
    }

    fn ensure_column(
        &self,
        table: &str,
        column: &str,
        definition: &str,
    ) -> Result<(), StorageError> {
        let mut stmt = self.conn.prepare(&format!("PRAGMA table_info({table})"))?;
        let exists = stmt
            .query_map([], |r| r.get::<_, String>(1))?
            .filter_map(Result::ok)
            .any(|name| name == column);
        if !exists {
            self.conn.execute(
                &format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"),
                [],
            )?;
        }
        Ok(())
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    // ---- Zones ----

    /// Ensures `1..=total_zones` exist with sensible defaults and returns `1..=total_zones`.
    pub fn ensure_default_zones(
        &self,
        total_zones: usize,
    ) -> Result<Vec<ZoneConfig>, StorageError> {
        for i in 1..=(total_zones as u16) {
            let z = ZoneConfig::default_for(i);
            self.conn.execute(
                "INSERT OR IGNORE INTO zones \
                 (id, name, enabled, role, group_id, max_runtime_secs, master_on_offset_secs, master_off_offset_secs, ignore_weather, ignore_rain_sensor) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    z.id.0 as i64,
                    z.name,
                    z.enabled as i64,
                    z.role.as_str(),
                    z.group_id as i64,
                    z.max_runtime_secs as i64,
                    z.master_on_offset_secs as i64,
                    z.master_off_offset_secs as i64,
                    z.ignore_weather as i64,
                    z.ignore_rain_sensor as i64,
                ],
            )?;
        }
        self.list_zones_up_to(total_zones)
    }

    pub fn list_zones(&self) -> Result<Vec<ZoneConfig>, StorageError> {
        self.list_zones_up_to(usize::MAX)
    }

    pub fn list_zones_up_to(&self, max_zone_id: usize) -> Result<Vec<ZoneConfig>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, enabled, role, group_id, max_runtime_secs, \
             master_on_offset_secs, master_off_offset_secs, ignore_weather, ignore_rain_sensor \
             FROM zones WHERE id <= ?1 ORDER BY id ASC",
        )?;
        let limit = max_zone_id.min(i64::MAX as usize) as i64;
        let rows = stmt.query_map(params![limit], |r| {
            Ok(ZoneConfig {
                id: ZoneId(r.get::<_, u16>(0)?),
                name: r.get(1)?,
                enabled: r.get::<_, i64>(2)? != 0,
                role: ZoneRole::parse(&r.get::<_, String>(3)?),
                group_id: r.get::<_, u8>(4)?,
                max_runtime_secs: r.get::<_, u32>(5)?,
                master_on_offset_secs: r.get::<_, i16>(6)?,
                master_off_offset_secs: r.get::<_, i16>(7)?,
                ignore_weather: r.get::<_, i64>(8)? != 0,
                ignore_rain_sensor: r.get::<_, i64>(9)? != 0,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn upsert_zones_bulk(&self, zones: &[ZoneConfig]) -> Result<(), StorageError> {
        let tx = self.conn.unchecked_transaction()?;
        for z in zones {
            tx.execute(
                "INSERT INTO zones \
                 (id, name, enabled, role, group_id, max_runtime_secs, master_on_offset_secs, master_off_offset_secs, ignore_weather, ignore_rain_sensor) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) \
                 ON CONFLICT(id) DO UPDATE SET \
                   name=excluded.name, enabled=excluded.enabled, role=excluded.role, \
                   group_id=excluded.group_id, max_runtime_secs=excluded.max_runtime_secs, \
                   master_on_offset_secs=excluded.master_on_offset_secs, \
                   master_off_offset_secs=excluded.master_off_offset_secs, \
                   ignore_weather=excluded.ignore_weather, \
                   ignore_rain_sensor=excluded.ignore_rain_sensor",
                params![
                    z.id.0 as i64,
                    z.name,
                    z.enabled as i64,
                    z.role.as_str(),
                    z.group_id as i64,
                    z.max_runtime_secs as i64,
                    z.master_on_offset_secs as i64,
                    z.master_off_offset_secs as i64,
                    z.ignore_weather as i64,
                    z.ignore_rain_sensor as i64,
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn upsert_zone(&self, z: &ZoneConfig) -> Result<(), StorageError> {
        self.conn.execute(
            "INSERT INTO zones \
             (id, name, enabled, role, group_id, max_runtime_secs, master_on_offset_secs, master_off_offset_secs, ignore_weather, ignore_rain_sensor) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) \
             ON CONFLICT(id) DO UPDATE SET \
               name=excluded.name, enabled=excluded.enabled, role=excluded.role, \
               group_id=excluded.group_id, max_runtime_secs=excluded.max_runtime_secs, \
               master_on_offset_secs=excluded.master_on_offset_secs, \
               master_off_offset_secs=excluded.master_off_offset_secs, \
               ignore_weather=excluded.ignore_weather, \
               ignore_rain_sensor=excluded.ignore_rain_sensor",
            params![
                z.id.0 as i64,
                z.name,
                z.enabled as i64,
                z.role.as_str(),
                z.group_id as i64,
                z.max_runtime_secs as i64,
                z.master_on_offset_secs as i64,
                z.master_off_offset_secs as i64,
                z.ignore_weather as i64,
                z.ignore_rain_sensor as i64,
            ],
        )?;
        Ok(())
    }

    // ---- Programs ----

    pub fn list_programs(&self) -> Result<Vec<Program>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, enabled, cadence_json, start_json, cycle_soak_json, use_weather, steps_json \
             FROM programs ORDER BY id ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, u32>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)? != 0,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, i64>(6)? != 0,
                r.get::<_, String>(7)?,
            ))
        })?;

        let mut programs = Vec::new();
        for row in rows {
            let (id, name, enabled, cadence_j, start_j, cs_j, use_weather, steps_j) = row?;
            programs.push(Program {
                id,
                name,
                enabled,
                cadence: serde_json::from_str(&cadence_j)?,
                start: serde_json::from_str(&start_j)?,
                cycle_soak: cs_j.as_deref().map(serde_json::from_str).transpose()?,
                use_weather,
                steps: serde_json::from_str(&steps_j)?,
            });
        }
        Ok(programs)
    }

    pub fn create_program(&self, p: &Program) -> Result<Program, StorageError> {
        self.conn.execute(
            "INSERT INTO programs (name, enabled, cadence_json, start_json, cycle_soak_json, use_weather, steps_json) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                p.name,
                p.enabled as i64,
                serde_json::to_string(&p.cadence)?,
                serde_json::to_string(&p.start)?,
                p.cycle_soak.as_ref().map(serde_json::to_string).transpose()?,
                p.use_weather as i64,
                serde_json::to_string(&p.steps)?,
            ],
        )?;
        let id = self.conn.last_insert_rowid() as u32;
        let mut created = p.clone();
        created.id = id;
        Ok(created)
    }

    pub fn update_program(&self, p: &Program) -> Result<bool, StorageError> {
        let changed = self.conn.execute(
            "UPDATE programs SET name=?2, enabled=?3, cadence_json=?4, start_json=?5, \
             cycle_soak_json=?6, use_weather=?7, steps_json=?8 WHERE id=?1",
            params![
                p.id as i64,
                p.name,
                p.enabled as i64,
                serde_json::to_string(&p.cadence)?,
                serde_json::to_string(&p.start)?,
                p.cycle_soak
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()?,
                p.use_weather as i64,
                serde_json::to_string(&p.steps)?,
            ],
        )?;
        Ok(changed > 0)
    }

    pub fn delete_program(&self, id: u32) -> Result<bool, StorageError> {
        let changed = self
            .conn
            .execute("DELETE FROM programs WHERE id=?1", params![id as i64])?;
        Ok(changed > 0)
    }

    // ---- Settings & Weather Cache ----

    pub fn load_settings(&self) -> Result<SystemSettings, StorageError> {
        let val: Option<String> = self
            .conn
            .query_row(
                "SELECT value_json FROM kv_settings WHERE key='system_settings'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        match val {
            Some(s) => Ok(serde_json::from_str(&s)?),
            None => Ok(SystemSettings::default()),
        }
    }

    pub fn save_settings(&self, settings: &SystemSettings) -> Result<(), StorageError> {
        let json = serde_json::to_string(settings)?;
        self.conn.execute(
            "INSERT INTO kv_settings (key, value_json, updated_at) VALUES ('system_settings', ?1, ?2) \
             ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json, updated_at=excluded.updated_at",
            params![json, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn load_weather_cache(&self) -> Result<Option<WeatherSnapshot>, StorageError> {
        let val: Option<String> = self
            .conn
            .query_row(
                "SELECT value_json FROM kv_settings WHERE key='weather_cache'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        val.as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(Into::into)
    }

    pub fn save_weather_cache(&self, snap: &WeatherSnapshot) -> Result<(), StorageError> {
        let json = serde_json::to_string(snap)?;
        self.conn.execute(
            "INSERT INTO kv_settings (key, value_json, updated_at) VALUES ('weather_cache', ?1, ?2) \
             ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json, updated_at=excluded.updated_at",
            params![json, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    // ---- Run Log & Analytics ----

    pub fn insert_run_log(&self, entry: &RunLogEntry) -> Result<i64, StorageError> {
        self.conn.execute(
            "INSERT INTO run_log (zone_id, zone_name, started_at, ended_at, duration_secs, flow_liters, source) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                entry.zone_id.0 as i64,
                entry.zone_name,
                entry.started_at.to_rfc3339(),
                entry.ended_at.to_rfc3339(),
                entry.duration_secs as i64,
                entry.flow_liters,
                entry.source,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn analytics_summary(&self, days: u32) -> Result<AnalyticsSummary, StorageError> {
        let since = (Utc::now() - chrono::Duration::days(days as i64)).to_rfc3339();

        let mut daily_stmt = self.conn.prepare(
            "SELECT substr(started_at, 1, 10) AS day, SUM(duration_secs), SUM(flow_liters), COUNT(*) \
             FROM run_log WHERE started_at >= ?1 GROUP BY day ORDER BY day ASC",
        )?;
        let daily: Vec<DailyAnalytics> = daily_stmt
            .query_map(params![since], |r| {
                Ok(DailyAnalytics {
                    date: r.get(0)?,
                    total_duration_secs: r.get::<_, i64>(1)?.max(0) as u64,
                    total_liters: r.get::<_, f64>(2)?,
                    runs: r.get::<_, i64>(3)?.max(0) as u64,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut zone_stmt = self.conn.prepare(
            "SELECT zone_id, MAX(zone_name), SUM(duration_secs), SUM(flow_liters), COUNT(*) \
             FROM run_log WHERE started_at >= ?1 GROUP BY zone_id ORDER BY SUM(duration_secs) DESC",
        )?;
        let by_zone: Vec<ZoneAnalytics> = zone_stmt
            .query_map(params![since], |r| {
                Ok(ZoneAnalytics {
                    zone_id: ZoneId(r.get::<_, u16>(0)?),
                    zone_name: r.get(1)?,
                    total_duration_secs: r.get::<_, i64>(2)?.max(0) as u64,
                    total_liters: r.get::<_, f64>(3)?,
                    runs: r.get::<_, i64>(4)?.max(0) as u64,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut recent_stmt = self.conn.prepare(
            "SELECT id, zone_id, zone_name, started_at, ended_at, duration_secs, flow_liters, source \
             FROM run_log WHERE started_at >= ?1 ORDER BY id DESC LIMIT 200",
        )?;
        let recent_runs: Vec<RunLogEntry> = recent_stmt
            .query_map(params![since], |r| {
                let s_str: String = r.get(3)?;
                let e_str: String = r.get(4)?;
                Ok(RunLogEntry {
                    id: r.get(0)?,
                    zone_id: ZoneId(r.get::<_, u16>(1)?),
                    zone_name: r.get(2)?,
                    started_at: DateTime::parse_from_rfc3339(&s_str)
                        .map(|d| d.with_timezone(&Utc))
                        .unwrap_or_else(|_| Utc::now()),
                    ended_at: DateTime::parse_from_rfc3339(&e_str)
                        .map(|d| d.with_timezone(&Utc))
                        .unwrap_or_else(|_| Utc::now()),
                    duration_secs: r.get::<_, u32>(5)?,
                    flow_liters: r.get(6)?,
                    source: r.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let total_duration_secs = daily.iter().map(|d| d.total_duration_secs).sum();
        let total_liters = daily.iter().map(|d| d.total_liters).sum();
        let total_runs = daily.iter().map(|d| d.runs).sum();

        Ok(AnalyticsSummary {
            days,
            total_duration_secs,
            total_liters,
            total_runs,
            daily,
            by_zone,
            recent_runs,
        })
    }

    // ---- Auth: Users, Sessions, API Tokens ----

    pub fn has_any_user(&self) -> Result<bool, StorageError> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
        Ok(count > 0)
    }

    pub fn create_user(&self, username: &str, password_hash: &str) -> Result<i64, StorageError> {
        self.conn.execute(
            "INSERT INTO users (username, password_hash, created_at) VALUES (?1, ?2, ?3)",
            params![username, password_hash, Utc::now().to_rfc3339()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn find_user_by_username(
        &self,
        username: &str,
    ) -> Result<Option<UserRecord>, StorageError> {
        self.conn
            .query_row(
                "SELECT id, username, password_hash, created_at FROM users WHERE username = ?1",
                params![username],
                |r| {
                    let ts: String = r.get(3)?;
                    Ok(UserRecord {
                        id: r.get(0)?,
                        username: r.get(1)?,
                        password_hash: r.get(2)?,
                        created_at: DateTime::parse_from_rfc3339(&ts)
                            .map(|d| d.with_timezone(&Utc))
                            .unwrap_or_else(|_| Utc::now()),
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn create_session(
        &self,
        token_hash: &str,
        user_id: i64,
        expires_at: DateTime<Utc>,
    ) -> Result<(), StorageError> {
        self.conn.execute(
            "INSERT INTO sessions (token_hash, user_id, expires_at) VALUES (?1, ?2, ?3)",
            params![token_hash, user_id, expires_at.to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn validate_session(&self, token_hash: &str) -> Result<Option<String>, StorageError> {
        let row: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT u.username, s.expires_at FROM sessions s \
                 JOIN users u ON u.id = s.user_id WHERE s.token_hash = ?1",
                params![token_hash],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((username, exp_str)) = row {
            if let Ok(exp) = DateTime::parse_from_rfc3339(&exp_str) {
                if exp.with_timezone(&Utc) > Utc::now() {
                    return Ok(Some(username));
                }
            }
            let _ = self.delete_session(token_hash);
        }
        Ok(None)
    }

    pub fn delete_session(&self, token_hash: &str) -> Result<(), StorageError> {
        self.conn.execute(
            "DELETE FROM sessions WHERE token_hash = ?1",
            params![token_hash],
        )?;
        Ok(())
    }

    pub fn update_user_password(
        &self,
        username: &str,
        new_password_hash: &str,
    ) -> Result<bool, StorageError> {
        let changed = self.conn.execute(
            "UPDATE users SET password_hash = ?2 WHERE username = ?1",
            params![username, new_password_hash],
        )?;
        Ok(changed > 0)
    }

    pub fn delete_all_sessions(&self) -> Result<usize, StorageError> {
        let deleted = self.conn.execute("DELETE FROM sessions", [])?;
        Ok(deleted)
    }

    /// Removes all administrator accounts and active sessions so first-run setup can recreate them.
    pub fn reset_all_users_and_sessions(&self) -> Result<(usize, usize), StorageError> {
        let sessions_deleted = self.conn.execute("DELETE FROM sessions", [])?;
        let users_deleted = self.conn.execute("DELETE FROM users", [])?;
        Ok((users_deleted, sessions_deleted))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ProgramStep, ScheduleCadence, StartTrigger};

    #[test]
    fn crud_zones_programs_settings_and_analytics() {
        let store = Store::open_in_memory().expect("in-memory store should initialize");
        let zones = store.ensure_default_zones(8).expect("seed 8 zones");
        assert_eq!(zones.len(), 8);

        let mut z1 = zones[0].clone();
        z1.name = "Front Lawn".into();
        z1.max_runtime_secs = 1800;
        store.upsert_zone(&z1).unwrap();
        assert_eq!(store.list_zones().unwrap()[0].name, "Front Lawn");

        let prog = store
            .create_program(&Program {
                id: 0,
                name: "Morning".into(),
                enabled: true,
                cadence: ScheduleCadence::Weekly {
                    days_mask: 0b1010101,
                },
                start: StartTrigger::SunriseOffset {
                    offset_minutes: -15,
                },
                cycle_soak: None,
                use_weather: true,
                steps: vec![ProgramStep {
                    zone_id: ZoneId(1),
                    duration_secs: 600,
                }],
            })
            .unwrap();
        assert_eq!(store.list_programs().unwrap().len(), 1);
        assert!(store.delete_program(prog.id).unwrap());

        let now = Utc::now();
        store
            .insert_run_log(&RunLogEntry {
                id: 0,
                zone_id: ZoneId(1),
                zone_name: "Front Lawn".into(),
                started_at: now - chrono::Duration::seconds(300),
                ended_at: now,
                duration_secs: 300,
                flow_liters: 42.5,
                source: "manual".into(),
            })
            .unwrap();

        let summary = store.analytics_summary(7).unwrap();
        assert_eq!(summary.total_runs, 1);
        assert_eq!(summary.total_duration_secs, 300);
        assert!((summary.total_liters - 42.5).abs() < 0.01);
    }

    #[test]
    fn migrates_legacy_schema_without_new_columns() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE zones (
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                role TEXT NOT NULL DEFAULT 'standard',
                group_id INTEGER NOT NULL DEFAULT 0,
                max_runtime_secs INTEGER NOT NULL DEFAULT 3600,
                master_on_offset_secs INTEGER NOT NULL DEFAULT 0,
                master_off_offset_secs INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE run_log (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                zone_id INTEGER NOT NULL,
                started_at TEXT NOT NULL,
                ended_at TEXT,
                duration_secs INTEGER NOT NULL,
                flow_liters REAL,
                source TEXT NOT NULL
            );
            "#,
        )
        .unwrap();

        let store = Store { conn };
        store
            .migrate()
            .expect("migration must succeed on legacy schema");
        let zones = store
            .ensure_default_zones(8)
            .expect("seed zones after migration");
        assert_eq!(zones.len(), 8);
    }

    #[test]
    fn password_update_and_admin_reset() {
        let store = Store::open_in_memory().unwrap();
        let uid = store.create_user("admin", "hash-v1").unwrap();
        store
            .create_session("tok1", uid, Utc::now() + chrono::Duration::days(1))
            .unwrap();
        assert!(store.validate_session("tok1").unwrap().is_some());

        assert!(store.update_user_password("admin", "hash-v2").unwrap());
        assert_eq!(
            store
                .find_user_by_username("admin")
                .unwrap()
                .unwrap()
                .password_hash,
            "hash-v2"
        );
        assert_eq!(store.delete_all_sessions().unwrap(), 1);
        assert!(store.validate_session("tok1").unwrap().is_none());

        let (users_del, _) = store.reset_all_users_and_sessions().unwrap();
        assert_eq!(users_del, 1);
        assert!(!store.has_any_user().unwrap());
    }
}

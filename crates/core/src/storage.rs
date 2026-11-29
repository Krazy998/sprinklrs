use std::path::Path;

use rusqlite::Connection;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
}

/// SQLite-backed persistence configured with WAL mode and strict foreign keys.
pub struct Store {
    conn: Connection,
}

impl Store {
    /// Opens (or creates) the SQLite database at `path` and applies initial schema migrations.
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
                master_off_offset_secs INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS run_log (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                zone_id INTEGER NOT NULL,
                started_at TEXT NOT NULL,
                ended_at TEXT,
                duration_secs INTEGER NOT NULL,
                flow_liters REAL,
                source TEXT NOT NULL,
                FOREIGN KEY (zone_id) REFERENCES zones(id)
            );
            "#,
        )?;
        Ok(())
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initializes_in_memory_schema() {
        let store = Store::open_in_memory().expect("in-memory store should initialize");
        let count: i64 = store
            .connection()
            .query_row("SELECT COUNT(*) FROM zones", [], |r| r.get(0))
            .expect("zones table should exist");
        assert_eq!(count, 0);
    }
}

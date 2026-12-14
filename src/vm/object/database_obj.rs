use std::sync::Arc;
use parking_lot::{RwLock, Mutex};
use std::collections::HashMap;
use crate::vm::value::Value;
use parking_lot::MappedMutexGuard;
use rusqlite::{Connection, OpenFlags};
use std::time::Duration;

pub(crate) const DEFAULT_BUSY_TIMEOUT_MS: i64 = 5000;

pub(crate) struct DatabaseOptions {
    pub(crate) path: String,
    pub(crate) readonly: bool,
    pub(crate) timeout: Duration,
    pub(crate) preload: Vec<String>,
}

enum ConnectionState {
    Pending,
    Open(Connection),
    Closed,
}

pub struct DatabaseConnection {
    options: DatabaseOptions,
    state: Mutex<ConnectionState>,
}

impl DatabaseConnection {
    pub(crate) fn new(options: DatabaseOptions) -> Self {
        Self { options, state: Mutex::new(ConnectionState::Pending) }
    }

    pub(crate) fn open(&self) -> Result<MappedMutexGuard<'_, Connection>, String> {
        let mut state = self.state.lock();
        match &*state {
            ConnectionState::Closed => return Err("R401: database connection is closed".into()),
            ConnectionState::Pending => {
                let connection = self.connect().map_err(|error| format!(
                    "R401: Failed to open database {}: {error}", self.options.path,
                ))?;
                *state = ConnectionState::Open(connection);
            }
            ConnectionState::Open(_) => {}
        }
        Ok(parking_lot::MutexGuard::map(state, |state| match state {
            ConnectionState::Open(connection) => connection,
            _ => unreachable!(),
        }))
    }

    fn connect(&self) -> rusqlite::Result<Connection> {
        let flags = if self.options.readonly {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        } else {
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
        } | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let connection = Connection::open_with_flags(&self.options.path, flags)?;
        connection.busy_timeout(self.options.timeout)?;
        connection.execute_batch("PRAGMA foreign_keys = ON")?;
        for name in &self.options.preload {
            let exists: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1))", [name], |row| row.get(0),
            )?;
            if !exists {
                return Err(rusqlite::Error::InvalidParameterName(name.clone()));
            }
        }
        Ok(connection)
    }

    pub(crate) fn is_open(&self) -> bool {
        matches!(*self.state.lock(), ConnectionState::Open(_))
    }

    pub(crate) fn close(&self) {
        *self.state.lock() = ConnectionState::Closed;
    }
}

pub struct DatabaseObj {
    pub conn: Arc<DatabaseConnection>,
    pub engine: String,
    pub path: String,
    pub tables: Arc<RwLock<HashMap<String, Value>>>,
}

impl Drop for DatabaseObj {
    fn drop(&mut self) {
        let tables = self.tables.read();
        for (_, val) in tables.iter() {
            unsafe { val.dec_ref(); }
        }
    }
}

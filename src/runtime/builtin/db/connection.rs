use std::path::{Component, Path};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::RwLock;
use crate::vm::core::vm::OpResult;
use crate::vm::object::DatabaseObj;
use crate::vm::object::database_obj::{DatabaseConnection, DatabaseOptions};
use crate::vm::opcode::MethodKind;
use crate::vm::value::Value;
use crate::vm::Executor;

impl Executor {
    pub(crate) fn database_value(&mut self, engine: Value, path: Value, options: &[Value], ip: usize) -> Result<Value, OpResult> {
        if !engine.is_string() || engine.to_string() != "sqlite" || !path.is_string() {
            return Err(self.raise_runtime_error("R401: database requires SQLite engine and a string path".into(), ip));
        }
        let path = path.to_string();
        if path.contains("..") || Path::new(&path).components().any(|part|
            matches!(part, Component::Prefix(_) | Component::RootDir | Component::ParentDir))
        {
            return Err(self.raise_runtime_fatal(format!("Security violation - illegal DB path access: {path}"), ip));
        }
        let [readonly, timeout, preload @ ..] = options else {
            return Err(self.raise_runtime_error("R401: missing database options".into(), ip));
        };
        if !readonly.is_bool() || !timeout.is_int() || !(0..=i64::from(i32::MAX)).contains(&timeout.as_i64())
            || preload.iter().any(|value| !value.is_string())
        {
            return Err(self.raise_runtime_error("R401: invalid database options".into(), ip));
        }
        let configuration = DatabaseOptions {
            path: path.clone(),
            readonly: readonly.as_bool(),
            timeout: Duration::from_millis(timeout.as_i64() as u64),
            preload: preload.iter().map(Value::to_string).collect(),
        };
        Ok(Value::from_database(Arc::new(DatabaseObj {
            conn: Arc::new(DatabaseConnection::new(configuration)),
            engine: "sqlite".to_owned(),
            path,
            tables: Arc::new(RwLock::new(std::collections::HashMap::new())),
        })))
    }

    pub fn handle_database_maintenance(&mut self, dst: u8, db: Arc<DatabaseObj>, kind: MethodKind, ip: usize, locals: &mut [Value]) -> OpResult {
        let result = match kind {
            MethodKind::IsOpen => db.conn.is_open(),
            MethodKind::Sync => {
                let connection = match db.conn.open() {
                    Ok(connection) => connection,
                    Err(error) => return self.raise_runtime_error(error, ip),
                };
                if let Err(error) = connection.execute_batch("PRAGMA wal_checkpoint(PASSIVE)") {
                    return self.raise_runtime_error(format!("R406: database sync failed: {error}"), ip);
                }
                true
            }
            _ => {
                db.conn.close();
                true
            }
        };
        unsafe { locals[dst as usize].dec_ref(); }
        locals[dst as usize] = Value::from_bool(result);
        OpResult::Continue
    }
}

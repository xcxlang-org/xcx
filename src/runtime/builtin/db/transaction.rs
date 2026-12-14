use std::sync::Arc;
use crate::vm::value::Value;
use crate::vm::core::vm::OpResult;
use crate::vm::object::DatabaseObj;
use crate::vm::opcode::MethodKind;
use crate::vm::Executor;

impl Executor {
    pub fn handle_database_transaction(&mut self, dst: u8, db_rc: Arc<DatabaseObj>, kind: MethodKind, ip: usize, locals: &mut [Value]) -> OpResult {
        let sql = match kind {
            MethodKind::Begin => "BEGIN TRANSACTION",
            MethodKind::Commit => "COMMIT",
            MethodKind::Rollback => "ROLLBACK",
            _ => {
                return self.raise_runtime_error(format!("Method {:?} not supported for Database transaction", kind), ip);
            }
        };
        let ok = match db_rc.conn.open() {
            Ok(connection) => connection.execute(sql, []).is_ok(),
            Err(error) => return self.raise_runtime_error(error, ip),
        };
        let res = Value::from_bool(ok);
        unsafe { locals[dst as usize].dec_ref(); }
        locals[dst as usize] = res;
        OpResult::Continue
    }
}

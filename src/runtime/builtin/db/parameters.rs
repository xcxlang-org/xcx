use crate::vm::object::JsonVal;
use crate::vm::value::Value;
use rusqlite::types::Value as SqlValue;

pub fn bind(value: &Value) -> Result<Vec<SqlValue>, String> {
    if value.is_bool_array() {
        let array = value.as_bool_array();
        return Ok(array.read().data.iter()
            .map(|item| SqlValue::Integer(i64::from(*item != 0))).collect());
    }
    if value.is_array() {
        let array = value.as_array();
        return array.read().elements.iter().enumerate().map(|(index, item)| {
            if item.is_int() || item.is_float() || item.is_bool() || item.is_string() || item.is_date() || item.is_null() {
                Ok(item.to_sql_value())
            } else {
                Err(format!("R403: SQL parameter {} must be a scalar or null", index + 1))
            }
        }).collect();
    }
    if value.is_json() {
        let json = value.as_json();
        if let JsonVal::Array(array) = &json.root {
            return array.read().iter().enumerate().map(|(index, item)| match item {
                JsonVal::Null => Ok(SqlValue::Null),
                JsonVal::Bool(value) => Ok(SqlValue::Integer(i64::from(*value))),
                JsonVal::Int(value) => Ok(SqlValue::Integer(*value)),
                JsonVal::Float(value) => Ok(SqlValue::Real(*value)),
                JsonVal::String(value) => Ok(SqlValue::Text(String::from_utf8_lossy(&value.data).into_owned())),
                JsonVal::Array(_) | JsonVal::Object(_) => Err(format!("R403: SQL parameter {} must be a scalar or null", index + 1)),
            }).collect();
        }
    }
    Err("R403: SQL parameters must be a native array or a JSON array".to_string())
}

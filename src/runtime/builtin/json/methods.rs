use std::sync::Arc;

use crate::vm::core::vm::{VM, OpResult};
use crate::vm::core::executor::Executor;
use crate::vm::opcode::MethodKind;
use crate::vm::value::{Value};
use parking_lot::RwLock;
use crate::vm::object::{JsonObj, StringObj, ArrayObj};
use crate::vm::utils::json::value_to_json;

impl Executor {
    pub fn handle_json_method(
        &mut self,
        dst: u8,
        json_rc: Arc<JsonObj>,
        kind: MethodKind,
        args: &[Value],
        _names: Option<&[String]>,
        ip: usize,
        locals: &mut [Value],
        _vm_arc: &Arc<VM>,
    ) -> OpResult {
        match kind {
            MethodKind::Get => {
                if args[0].is_int() {
                    if let crate::vm::object::JsonVal::Array(a) = &json_rc.root {
                        let idx = args[0].as_i64();
                        if idx >= 0 {
                            let idx_u = idx as usize;
                            let a_read = unsafe { &*(*a).data_ptr() };
                            if idx_u < a_read.len() {
                                let val = crate::vm::utils::json_val_to_value(&a_read[idx_u]);
                                unsafe { locals[dst as usize].dec_ref(); }
                                locals[dst as usize] = val;
                            } else {
                                unsafe { locals[dst as usize].dec_ref(); }
                                locals[dst as usize] = Value::from_bool(false);
                            }
                        } else {
                            unsafe { locals[dst as usize].dec_ref(); }
                            locals[dst as usize] = Value::from_bool(false);
                        }
                        return OpResult::Continue;
                    }
                }
                let path_borrow = unsafe { args[0].as_str_borrow() };
                let path_temp;
                let path = match path_borrow {
                    Some(s) => s,
                    None => {
                        path_temp = args[0].to_string();
                        &path_temp
                    }
                };
                let is_simple = !path.is_empty() && path.bytes().all(|b| b != b'.' && b != b'[' && b != b']' && b != b'/');
                if is_simple {
                    match &json_rc.root {
                        crate::vm::object::JsonVal::Object(o) => {
                            let o_read = unsafe { &*(*o).data_ptr() };
                            if let Some((_, v)) = o_read.iter().find(|(k, _)| k.as_str() == path) {
                                let val = crate::vm::utils::json_val_to_value(v);
                                unsafe { locals[dst as usize].dec_ref(); }
                                locals[dst as usize] = val;
                            } else {
                                unsafe { locals[dst as usize].dec_ref(); }
                                locals[dst as usize] = Value::from_bool(false);
                            }
                        }
                        crate::vm::object::JsonVal::Array(a) => {
                            if let Ok(idx) = path.parse::<usize>() {
                                let a_read = unsafe { &*(*a).data_ptr() };
                                if idx < a_read.len() {
                                    let val = crate::vm::utils::json_val_to_value(&a_read[idx]);
                                    unsafe { locals[dst as usize].dec_ref(); }
                                    locals[dst as usize] = val;
                                } else {
                                    unsafe { locals[dst as usize].dec_ref(); }
                                    locals[dst as usize] = Value::from_bool(false);
                                }
                            } else {
                                unsafe { locals[dst as usize].dec_ref(); }
                                locals[dst as usize] = Value::from_bool(false);
                            }
                        }
                        _ => {
                            unsafe { locals[dst as usize].dec_ref(); }
                            locals[dst as usize] = Value::from_bool(false);
                        }
                    }
                    return OpResult::Continue;
                }
                let pointer = crate::runtime::builtin::json::access::normalize_json_path(path);
                if let Some(v) = json_rc.root.pointer(&pointer) {
                    let val = crate::vm::utils::json_val_to_value(&v);
                    unsafe { locals[dst as usize].dec_ref(); }
                    locals[dst as usize] = val;
                } else {
                    unsafe { locals[dst as usize].dec_ref(); }
                    locals[dst as usize] = Value::from_bool(false);
                }
            }
            MethodKind::Set => {
                let path_borrow = unsafe { args[0].as_str_borrow() };
                let path_temp;
                let path = match path_borrow {
                    Some(s) => s,
                    None => {
                        path_temp = args[0].to_string();
                        &path_temp
                    }
                };
                let val = args[1];
                let is_simple = !path.starts_with('/') && !path.contains('.') && !path.contains('[') && !path.contains(']');
                let json_ptr = Arc::as_ptr(&json_rc) as *mut JsonObj;
                unsafe {
                    if is_simple {
                        if let crate::vm::object::JsonVal::Object(o) = &mut (*json_ptr).root {
                            let mut obj = o.write();
                            if let Some(pos) = obj.iter().position(|(k, _)| k.as_str() == path) {
                                obj[pos].1 = value_to_json(&val);
                            } else {
                                obj.push((std::sync::Arc::new(path.to_string()), value_to_json(&val)));
                            }
                        }
                    } else {
                        let mut root_copy = (*json_ptr).root.clone();
                        crate::vm::utils::set_json_value_at_path(&mut root_copy, path, value_to_json(&val));
                        (*json_ptr).root = root_copy;
                    }
                }
                let res = Value::from_json(json_rc);
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::Delete => {
                let path_borrow = unsafe { args[0].as_str_borrow() };
                let path_temp;
                let path = match path_borrow {
                    Some(s) => s,
                    None => {
                        path_temp = args[0].to_string();
                        &path_temp
                    }
                };
                let is_simple = !path.starts_with('/') && !path.contains('.') && !path.contains('[') && !path.contains(']');
                let json_ptr = Arc::as_ptr(&json_rc) as *mut JsonObj;
                let removed = unsafe {
                    if is_simple {
                        if let crate::vm::object::JsonVal::Object(o) = &mut (*json_ptr).root {
                            let mut obj = o.write();
                            if let Some(pos) = obj.iter().position(|(k, _)| k.as_str() == path) {
                                obj.remove(pos);
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    } else {
                        let mut root_copy = (*json_ptr).root.clone();
                        let removed = crate::vm::utils::remove_json_path(&mut root_copy, path);
                        if removed {
                            (*json_ptr).root = root_copy;
                        }
                        removed
                    }
                };
                let res = Value::from_bool(removed);
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::ToStr => {
                let capacity = match &json_rc.root {
                    crate::vm::object::JsonVal::Array(a) => a.read().len() * 64,
                    crate::vm::object::JsonVal::Object(o) => o.read().len() * 64,
                    _ => 1024,
                };
                let mut buf = String::with_capacity(capacity.max(4096));
                json_rc.root.to_string_buf(&mut buf);
                let string_obj = Arc::new(StringObj::new(buf.into_bytes()));
                let res = Value::from_string(string_obj);
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::Show => {
                let capacity = match &json_rc.root {
                    crate::vm::object::JsonVal::Array(a) => a.read().len() * 64,
                    crate::vm::object::JsonVal::Object(o) => o.read().len() * 64,
                    _ => 1024,
                };
                let mut buf = String::with_capacity(capacity.max(4096));
                json_rc.root.to_string_buf(&mut buf);
                println!("{}", buf);
                let res = Value::from_bool(true);
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::Inject => {
                let ok = if args.len() == 2 {
                    if args[0].is_map() && args[1].is_table() {
                        self.native_inject_table(&args[1], Value::from_json(json_rc.clone()), &args[0]);
                        true
                    } else { false }
                } else if args.len() == 3 {
                    if args[0].is_string() && args[1].is_map() && args[2].is_table() {
                        let path = args[0].to_string();
                        let ok = if let Some(sub_val) = crate::runtime::builtin::json::access::get_path_value_xcx(Value::from_json(json_rc.clone()), &path) {
                            self.native_inject_table(&args[2], sub_val, &args[1]);
                            true
                        } else {
                            false
                        };
                        ok
                    } else { false }
                } else { false };
                let res = Value::from_bool(ok);
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::Push => {
                let val = args[0];
                let json_ptr = Arc::as_ptr(&json_rc) as *mut JsonObj;
                unsafe {
                    if let crate::vm::object::JsonVal::Array(a) = &mut (*json_ptr).root {
                        let mut arr = a.write();
                        arr.push(value_to_json(&val));
                        let res = Value::from_bool(true);
                        locals[dst as usize].dec_ref();
                        locals[dst as usize] = res;
                    } else {
                        return self.raise_runtime_error("R306: Invalid root object for push".to_string(), ip);
                    }
                }
            }

            MethodKind::First => {
                if let crate::vm::object::JsonVal::Array(a) = &json_rc.root {
                    let arr = a.read();
                    if arr.is_empty() {
                        return self.raise_runtime_error("HALT.ERROR: JSON array is empty on .first()".to_string(), ip);
                    } else {
                        let res = crate::vm::utils::json::json_val_to_value(&arr[0]);
                        unsafe { locals[dst as usize].dec_ref(); }
                        locals[dst as usize] = res;
                    }
                } else {
                    return self.raise_runtime_error("HALT.ERROR: .first() called on non-array JSON".to_string(), ip);
                }
            }
            MethodKind::Exists | MethodKind::Has | MethodKind::Contains => {
                let path_borrow = unsafe { args[0].as_str_borrow() };
                let path_temp;
                let path = match path_borrow {
                    Some(s) => s,
                    None => {
                        path_temp = args[0].to_string();
                        &path_temp
                    }
                };
                let is_simple = !path.is_empty() && path.bytes().all(|b| b != b'.' && b != b'[' && b != b']' && b != b'/');
                let exists = if is_simple {
                    match &json_rc.root {
                        crate::vm::object::JsonVal::Object(o) => {
                            let o_read = unsafe { &*(*o).data_ptr() };
                            o_read.iter().any(|(k, _)| k.as_str() == path)
                        }
                        crate::vm::object::JsonVal::Array(a) => {
                            if let Ok(idx) = path.parse::<usize>() {
                                idx < unsafe { &*(*a).data_ptr() }.len()
                            } else {
                                false
                            }
                        }
                        _ => false,
                    }
                } else {
                    let pointer = crate::runtime::builtin::json::access::normalize_json_path(path);
                    json_rc.root.pointer(&pointer).is_some()
                };
                let res = Value::from_bool(exists);
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::Keys => {
                if !matches!(&json_rc.root, crate::vm::object::JsonVal::Object(_)) {
                    return self.raise_runtime_error(
                        "R308: '.keys()' cannot be called on a json scalar value".to_string(),
                        ip,
                    );
                }
                let obj = match &json_rc.root { crate::vm::object::JsonVal::Object(o) => o, _ => unreachable!() };
                let obj_read = unsafe { &*(*obj).data_ptr() };
                let keys: Vec<Value> = obj_read
                    .iter()
                    .map(|(k, _)| Value::from_string(Arc::new(StringObj::new(k.as_bytes().to_vec()))))
                    .collect();
                let res = Value::from_array(Arc::new(RwLock::new(ArrayObj::new(keys))));
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::Len | MethodKind::Count | MethodKind::Size => {
                let len = match &json_rc.root {
                    crate::vm::object::JsonVal::Array(a) => unsafe { &*(*a).data_ptr() }.len(),
                    crate::vm::object::JsonVal::Object(o) => unsafe { &*(*o).data_ptr() }.len(),

                    _ => {
                        return self.raise_runtime_error(
                            "R308: '.size()' cannot be called on a json scalar value".to_string(),
                            ip,
                        );
                    }
                };
                let res = Value::from_i64(len as i64);
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            _ => {
                return self.raise_runtime_error(format!("Method {:?} not supported for JSON", kind), ip);
            }
        }
        OpResult::Continue
    }

    pub fn handle_json_custom(
        &mut self,
        dst: u8,
        json_rc: Arc<JsonObj>,
        method_name_bytes: &[u8],
        args: &[Value],
        _ip: usize,
        locals: &mut [Value],
        _vm_arc: &Arc<VM>,
    ) -> OpResult {
        let path_borrow = std::str::from_utf8(method_name_bytes).ok();
        let path_temp;
        let path = match path_borrow {
            Some(s) => s,
            None => {
                path_temp = String::from_utf8_lossy(method_name_bytes).into_owned();
                &path_temp
            }
        };
        if args.is_empty() {
            let is_simple = !path.contains('.') && !path.contains('[') && !path.contains(']') && !path.contains('/') && !path.is_empty();
            let mut found_val = None;
            if is_simple {
                match &json_rc.root {
                    crate::vm::object::JsonVal::Object(o) => {
                        let o_read = unsafe { &*(*o).data_ptr() };
                        if let Some((_, v)) = o_read.iter().find(|(k, _)| k.as_str() == path) {
                            found_val = Some(v.clone());
                        }
                    }
                    crate::vm::object::JsonVal::Array(a) => {
                        if let Ok(idx) = path.parse::<usize>() {
                            let a_read = unsafe { &*(*a).data_ptr() };
                            if idx < a_read.len() {
                                found_val = Some(a_read[idx].clone());
                            }
                        }
                    }
                    _ => {}
                }
            }
            if let Some(ref v) = found_val {
                let val = crate::vm::utils::json_val_to_value(v);
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = val;
            } else if is_simple {
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = Value::from_bool(false);
            } else {
                let pointer = format!("/{}", path);
                if let Some(v) = json_rc.root.pointer(&pointer) {
                    let val = crate::vm::utils::json_val_to_value(&v);
                    unsafe { locals[dst as usize].dec_ref(); }
                    locals[dst as usize] = val;
                } else {
                    unsafe { locals[dst as usize].dec_ref(); }
                    locals[dst as usize] = Value::from_bool(false);
                }
            }
        } else {
            let val = args[0];
            let json_ptr = Arc::as_ptr(&json_rc) as *mut JsonObj;
            unsafe {
                let mut root_copy = (*json_ptr).root.clone();
                crate::vm::utils::set_json_value_at_path(&mut root_copy, path, value_to_json(&val));
                (*json_ptr).root = root_copy;
            }
            let res = Value::from_bool(true);
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = res;
        }
        OpResult::Continue
    }
}

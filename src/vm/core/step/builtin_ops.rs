use std::sync::Arc;
use std::sync::atomic::Ordering;
use crate::vm::value::Value;
use crate::vm::opcode::OpCode;
use crate::vm::core::vm::{VM, OpResult};
use crate::vm::core::executor::Executor;
use crate::vm::object::StringObj;

pub fn handle<'a>(
    exec: &mut Executor,
    op: OpCode,
    locals: &mut [Value],
    vm_arc: &'a Arc<VM>,
    ip: usize,
) -> Option<OpResult> {
    match op {
        OpCode::StoreRead { dst, base } => Some(crate::runtime::builtin::store::read(dst, base, locals, ip)),
        OpCode::StoreWrite { dst, base } => Some(crate::runtime::builtin::store::write(dst, base, locals, ip)),
        OpCode::StoreAppend { dst, base } => Some(crate::runtime::builtin::store::append(dst, base, locals, ip)),
        OpCode::StoreExists { dst, base } => Some(crate::runtime::builtin::store::exists(dst, base, locals, ip)),
        OpCode::StoreDelete { dst, base } => Some(crate::runtime::builtin::store::delete(dst, base, locals, ip)),
        OpCode::StoreList { dst, base } => Some(crate::runtime::builtin::store::list(dst, base, locals, ip)),
        OpCode::StoreIsDir { dst, base } => Some(crate::runtime::builtin::store::is_dir(dst, base, locals, ip)),
        OpCode::StoreSize { dst, base } => Some(crate::runtime::builtin::store::size(dst, base, locals, ip)),
        OpCode::StoreMkdir { dst, base } => Some(crate::runtime::builtin::store::mkdir(dst, base, locals, ip)),
        OpCode::StoreGlob { dst, base } => Some(crate::runtime::builtin::store::glob(dst, base, locals, ip)),
        OpCode::StoreZip { dst, base } => Some(crate::runtime::builtin::store::zip(dst, base, locals, ip)),
        OpCode::StoreZipFiles { dst, paths, target } => Some(crate::runtime::builtin::store::zip_files::execute(dst, paths, target, locals, ip)),
        OpCode::StoreUnzip { dst, base } => Some(crate::runtime::builtin::store::unzip(dst, base, locals, ip)),

        OpCode::DatabaseInit { dst, engine_src, path_src, options_base_reg, table_count } => {
            let start = options_base_reg as usize;
            let engine = locals[engine_src as usize];
            let path = locals[path_src as usize];
            let database = exec.database_value(engine, path, &locals[start..start + 2 + table_count as usize], ip);
            Some(match database {
                Ok(database) => {
                    unsafe { locals[dst as usize].dec_ref(); }
                    locals[dst as usize] = database;
                    OpResult::Continue
                }
                Err(result) => result,
            })
        }

        OpCode::EnvGet { dst, src } => {
            let key = locals[src as usize].to_string();
            match std::env::var(&key) {
                Ok(val) => {
                    let res = Value::from_string(Arc::new(StringObj::new(val.into_bytes())));
                    unsafe { locals[dst as usize].dec_ref(); }
                    locals[dst as usize] = res;
                    Some(OpResult::Continue)
                }
                Err(_) => Some(exec.raise_runtime_error(
                    format!("HALT.ERROR: environment variable '{}' is not set", key),
                    ip,
                )),
            }
        }
        OpCode::EnvArgs { dst } => {
            let res = vm_arc.arguments_value();
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = res;
            Some(OpResult::Continue)
        }

        OpCode::JsonBindLocal { dst, json_src, path_src } => {
            let json = locals[json_src as usize];
            let path_val = locals[path_src as usize];
            let path_borrow = unsafe { path_val.as_str_borrow() };
            let path_temp;
            let path = match path_borrow {
                Some(s) => s,
                None => { path_temp = path_val.to_string(); &path_temp }
            };
            let is_simple = !path.is_empty()
                && path.bytes().all(|b| b != b'.' && b != b'[' && b != b']' && b != b'/');
            let result = if is_simple && json.is_json() {
                let json_rc = json.as_json();
                match &json_rc.root {
                    crate::vm::object::JsonVal::Object(o) => {
                        let o_read = unsafe { &*(*o).data_ptr() };
                        o_read.iter()
                            .find(|(k, _)| k.as_str() == path)
                            .map(|(_, v)| crate::vm::utils::json::json_val_to_value(v))
                    }
                    _ => crate::runtime::builtin::json::access::get_path_value_xcx(json, path),
                }
            } else {
                crate::runtime::builtin::json::access::get_path_value_xcx(json, path)
            };
            if let Some(val) = result {
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = val;
                Some(OpResult::Continue)
            } else {
                Some(exec.raise_runtime_error(format!("R404: JSON path '{}' not found for .bind()", path), ip))
            }
        }
        OpCode::JsonBind { idx, json_src, path_src } => {
            let json = locals[json_src as usize];
            let path = locals[path_src as usize].to_string();
            if let Some(val) = crate::runtime::builtin::json::access::get_path_value_xcx(json, &path) {
                vm_arc.set_global(idx as usize, val);
                Some(OpResult::Continue)
            } else {
                Some(exec.raise_runtime_error(format!("R404: JSON path '{}' not found for .bind()", path), ip))
            }
        }
        OpCode::JsonInjectLocal { table_reg, json_src, mapping_src } => {
            let table = locals[table_reg as usize];
            let json = locals[json_src as usize];
            let mapping = locals[mapping_src as usize];
            unsafe { table.inc_ref(); json.inc_ref(); mapping.inc_ref(); }
            Some(crate::runtime::builtin::json::inject::json_inject_table_impl(exec, table, json, mapping))
        }
        OpCode::JsonInject { table_idx, json_src, mapping_src } => {
            let table = vm_arc.get_global(table_idx as usize);
            let json = locals[json_src as usize];
            let mapping = locals[mapping_src as usize];
            unsafe { table.inc_ref(); json.inc_ref(); mapping.inc_ref(); }
            Some(crate::runtime::builtin::json::inject::json_inject_table_impl(exec, table, json, mapping))
        }
        OpCode::JsonFastGetPush { json_src, path_src, val_src } => {
            let json = locals[json_src as usize];
            let val = locals[val_src as usize];
            if !json.is_json() {
                exec.raise_runtime_error("R306: Invalid root object for push".to_string(), 0);
                return Some(OpResult::Halt);
            }
            let path_borrow = unsafe { locals[path_src as usize].as_str_borrow() };
            let path_temp;
            let path_str = match path_borrow {
                Some(s) => s,
                None => { path_temp = locals[path_src as usize].to_string(); &path_temp }
            };
            
            let json_ptr = json.unpack_ptr::<crate::vm::object::JsonObj>() as *mut crate::vm::object::JsonObj;
            
            let is_simple = path_str.bytes().all(|b| b != b'/' && b != b'.' && b != b'[' && b != b']');
            unsafe {
                if is_simple {
                    if let crate::vm::object::JsonVal::Object(o) = &mut (*json_ptr).root {
                        let o_write = &mut *(*o).data_ptr();
                        if let Some(pos) = o_write.iter().position(|(k, _)| k.as_str() == path_str) {
                            if let crate::vm::object::JsonVal::Array(a) = &mut o_write[pos].1 {
                                let arr = &mut *(*a).data_ptr();
                                arr.push(crate::vm::utils::json::value_to_json(&val));
                                return Some(OpResult::Continue);
                            }
                        }
                    }
                } else {
                    let mut root_copy = (*json_ptr).root.clone();
                    let pushed = crate::vm::utils::push_json_value_at_path(&mut root_copy, path_str, crate::vm::utils::json::value_to_json(&val));
                    if pushed {
                        (*json_ptr).root = root_copy;
                        return Some(OpResult::Continue);
                    }
                }
            }
            exec.raise_runtime_error("R306: push target is not an array".to_string(), 0);
            Some(OpResult::Halt)
        }

        OpCode::TerminalClear { dst } => {
            let res = crate::runtime::builtin::io::clear();
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = Value::from_bool(true);
            Some(res)
        }
        OpCode::TerminalRaw { dst } => {
            let res = crate::runtime::builtin::io::raw_mode(exec, ip);
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = Value::from_bool(true);
            Some(res)
        }
        OpCode::TerminalNormal { dst } => {
            let res = crate::runtime::builtin::io::normal_mode(exec, ip);
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = Value::from_bool(true);
            Some(res)
        }
        OpCode::TerminalCursor { dst, on } => {
            let res = crate::runtime::builtin::io::cursor(on);
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = Value::from_bool(true);
            Some(res)
        }
        OpCode::TerminalMove { dst, x_src, y_src } => {
            let res = crate::runtime::builtin::io::move_cursor(exec, x_src, y_src, locals, ip);
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = Value::from_bool(true);
            Some(res)
        }
        OpCode::TerminalExit { dst } => {
            let res = crate::runtime::builtin::io::exit();
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = Value::from_bool(true);
            Some(res)
        }
        OpCode::TerminalRun { dst, cmd_src } => {
            let cmd = locals[cmd_src as usize].to_string();
            let output = crate::runtime::builtin::io::execute_run(&cmd);
            let res = match output {
                Ok(o) => {
                    if o.status.success() {
                        if o.stdout.is_empty() {
                            Value::from_bool(true)
                        } else {
                            Value::from_string(Arc::new(StringObj::new(o.stdout)))
                        }
                    } else {
                        Value::from_bool(false)
                    }
                }
                Err(_) => Value::from_bool(false),
            };
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = res;
            Some(OpResult::Continue)
        }


        OpCode::TerminalWrite { dst, src } => {
            let _s = locals[src as usize].to_string();
            crate::runtime::builtin::io::write_buffered(&_s);
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = Value::from_bool(true);
            Some(OpResult::Continue)
        }

        OpCode::Print { src } => {
            let _s = locals[src as usize].to_string();
            crate::runtime::builtin::io::write_line_buffered(&_s);
            Some(OpResult::Continue)
        }
        OpCode::Input { dst, ty } => Some(crate::runtime::builtin::io::input(dst, ty, locals, exec)),
        OpCode::InputKey { dst } => Some(crate::runtime::builtin::io::input::read_key(dst, locals, exec)),
        OpCode::InputKeyWait { dst } => Some(crate::runtime::builtin::io::input::wait_key(dst, locals, exec)),
        OpCode::InputReady { dst } => Some(crate::runtime::builtin::io::input::is_ready(dst, locals)),

        OpCode::CryptoHash { dst, pass_src, alg_src } => Some(crate::runtime::builtin::crypto::hash(dst, pass_src, alg_src, locals)),
        OpCode::CryptoVerify { dst, pass_src, hash_src, alg_src } => Some(crate::runtime::builtin::crypto::verify(dst, pass_src, hash_src, alg_src, locals)),
        OpCode::CryptoToken { dst, len_src } => Some(crate::runtime::builtin::crypto::token(dst, len_src, locals)),

        OpCode::HttpCall { dst, method_idx, url_src, body_src } => {
            let constants = exec.ctx.constants.clone();
            Some(crate::runtime::builtin::net::call(dst, method_idx, url_src, body_src, locals, &constants))
        }
        OpCode::HttpServe { func_idx, port_src, host_src, workers_src, max_body_src, routes_src, hooks_src } => {
            Some(crate::runtime::builtin::net::serve(func_idx, port_src, host_src, workers_src, max_body_src, routes_src, hooks_src, locals, &exec.ctx, vm_arc))
        }
        OpCode::HttpRespond { dst, status_src, body_src, headers_src } => {
            Some(crate::runtime::builtin::net::respond(dst, status_src, body_src, headers_src, locals, exec.ctx.http_req.clone()))
        }
        OpCode::HttpRequest { dst, arg_src } => Some(crate::runtime::builtin::net::request(dst, arg_src, locals, None)),

        OpCode::MailInit { dst, base, fields, declaration } => {
            let values = &locals[base as usize..base as usize + crate::mail::contract::MAIL_FIELD_COUNT];
            match crate::runtime::builtin::mail::config::create(declaration, fields, values, vm_arc.mail_resources()) {
                Ok(value) => {
                    unsafe { locals[dst as usize].dec_ref(); }
                    locals[dst as usize] = value;
                    Some(OpResult::Continue)
                }
                Err(error) => Some(exec.raise_runtime_error(error.to_string(), ip)),
            }
        }
        OpCode::MailTemplate { dst, source, data, operation } => {
            match crate::runtime::builtin::mail::evaluate(operation, locals[source as usize], locals[data as usize], vm_arc.mail_resources()) {
                Ok(value) => {
                    unsafe { locals[dst as usize].dec_ref(); }
                    locals[dst as usize] = value;
                    Some(OpResult::Continue)
                }
                Err(error) => Some(exec.raise_runtime_error(error.to_string(), ip)),
            }
        }
        OpCode::MailSend { dst, receiver, base, fields } => {
            let values = &locals[base as usize..base as usize + crate::mail::contract::MESSAGE_FIELD_COUNT];
            match crate::runtime::builtin::mail::service::execute(exec, locals[receiver as usize], values, fields, ip) {
                Ok(value) => {
                    unsafe { value.replace_at(&mut locals[dst as usize]); }
                    Some(OpResult::Continue)
                }
                Err(outcome) => Some(outcome),
            }
        }
        OpCode::JsonParse { dst, src } => {
            let val = locals[src as usize];
            let res = crate::runtime::builtin::json::parse::json_parse_impl(val, ip);
            if exec.halt_pending >= 0 {
                unsafe { res.dec_ref(); }
                Some(OpResult::Halt)
            } else {
                unsafe { res.replace_at(&mut locals[dst as usize]); }
                Some(OpResult::Continue)
            }
        }
        OpCode::DateNow { dst } => {
            let now = chrono::Utc::now().timestamp_millis();
            let res = Value::from_date(now);
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = res;
            Some(OpResult::Continue)
        }
        OpCode::DateFromString { dst, src, fmt_src, has_fmt } => {
            let s_val = locals[src as usize].to_string();
            let has = !locals[has_fmt as usize].is_bool_false();
            let fmt_val = if has { Some(locals[fmt_src as usize].to_string()) } else { None };
            let ts = match crate::runtime::builtin::date::ops::date_string_to_millis(&s_val, fmt_val.as_deref()) {
                Some(ts) => ts,
                None => {
                    return Some(exec.raise_runtime_error(
                        format!("R411: cannot parse date string '{}' against the expected format", s_val),
                        ip,
                    ));
                }
            };
            let res = Value::from_date(ts);
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = res;
            Some(OpResult::Continue)
        }
        OpCode::PerfMs { dst } => {
            let elapsed = vm_arc.start_instant.elapsed().as_millis() as i64;
            let res = Value::from_i64(elapsed);
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = res;
            Some(OpResult::Continue)
        }
        OpCode::PerfUs { dst } => {
            let elapsed = vm_arc.start_instant.elapsed().as_micros() as i64;
            let res = Value::from_i64(elapsed);
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = res;
            Some(OpResult::Continue)
        }
        OpCode::PerfNs { dst } => {
            let elapsed = vm_arc.start_instant.elapsed().as_nanos() as i64;
            let res = Value::from_i64(elapsed);
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = res;
            Some(OpResult::Continue)
        }

        OpCode::HaltAlert { src } => {
            let msg = locals[src as usize].to_string();
            eprintln!("XCX Alert: {}", msg);
            Some(OpResult::Continue)
        }
        OpCode::HaltError { src } => {
            let msg = locals[src as usize].to_string();
            eprintln!("XCX Error: {}", msg);
            exec.halt_state = Some((crate::vm::opcode::chunk::HALT_LEVEL_ERROR, msg));
            exec.halt_pending = crate::vm::opcode::chunk::HALT_LEVEL_ERROR as i64;
            Some(OpResult::Halt)
        }
        OpCode::HaltFatal { src, code_src } => {
            let msg = locals[src as usize].to_string();
            let code = locals[code_src as usize].as_i64();
            exec.raise_fatal_silent(msg, code);
            Some(OpResult::Halt)
        }
        OpCode::LoadHaltPayload { dst } => {
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = match exec.halt_state.as_ref() {
                Some((_, msg)) => Value::from_string(Arc::new(crate::vm::object::StringObj::new(msg.clone().into_bytes()))),
                None => Value::from_bool(false),
            };
            Some(OpResult::Continue)
        }
        OpCode::HaltRecover => {
            exec.halt_state = None;
            exec.halt_pending = -1;
            exec.halt_exit_code = 1;

            if exec.halt_tallied {
                exec.vm.error_count.fetch_sub(1, Ordering::SeqCst);
                exec.halt_tallied = false;
            }
            Some(OpResult::Continue)
        }
        OpCode::HaltTerminate => {
            if let Some((_, msg)) = exec.halt_state.as_ref() {
                if !msg.is_empty() {
                    eprintln!("XCX Fatal: {}", msg);
                }
            }
            if crate::vm::core::vm::request_scope_active() {
                crate::vm::core::vm::note_request_fatal();
                exec.halt_state = None;
                exec.halt_pending = -1;
                exec.halt_exit_code = 1;
                Some(OpResult::Continue)
            } else {
                std::process::exit(exec.halt_exit_code as i32);
            }
        }

        _ => None,
    }
}

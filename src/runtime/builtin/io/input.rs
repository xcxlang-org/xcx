use std::sync::Arc;
use crate::vm::object::StringObj;
use crate::vm::value::Value;
use crate::vm::TypeTag;
use crate::vm::core::vm::OpResult;
use crate::vm::core::executor::Executor;
use crossterm::event::{self, Event, KeyCode, KeyModifiers};

pub fn input(dst: u8, ty: TypeTag, locals: &mut [Value], executor: &mut Executor) -> OpResult {
    if executor.terminal_raw_enabled {
        return read_key(dst, locals, executor);
    }


    if crate::runtime::builtin::io::terminal::OS_RAW_ACTIVE.load(std::sync::atomic::Ordering::Acquire) {
        super::flush_buffered();
        let res = loop {
            match event::read() {
                Ok(Event::Key(ke)) => {
                    if ke.kind == event::KeyEventKind::Release {
                        continue;
                    }
                    let kv = map_key_event_to_value(&ke);
                    if !kv.to_string().is_empty() {
                        break kv;
                    }
                }
                Ok(_) => continue,
                Err(_) => {
                    crate::vm::core::executor::Executor::raise_runtime_error_active("R443: Error: Failed to read input".to_string());
                    return OpResult::Halt;
                }
            }
        };
        unsafe { locals[dst as usize].dec_ref(); }
        locals[dst as usize] = res;
        return OpResult::Continue;
    }

    super::flush_buffered();
    use std::io::BufRead;
    
    let mut line = String::new();
    let stdin = std::io::stdin();
    let _ = stdin.lock().read_line(&mut line);

    let trimmed = line.trim_end_matches(['\n', '\r']);
    
    let val = match ty {
        TypeTag::Int => {
            if trimmed.contains('.') {
                crate::vm::core::executor::Executor::raise_runtime_error_active("R103: Error: Type mismatch - expected integer, got float at input".to_string());
                return OpResult::Halt;
            }
            if let Ok(n) = trimmed.parse::<i64>() {
                Value::from_i64(n)
            } else {
                crate::vm::core::executor::Executor::raise_runtime_error_active(format!("R103: Error: Type mismatch - expected integer, got '{}' at input", trimmed));
                return OpResult::Halt;
            }
        }
        TypeTag::Float => {
            if let Ok(f) = trimmed.parse::<f64>() {
                Value::from_f64(f)
            } else {
                crate::vm::core::executor::Executor::raise_runtime_error_active(format!("R103: Error: Type mismatch - expected float, got '{}' at input", trimmed));
                return OpResult::Halt;
            }
        }
        TypeTag::Bool => {
            if trimmed == "true" {
                Value::from_bool(true)
            } else if trimmed == "false" {
                Value::from_bool(false)
            } else {
                crate::vm::core::executor::Executor::raise_runtime_error_active(format!("R103: Error: Type mismatch - expected boolean, got '{}' at input", trimmed));
                return OpResult::Halt;
            }
        }
        TypeTag::String => {
            Value::from_string(Arc::new(StringObj::new(trimmed.to_string().into_bytes())))
        }
        TypeTag::Unknown => {
            if let Ok(n) = trimmed.parse::<i64>() {
                Value::from_i64(n)
            } else if let Ok(f) = trimmed.parse::<f64>() {
                Value::from_f64(f)
            } else if trimmed == "true" {
                Value::from_bool(true)
            } else if trimmed == "false" {
                Value::from_bool(false)
            } else {
                Value::from_string(Arc::new(StringObj::new(trimmed.to_string().into_bytes())))
            }
        }
        _ => {
            Value::from_string(Arc::new(StringObj::new(trimmed.to_string().into_bytes())))
        }
    };
    
    unsafe { locals[dst as usize].dec_ref(); }
    locals[dst as usize] = val;
    OpResult::Continue
}

pub fn read_key(dst: u8, locals: &mut [Value], executor: &Executor) -> OpResult {
    if !executor.terminal_raw_enabled {
        eprintln!("R442: Alert: input.key() called outside !raw mode");
        unsafe { locals[dst as usize].dec_ref(); }
        locals[dst as usize] = Value::from_string(Arc::new(StringObj::new(vec![])));
        return OpResult::Continue;
    }

    let mut last_key_val = Value::from_string(Arc::new(StringObj::new(vec![])));

    let mut has_event = event::poll(std::time::Duration::from_millis(15)).unwrap_or(false);
    while has_event {
        match event::read() {
            Ok(Event::Key(ke)) => {
                if ke.kind == event::KeyEventKind::Release {
                    has_event = event::poll(std::time::Duration::from_millis(0)).unwrap_or(false);
                    continue;
                }
                let kv = map_key_event_to_value(&ke);
                if !kv.to_string().is_empty() {
                    last_key_val = kv;
                }
            }
            Ok(_) => {} // Ignore mouse/focus/resize
            Err(_) => break,
        }

        has_event = event::poll(std::time::Duration::from_millis(0)).unwrap_or(false);
    }
    let res = last_key_val;
    unsafe { locals[dst as usize].dec_ref(); }
    locals[dst as usize] = res;
    OpResult::Continue
}


pub fn wait_key(dst: u8, locals: &mut [Value], executor: &Executor) -> OpResult {
    if !executor.terminal_raw_enabled {
        eprintln!("R442: Alert: input.key() called outside !raw mode");
        unsafe { locals[dst as usize].dec_ref(); }
        locals[dst as usize] = Value::from_string(Arc::new(StringObj::new(vec![])));
        return OpResult::Continue;
    }

    super::flush_buffered();
    let res = loop {
        match event::read() {
            Ok(Event::Key(ke)) => {
                if ke.kind == event::KeyEventKind::Release {
                    continue;
                }
                let kv = map_key_event_to_value(&ke);
                if !kv.to_string().is_empty() {
                    break kv;
                }
            }
            Ok(_) => continue,
            Err(_) => {
                crate::vm::core::executor::Executor::raise_runtime_error_active("R443: Error: Failed to read input".to_string());
                return OpResult::Halt;
            }
        }
    };
    unsafe { locals[dst as usize].dec_ref(); }
    locals[dst as usize] = res;
    OpResult::Continue
}


pub fn is_ready(dst: u8, locals: &mut [Value]) -> OpResult {
    let ready = event::poll(std::time::Duration::from_millis(0)).unwrap_or(false);
    unsafe { locals[dst as usize].dec_ref(); }
    locals[dst as usize] = Value::from_bool(ready);
    OpResult::Continue
}

fn map_key_event_to_value(ke: &event::KeyEvent) -> Value {

    if ke.modifiers.contains(KeyModifiers::CONTROL) {
        match ke.code {
            KeyCode::Char('c') | KeyCode::Char('C') => return key_value("KEY_CTRL_C"),
            KeyCode::Char('z') | KeyCode::Char('Z') => return key_value("KEY_CTRL_Z"),
            KeyCode::Char('s') | KeyCode::Char('S') => return key_value("KEY_CTRL_S"),
            _ => {}
        }
    }
    match ke.code {
        KeyCode::Char(c) => Value::from_string(Arc::new(StringObj::new(c.encode_utf8(&mut [0; 4]).as_bytes().to_vec()))),
        KeyCode::Esc => key_value("ESC"),
        KeyCode::Enter => key_value("ENTER"),
        KeyCode::Tab => key_value("TAB"),
        KeyCode::Backspace => key_value("BACKSPACE"),
        KeyCode::Up => key_value("UP"),
        KeyCode::Down => key_value("DOWN"),
        KeyCode::Left => key_value("LEFT"),
        KeyCode::Right => key_value("RIGHT"),
        KeyCode::F(n) => key_value(&format!("F{}", n)),
        _ => Value::from_string(Arc::new(StringObj::new(vec![]))),
    }
}

fn key_value(text: &str) -> Value {
    Value::from_string(Arc::new(StringObj::new(text.as_bytes().to_vec())))
}

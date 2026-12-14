use std::sync::Arc;
use std::path::Path;
use crate::vm::core::executor::Executor;
use crate::vm::object::StringObj;
use crate::vm::value::Value;
use crate::vm::core::vm::OpResult;

pub fn read(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    let Some(contents) = read_file(locals[base as usize], ip) else {
        return OpResult::Halt;
    };
    unsafe { locals[dst as usize].dec_ref(); }
    locals[dst as usize] = contents;
    OpResult::Continue
}

pub(crate) fn read_file(path: Value, ip: usize) -> Option<Value> {
    let path = path.to_string();
    if !super::fs_ops::validate_path_safety(&path, ip) {
        return None;
    }

    match std::fs::read(&path) {
        Ok(bytes) => Some(Value::from_string(Arc::new(StringObj::new(bytes)))),
        Err(error) => {
            Executor::raise_runtime_error_at_active(
                format!("store.read failed for '{path}': {error}"),
                ip,
            );
            None
        }
    }
}


pub fn write(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    let Some(written) = write_file(locals[base as usize], locals[(base + 1) as usize], ip) else {
        return OpResult::Halt;
    };
    unsafe { locals[dst as usize].dec_ref(); }
    locals[dst as usize] = Value::from_bool(written);
    OpResult::Continue
}

pub(crate) fn write_file(path: Value, contents: Value, ip: usize) -> Option<bool> {
    let path = path.to_string();
    if !super::fs_ops::validate_path_safety(&path, ip) {
        return None;
    }

    let path = Path::new(&path);
    if path.parent().is_some_and(|parent| std::fs::create_dir_all(parent).is_err()) {
        return Some(false);
    }
    let contents = contents.as_string();
    let written = std::fs::write(path, &contents.data).is_ok();

    #[cfg(windows)]
    if !written && path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("exe")) {
        let old_path = path.with_extension("exe.old");
        let _ = std::fs::remove_file(&old_path);
        if std::fs::rename(path, old_path).is_ok() {
            return Some(std::fs::write(path, &contents.data).is_ok());
        }
    }

    Some(written)
}


pub fn append(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    let path_str = locals[base as usize].to_string();
    if !super::fs_ops::validate_path_safety(&path_str, ip) { return OpResult::Halt; }
    let path = std::path::Path::new(&path_str);
    let content_val = locals[(base + 1) as usize];
    let content = content_val.as_string();
    
    use std::io::Write as _;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let ok = if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(path) {
        f.write_all(&content.data).is_ok()
    } else {
        false
    };

    unsafe { locals[dst as usize].dec_ref(); }
    locals[dst as usize] = Value::from_bool(ok);
    OpResult::Continue
}


pub fn delete(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    let path_str = locals[base as usize].to_string();
    if !super::fs_ops::validate_path_safety(&path_str, ip) { return OpResult::Halt; }
    let path = std::path::Path::new(&path_str);
    let ok = if path.is_dir() {
        std::fs::remove_dir_all(path).is_ok()
    } else {
        std::fs::remove_file(path).is_ok()
    };
    
    unsafe { locals[dst as usize].dec_ref(); }
    locals[dst as usize] = Value::from_bool(ok);
    OpResult::Continue
}

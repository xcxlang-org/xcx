use std::sync::Arc;
use parking_lot::RwLock;
use crate::vm::value::Value;
use crate::vm::core::vm::OpResult;
use crate::vm::object::ArrayObj;
use crate::vm::utils::archive::{zip_folder, unzip_archive};

pub fn validate_path_safety(path: &str, ip: usize) -> bool {
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(bin_dir) = exe_path.parent() {
            if let Some(install_dir) = bin_dir.parent() {
                let install_dir_str = install_dir.to_string_lossy().replace("\\", "/");
                let normalized_path = path.replace("\\", "/");

                #[cfg(windows)]
                let is_match = normalized_path.to_lowercase().starts_with(&install_dir_str.to_lowercase());
                #[cfg(not(windows))]
                let is_match = normalized_path.starts_with(&install_dir_str);

                if is_match {
                    if path.contains("..") {
                        crate::vm::core::executor::Executor::raise_runtime_fatal_active(format!("Security violation - path traversal in: {}", path), ip);
                        return false;
                    }
                    return true;
                }
            }
        }
    }

    if path.contains("..") || path.starts_with('/') || (path.len() > 1 && path.as_bytes()[1] == b':') {
        crate::vm::core::executor::Executor::raise_runtime_fatal_active(format!("Security violation - illegal path access: {}", path), ip);
        return false;
    }
    true
}

pub fn exists(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    let path_str = locals[base as usize].to_string();
    if !validate_path_safety(&path_str, ip) { return OpResult::Halt; }
    let path = std::path::Path::new(&path_str);
    let exists = path.exists();
    
    unsafe { locals[dst as usize].dec_ref(); }
    locals[dst as usize] = Value::from_bool(exists);
    OpResult::Continue
}

pub fn list(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    let path_str = locals[base as usize].to_string();
    if !validate_path_safety(&path_str, ip) { return OpResult::Halt; }
    
    let mut files = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&path_str) {
        for entry in entries.flatten() {
            if let Ok(name) = entry.file_name().into_string() {
                files.push(Value::from_string(Arc::new(crate::vm::object::StringObj::new(name.into_bytes()))));
            }
        }
    }
    
    let res = Value::from_array(Arc::new(RwLock::new(ArrayObj::new(files))));
    unsafe { locals[dst as usize].dec_ref(); }
    locals[dst as usize] = res;
    OpResult::Continue
}

pub fn is_dir(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    let path_str = locals[base as usize].to_string();
    if !validate_path_safety(&path_str, ip) { return OpResult::Halt; }
    
    let res = Value::from_bool(std::path::Path::new(&path_str).is_dir());
    unsafe { locals[dst as usize].dec_ref(); }
    locals[dst as usize] = res;
    OpResult::Continue
}

pub fn size(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    let path_str = locals[base as usize].to_string();
    if !validate_path_safety(&path_str, ip) { return OpResult::Halt; }
    
    let size = std::fs::metadata(&path_str).map(|m| m.len()).unwrap_or(0);
    let res = Value::from_i64(size as i64);
    unsafe { locals[dst as usize].dec_ref(); }
    locals[dst as usize] = res;
    OpResult::Continue
}

pub fn mkdir(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    let path_str = locals[base as usize].to_string();
    if !validate_path_safety(&path_str, ip) { return OpResult::Halt; }
    let ok = std::fs::create_dir_all(path_str).is_ok();
    
    unsafe { locals[dst as usize].dec_ref(); }
    locals[dst as usize] = Value::from_bool(ok);
    OpResult::Continue
}

pub fn glob(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    let pattern = locals[base as usize].to_string();
    if !validate_path_safety(&pattern, ip) { return OpResult::Halt; }
    
    let mut results = Vec::new();
    if let Ok(paths) = glob::glob(&pattern) {
        for entry in paths.filter_map(Result::ok) {
            if let Some(s) = entry.to_str() {
                results.push(Value::from_string(Arc::new(crate::vm::object::StringObj::new(s.to_string().into_bytes()))));
            }
        }
    }
    
    let res = Value::from_array(Arc::new(RwLock::new(ArrayObj::new(results))));
    unsafe { locals[dst as usize].dec_ref(); }
    locals[dst as usize] = res;
    OpResult::Continue
}

pub fn zip(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    let source = locals[base as usize].to_string();
    let target = locals[(base + 1) as usize].to_string();
    if !validate_path_safety(&source, ip) { return OpResult::Halt; }
    if !validate_path_safety(&target, ip) { return OpResult::Halt; }
    
    let ok = zip_folder(&source, &target).is_ok();
    let res = Value::from_bool(ok);
    unsafe { locals[dst as usize].dec_ref(); }
    locals[dst as usize] = res;
    OpResult::Continue
}

pub fn unzip(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    let zip_file = locals[base as usize].to_string();
    let dest_dir = locals[(base + 1) as usize].to_string();
    if !validate_path_safety(&zip_file, ip) { return OpResult::Halt; }
    if !validate_path_safety(&dest_dir, ip) { return OpResult::Halt; }
    
    let ok = unzip_archive(&zip_file, &dest_dir).is_ok();
    let res = Value::from_bool(ok);
    unsafe { locals[dst as usize].dec_ref(); }
    locals[dst as usize] = res;
    OpResult::Continue
}

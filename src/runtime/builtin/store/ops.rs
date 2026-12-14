use crate::vm::value::Value;
use crate::vm::core::vm::OpResult;

pub fn read(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    super::read_write::read(dst, base, locals, ip)
}

pub fn write(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    super::read_write::write(dst, base, locals, ip)
}

pub fn append(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    super::read_write::append(dst, base, locals, ip)
}

pub fn exists(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    super::fs_ops::exists(dst, base, locals, ip)
}

pub fn delete(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    super::read_write::delete(dst, base, locals, ip)
}

pub fn list(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    super::fs_ops::list(dst, base, locals, ip)
}

pub fn is_dir(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    super::fs_ops::is_dir(dst, base, locals, ip)
}

pub fn size(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    super::fs_ops::size(dst, base, locals, ip)
}

pub fn mkdir(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    super::fs_ops::mkdir(dst, base, locals, ip)
}

pub fn glob(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    super::fs_ops::glob(dst, base, locals, ip)
}

pub fn zip(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    super::fs_ops::zip(dst, base, locals, ip)
}

pub fn unzip(dst: u8, base: u8, locals: &mut [Value], ip: usize) -> OpResult {
    super::fs_ops::unzip(dst, base, locals, ip)
}

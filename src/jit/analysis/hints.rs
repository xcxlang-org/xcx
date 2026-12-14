use crate::vm::opcode::{OpCode, TypeTag};
use std::collections::HashSet;

pub fn getvar_inc_elidable(bytecode: &[OpCode], types: &[[TypeTag; 256]], ip: usize) -> bool {
    let _ = types;
    let recv = match &bytecode[ip] {
        OpCode::GetVar { dst, .. } => *dst,
        _ => return false,
    };

    for pos in (ip + 1)..bytecode.len() {
        let op = &bytecode[pos];
        let writes_recv = match op {
            OpCode::LoadConst { dst, .. } | OpCode::GetVar { dst, .. } | OpCode::Move { dst, .. }
            | OpCode::Add { dst, .. } | OpCode::Sub { dst, .. } | OpCode::Mul { dst, .. }
            | OpCode::Div { dst, .. } | OpCode::Mod { dst, .. } | OpCode::Pow { dst, .. }
            | OpCode::Neg { dst, .. } | OpCode::Not { dst, .. }
            | OpCode::Equal { dst, .. } | OpCode::NotEqual { dst, .. }
            | OpCode::Greater { dst, .. } | OpCode::Less { dst, .. }
            | OpCode::GreaterEqual { dst, .. } | OpCode::LessEqual { dst, .. }
            | OpCode::And { dst, .. } | OpCode::Or { dst, .. }
            | OpCode::IntConcat { dst, .. } | OpCode::Has { dst, .. }
            | OpCode::CastInt { dst, .. } | OpCode::CastFloat { dst, .. }
            | OpCode::CastString { dst, .. } | OpCode::CastBool { dst, .. } => *dst == recv,
            _ => false,
        };
        if writes_recv {
            return false;
        }

        match op {
            OpCode::MethodCall { dst, base, .. } => {
                if *dst != recv || *base != recv {
                    return false; // unrelated (nested) method call in an argument
                }
                return true;
            }
            OpCode::LoadConst { .. } | OpCode::GetVar { .. } | OpCode::Move { .. }
            | OpCode::Add { .. } | OpCode::Sub { .. } | OpCode::Mul { .. }
            | OpCode::Div { .. } | OpCode::Mod { .. } | OpCode::Pow { .. }
            | OpCode::Neg { .. } | OpCode::Not { .. }
            | OpCode::Equal { .. } | OpCode::NotEqual { .. }
            | OpCode::Greater { .. } | OpCode::Less { .. }
            | OpCode::GreaterEqual { .. } | OpCode::LessEqual { .. }
            | OpCode::And { .. } | OpCode::Or { .. }
            | OpCode::IntConcat { .. } | OpCode::Has { .. }
            | OpCode::CastInt { .. } | OpCode::CastFloat { .. }
            | OpCode::CastString { .. } | OpCode::CastBool { .. } => {}
            _ => return false,
        }
    }
    false
}


pub fn analyze_bool_array_regs(bytecode: &[OpCode], constants: &[crate::vm::value::Value]) -> HashSet<u8> {
    let mut bool_array: HashSet<u8> = HashSet::new();
    let mut non_bool_array: HashSet<u8> = HashSet::new();
    let mut reg_is_bool_const = [false; 256];
    let mut array_origins: [Option<u8>; 256] = [None; 256];
    let mut global_origins: std::collections::HashMap<u32, u8> = std::collections::HashMap::new();

    for op in bytecode {
        let pre_origin = match op {
            OpCode::MethodCall { base, .. } => array_origins[*base as usize],
            OpCode::SetIndex { container, .. } => array_origins[*container as usize],
            _ => None,
        };

        if let Some(dst) = op.dst_reg() {
            let d = dst as usize;
            reg_is_bool_const[d] = false;
            array_origins[d] = None;
        }

        match op {
            OpCode::LoadConst { dst, idx } => {
                reg_is_bool_const[*dst as usize] = constants
                    .get(*idx as usize)
                    .map_or(false, |v| v.is_bool());
            }
            OpCode::BoolArrayInit { dst } => {
                array_origins[*dst as usize] = Some(*dst);
                bool_array.insert(*dst);
            }
            OpCode::MethodCall { kind, base, arg_count, .. } => {
                let base_reg = *base;
                let mark = |non_bool_array: &mut HashSet<u8>| match pre_origin {
                    Some(origin) => { non_bool_array.insert(origin); }
                    None => { non_bool_array.insert(base_reg); }
                };
                match kind {
                    crate::vm::opcode::MethodKind::Push => {
                        if *arg_count >= 1 && !reg_is_bool_const[(base_reg + 1) as usize] {
                            mark(&mut non_bool_array);
                        }
                    }

                    crate::vm::opcode::MethodKind::Insert
                    | crate::vm::opcode::MethodKind::Set
                    | crate::vm::opcode::MethodKind::Update => {
                        if *arg_count >= 2 && !reg_is_bool_const[(base_reg + 2) as usize] {
                            mark(&mut non_bool_array);
                        }
                    }
                    _ => {}
                }
            }
            OpCode::SetIndex { container, src, .. } => {
                if !reg_is_bool_const[*src as usize] {
                    match pre_origin {
                        Some(origin) => { non_bool_array.insert(origin); }
                        None => { non_bool_array.insert(*container); }
                    }
                }
            }
            OpCode::Move { dst, src } => {
                reg_is_bool_const[*dst as usize] = reg_is_bool_const[*src as usize];
                array_origins[*dst as usize] = array_origins[*src as usize];
            }
            OpCode::GetVar { dst, idx } => {
                array_origins[*dst as usize] = global_origins.get(idx).copied();
            }
            OpCode::SetVar { idx, src } => {
                if let Some(origin) = array_origins[*src as usize] {
                    global_origins.insert(*idx, origin);
                } else {
                    global_origins.remove(idx);
                }
            }
            OpCode::Call { .. } => {
                global_origins.clear();
            }
            _ => {}
        }
    }

    for reg in &non_bool_array {
        bool_array.remove(reg);
    }
    bool_array
}

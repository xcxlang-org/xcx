use crate::vm::opcode::{MethodCallWindow, OpCode};
use std::collections::{BTreeSet, HashSet};

pub fn analyze_chunk_locals(bytecode: &[OpCode]) -> Vec<u8> {
    analyze_locals_iter(bytecode.iter().cloned())
}

pub fn analyze_chunk_locals_init(bytecode: &[OpCode], arity: u8) -> Vec<u8> {
    let mut needs_init = HashSet::new();
    let mut written = HashSet::new();
    let mut sources = Vec::new();
    for i in 0..arity {
        written.insert(i); // Args are written by caller
    }

    macro_rules! read {
        ($reg:expr) => {
            if !written.contains(&$reg) {
                needs_init.insert($reg);
            }
        }
    }

    macro_rules! write {
        ($reg:expr) => {
            written.insert($reg);
        }
    }

    for op in bytecode.iter().cloned() {
        match op {
            OpCode::Move { dst, src } => { read!(src); write!(dst); }
            OpCode::LoadConst { dst, .. } => { write!(dst); }
            OpCode::Add { dst, src1, src2 } | OpCode::Sub { dst, src1, src2 } |
            OpCode::Mul { dst, src1, src2 } | OpCode::Div { dst, src1, src2 } |
            OpCode::Mod { dst, src1, src2 } | OpCode::Pow { dst, src1, src2 } |
            OpCode::Equal { dst, src1, src2 } | OpCode::NotEqual { dst, src1, src2 } |
            OpCode::Greater { dst, src1, src2 } | OpCode::Less { dst, src1, src2 } |
            OpCode::GreaterEqual { dst, src1, src2 } | OpCode::LessEqual { dst, src1, src2 } |
            OpCode::And { dst, src1, src2 } | OpCode::Or { dst, src1, src2 } |
            OpCode::IntConcat { dst, src1, src2 } | OpCode::Has { dst, src1, src2 } |
            OpCode::SetUnion { dst, src1, src2 } | OpCode::SetIntersection { dst, src1, src2 } |
            OpCode::SetDifference { dst, src1, src2 } | OpCode::SetSymDifference { dst, src1, src2 } => {
                read!(src1); read!(src2); write!(dst);
            }
            OpCode::Not { dst, src } | OpCode::Neg { dst, src } | OpCode::CastInt { dst, src } |
            OpCode::CastFloat { dst, src } | OpCode::CastString { dst, src } | OpCode::CastBool { dst, src } |
            OpCode::EnvGet { dst, src } => {
                read!(src); write!(dst);
            }
            OpCode::GetVar { dst, .. } | OpCode::DateNow { dst } | OpCode::EnvArgs { dst } | OpCode::InputKeyWait { dst } => {
                write!(dst);
            }
            OpCode::Typeof { dst, src } => { read!(src); write!(dst); }
            OpCode::JsonParse { dst, src } => { read!(src); write!(dst); }
            OpCode::MailTemplate { dst, .. } | OpCode::MailInit { dst, .. } | OpCode::MailSend { dst, .. } => {
                op.src_regs(&mut sources);
                for source in sources.drain(..) { read!(source); }
                write!(dst);
            }
            OpCode::DateFromString { dst, src, fmt_src, has_fmt } => {
                read!(src); read!(fmt_src); read!(has_fmt); write!(dst);
            }
            OpCode::JsonFastGetPush { json_src, path_src, val_src } => { read!(json_src); read!(path_src); read!(val_src); }

            OpCode::HttpCall { dst, url_src, body_src, .. } => { read!(url_src); read!(body_src); write!(dst); }
            OpCode::JumpIfFalse { src, .. } | OpCode::JumpIfTrue { src, .. } |
            OpCode::Return { src } | OpCode::Wait { src } | OpCode::Yield { src } |
            OpCode::HaltAlert { src } | OpCode::HaltError { src } |
            OpCode::Print { src } | OpCode::StrAppendVar { src, .. } => {
                read!(src);
            }
            OpCode::HaltFatal { src, code_src } => { read!(src); read!(code_src); }
            OpCode::StrAppendLocal { local_idx, src } => {
                read!(local_idx);
                read!(src);
                write!(local_idx);
            }
            OpCode::IncLocal { reg } => { read!(reg); write!(reg); }
            OpCode::LoopNext { reg, limit_reg, .. } | OpCode::IncVarLoopNext { reg, limit_reg, .. } |
            OpCode::ArrayLoopNext { idx_reg: reg, size_reg: limit_reg, .. } => {
                read!(reg); read!(limit_reg);
            }
            OpCode::IncLocalLoopNext { inc_reg, reg, limit_reg, .. } => {
                read!(inc_reg); write!(inc_reg); read!(reg); read!(limit_reg);
            }
            OpCode::Call { dst, base, arg_count, .. } |
            OpCode::FiberCreate { dst, base, arg_count, .. } => {
                for i in 0..arg_count { read!(base + i); }
                write!(dst);
            }
            OpCode::MethodCall { dst, base, arg_count, .. } |
            OpCode::MethodCallNamed { dst, base, arg_count, .. } |
            OpCode::MethodCallCustom { dst, base, arg_count, .. } => {
                if let Some(window) = MethodCallWindow::new(base, usize::from(arg_count)) {
                    for reg in window.registers() { read!(reg as u8); }
                }
                write!(dst);
            }
            OpCode::ArrayInit { dst, base, count } |
            OpCode::SetInit { dst, base, count } => {
                for i in 0..count { read!(base + (i as u8)); }
                write!(dst);
            }

            OpCode::MapInit { dst, base, count } => {
                for i in 0..(count as usize * 2) { read!(base + (i as u8)); }
                write!(dst);
            }
            OpCode::BoolArrayInit { dst } => {
                write!(dst);
            }
            OpCode::GetIndex { dst, container, index } => {
                read!(container); read!(index); write!(dst);
            }
            OpCode::SetIndex { container, index, src } |
            OpCode::StrAppendElement { container, index, src } => {
                read!(container); read!(index); read!(src);
            }
            OpCode::GetMember { dst, container, .. } => {
                read!(container); write!(dst);
            }
            OpCode::SetMember { container, src, .. } |
            OpCode::StrAppendMember { container, src, .. } => {
                read!(container); read!(src);
            }
            OpCode::TableIter { tbl_reg, idx_reg, row_reg, limit_reg, .. } => {
                read!(tbl_reg); read!(idx_reg); write!(row_reg); write!(limit_reg);
            }
            OpCode::TerminalWrite { dst, src } => { read!(src); write!(dst); }
            _ => {}
        }
    }
    needs_init.into_iter().collect()
}

fn analyze_locals_iter<I>(bytecode: I) -> Vec<u8>
where
    I: IntoIterator<Item = OpCode>,
{
    // BTreeSet: this Vec fixes the JIT prologue preload order, identical in every process.
    let mut used = BTreeSet::new();
    let mut sources = Vec::new();
    for op in bytecode {
        match op {
            OpCode::Move { dst, src } | OpCode::Add { dst, src1: src, src2: _ } |
            OpCode::Sub { dst, src1: src, src2: _ } | OpCode::Mul { dst, src1: src, src2: _ } |
            OpCode::Div { dst, src1: src, src2: _ } | OpCode::Mod { dst, src1: src, src2: _ } |
            OpCode::Pow { dst, src1: src, src2: _ } | OpCode::Equal { dst, src1: src, src2: _ } |
            OpCode::NotEqual { dst, src1: src, src2: _ } | OpCode::Greater { dst, src1: src, src2: _ } |
            OpCode::Less { dst, src1: src, src2: _ } | OpCode::GreaterEqual { dst, src1: src, src2: _ } |
            OpCode::LessEqual { dst, src1: src, src2: _ } | OpCode::And { dst, src1: src, src2: _ } |
            OpCode::Or { dst, src1: src, src2: _ } | OpCode::IntConcat { dst, src1: src, src2: _ } |
            OpCode::Has { dst, src1: src, src2: _ } |
            OpCode::SetUnion { dst, src1: src, src2: _ } |
            OpCode::SetIntersection { dst, src1: src, src2: _ } |
            OpCode::SetDifference { dst, src1: src, src2: _ } |
            OpCode::SetSymDifference { dst, src1: src, src2: _ } => {
                used.insert(dst); used.insert(src);
                if let OpCode::Add { src2, .. } | OpCode::Sub { src2, .. } | OpCode::Mul { src2, .. } |
                       OpCode::Div { src2, .. } | OpCode::Mod { src2, .. } | OpCode::Pow { src2, .. } |
                       OpCode::Equal { src2, .. } | OpCode::NotEqual { src2, .. } | OpCode::Greater { src2, .. } |
                       OpCode::Less { src2, .. } | OpCode::GreaterEqual { src2, .. } | OpCode::LessEqual { src2, .. } |
                       OpCode::And { src2, .. } | OpCode::Or { src2, .. } | OpCode::IntConcat { src2, .. } |
                       OpCode::Has { src2, .. } |
                       OpCode::SetUnion { src2, .. } |
                       OpCode::SetIntersection { src2, .. } |
                       OpCode::SetDifference { src2, .. } |
                       OpCode::SetSymDifference { src2, .. } = op {
                    used.insert(src2);
                }
            }
            OpCode::LoadConst { dst, .. } | OpCode::GetVar { dst, .. } |
            OpCode::Typeof { dst, .. } => {
                used.insert(dst);
                if let OpCode::Typeof { src, .. } = op {
                    used.insert(src);
                }
            }
            OpCode::Not { dst, src } | OpCode::Neg { dst, src } | OpCode::CastInt { dst, src } |
            OpCode::CastFloat { dst, src } | OpCode::CastString { dst, src } | OpCode::CastBool { dst, src } => {
                used.insert(dst); used.insert(src);
            }
            OpCode::DateNow { dst } | OpCode::EnvArgs { dst } | OpCode::JsonParse { dst, .. } => {
                used.insert(dst);
                if let OpCode::JsonParse { src, .. } = op { used.insert(src); }
            }
            OpCode::MailTemplate { dst, .. } | OpCode::MailInit { dst, .. } | OpCode::MailSend { dst, .. } => {
                used.insert(dst);
                op.src_regs(&mut sources);
                used.extend(sources.drain(..));
            }
            OpCode::DateFromString { dst, src, fmt_src, has_fmt } => {
                used.insert(dst); used.insert(src); used.insert(fmt_src); used.insert(has_fmt);
            }
            OpCode::JsonFastGetPush { json_src, path_src, val_src } => {
                used.insert(json_src); used.insert(path_src); used.insert(val_src);
            }
            OpCode::JumpIfFalse { src, .. } | OpCode::JumpIfTrue { src, .. } |
            OpCode::Return { src } | OpCode::Wait { src } | OpCode::IncLocal { reg: src } |
            OpCode::Yield { src } | OpCode::YieldWithTarget { src, .. } |
            OpCode::HaltAlert { src } | OpCode::HaltError { src } |
            OpCode::Print { src } | OpCode::StrAppendVar { src, .. } => {
                used.insert(src);
            }
            OpCode::HaltFatal { src, code_src } => { used.insert(src); used.insert(code_src); }
            OpCode::StrAppendLocal { local_idx, src } => {
                used.insert(local_idx);
                used.insert(src);
            }
            OpCode::LoopNext { reg, limit_reg, .. } |
            OpCode::IncVarLoopNext { reg, limit_reg, .. } |
            OpCode::ArrayLoopNext { idx_reg: reg, size_reg: limit_reg, .. } => {
                used.insert(reg);
                used.insert(limit_reg);
            }
            OpCode::IncLocalLoopNext { inc_reg, reg, limit_reg, .. } => {
                used.insert(inc_reg);
                used.insert(reg);
                used.insert(limit_reg);
            }
            OpCode::Call { dst, base, arg_count, .. } |
            OpCode::FiberCreate { dst, base, arg_count, .. } => {
                used.insert(dst);
                for i in 0..arg_count { used.insert(base + i); }
            }
            OpCode::MethodCall { dst, base, arg_count, .. } |
            OpCode::MethodCallNamed { dst, base, arg_count, .. } |
            OpCode::MethodCallCustom { dst, base, arg_count, .. } => {
                used.insert(dst);
                if let Some(window) = MethodCallWindow::new(base, usize::from(arg_count)) {
                    used.extend(window.registers().map(|reg| reg as u8));
                }
            }
            OpCode::ArrayInit { dst, base, count } |
            OpCode::SetInit { dst, base, count } |
            OpCode::MapInit { dst, base, count } => {
                used.insert(dst);
                for i in 0..count {
                    used.insert((base as usize + i as usize) as u8);
                }
            }
            OpCode::BoolArrayInit { dst } => {
                used.insert(dst);
            }
            OpCode::GetIndex { dst, container, index } => {
                used.insert(dst); used.insert(container); used.insert(index);
            }
            OpCode::SetIndex { container, index, src } |
            OpCode::StrAppendElement { container, index, src } => {
                used.insert(container); used.insert(index); used.insert(src);
            }
            OpCode::GetMember { dst, container, .. } => {
                used.insert(dst); used.insert(container);
            }
            OpCode::SetMember { container, src, .. } |
            OpCode::StrAppendMember { container, src, .. } => {
                used.insert(container); used.insert(src);
            }
            OpCode::TableIter { tbl_reg, idx_reg, row_reg, limit_reg, .. } => {
                used.insert(tbl_reg); used.insert(idx_reg); used.insert(row_reg); used.insert(limit_reg);
            }
            OpCode::DatabaseInit { dst, engine_src, path_src, options_base_reg, table_count } => {
                used.extend([dst, engine_src, path_src]);
                used.extend((0..2 + table_count).map(|offset| (options_base_reg as u32 + offset) as u8));
            }
            OpCode::TableInit { dst, base, row_count, col_count, .. } => {
                used.insert(dst);
                for i in 0..(row_count * col_count) {
                    used.insert((base as usize + i as usize) as u8);
                }
            }
            OpCode::RandomInt { dst, min, max, step, has_step } |
            OpCode::RandomFloat { dst, min, max, step, has_step } => {
                used.insert(dst);
                used.insert(min);
                used.insert(max);
                if has_step != 0 {
                    used.insert(step);
                }
            }
            OpCode::StoreWrite { dst, base } | OpCode::StoreRead { dst, base } |
            OpCode::StoreAppend { dst, base } | OpCode::StoreExists { dst, base } |
            OpCode::StoreDelete { dst, base } | OpCode::StoreList { dst, base } |
            OpCode::StoreIsDir { dst, base } | OpCode::StoreSize { dst, base } |
            OpCode::StoreMkdir { dst, base } | OpCode::StoreGlob { dst, base } |
            OpCode::StoreZip { dst, base } | OpCode::StoreUnzip { dst, base } => {
                used.insert(dst);
                used.insert(base);
            }
            OpCode::StoreZipFiles { dst, paths, target } => {
                used.insert(dst);
                used.insert(paths);
                used.insert(target);
            }
            OpCode::JsonBind { json_src, path_src, .. } => {
                used.insert(json_src);
                used.insert(path_src);
            }
            OpCode::JsonBindLocal { dst, json_src, path_src } => {
                used.insert(dst);
                used.insert(json_src);
                used.insert(path_src);
            }
            OpCode::JsonInject { json_src, mapping_src, .. } => {
                used.insert(json_src);
                used.insert(mapping_src);
            }
            OpCode::JsonInjectLocal { table_reg, json_src, mapping_src } => {
                used.insert(table_reg);
                used.insert(json_src);
                used.insert(mapping_src);
            }
            OpCode::PerfMs { dst } | OpCode::PerfUs { dst } | OpCode::PerfNs { dst } => {
                used.insert(dst);
            }
            OpCode::HttpRequest { dst, arg_src } => {
                used.insert(dst);
                used.insert(arg_src);
            }
            OpCode::HttpRespond { dst, status_src, body_src, headers_src } => {
                used.insert(dst);
                used.insert(status_src);
                used.insert(body_src);
                used.insert(headers_src);
            }
            OpCode::HttpServe { port_src, host_src, workers_src, max_body_src, routes_src, hooks_src, .. } => {
                used.insert(port_src);
                used.insert(host_src);
                used.insert(workers_src);
                used.insert(max_body_src);
                used.insert(routes_src);
                used.insert(hooks_src);
            }
            OpCode::EnvGet { dst, src } => {
                used.insert(dst);
                used.insert(src);
            }
            OpCode::CryptoHash { dst, pass_src, alg_src } => {
                used.insert(dst);
                used.insert(pass_src);
                used.insert(alg_src);
            }
            OpCode::CryptoVerify { dst, pass_src, hash_src, alg_src } => {
                used.insert(dst);
                used.insert(pass_src);
                used.insert(hash_src);
                used.insert(alg_src);
            }
            OpCode::CryptoToken { dst, len_src } => {
                used.insert(dst);
                used.insert(len_src);
            }
            OpCode::DecLocal { reg } => {
                used.insert(reg);
            }
            OpCode::LoopPrev { reg, limit_reg, .. } |
            OpCode::DecVarLoopPrev { reg, limit_reg, .. } => {
                used.insert(reg);
                used.insert(limit_reg);
            }
            OpCode::DecLocalLoopPrev { dec_reg, reg, limit_reg, .. } => {
                used.insert(dec_reg);
                used.insert(reg);
                used.insert(limit_reg);
            }
            OpCode::TerminalCursor { dst, .. } => {
                used.insert(dst);
            }
            OpCode::TerminalMove { dst, x_src, y_src } => {
                used.insert(dst);
                used.insert(x_src);
                used.insert(y_src);
            }
            OpCode::RowGet { dst, row_reg, .. } => {
                used.insert(dst);
                used.insert(row_reg);
            }
            OpCode::TablePushRow { tbl_reg, row_reg } => {
                used.insert(tbl_reg);
                used.insert(row_reg);
            }
            OpCode::TableBegin { dst, .. } => {
                used.insert(dst);
            }
            OpCode::TableInitRow { tbl_dst, base, col_count } => {
                used.insert(tbl_dst);
                for i in 0..col_count {
                    used.insert((base as usize + i as usize) as u8);
                }
            }
            _ => {}
        }
    }
    used.into_iter().collect()
}

pub fn analyze_chunk_read_locals(bytecode: &[OpCode]) -> Vec<u8> {
    let mut reads = BTreeSet::new();
    fn r(reads: &mut BTreeSet<u8>, reg: u8) {
        reads.insert(reg);
    }
    fn r_win(reads: &mut BTreeSet<u8>, base: u8, count: u8) {
        for i in 0..count as usize {
            reads.insert((base as usize + i) as u8);
        }
    }
    let mut sources = Vec::new();
    for op in bytecode {
        match *op {
            OpCode::MailTemplate { .. } | OpCode::MailInit { .. } | OpCode::MailSend { .. } => {
                op.src_regs(&mut sources);
                for source in sources.drain(..) { r(&mut reads, source); }
            }
            OpCode::Move { src, .. }
            | OpCode::Not { src, .. }
            | OpCode::Neg { src, .. }
            | OpCode::CastInt { src, .. }
            | OpCode::CastFloat { src, .. }
            | OpCode::CastString { src, .. }
            | OpCode::CastBool { src, .. }
            | OpCode::Typeof { src, .. }
            | OpCode::JsonParse { src, .. }
            | OpCode::EnvGet { src, .. }
            | OpCode::JumpIfFalse { src, .. }
            | OpCode::JumpIfTrue { src, .. }
            | OpCode::Print { src, .. }
            | OpCode::Wait { src, .. }
            | OpCode::Yield { src, .. }
            | OpCode::YieldWithTarget { src, .. }
            | OpCode::HaltAlert { src }
            | OpCode::HaltError { src }
            | OpCode::Return { src }
            | OpCode::StrAppendVar { src, .. }
            | OpCode::RandomChoice { src, .. }
            | OpCode::SetVar { src, .. } => r(&mut reads, src),
            OpCode::HaltFatal { src, code_src } => { r(&mut reads, src); r(&mut reads, code_src); }
            OpCode::Add { src1, src2, .. }
            | OpCode::Sub { src1, src2, .. }
            | OpCode::Mul { src1, src2, .. }
            | OpCode::Div { src1, src2, .. }
            | OpCode::Mod { src1, src2, .. }
            | OpCode::Pow { src1, src2, .. }
            | OpCode::Equal { src1, src2, .. }
            | OpCode::NotEqual { src1, src2, .. }
            | OpCode::Greater { src1, src2, .. }
            | OpCode::Less { src1, src2, .. }
            | OpCode::GreaterEqual { src1, src2, .. }
            | OpCode::LessEqual { src1, src2, .. }
            | OpCode::And { src1, src2, .. }
            | OpCode::Or { src1, src2, .. }
            | OpCode::Has { src1, src2, .. }
            | OpCode::IntConcat { src1, src2, .. }
            | OpCode::SetUnion { src1, src2, .. }
            | OpCode::SetIntersection { src1, src2, .. }
            | OpCode::SetDifference { src1, src2, .. }
            | OpCode::SetSymDifference { src1, src2, .. } => {
                r(&mut reads, src1);
                r(&mut reads, src2);
            }
            OpCode::IncLocal { reg }
            | OpCode::DecLocal { reg } => r(&mut reads, reg),
            OpCode::LoopNext { reg, limit_reg, .. }
            | OpCode::LoopPrev { reg, limit_reg, .. }
            | OpCode::IncVarLoopNext { reg, limit_reg, .. }
            | OpCode::DecVarLoopPrev { reg, limit_reg, .. }
            | OpCode::ArrayLoopNext { idx_reg: reg, size_reg: limit_reg, .. } => {
                r(&mut reads, reg);
                r(&mut reads, limit_reg);
            }
            OpCode::IncLocalLoopNext { inc_reg, reg, limit_reg, .. }
            | OpCode::DecLocalLoopPrev { dec_reg: inc_reg, reg, limit_reg, .. } => {
                r(&mut reads, inc_reg);
                r(&mut reads, reg);
                r(&mut reads, limit_reg);
            }
            OpCode::Call { base, arg_count, .. }
            | OpCode::FiberCreate { base, arg_count, .. } => {
                r_win(&mut reads, base, arg_count);
            }
            OpCode::MethodCall { base, arg_count, .. }
            | OpCode::MethodCallNamed { base, arg_count, .. }
            | OpCode::MethodCallCustom { base, arg_count, .. } => {
                if let Some(window) = MethodCallWindow::new(base, usize::from(arg_count)) {
                    for reg in window.registers() { r(&mut reads, reg as u8); }
                }
            }
            OpCode::ArrayInit { base, count, .. }
            | OpCode::SetInit { base, count, .. } => r_win(&mut reads, base, count as u8),

            OpCode::MapInit { base, count, .. } => {
                for i in 0..(count as usize * 2) {
                    reads.insert((base as usize + i) as u8);
                }
            }
            OpCode::GetIndex { container, index, .. } => {
                r(&mut reads, container);
                r(&mut reads, index);
            }
            OpCode::SetIndex { container, index, src, .. }
            | OpCode::StrAppendElement { container, index, src, .. } => {
                r(&mut reads, container);
                r(&mut reads, index);
                r(&mut reads, src);
            }
            OpCode::GetMember { container, .. } => r(&mut reads, container),
            OpCode::SetMember { container, src, .. }
            | OpCode::StrAppendMember { container, src, .. } => {
                r(&mut reads, container);
                r(&mut reads, src);
            }
            OpCode::TableIter { tbl_reg, idx_reg, limit_reg, .. } => {

                r(&mut reads, tbl_reg);
                r(&mut reads, idx_reg);
                r(&mut reads, limit_reg);
            }
            OpCode::TablePushRow { tbl_reg, row_reg } => {
                r(&mut reads, tbl_reg);
                r(&mut reads, row_reg);
            }
            OpCode::TableInitRow { tbl_dst, base, col_count } => {
                r(&mut reads, tbl_dst);
                r_win(&mut reads, base, col_count);
            }
            OpCode::TableInit { base, row_count, col_count, .. } => {
                r_win(&mut reads, base, (row_count * col_count) as u8);
            }
            OpCode::DatabaseInit { engine_src, path_src, options_base_reg, table_count, .. } => {
                r(&mut reads, engine_src);
                r(&mut reads, path_src);
                r_win(&mut reads, options_base_reg, (2 + table_count) as u8);
            }
            OpCode::RandomInt { min, max, step, has_step, .. }
            | OpCode::RandomFloat { min, max, step, has_step, .. } => {
                r(&mut reads, min);
                r(&mut reads, max);
                if has_step != 0 {
                    r(&mut reads, step);
                }
            }
            OpCode::SetRange { start, end, step, has_step, .. } => {
                r(&mut reads, start);
                r(&mut reads, end);
                if has_step != 0 {
                    r(&mut reads, step);
                }
            }
            OpCode::StoreWrite { base, .. }
            | OpCode::StoreRead { base, .. }
            | OpCode::StoreAppend { base, .. }
            | OpCode::StoreExists { base, .. }
            | OpCode::StoreDelete { base, .. }
            | OpCode::StoreList { base, .. }
            | OpCode::StoreIsDir { base, .. }
            | OpCode::StoreSize { base, .. }
            | OpCode::StoreMkdir { base, .. }
            | OpCode::StoreGlob { base, .. }
            | OpCode::StoreZip { base, .. }
            | OpCode::StoreUnzip { base, .. } => r(&mut reads, base),
            OpCode::StoreZipFiles { paths, target, .. } => {
                r(&mut reads, paths);
                r(&mut reads, target);
            }
            OpCode::JsonBind { json_src, path_src, .. }
            | OpCode::JsonBindLocal { json_src, path_src, .. } => {
                r(&mut reads, json_src);
                r(&mut reads, path_src);
            }
            OpCode::JsonInject { json_src, mapping_src, .. } => {
                r(&mut reads, json_src);
                r(&mut reads, mapping_src);
            }
            OpCode::JsonInjectLocal { table_reg, json_src, mapping_src } => {

                r(&mut reads, table_reg);
                r(&mut reads, json_src);
                r(&mut reads, mapping_src);
            }
            OpCode::JsonFastGetPush { json_src, path_src, val_src } => {
                r(&mut reads, json_src);
                r(&mut reads, path_src);
                r(&mut reads, val_src);
            }
            OpCode::HttpRequest { arg_src, .. } => r(&mut reads, arg_src),
            OpCode::HttpRespond { status_src, body_src, headers_src, .. } => {
                r(&mut reads, status_src);
                r(&mut reads, body_src);
                r(&mut reads, headers_src);
            }
            OpCode::HttpServe { port_src, host_src, workers_src, max_body_src, routes_src, hooks_src, .. } => {
                r(&mut reads, port_src);
                r(&mut reads, host_src);
                r(&mut reads, workers_src);
                r(&mut reads, max_body_src);
                r(&mut reads, routes_src);
                r(&mut reads, hooks_src);
            }
            OpCode::HttpCall { url_src, body_src, .. } => {
                r(&mut reads, url_src);
                r(&mut reads, body_src);
            }
            OpCode::CryptoHash { pass_src, alg_src, .. } => {
                r(&mut reads, pass_src);
                r(&mut reads, alg_src);
            }
            OpCode::CryptoVerify { pass_src, hash_src, alg_src, .. } => {
                r(&mut reads, pass_src);
                r(&mut reads, hash_src);
                r(&mut reads, alg_src);
            }
            OpCode::CryptoToken { len_src, .. } => r(&mut reads, len_src),
            OpCode::TerminalRun { cmd_src, .. } => r(&mut reads, cmd_src),
            OpCode::TerminalMove { x_src, y_src, .. } => {
                r(&mut reads, x_src);
                r(&mut reads, y_src);
            }
            OpCode::TerminalWrite { src, .. } => r(&mut reads, src),
            OpCode::RowGet { row_reg, .. } => r(&mut reads, row_reg),
            _ => {}
        }
    }
    reads.into_iter().collect()
}

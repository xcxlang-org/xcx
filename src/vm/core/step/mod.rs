use std::sync::Arc;

use crate::vm::core::vm::{VM, OpResult};
use crate::vm::value::Value;
use crate::vm::opcode::{MethodCallWindow, OpCode};
use crate::vm::core::executor::Executor;

pub mod arith;
pub mod compare;
pub mod logic;
pub mod collection;
pub mod member;
pub mod cast;
pub mod builtin_ops;
pub mod control;
pub mod var_ops;

impl Executor {
    pub(crate) fn execute_step(
        &mut self,
        op: OpCode,
        locals: &mut [Value],
        vm_arc: &Arc<VM>,
        ip: &mut usize,
    ) -> Option<OpResult> {
        match op {
            OpCode::LoadConst { dst, idx } => {
                let val = self.ctx.constants[idx as usize];
                unsafe { val.assign_to(&mut locals[dst as usize]); }
                Some(OpResult::Continue)
            }
            OpCode::Move { dst, src } => {
                let val = locals[src as usize];
                unsafe { val.assign_to(&mut locals[dst as usize]); }
                Some(OpResult::Continue)
            }
            OpCode::GetVar { .. } | OpCode::SetVar { .. } | OpCode::IncVar { .. } | OpCode::DecVar { .. } | OpCode::StrAppendVar { .. } | OpCode::StrAppendLocal { .. } => {
                self.handle_var_op(op, locals)
            }

            OpCode::Add {..} | OpCode::Sub {..} | OpCode::Mul {..} | OpCode::Div {..} |
            OpCode::Mod {..} | OpCode::Pow {..} | OpCode::Neg {..} | OpCode::IncLocal {..} | OpCode::DecLocal {..} => {
                arith::handle(self, op, locals, *ip)
            }
            
            OpCode::Equal {..} | OpCode::NotEqual {..} | OpCode::Greater {..} | 
            OpCode::Less {..} | OpCode::GreaterEqual {..} | OpCode::LessEqual {..} => {
                compare::handle(op, locals)
            }

            OpCode::And {..} | OpCode::Or {..} | OpCode::Not {..} => {
                logic::handle(op, locals)
            }

            OpCode::ArrayInit {..} | OpCode::BoolArrayInit {..} | OpCode::SetInit {..} | OpCode::MapInit {..} | 
            OpCode::Has {..} | OpCode::GetIndex {..} | OpCode::SetIndex {..} | OpCode::StrAppendElement {..} |
            OpCode::SetUnion {..} | OpCode::SetIntersection {..} | 
            OpCode::SetDifference {..} | OpCode::SetSymDifference {..} |
            OpCode::RandomChoice {..} | OpCode::IntConcat {..} | 
            OpCode::SetRange {..} | OpCode::RandomInt {..} | OpCode::RandomFloat {..} |
            OpCode::RowGet {..} | OpCode::TablePushRow {..} |
            OpCode::TableInitRow {..} => {
                collection::handle(self, op, locals, *ip)
            }

            OpCode::TableInit {..} | OpCode::TableBegin {..} => {
                collection::handle_table_init(self, op, locals)
            }

            OpCode::GetMember {..} | OpCode::SetMember {..} | OpCode::StrAppendMember {..} => {
                member::handle(self, op, locals, vm_arc, *ip)
            }

            OpCode::CastInt {..} | OpCode::CastFloat {..} | OpCode::CastString {..} | 
            OpCode::CastBool {..} | OpCode::Typeof {..} => {
                cast::handle(op, locals)
            }

            OpCode::Print {..} | OpCode::Input {..} | OpCode::TerminalWrite {..} |
            OpCode::JsonParse {..} | OpCode::MailTemplate {..} | OpCode::MailInit {..} | OpCode::MailSend {..} | OpCode::DateNow {..} | OpCode::DateFromString {..} |
            OpCode::PerfMs {..} | OpCode::PerfUs {..} | OpCode::PerfNs {..} |
            OpCode::JsonBind {..} | OpCode::JsonBindLocal {..} | OpCode::JsonInject {..} | OpCode::JsonInjectLocal {..} | OpCode::JsonFastGetPush {..} |
            OpCode::HttpCall {..} | OpCode::HttpRequest {..} | OpCode::HttpRespond {..} | OpCode::HttpServe {..} |
            OpCode::StoreRead {..} | OpCode::StoreWrite {..} | OpCode::StoreAppend {..} |
            OpCode::StoreExists {..} | OpCode::StoreDelete {..} | OpCode::StoreList {..} |
            OpCode::StoreIsDir {..} | OpCode::StoreSize {..} | OpCode::StoreMkdir {..} |
            OpCode::StoreGlob {..} | OpCode::StoreZip {..} | OpCode::StoreZipFiles {..} | OpCode::StoreUnzip {..} |
            OpCode::CryptoHash {..} | OpCode::CryptoVerify {..} | OpCode::CryptoToken {..} |
            OpCode::EnvGet {..} | OpCode::EnvArgs {..} |
            OpCode::TerminalClear {..} | OpCode::TerminalRaw {..} | OpCode::TerminalNormal {..} |
            OpCode::TerminalCursor {..} | OpCode::TerminalMove {..} |
            OpCode::TerminalRun {..} | OpCode::TerminalExit {..} |
            OpCode::InputKey {..} | OpCode::InputKeyWait {..} | OpCode::InputReady {..} |
            OpCode::DatabaseInit {..} | OpCode::HaltAlert {..} | OpCode::HaltError {..} | OpCode::HaltFatal {..} |
            OpCode::LoadHaltPayload {..} | OpCode::HaltRecover | OpCode::HaltTerminate => {
                builtin_ops::handle(self, op, locals, vm_arc, *ip)
            }

            OpCode::Jump {..} | OpCode::JumpIfFalse {..} | OpCode::JumpIfTrue {..} |
            OpCode::LoopNext {..} | OpCode::LoopPrev {..} |
            OpCode::IncLocalLoopNext {..} | OpCode::DecLocalLoopPrev {..} |
            OpCode::IncVarLoopNext {..} | OpCode::DecVarLoopPrev {..} |
            OpCode::ArrayLoopNext {..} | OpCode::TableIter {..} |
            OpCode::Call {..} | OpCode::Return {..} | OpCode::ReturnVoid | 
            OpCode::FiberCreate {..} | OpCode::Yield {..} | OpCode::YieldWithTarget {..} | 
            OpCode::YieldVoid | OpCode::Wait {..} | OpCode::Halt => {
                control::handle(self, op, locals, vm_arc, ip)
            }

            OpCode::MethodCall { dst, kind, base, arg_count } => {
                Some(self.with_method_args(locals, dst, base, arg_count, *ip, |executor, receiver, args, locals| {
                    executor.handle_method_call(dst, receiver, kind, args, None, *ip, locals, vm_arc)
                }))
            }
            OpCode::MethodCallCustom { dst, method_name_idx, base, arg_count } => {
                Some(self.with_method_args(locals, dst, base, arg_count, *ip, |executor, receiver, args, locals| {
                    let name = executor.const_string(method_name_idx);
                    executor.handle_method_call_custom(dst, receiver, name.as_str(), args, *ip, locals, vm_arc)
                }))
            }
            OpCode::MethodCallNamed { dst, kind, base, arg_count, names_idx } => {
                Some(self.with_method_args(locals, dst, base, arg_count, *ip, |executor, receiver, args, locals| {
                    let names = executor.const_name_list(names_idx);
                    executor.handle_method_call(dst, receiver, kind, args, names.as_deref().map(Vec::as_slice), *ip, locals, vm_arc)
                }))
            }
        }
    }

    #[inline]
    fn with_method_args(
        &mut self,
        locals: &mut [Value],
        dst: u8,
        base: u8,
        arg_count: u8,
        ip: usize,
        dispatch: impl FnOnce(&mut Self, Value, &[Value], &mut [Value]) -> OpResult,
    ) -> OpResult {
        let Some(window) = MethodCallWindow::new(base, usize::from(arg_count)).filter(|window| window.fits(dst, locals.len())) else {
            return self.raise_runtime_error("R502: invalid method argument window".to_owned(), ip);
        };
        let receiver = locals[usize::from(base)];
        let args = &locals[window.arguments()];
        let mut inline = [Value::from_bool(false); 16];
        if let Some(buffer) = inline.get_mut(..args.len()) {
            buffer.copy_from_slice(args);
            dispatch(self, receiver, buffer, locals)
        } else {
            let args = args.to_vec();
            dispatch(self, receiver, &args, locals)
        }
    }
}


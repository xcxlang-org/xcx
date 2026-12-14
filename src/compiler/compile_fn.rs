use std::sync::Arc;
use crate::frontend::ast::Stmt;
use crate::frontend::ast::Type;
use crate::intern::StringId;
use crate::vm::opcode::OpCode;
use crate::vm::opcode::Chunk;
use crate::vm::value::Value;
use crate::compiler::{FunctionCompiler, CompileContext, CompileResult};

pub(crate) fn return_default_for_type(ty: &Type) -> Option<Value> {
    match ty {
        Type::Int => Some(Value::from_i64(0)),
        Type::Float => Some(Value::from_f64(0.0)),
        Type::Bool => Some(Value::from_bool(false)),
        Type::String => Some(Value::from_string(Arc::new(crate::vm::object::StringObj::new(Vec::new())))),
        Type::Date => Some(Value::from_date(0)),
        _ => None,
    }
}

impl FunctionCompiler {
    pub(crate) fn finish_callable<'a>(
        self,
        name: String,
        is_fiber: bool,
        param_count: usize,
        parameters: impl IntoIterator<Item = (usize, &'a Type)>,
        return_type: Option<&Type>,
        halt_pads: Vec<(u8, usize)>,
    ) -> Chunk {
        let mut chunk = Chunk::new(
            self.bytecode, self.spans, is_fiber,
            self.max_locals_used.max(self.next_local), name, param_count,
        );
        chunk.param_types.resize(param_count, crate::vm::opcode::TypeTag::Unknown);
        for (slot, ty) in parameters {
            if let Some(tag) = chunk.param_types.get_mut(slot) {
                *tag = crate::hir::compile_hir::declared_type_tag(ty);
            }
        }
        if !is_fiber {
            chunk.ret_default = return_type.and_then(return_default_for_type);
        }
        if !halt_pads.is_empty() {
            chunk.halt_pads = Arc::new(halt_pads);
        }
        chunk
    }

    pub fn compile_fn_def(&mut self, name: &StringId, params: &[(Type, StringId)], return_type: Option<&Type>, body: &[Stmt], stmt: &Stmt, ctx: &mut CompileContext) -> CompileResult<()> {
        let mut fc = self.nested(None);
        for (i, (ty, pname)) in params.iter().enumerate() {
            fc.define_local(*pname, i);
            fc.local_types.insert(*pname, ty.clone());
        }
        fc.next_local = params.len();
        fc.sync_max_locals()?;
        for s in body { fc.compile_stmt(s, ctx)?; }
        if fc.bytecode.is_empty() || !matches!(fc.bytecode.last(), Some(OpCode::Return { .. }) | Some(OpCode::ReturnVoid)) {
            fc.emit(OpCode::ReturnVoid, &stmt.span);
        }
        let name_str = ctx.interner.lookup(*name).to_string();
        let parameters = params.iter().map(|(ty, _)| ty).enumerate();
        let chunk = fc.finish_callable(name_str, false, params.len(), parameters, return_type, Vec::new());
        let fid = ctx.func_indices.get(name).copied().unwrap_or(0);
        ctx.functions[fid] = std::sync::Arc::new(chunk);
        Ok(())
    }
}

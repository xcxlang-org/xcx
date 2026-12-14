use crate::frontend::ast::Stmt;
use crate::vm::opcode::{OpCode, MethodKind};
use crate::vm::value::Value;
use crate::vm::opcode::Chunk;
use crate::vm::object::StringObj;
use crate::intern::{Interner, StringId};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::mapping;
use super::defaults;
use super::globals;
use super::{CompileError, CompileResult};
use super::registers::{register_at, RegisterWindow, REGISTER_LIMIT};

const BUILT_INS: [&str; 5] = ["json", "date", "random", "store", "input"];

pub struct Compiler {
    pub globals: HashMap<StringId, usize>,
    pub global_types: HashMap<StringId, crate::frontend::ast::Type>,
    pub func_indices: HashMap<StringId, usize>,
    pub functions: Vec<Arc<Chunk>>,
    pub constants: Vec<Value>,
    pub string_constants: HashMap<Vec<u8>, usize>,
    pub numeric_constants: HashMap<(u64, u64), usize>,
    pub disable_inline: bool,
}

pub struct CompiledProgram {
    pub(crate) entry: Chunk,
    pub(crate) context: crate::vm::SharedContext,
}

#[derive(Default)]
pub(crate) struct SubmissionCompiler {
    compiler: Compiler,
    values: Vec<Arc<super::constant_pool::ProgramValues>>,
}

impl SubmissionCompiler {
    pub(crate) fn try_compile(
        &mut self,
        program: &crate::frontend::ast::Program,
        interner: &mut Interner,
    ) -> CompileResult<CompiledProgram> {
        let previous = &self.compiler;
        let first_constant = previous.constants.len();
        let first_function = previous.functions.len();
        let mut compiler = Compiler {
            globals: previous.globals.clone(),
            global_types: previous.global_types.clone(),
            func_indices: previous.func_indices.clone(),
            functions: previous.functions.clone(),
            constants: previous.constants.clone(),
            string_constants: previous.string_constants.clone(),
            numeric_constants: previous.numeric_constants.clone(),
            disable_inline: previous.disable_inline,
        };

        let mut entry = match compiler.compile_entry(program, interner) {
            Ok(entry) => entry,
            Err(error) => {
                compiler.discard_values(first_constant, first_function);
                return Err(error);
            }
        };
        let new_functions = &mut compiler.functions[first_function..];
        let values = Arc::new(super::constant_pool::ProgramValues {
            constants: Arc::new(compiler.constants[first_constant..].to_vec()),
            defaults: new_functions.iter().filter_map(|chunk| chunk.ret_default).collect(),
        });
        entry.program_values = Some(Arc::clone(&values));
        for chunk in new_functions {
            Arc::make_mut(chunk).program_values = Some(Arc::clone(&values));
        }
        let context = crate::vm::SharedContext {
            constants: Arc::new(compiler.constants.clone()),
            functions: Arc::new(compiler.functions.clone()),
            http_req: None,
        };
        self.values.push(values);
        self.compiler = compiler;
        Ok(CompiledProgram { entry, context })
    }
}

impl Default for Compiler {
    fn default() -> Self {
        Self::new()
    }
}

impl CompiledProgram {
    pub fn entry(&self) -> &Chunk {
        &self.entry
    }

    pub fn constants(&self) -> &[Value] {
        &self.context.constants
    }

    pub fn functions(&self) -> &[Arc<Chunk>] {
        &self.context.functions
    }
}

pub struct CompileContext<'a> {
    pub constants: &'a mut Vec<Value>,
    pub string_constants: &'a mut HashMap<Vec<u8>, usize>,
    pub numeric_constants: &'a mut HashMap<(u64, u64), usize>,
    pub functions: &'a mut Vec<Arc<Chunk>>,
    pub func_indices: &'a HashMap<StringId, usize>,
    pub globals: &'a HashMap<StringId, usize>,
    pub global_types: &'a HashMap<StringId, crate::frontend::ast::Type>,
    pub interner: &'a mut Interner,
}

#[derive(Clone, Copy)]
pub(crate) struct EmissionCheckpoint {
    constants: usize,
    functions: usize,
}

impl CompileContext<'_> {
    pub(crate) fn emission_checkpoint(&self) -> EmissionCheckpoint {
        EmissionCheckpoint { constants: self.constants.len(), functions: self.functions.len() }
    }

    pub(crate) fn discard_emission(&mut self, checkpoint: EmissionCheckpoint) {
        self.string_constants.retain(|_, index| *index < checkpoint.constants);
        self.numeric_constants.retain(|_, index| *index < checkpoint.constants);
        super::constant_pool::discard_values(self.constants, self.functions, checkpoint.constants, checkpoint.functions);
    }
}

#[derive(Debug, Clone)]
pub struct LoopFrame {
    pub breaks: Vec<usize>,
    pub continues: Vec<usize>,
    pub fiber_reg: Option<usize>,
}

pub(crate) struct InlineFrame {
    pub(crate) result: Option<InlineResult>,
    pub(crate) returns: Vec<usize>,
}

pub(crate) struct InlineResult {
    pub(crate) register: u8,
    pub(crate) return_type: Option<crate::sema::types::Type>,
}

pub struct FunctionCompiler {
    pub bytecode: Vec<OpCode>,
    pub spans: Vec<crate::error::Span>,
    pub scopes: Vec<HashMap<StringId, usize>>,
    pub next_local: usize,
    pub loop_stack: Vec<LoopFrame>,
    pub parent_locals: Option<HashMap<StringId, usize>>,
    pub local_types: HashMap<StringId, crate::frontend::ast::Type>,
    pub captures: Vec<StringId>,
    pub is_main: bool,
    pub is_table_lambda: bool,
    pub max_locals_used: usize,
    pub(crate) inline_frames: Vec<InlineFrame>,
    pub(crate) hir_locals: Arc<[crate::hir::HirLocalDef]>,
    pub(crate) hir_registers: Vec<usize>,
    pub(crate) hir_branch_bindings: Vec<Vec<HashMap<StringId, usize>>>,
    pub(crate) query_globals: Option<Arc<HashSet<StringId>>>,
    pub local_regs: HashSet<usize>,
    pub reg_floor: usize,
}

impl FunctionCompiler {
    pub fn new(is_main: bool, parent_locals: Option<HashMap<StringId, usize>>) -> Self {
        Self {
            bytecode: Vec::new(),
            spans: Vec::new(),
            scopes: vec![HashMap::new()],
            next_local: 0,
            max_locals_used: 0,
            loop_stack: Vec::new(),
            parent_locals,
            local_types: HashMap::new(),
            captures: Vec::new(),
            is_main,
            is_table_lambda: false,
            inline_frames: Vec::new(),
            hir_locals: Arc::from([]),
            hir_registers: Vec::new(),
            hir_branch_bindings: Vec::new(),
            query_globals: None,
            local_regs: HashSet::new(),
            reg_floor: 0,
        }
    }

    pub(crate) fn nested(&self, locals: Option<HashMap<StringId, usize>>) -> Self {
        let mut compiler = Self::new(false, locals);
        compiler.query_globals.clone_from(&self.query_globals);
        compiler
    }

    pub fn map_method_kind(&self, name: &str) -> Option<MethodKind> {
        mapping::map_method_kind(name)
    }

    pub fn get_default_value(&self, ty: &crate::frontend::ast::Type, ctx: &mut CompileContext) -> Value {
        defaults::get_default_value(ty, ctx)
    }

    pub fn sync_max_locals(&mut self) -> CompileResult<()> {
        if self.next_local > REGISTER_LIMIT { return Err(CompileError::register_capacity()); }
        if self.next_local > self.max_locals_used {
            self.max_locals_used = self.next_local;
        }
        Ok(())
    }

    pub fn reserve_registers(&mut self, count: usize) -> CompileResult<RegisterWindow> {
        let window = RegisterWindow::new(self.next_local, count)?;
        self.next_local = window.end();
        self.sync_max_locals()?;
        Ok(window)
    }

    pub fn push_reg(&mut self) -> CompileResult<u8> {
        Ok(self.reserve_registers(1)?.base())
    }

    pub fn register_at(&self, slot: usize) -> CompileResult<u8> {
        register_at(slot)
    }

    pub(crate) fn hir_slot(&self, local: crate::hir::HirLocal) -> usize {
        if self.hir_registers.is_empty() {
            local as usize
        } else {
            self.hir_registers[local as usize]
        }
    }

    pub(crate) fn hir_register(&self, local: crate::hir::HirLocal) -> CompileResult<u8> {
        self.register_at(self.hir_slot(local))
    }

    pub fn pop_reg(&mut self) {
        if self.next_local > self.reg_floor {
            let reg_to_pop = self.next_local - 1;
            let is_local = self.scopes.iter().any(|scope| {
                scope.values().any(|&slot| slot == reg_to_pop)
            });
            if !is_local {
                self.next_local -= 1;
            }
        }
    }
}

impl Compiler {
    pub fn new() -> Self {
        Self {
            globals: HashMap::new(),
            global_types: HashMap::new(),
            func_indices: HashMap::new(),
            functions: Vec::new(),
            constants: Vec::new(),
            string_constants: HashMap::new(),
            numeric_constants: HashMap::new(),
            disable_inline: false,
        }
    }

    pub fn compile(&mut self, program: &crate::frontend::ast::Program, interner: &mut Interner) -> (Chunk, Arc<Vec<Value>>, Arc<Vec<Arc<Chunk>>>) {
        self.try_compile(program, interner).unwrap_or_else(|error| panic!("{error}"))
    }

    pub fn try_compile(&mut self, program: &crate::frontend::ast::Program, interner: &mut Interner) -> CompileResult<(Chunk, Arc<Vec<Value>>, Arc<Vec<Arc<Chunk>>>)> {
        let result = self.compile_entry(program, interner);
        self.string_constants.clear();
        self.numeric_constants.clear();
        self.func_indices.clear();
        let entry = match result {
            Ok(entry) => entry,
            Err(error) => {
                self.discard_values(0, 0);
                self.globals.clear();
                self.global_types.clear();
                return Err(error);
            }
        };
        Ok((entry, Arc::new(std::mem::take(&mut self.constants)), Arc::new(std::mem::take(&mut self.functions))))
    }

    fn discard_values(&mut self, first_constant: usize, first_function: usize) {
        super::constant_pool::discard_values(&mut self.constants, &mut self.functions, first_constant, first_function);
    }

    pub fn try_compile_owned(
        &mut self,
        program: &crate::frontend::ast::Program,
        interner: &mut Interner,
    ) -> CompileResult<CompiledProgram> {
        let (mut entry, constants, mut functions) = self.try_compile(program, interner)?;
        let values = Arc::new(super::constant_pool::ProgramValues {
            constants: Arc::clone(&constants),
            defaults: functions.iter().filter_map(|chunk| chunk.ret_default).collect(),
        });
        entry.program_values = Some(Arc::clone(&values));
        for chunk in Arc::make_mut(&mut functions) {
            Arc::make_mut(chunk).program_values = Some(Arc::clone(&values));
        }
        Ok(CompiledProgram {
            entry,
            context: crate::vm::SharedContext { constants, functions, http_req: None },
        })
    }

    fn compile_entry(&mut self, program: &crate::frontend::ast::Program, interner: &mut Interner) -> CompileResult<Chunk> {
        let mut main_compiler = FunctionCompiler::new(true, None);
        for (i, name) in BUILT_INS.iter().enumerate() {
            let id = interner.intern(name);
            self.globals.insert(id, i);
            
            let val = Value::from_string(Arc::new(StringObj::new(name.to_string().into_bytes())));
            let val_idx = super::constant_pool::add_string_constant(
                &mut self.constants, &mut self.string_constants, val,
            );
            let dst = main_compiler.push_reg()?;
            main_compiler.emit(OpCode::LoadConst { dst, idx: val_idx }, &crate::error::Span::default());
            main_compiler.emit(OpCode::SetVar { idx: i as u32, src: dst }, &crate::error::Span::default());
            main_compiler.pop_reg();
        }
        let entry_globals = self.globals.clone();
        main_compiler.query_globals = Some(Arc::new(entry_globals.keys().copied().collect()));
        globals::register_globals_recursive(&program.stmts, &mut self.globals, &mut self.func_indices, &mut self.functions, &mut self.global_types, true);
        
        let mut ctx = CompileContext {
            constants: &mut self.constants,
            string_constants: &mut self.string_constants,
            numeric_constants: &mut self.numeric_constants,
            functions: &mut self.functions,
            func_indices: &self.func_indices,
            globals: &self.globals,
            global_types: &self.global_types,
            interner,
        };

        
        let hir_funcs = crate::hir::lower::lower_program_in_scope(program, &self.func_indices, &self.globals, entry_globals);
        let inline_plan = (!self.disable_inline).then(|| crate::hir::pass::InlinePlan::new(&hir_funcs, ctx.interner));

        for stmt in &program.stmts {
            match &stmt.kind {
                crate::frontend::ast::StmtKind::FunctionDef { name, params, body, .. } => {
                    let fid = *self.func_indices.get(name).unwrap();
                    let name_str = ctx.interner.lookup(*name).to_string();
                    if let Some(hir) = hir_funcs.get(&(fid as u32)) {
                        let chunk = match &inline_plan {
                            Some(plan) => crate::hir::compile_hir::compile_inlined_hir(plan, fid as u32, hir, &mut ctx, name_str, params.len()),
                            None => crate::hir::compile_hir_to_chunk(hir, false, &mut ctx, name_str, params.len()),
                        }.map_err(|error| error.at(stmt.span))?;
                        ctx.functions[fid] = Arc::new(chunk);
                    } else {
                        let chunk = compile_function_in_scope(main_compiler.nested(None), params, body, false, &mut ctx, name_str).map_err(|error| error.at(stmt.span))?;
                        ctx.functions[fid] = Arc::new(chunk);
                    }
                }
                crate::frontend::ast::StmtKind::FiberDef { name, params, body, .. } => {
                    let fid = *self.func_indices.get(name).unwrap();
                    let name_str = ctx.interner.lookup(*name).to_string();
                    if let Some(hir) = hir_funcs.get(&(fid as u32)) {
                        let chunk = crate::hir::compile_hir_to_chunk(hir, true, &mut ctx, name_str, params.len()).map_err(|error| error.at(stmt.span))?;
                        ctx.functions[fid] = Arc::new(chunk);
                    } else {
                        let chunk = compile_function_in_scope(main_compiler.nested(None), params, body, true, &mut ctx, name_str).map_err(|error| error.at(stmt.span))?;
                        ctx.functions[fid] = Arc::new(chunk);
                    }
                }
                _ => main_compiler.compile_stmt(stmt, &mut ctx)?,
            }
        }
        
        main_compiler.max_locals_used = main_compiler.max_locals_used.max(main_compiler.next_local);
        Ok(Chunk::new(main_compiler.bytecode, main_compiler.spans, false, main_compiler.max_locals_used, "main".to_string(), 0))
    }
}

pub fn compile_function_helper(
    params: &[(crate::frontend::ast::Type, StringId)],
    body: &[Stmt],
    is_fiber: bool,
    ctx: &mut CompileContext,
    name: String,
) -> CompileResult<Chunk> {
    compile_function_in_scope(FunctionCompiler::new(false, None), params, body, is_fiber, ctx, name)
}

fn compile_function_in_scope(
    mut compiler: FunctionCompiler,
    params: &[(crate::frontend::ast::Type, StringId)],
    body: &[Stmt],
    is_fiber: bool,
    ctx: &mut CompileContext,
    name: String,
) -> CompileResult<Chunk> {
    for (i, (_, param_name)) in params.iter().enumerate() {
        compiler.define_local(*param_name, i);
    }
    compiler.next_local = params.len();
    compiler.sync_max_locals()?;
    for s in body {
        compiler.compile_stmt(s, ctx)?;
    }
    if !compiler.bytecode.last().map_or(false, |op| {
        matches!(op, OpCode::Return { .. } | OpCode::ReturnVoid)
    }) {
        compiler.emit(OpCode::ReturnVoid, &crate::error::Span::default());
    }
    let parameters = params.iter().map(|(ty, _)| ty).enumerate();
    Ok(compiler.finish_callable(name, is_fiber, params.len(), parameters, None, Vec::new()))
}

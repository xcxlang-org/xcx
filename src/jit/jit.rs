use cranelift::prelude::*;
use cranelift_jit::JITModule;
use cranelift_module::Module;

use super::builder::create_jit_builder;
use super::symbols::SymbolRegistry;

pub struct JIT {
    pub(crate) module: JITModule,
    pub(crate) ctx: codegen::Context,
    pub(crate) in_progress: std::collections::HashSet<usize>,
    pub(crate) inner_functions: std::collections::HashMap<usize, cranelift_module::FuncId>,
    pub(crate) probe_isa: std::sync::Arc<dyn codegen::isa::TargetIsa>,
    pub(crate) symbols: Option<SymbolRegistry>,
    pub(crate) source_spans: Vec<std::sync::Arc<Vec<crate::error::Span>>>,
}

impl JIT {
    pub fn new() -> Self {
        let builder = create_jit_builder();
        let module = JITModule::new(builder);
        let ctx = module.make_context();

        Self {
            module,
            ctx,
            in_progress: std::collections::HashSet::new(),
            inner_functions: std::collections::HashMap::new(),
            probe_isa: super::builder::probe_isa(),
            symbols: None,
            source_spans: Vec::new(),
        }
    }
}

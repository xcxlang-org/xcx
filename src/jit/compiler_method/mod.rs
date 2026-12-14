mod compile;
mod compiler_body;
mod ops_arith_cmp;
mod ops_collections;
mod ops_control;
mod ops_input;
mod ops_json_net;
mod ops_mail;
mod ops_load_store;
mod ops_terminal;

pub(crate) use compile::CompileOutcome;

const PAD_UNIT_BYTES: usize = 11;
const ALIGN_ATTEMPTS: u32 = 4;

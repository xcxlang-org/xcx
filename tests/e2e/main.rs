//! End-to-end suite: every test spawns the real CLI binary (subprocess) and
//! asserts on exit codes, stdout/stderr, or real network/HTTP behaviour.

#[path = "../common/mod.rs"]
pub mod common;

mod bundled_library_include;
mod cli_contract;
mod fiber_loop_state;
mod for_key_value_iteration;
mod halt_error_frame_recovery;
mod halt_exit_code;
mod halt_recovery;
mod hardening_phase1;
mod hardening_phase2;
mod hardening_phase3;
mod hardening_phase4;
mod http_body_limit;
mod jit_verifier_health;
mod json_concurrency;
mod json_delete;
mod json_parse_loop_ram;
mod json_scalar_tostr;
mod json_view_mutation;
mod lexer_diagnostics;
mod method_len_alias;
mod nested_definitions;
mod parse_malformed_literals;
mod parser_depth_limit;
mod parser_malformed_statements;
mod print_piped_output;
mod net_publish_body_integrity;
mod serve_body_validation;
mod serve_db_as_results;
mod serve_fatal_containment;
mod serve_hooks;
mod serve_max_body;
mod serve_workers;
mod serve_workers_scenarios;
mod ssrf_link_local;
mod string_float_concat_chain;

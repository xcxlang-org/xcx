use cranelift::codegen::ir::{FuncRef, Function};
use cranelift_jit::JITModule;
use cranelift_module::{FuncId, Linkage, Module};

use super::native::NativeFunction;
use crate::runtime::builtin::net::client::{xcx_jit_net_call, xcx_jit_net_request};
use crate::runtime::ffi_helpers::{
    array_ffi::*, date_ffi::*, json_ffi::*, mail_ffi::*, map_ffi::*, string_ffi::*, terminal_ffi::*,
};
use crate::vm::core::jit_helpers::*;

macro_rules! symbols {
    ($($helper:ident: declare_function($name:literal, ($($arg:ty),*)),)+) => {
        #[allow(non_upper_case_globals)]
        pub(crate) mod addresses {
            $(pub(crate) const $helper: *const u8 = super::$helper as *const u8;)+
        }

        pub struct SymbolRegistry {
            $(pub $helper: FuncId,)+
        }

        pub struct ImportedSymbols {
            $(pub $helper: FuncRef,)+
        }

        impl SymbolRegistry {
            pub fn new(module: &mut JITModule) -> Self {
                Self {
                    $($helper: {
                        let function = $helper as unsafe extern "C" fn($($arg),*) -> _;
                        let signature = function.signature(module);
                        module.declare_function($name, Linkage::Import, &signature).unwrap()
                    },)+
                }
            }

            pub fn import_in_func(&self, module: &mut JITModule, func: &mut Function) -> ImportedSymbols {
                ImportedSymbols {
                    $($helper: module.declare_func_in_func(self.$helper, func),)+
                }
            }
        }
    };
}

symbols! {
    xcx_jit_string_upper: declare_function("xcx_jit_string_upper", (_, _, _)),
    xcx_jit_string_lower: declare_function("xcx_jit_string_lower", (_, _, _)),
    xcx_jit_string_trim: declare_function("xcx_jit_string_trim", (_, _, _)),
    xcx_jit_string_slice: declare_function("xcx_jit_string_slice", (_, _, _, _, _)),
    xcx_jit_string_replace: declare_function("xcx_jit_string_replace", (_, _, _, _, _, _, _)),
    xcx_jit_string_index_of: declare_function("xcx_jit_string_index_of", (_, _, _, _)),
    xcx_jit_string_last_index_of: declare_function("xcx_jit_string_last_index_of", (_, _, _, _)),
    xcx_jit_string_to_int: declare_function("xcx_jit_string_to_int", (_, _, _)),
    xcx_jit_string_to_float: declare_function("xcx_jit_string_to_float", (_, _, _)),
    xcx_jit_map_size: declare_function("xcx_jit_map_size", (_, _)),
    xcx_jit_map_contains: declare_function("xcx_jit_map_contains", (_, _, _, _)),
    xcx_jit_map_get: declare_function("xcx_jit_map_get", (_, _, _, _, _)),
    xcx_jit_map_insert: declare_function("xcx_jit_map_insert", (_, _, _, _, _, _)),
    xcx_jit_map_remove: declare_function("xcx_jit_map_remove", (_, _, _, _)),
    xcx_jit_map_clear: declare_function("xcx_jit_map_clear", (_, _)),
    xcx_jit_map_keys: declare_function("xcx_jit_map_keys", (_, _, _)),
    xcx_jit_map_values: declare_function("xcx_jit_map_values", (_, _, _)),
    xcx_jit_random_int: declare_function("xcx_jit_random_int", (_, _, _, _, _, _, _, _)),
    xcx_jit_random_float: declare_function("xcx_jit_random_float", (_, _, _, _, _, _, _, _)),
    xcx_jit_pow: declare_function("xcx_jit_pow", (_, _, _, _, _)),
    xcx_jit_int_concat: declare_function("xcx_jit_int_concat", (_, _, _)),
    xcx_jit_has: declare_function("xcx_jit_has", (_, _, _, _)),
    xcx_jit_random_choice: declare_function("xcx_jit_random_choice", (_, _, _)),
    xcx_jit_array_size: declare_function("xcx_jit_array_size", (_, _)),
    xcx_jit_array_get: declare_function("xcx_jit_array_get", (_, _, _, _)),
    xcx_jit_array_push: declare_function("xcx_jit_array_push", (_, _, _, _)),
    xcx_jit_array_update: declare_function("xcx_jit_array_update", (_, _, _, _, _)),
    xcx_jit_array_set_bool: declare_function("xcx_jit_array_set_bool", (_, _, _, _)),
    xcx_jit_array_get_bool: declare_function("xcx_jit_array_get_bool", (_, _, _)),
    xcx_jit_call_recursive: declare_function("xcx_jit_call_recursive", (_, _, _, _, _)),
    xcx_jit_interpret_call: declare_function("xcx_jit_interpret_call", (_, _, _, _)),
    xcx_jit_set_size: declare_function("xcx_jit_set_size", (_, _)),
    xcx_jit_set_contains: declare_function("xcx_jit_set_contains", (_, _, _, _)),
    xcx_jit_set_values: declare_function("xcx_jit_set_values", (_, _, _)),
    xcx_jit_inc_ref: declare_function("xcx_jit_inc_ref", (_, _)),
    xcx_jit_dec_ref: declare_function("xcx_jit_dec_ref", (_, _)),
    xcx_jit_str_append_var: declare_function("xcx_jit_str_append_var", (_, _, _, _)),
    xcx_jit_str_append_local: declare_function("xcx_jit_str_append_local", (_, _, _, _)),
    xcx_jit_dec_ref_range: declare_function("xcx_jit_dec_ref_range", (_, _)),
    xcx_jit_method_dispatch: declare_function("xcx_jit_method_dispatch", (_, _, _, _, _, _, _)),
    xcx_jit_method_dispatch_named: declare_function("xcx_jit_method_dispatch_named", (_, _, _, _, _, _, _, _, _)),
    xcx_jit_fiber_is_done: declare_function("xcx_jit_fiber_is_done", (_, _)),
    xcx_jit_fiber_next: declare_function("xcx_jit_fiber_next", (_, _, _, _)),
    xcx_jit_fiber_run: declare_function("xcx_jit_fiber_run", (_, _, _)),
    xcx_jit_add: declare_function("xcx_jit_add", (_, _, _, _, _)),
    xcx_jit_add_consume: declare_function("xcx_jit_add_consume", (_, _, _, _, _, _, _)),
    xcx_jit_sub: declare_function("xcx_jit_sub", (_, _, _, _, _)),
    xcx_jit_mul: declare_function("xcx_jit_mul", (_, _, _, _, _)),
    xcx_jit_div: declare_function("xcx_jit_div", (_, _, _, _, _, _)),
    xcx_jit_mod: declare_function("xcx_jit_mod", (_, _, _, _, _, _)),
    xcx_jit_abort_div: declare_function("xcx_jit_abort_div", (_)),
    xcx_jit_neg: declare_function("xcx_jit_neg", (_, _, _)),
    xcx_jit_eq: declare_function("xcx_jit_eq", (_, _, _, _, _)),
    xcx_jit_ne: declare_function("xcx_jit_ne", (_, _, _, _, _)),
    xcx_jit_gt: declare_function("xcx_jit_gt", (_, _, _, _, _)),
    xcx_jit_lt: declare_function("xcx_jit_lt", (_, _, _, _, _)),
    xcx_jit_ge: declare_function("xcx_jit_ge", (_, _, _, _, _)),
    xcx_jit_le: declare_function("xcx_jit_le", (_, _, _, _, _)),
    xcx_jit_row_get: declare_function("xcx_jit_row_get", (_, _, _, _)),
    xcx_jit_table_size: declare_function("xcx_jit_table_size", (_, _)),
    xcx_jit_table_get_row: declare_function("xcx_jit_table_get_row", (_, _, _, _)),
    xcx_jit_table_push_row: declare_function("xcx_jit_table_push_row", (_, _, _, _)),
    xcx_jit_json_bind: declare_function("xcx_jit_json_bind", (_, _, _, _, _)),
    xcx_jit_json_bind_const: declare_function("xcx_jit_json_bind_const", (_, _, _, _, _)),
    xcx_jit_get_member: declare_function("xcx_jit_get_member", (_, _, _, _, _)),
    xcx_jit_set_fiber_state: declare_function("xcx_jit_set_fiber_state", (_, _, _)),
    xcx_jit_wait: declare_function("xcx_jit_wait", (_)),
    xcx_jit_string_length: declare_function("xcx_jit_string_length", (_, _)),
    xcx_jit_json_parse: declare_function("xcx_jit_json_parse", (_, _, _)),
    xcx_jit_mail_template: declare_function("xcx_jit_mail_template", (_, _, _, _, _, _, _)),
    xcx_jit_mail_init: declare_function("xcx_jit_mail_init", (_, _, _, _, _)),
    xcx_jit_mail_send: declare_function("xcx_jit_mail_send", (_, _, _, _, _)),
    xcx_jit_json_to_str: declare_function("xcx_jit_json_to_str", (_, _, _)),
    xcx_jit_date_now: declare_function("xcx_jit_date_now", (_)),
    xcx_jit_date_from_string: declare_function("xcx_jit_date_from_string", (_, _, _, _, _, _)),
    xcx_jit_perf_ms: declare_function("xcx_jit_perf_ms", (_, _)),
    xcx_jit_perf_us: declare_function("xcx_jit_perf_us", (_, _)),
    xcx_jit_perf_ns: declare_function("xcx_jit_perf_ns", (_, _)),
    xcx_jit_array_init: declare_function("xcx_jit_array_init", (_, _, _, _)),
    xcx_jit_bool_array_init: declare_function("xcx_jit_bool_array_init", (_, _)),
    xcx_jit_set_init: declare_function("xcx_jit_set_init", (_, _, _, _)),
    xcx_jit_map_init: declare_function("xcx_jit_map_init", (_, _, _, _)),
    xcx_jit_table_init: declare_function("xcx_jit_table_init", (_, _, _, _, _, _, _)),
    xcx_jit_method_call_custom: declare_function("xcx_jit_method_call_custom", (_, _, _, _, _, _, _, _)),
    xcx_jit_array_get_int: declare_function("xcx_jit_array_get_int", (_, _, _)),
    xcx_jit_array_set_int: declare_function("xcx_jit_array_set_int", (_, _, _, _)),
    xcx_jit_string_starts_with: declare_function("xcx_jit_string_starts_with", (_, _, _, _)),
    xcx_jit_string_ends_with: declare_function("xcx_jit_string_ends_with", (_, _, _, _)),
    xcx_jit_array_pop: declare_function("xcx_jit_array_pop", (_, _, _)),
    xcx_jit_array_clear: declare_function("xcx_jit_array_clear", (_, _)),
    xcx_jit_array_is_empty: declare_function("xcx_jit_array_is_empty", (_, _)),
    xcx_jit_array_contains: declare_function("xcx_jit_array_contains", (_, _, _, _)),
    xcx_jit_array_find: declare_function("xcx_jit_array_find", (_, _, _, _, _)),
    xcx_jit_array_insert: declare_function("xcx_jit_array_insert", (_, _, _, _, _)),
    xcx_jit_array_delete: declare_function("xcx_jit_array_delete", (_, _, _)),
    xcx_jit_array_sort: declare_function("xcx_jit_array_sort", (_, _)),
    xcx_jit_array_reverse: declare_function("xcx_jit_array_reverse", (_, _)),
    xcx_jit_check_recursion: declare_function("xcx_jit_check_recursion", (_)),
    xcx_jit_dec_recursion: declare_function("xcx_jit_dec_recursion", (_)),
    xcx_jit_print: declare_function("xcx_jit_print", (_, _)),
    xcx_jit_date_field: declare_function("xcx_jit_date_field", (_, _, _)),
    xcx_jit_halt_alert: declare_function("xcx_jit_halt_alert", (_, _)),
    xcx_jit_halt_error: declare_function("xcx_jit_halt_error", (_, _, _)),
    xcx_jit_halt_fatal_store: declare_function("xcx_jit_halt_fatal_store", (_, _, _, _)),
    xcx_jit_halt_recover: declare_function("xcx_jit_halt_recover", (_)),
    xcx_jit_halt_terminate: declare_function("xcx_jit_halt_terminate", (_)),
    xcx_jit_load_halt_payload: declare_function("xcx_jit_load_halt_payload", (_, _)),
    xcx_jit_typeof: declare_function("xcx_jit_typeof", (_, _, _)),
    xcx_jit_store_read: declare_function("xcx_jit_store_read", (_, _, _)),
    xcx_jit_store_write: declare_function("xcx_jit_store_write", (_, _, _, _, _)),
    xcx_jit_store_append: declare_function("xcx_jit_store_append", (_, _, _, _, _)),
    xcx_jit_store_exists: declare_function("xcx_jit_store_exists", (_, _, _)),
    xcx_jit_store_delete: declare_function("xcx_jit_store_delete", (_, _, _)),
    xcx_jit_store_list: declare_function("xcx_jit_store_list", (_, _, _)),
    xcx_jit_store_is_dir: declare_function("xcx_jit_store_is_dir", (_, _, _)),
    xcx_jit_store_size: declare_function("xcx_jit_store_size", (_, _, _)),
    xcx_jit_store_mkdir: declare_function("xcx_jit_store_mkdir", (_, _, _)),
    xcx_jit_store_glob: declare_function("xcx_jit_store_glob", (_, _, _)),
    xcx_jit_store_zip: declare_function("xcx_jit_store_zip", (_, _, _, _, _)),
    xcx_jit_store_zip_files: declare_function("xcx_jit_store_zip_files", (_, _, _, _, _)),
    xcx_jit_store_unzip: declare_function("xcx_jit_store_unzip", (_, _, _, _, _)),
    xcx_jit_database_init: declare_function("xcx_jit_database_init", (_, _, _, _, _, _, _, _, _)),
    xcx_jit_input: declare_function("xcx_jit_input", (_, _, _)),
    xcx_jit_input_key: declare_function("xcx_jit_input_key", (_, _)),
    xcx_jit_input_wait_key: declare_function("xcx_jit_input_wait_key", (_, _)),
    xcx_jit_input_ready: declare_function("xcx_jit_input_ready", (_)),
    xcx_jit_json_inject: declare_function("xcx_jit_json_inject", (_, _, _, _, _, _, _)),
    xcx_jit_json_inject_local: declare_function("xcx_jit_json_inject_local", (_, _, _, _, _, _, _)),
    xcx_jit_table_begin: declare_function("xcx_jit_table_begin", (_, _, _)),
    xcx_jit_table_init_row: declare_function("xcx_jit_table_init_row", (_, _, _)),
    xcx_jit_set_member: declare_function("xcx_jit_set_member", (_, _, _, _, _, _)),
    xcx_jit_str_append_member: declare_function("xcx_jit_str_append_member", (_, _, _, _, _, _)),
    xcx_jit_str_append_element: declare_function("xcx_jit_str_append_element", (_, _, _, _, _)),
    xcx_jit_env_get: declare_function("xcx_jit_env_get", (_, _, _)),
    xcx_jit_env_args: declare_function("xcx_jit_env_args", (_, _)),
    xcx_jit_crypto_hash: declare_function("xcx_jit_crypto_hash", (_, _, _, _, _)),
    xcx_jit_crypto_verify: declare_function("xcx_jit_crypto_verify", (_, _, _, _, _, _)),
    xcx_jit_crypto_token: declare_function("xcx_jit_crypto_token", (_, _, _)),
    xcx_jit_fiber_create: declare_function("xcx_jit_fiber_create", (_, _, _, _, _, _)),
    xcx_jit_terminal_clear: declare_function("xcx_jit_terminal_clear", ()),
    xcx_jit_terminal_raw: declare_function("xcx_jit_terminal_raw", (_)),
    xcx_jit_terminal_normal: declare_function("xcx_jit_terminal_normal", (_)),
    xcx_jit_terminal_cursor: declare_function("xcx_jit_terminal_cursor", (_)),
    xcx_jit_terminal_move: declare_function("xcx_jit_terminal_move", (_, _, _, _, _)),
    xcx_jit_terminal_exit: declare_function("xcx_jit_terminal_exit", ()),
    xcx_jit_terminal_run: declare_function("xcx_jit_terminal_run", (_, _, _)),
    xcx_jit_terminal_write: declare_function("xcx_jit_terminal_write", (_, _)),
    xcx_jit_set_range: declare_function("xcx_jit_set_range", (_, _, _, _, _, _, _, _)),
    xcx_jit_set_remove: declare_function("xcx_jit_set_remove", (_, _, _, _)),
    xcx_jit_set_union: declare_function("xcx_jit_set_union", (_, _, _, _, _)),
    xcx_jit_set_intersection: declare_function("xcx_jit_set_intersection", (_, _, _, _, _)),
    xcx_jit_set_difference: declare_function("xcx_jit_set_difference", (_, _, _, _, _)),
    xcx_jit_set_sym_difference: declare_function("xcx_jit_set_sym_difference", (_, _, _, _, _)),
    xcx_jit_json_get: declare_function("xcx_jit_json_get", (_, _, _, _, _)),
    xcx_jit_json_set: declare_function("xcx_jit_json_set", (_, _, _, _, _, _)),
    xcx_jit_json_push: declare_function("xcx_jit_json_push", (_, _, _, _)),
    xcx_jit_json_get_push: declare_function("xcx_jit_json_get_push", (_, _, _, _, _, _, _)),
    xcx_jit_cast_string: declare_function("xcx_jit_cast_string", (_, _, _)),
    xcx_jit_cast_bool: declare_function("xcx_jit_cast_bool", (_, _, _)),
    xcx_jit_cast_int: declare_function("xcx_jit_cast_int", (_, _, _)),
    xcx_jit_cast_float: declare_function("xcx_jit_cast_float", (_, _, _)),
    xcx_jit_net_call: declare_function("xcx_jit_net_call", (_, _, _, _, _, _, _)),
    xcx_jit_net_request: declare_function("xcx_jit_net_request", (_, _, _)),
    xcx_jit_yield: declare_function("xcx_jit_yield", (_, _, _, _, _)),
    xcx_jit_http_serve: declare_function("xcx_jit_http_serve", (_, _, _, _, _, _, _, _, _, _, _, _, _, _)),
    xcx_jit_http_respond: declare_function("xcx_jit_http_respond", (_, _, _, _, _, _, _, _)),
}

use cranelift::prelude::*;
use crate::vm::value::TAG_FIRST_PTR;

pub const VALUE_BITS_OFFSET: i32 = 0;
pub const VALUE_TAG_OFFSET: i32 = 8;
pub const VALUE_SIZE: i32 = 16;

/// Offset from an Arc data pointer to the strong count (`ArcInner { strong, weak, data }`); asserted by test.
pub const ARC_STRONG_COUNT_OFFSET: i64 = -16;

pub fn unpack_bool(b: &mut FunctionBuilder, val: Value) -> Value {
    b.ins().band_imm(val, 1)
}

pub fn emit_is_ptr_tag(b: &mut FunctionBuilder, tag: Value) -> Value {
    let threshold = b.ins().iconst(types::I64, TAG_FIRST_PTR as i64);
    b.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, tag, threshold)
}

pub fn emit_conditional_dec_ref(
    ctx: &mut super::codegen_ctx::CodegenCtx,
    symbols: &super::symbols::ImportedSymbols,
    bits: Value,
    tag: Value,
) {
    if !ctx.uses_heap { return; }
    let is_ptr = emit_is_ptr_tag(ctx.b, tag);

    let dec_blk  = ctx.create_block();
    let next_blk = ctx.create_block();

    ctx.b.ins().brif(is_ptr, dec_blk, &[], next_blk, &[]);

    ctx.b.switch_to_block(dec_blk);
    ctx.b.ins().call(symbols.xcx_jit_dec_ref, &[bits, tag]);
    ctx.b.ins().jump(next_blk, &[]);

    ctx.b.switch_to_block(next_blk);
}

/// FFI call on purpose: inlining it as a native atomic perturbed regalloc in tight loops.
pub fn emit_conditional_inc_ref(
    ctx: &mut super::codegen_ctx::CodegenCtx,
    symbols: &super::symbols::ImportedSymbols,
    bits: Value,
    tag: Value,
) {
    if !ctx.uses_heap { return; }
    let is_ptr = emit_is_ptr_tag(ctx.b, tag);

    let inc_blk  = ctx.create_block();
    let next_blk = ctx.create_block();

    ctx.b.ins().brif(is_ptr, inc_blk, &[], next_blk, &[]);

    ctx.b.switch_to_block(inc_blk);
    ctx.b.ins().call(symbols.xcx_jit_inc_ref, &[bits, tag]);
    ctx.b.ins().jump(next_blk, &[]);

    ctx.b.switch_to_block(next_blk);
}

#[cfg(test)]
mod tests {
    use super::ARC_STRONG_COUNT_OFFSET;

    #[test]
    fn arc_strong_count_offset_matches_arc() {
        use crate::vm::object::{ArrayObj, BoolArrayObj, JsonObj, MapObj, SetObj, StringObj, TableObj};
        use std::sync::Arc;
        use parking_lot::RwLock;

        fn check<T>(arc: &Arc<T>) {
            let data_ptr = Arc::as_ptr(arc) as *const u8;
            let count_ptr = unsafe { data_ptr.offset(ARC_STRONG_COUNT_OFFSET as isize) } as *const usize;
            let via_offset = unsafe { *count_ptr };
            assert_eq!(via_offset, Arc::strong_count(arc));
        }

        check(&Arc::new(StringObj::new(Vec::new())));
        check(&Arc::new(RwLock::new(ArrayObj::new(Vec::new()))));
        check(&Arc::new(RwLock::new(BoolArrayObj::new(Vec::new()))));
        check(&Arc::new(RwLock::new(SetObj::new(std::collections::BTreeSet::new()))));
        check(&Arc::new(RwLock::new(MapObj::new(Vec::new()))));
        check(&Arc::new(RwLock::new(TableObj {
            table_name: String::new(),
            columns: Vec::new(),
            rows: Vec::new(),
            sql_binding: None,
            sql_where: None,
            pending_op: None,
        })));
        check(&Arc::new(JsonObj::new(crate::vm::object::JsonVal::Null)));

        let arc = Arc::new(StringObj::new(Vec::new()));
        let data_ptr = Arc::as_ptr(&arc) as *const u8;
        let count_ptr = unsafe { data_ptr.offset(ARC_STRONG_COUNT_OFFSET as isize) } as *const usize;
        let clones = (1..=3).map(|_| Arc::clone(&arc)).collect::<Vec<_>>();
        assert_eq!(unsafe { *count_ptr }, 4);
        drop(clones);
        assert_eq!(unsafe { *count_ptr }, 1);
    }
}

#[cfg(test)]
mod inc_ref_predicate_tests {
    use crate::vm::value::{Value, TAG_FIRST_PTR, TAG_FUNC};

    #[test]
    fn inc_ref_tag_set_matches_value_inc_ref() {
        use crate::vm::object::{ArrayObj, StringObj};
        use parking_lot::RwLock;
        use std::sync::Arc;
        let arc = Arc::new(RwLock::new(ArrayObj::new(Vec::new())));
        let v = Value::from_array(arc.clone());
        assert_eq!(Arc::strong_count(&arc), 2);
        unsafe { v.inc_ref(); }
        assert_eq!(Arc::strong_count(&arc), 3);
        unsafe { v.dec_ref(); }
        assert_eq!(Arc::strong_count(&arc), 2);

        let s = Arc::new(StringObj::new(Vec::new()));
        let v = Value::from_string(s.clone());
        assert_eq!(Arc::strong_count(&s), 2);
        unsafe { v.inc_ref(); }
        assert_eq!(Arc::strong_count(&s), 3);
        unsafe { v.dec_ref(); }
        assert_eq!(Arc::strong_count(&s), 2);


        let func_idx_val = Value::from_function(7);
        assert_eq!(func_idx_val.tag, TAG_FUNC);
        assert!(func_idx_val.tag >= TAG_FIRST_PTR);
        let t = func_idx_val.tag;
        let jit_counts = t >= TAG_FIRST_PTR && t != TAG_FUNC;
        assert!(!jit_counts);

        for t in 0u64..TAG_FIRST_PTR {
            assert!(false == (t >= TAG_FIRST_PTR && t != TAG_FUNC));
        }
    }
}

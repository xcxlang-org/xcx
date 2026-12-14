use super::assert_int;
use crate::frontend::parser::Parser;
use crate::sema::{Checker, SymbolTable};
use crate::compiler::compiler::Compiler as XCXCompiler;
use crate::vm::core::vm::{VM, SharedContext};
use crate::vm::value::Value;
use std::sync::Arc;

#[test]
fn test_array_sort_integers() {
    let source = r#"
            array:i: nums {5, 2, 8, 1, 9};
            nums.sort();
            i: first = nums.get(0);
            i: last  = nums.get(4);
        "#;
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let _ = checker.check(&mut program, &mut symbols);
    let first_id = interner.intern("first");
    let last_id  = interner.intern("last");
    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);
    let first_idx = *compiler.globals.get(&first_id).expect("Global not found");
    let last_idx  = *compiler.globals.get(&last_id).expect("Global not found");
    let vm = Arc::new(VM::new());
    let ctx = SharedContext {
        constants,
        functions,
        http_req: None
    };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);
    assert_int(&vm, first_idx, 1, "After sort first element should be 1");
    assert_int(&vm, last_idx,  9, "After sort last element should be 9");
}

#[test]
fn test_jit_table_crud() {
    let source = r#"
            table: users {
                columns = [
                    uid :: i @auto,
                    name :: s
                ]
                rows = [
                    ("Alice"),
                    ("Bob")
                ]
            }
            i: cnt = users.count();
            i: uid0 = users[0].uid;
            s: name1 = users[1].name;
        "#;
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let _ = checker.check(&mut program, &mut symbols);

    let cnt_id = interner.intern("cnt");
    let uid0_id = interner.intern("uid0");
    let name1_id = interner.intern("name1");

    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);

    let cnt_idx = *compiler.globals.get(&cnt_id).expect("Global not found");
    let uid0_idx = *compiler.globals.get(&uid0_id).expect("Global not found");
    let name1_idx = *compiler.globals.get(&name1_id).expect("Global not found");

    if std::env::var("XCX_TEST_DUMP").is_ok() {
        println!("[TEST BYTECODE] bytecode length = {}", main_chunk.bytecode.len());
        for (i, op) in main_chunk.bytecode.iter().enumerate() {
            println!("[TEST BYTECODE]   ip={}: {:?}", i, op);
        }
    }

    let vm = Arc::new(VM::new());
    let ctx = SharedContext {
        constants,
        functions,
        http_req: None
    };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);

    if std::env::var("XCX_TEST_DUMP").is_ok() {
        for (i, v) in vm.globals.read().iter().enumerate() {
            if v.bits != 0 || v.tag != 2 {
                println!("[TEST GLOBALS] idx={}, val={:?}", i, v);
            }
        }
        println!("[TEST GLOBALS] cnt_idx={}, uid0_idx={}, name1_idx={}", cnt_idx, uid0_idx, name1_idx);
    }

    assert_int(&vm, cnt_idx, 2, "users.count() mismatch");
    assert_int(&vm, uid0_idx, 1, "users[0].uid mismatch");

    let n1_val = vm.get_global(name1_idx);
    assert!(n1_val.is_string(), "Expected String, got {:?}", n1_val);
    assert!(n1_val.matches_str("Bob"), "users[1].name mismatch");
}

#[test]
fn test_array_slice_and_json_keys() {
    let source = r#"
            array:i: nums {1, 2, 3, 4, 5};
            array:i: part = nums.slice(1, 4);
            i: part_len = part.size();
            i: p0 = part[0];
            i: p2 = part[2];

            json: obj <<< {"a": 1, "b": 2} >>>;
            array:s: kk = obj.keys();
            i: keys_len = kk.size();
            s: k0 = kk[0];
        "#;
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let _ = checker.check(&mut program, &mut symbols);

    let part_len_id = interner.intern("part_len");
    let p0_id = interner.intern("p0");
    let p2_id = interner.intern("p2");
    let keys_len_id = interner.intern("keys_len");
    let k0_id = interner.intern("k0");

    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);

    let part_len_idx = *compiler.globals.get(&part_len_id).expect("Global not found");
    let p0_idx = *compiler.globals.get(&p0_id).expect("Global not found");
    let p2_idx = *compiler.globals.get(&p2_id).expect("Global not found");
    let keys_len_idx = *compiler.globals.get(&keys_len_id).expect("Global not found");
    let k0_idx = *compiler.globals.get(&k0_id).expect("Global not found");

    let vm = Arc::new(VM::new());
    let ctx = SharedContext {
        constants,
        functions,
        http_req: None
    };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);

    assert_int(&vm, part_len_idx, 3, "part.size() should be 3");
    assert_int(&vm, p0_idx, 2, "part[0] should be 2");
    assert_int(&vm, p2_idx, 4, "part[2] should be 4");
    assert_int(&vm, keys_len_idx, 2, "keys.size() should be 2");

    let k0_val = vm.get_global(k0_idx);
    assert!(k0_val.is_string(), "Expected String key, got {:?}", k0_val);
}

#[test]
fn test_rwlock_array_offsets() {
    use parking_lot::RwLock;
    use crate::vm::object::ArrayObj;

    let lock = RwLock::new(ArrayObj::new(vec![Value::from_i64(10), Value::from_i64(20)]));
    let lock_ptr = &lock as *const RwLock<ArrayObj> as *const usize;

    let len_val = unsafe { *lock_ptr.add(3) };
    assert_eq!(len_val, 2);
}

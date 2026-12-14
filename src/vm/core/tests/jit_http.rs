use super::assert_int;
use crate::frontend::parser::Parser;
use crate::sema::{Checker, SymbolTable};
use crate::compiler::compiler::Compiler as XCXCompiler;
use crate::vm::core::vm::{VM, SharedContext};
use std::sync::Arc;

#[test]
fn test_http_client_local_server() {
    use std::thread;

    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let addr_str = server.server_addr().to_string();
    let port = addr_str.split(':').last().unwrap().parse::<u16>().unwrap();

    thread::spawn(move || {
        if let Ok(Some(request)) = server.recv_timeout(std::time::Duration::from_secs(5)) {
            let response = tiny_http::Response::from_string("{\"hello\":\"world\"}")
                .with_status_code(200);
            let _ = request.respond(response);
        }
    });

    let source = format!(r#"
            i: success = 0;
            json: res = net.get("http://127.0.0.1:{}");
            if (res.ok) then
                if (res.body.hello == "world") then
                    success = 42;
                end
            end
        "#, port);

    let mut parser = Parser::new(&source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let _ = checker.check(&mut program, &mut symbols);

    let success_id = interner.intern("success");
    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);
    let success_idx = *compiler.globals.get(&success_id).expect("Global not found");

    let vm = Arc::new(VM::new());
    let ctx = SharedContext {
        constants,
        functions,
        http_req: None
    };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);

    assert_int(&vm, success_idx, 42, "HTTP integration test failed");
}

#[test]
fn test_jit_fibonacci() {
    let source = r#"
            func fib(i: n -> i) {
                if (n < 2) then return n; end
                return fib(n - 1) + fib(n - 2);
            }
            i: result = fib(10);
        "#;
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let _ = checker.check(&mut program, &mut symbols);
    let id = interner.intern("result");
    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);
    let idx = *compiler.globals.get(&id).expect("Global not found");
    let vm = Arc::new(VM::new());
    let ctx = SharedContext {
        constants,
        functions,
        http_req: None
    };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);
    assert_int(&vm, idx, 55, "fib(10) should be 55");
}

#[test]
fn test_jit_sieve() {
    let source = r#"
            set:N: primes {2,,100};
            for p in 2 to 10 do
                if (primes.contains(p)) then
                    for mult in (p * p) to 100 @step p do
                        primes.remove(mult);
                    end
                end
            end
            i: count = primes.size();
        "#;
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let _ = checker.check(&mut program, &mut symbols);
    let id = interner.intern("count");
    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);
    let idx = *compiler.globals.get(&id).expect("Global not found");
    let vm = Arc::new(VM::new());
    let ctx = SharedContext {
        constants,
        functions,
        http_req: None
    };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);
    assert_int(&vm, idx, 25, "Primes up to 100 should be 25");
}

#[test]
fn test_jit_type_propagation_join() {
    let source = r#"
            func test_propagation(i: cond -> i) {
                i: x = 0;
                if (cond > 5) then
                    x = 42;
                else
                    x = 99;
                end
                return x;
            }
            i: result = 0;
            for idx in 0 to 10 do
                result = test_propagation(idx);
            end
        "#;
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let _ = checker.check(&mut program, &mut symbols);
    let id = interner.intern("result");
    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&mut program, &mut interner);
    let idx = *compiler.globals.get(&id).expect("Global not found");
    let vm = Arc::new(VM::new());
    let ctx = SharedContext {
        constants,
        functions,
        http_req: None
    };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);
    assert_int(&vm, idx, 42, "test_propagation(10) should be 42");
}

#[test]
fn test_parser_isolation_http() {
    let server_source = r#"
            fiber handler(json: req -> json) {
                yield net.respond(200, json.parse("{\"hello\":\"world\"}"));
            }
            serve: app {
                port = 8090,
                host = "127.0.0.1",
                routes = [
                    "GET /" :: handler
                ]
            }
        "#;

    let mut parser = Parser::new(server_source);
    let _program = parser.parse_program();

}

#[test]
fn test_http_serve_and_client_v6() {
    let dump = std::env::var("XCX_TEST_DUMP").is_ok();
    if dump { println!("**************************************************"); }


    let server_source = r#"
            fiber handler(json: req -> json) {
                yield net.respond(200, json.parse("{\"hello\":\"world\"}"));
            }
            serve: app {
                port = 8090,
                host = "localhost",
                routes = "GET /" :: handler
            }
        "#;

    let client_source = r#"
            i: result = 0;
            json: res = net.get("http://localhost:8090");
            if (res.ok) then
                if (res.body.hello == "world") then
                    result = 42;
                end
            end
            debug(result);
        "#;

    let mut parser_s = Parser::new(server_source);
    let mut program_s = parser_s.parse_program();

    let mut interner_s = parser_s.into_interner();
    let mut checker_s = Checker::new(&interner_s);
    let mut symbols_s = SymbolTable::new();
    let _ = checker_s.check(&mut program_s, &mut symbols_s);

    let mut compiler_s = XCXCompiler::new();

    let (main_chunk_s, constants_s, functions_s) = compiler_s.compile(&program_s, &mut interner_s);







    let vm_s = Arc::new(VM::new());
    let ctx_s = SharedContext {
        constants: constants_s,
        functions: functions_s,
        http_req: None
    };

    let vm_s_copy = vm_s.clone();

    std::thread::spawn(move || {

        vm_s_copy.run(Arc::new(main_chunk_s), ctx_s, &[]);
    });


    std::thread::sleep(std::time::Duration::from_millis(2000));


    let mut parser_c = Parser::new(client_source);
    let mut program_c = parser_c.parse_program();
    let mut interner_c = parser_c.into_interner();
    let mut checker_c = Checker::new(&interner_c);
    let mut symbols_c = SymbolTable::new();
    let _ = checker_c.check(&mut program_c, &mut symbols_c);
    let result_id = interner_c.intern("result");
    let mut compiler_c = XCXCompiler::new();
    let (main_chunk_c, constants_c, functions_c) = compiler_c.compile(&program_c, &mut interner_c);
    let result_idx = *compiler_c.globals.get(&result_id).expect("Global not found");

    let vm_c = Arc::new(VM::new());
    let ctx_c = SharedContext {
        constants: constants_c,
        functions: functions_c,
        http_req: None
    };
    vm_c.clone().run(Arc::new(main_chunk_c), ctx_c, &[]);

    assert_int(&vm_c, result_idx, 42, "HTTP serve/client integration failed");
}

use std::env;
use std::io::{self, IsTerminal};
use std::sync::Arc;
use std::path::Path;
use std::path::PathBuf;

mod cli_args;
use cli_args::{CliArgs, RunOptions};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use xcx::frontend::parser::Parser;
use xcx::frontend::parser::expander::Expander;
use xcx::frontend::source_loader::{SourceLoader, find_install_lib};
use xcx::sema::{Checker, SymbolTable};
use xcx::compiler::Compiler;
use xcx::vm::{VM, SHUTDOWN};
use xcx::error::Reporter;

struct TerminalCleanup;

impl Drop for TerminalCleanup {
    fn drop(&mut self) {
        if xcx::runtime::builtin::io::terminal::OS_RAW_ACTIVE.load(std::sync::atomic::Ordering::Acquire) {
            let _ = crossterm::terminal::disable_raw_mode();
        }
    }
}

fn main() {
    let _cleanup = TerminalCleanup;

    let arguments: Vec<_> = env::args_os().collect();
    if arguments.get(1).is_some_and(|argument| argument == "deploy") {
        match xcx::deploy::run(&arguments[2..]) {
            Ok(report) => print!("{report}"),
            Err(error) => {
                eprintln!("{}", error.diagnostic());
                std::process::exit(error.exit_code());
            }
        }
        return;
    }

    let cli = CliArgs::parse(env::args()).unwrap_or_else(|error| {
        eprintln!("Error: {error}");
        std::process::exit(1);
    });
    if cli.help {
        println!("xcx — statically typed language with JIT compilation\n");
        println!("Usage:");
        println!("  xcx                    Start REPL");
        println!("  xcx [options] <file> [--] [arguments...]");
        println!("                         Run file with script arguments\n");
        println!("Options:");
        println!("  -v, --version          Show version");
        println!("  -h, --help             Show this help");
        println!("  Multiple options can be combined with '|' (e.g. --no-jit | --bytecode)\n");
        println!("Execution:");
        println!("  --no-jit               Disable JIT compiler");
        println!("  --no-inline            Disable HIR-level inline optimizer pass");
        println!("  --threshold=N, --th=N  Set JIT compilation threshold (default: 50)\n");
        println!("Dev tools:");
        println!("  --check                Validate syntax and types only (dry run)");
        println!("  --bytecode             Print bytecode output and exit\n");
        println!("Tools:");
        println!("  xcx pax                Package manager for XCX projects");
        println!("  xcx doc <CODE>         Offline error code reference\n");
        println!("  xcx deploy docker <file> --name <name>");
        println!("                         Export a Docker Compose deployment bundle\n");
        println!("Use '--' before script arguments that would be read as execution options.");
        println!("Inside REPL, type !help for REPL commands.\n");
        println!("Website: xcxlang.com | Email: contact@xcxlang.com");
        return;
    }

    if cli.version {
        const VERSION: &str = "5.0a";
        println!("xcx {} ({}/{})", VERSION, env::consts::OS, env::consts::ARCH);
        return;
    }

    let _signals = match xcx::runtime::shutdown::install() {
        Ok(guard) => guard,
        Err(error) => {
            eprintln!("[XCX] Could not install shutdown handling: {error}");
            std::process::exit(1);
        }
    };

    let mut args = cli.arguments;
    let options = cli.options;
    if args.len() < 2 {
        let vm = make_vm(args, &options);
        let mut repl = xcx::repl::Repl::with_vm(vm);
        repl.run();
        return;
    }

    let first_arg = args[1].clone();
    if cli.tool {
        let executable = env::current_exe();
        if first_arg == "pax" {
            let Some(path) = executable.as_ref().ok().and_then(|path| path.to_str()) else {
                eprintln!("PAX could not determine the XCX executable path.");
                std::process::exit(1);
            };
            args[0] = path.to_owned();
        }
        if first_arg == "pax"
            && args.len() == 2
            && !(io::stdin().is_terminal() && io::stdout().is_terminal())
        {
            args.push("--help".to_owned());
        }
        let rel_path = if first_arg == "pax" { "lib/pax/src/pax.xcx" } else { "lib/explainer/explainer.xcx" };
        let mut resolved_path = rel_path.to_string();
        
        if !Path::new(&resolved_path).exists() {
            if let Ok(exe_path) = executable {
                let mut current = exe_path.parent();
                while let Some(dir) = current {
                    let alt_path = dir.join(rel_path);
                    if alt_path.exists() {
                        resolved_path = alt_path.to_string_lossy().to_string();
                        break;
                    }
                    current = dir.parent();
                }
            }
        }
 
        if !Path::new(&resolved_path).exists() {
            let tool_name = if first_arg == "pax" { "PAX manager" } else { "Explainer" };
            let install_dir = if first_arg == "pax" { "lib/pax/src directory" } else { "lib/explainer directory" };
            eprintln!("{} not found at {}. Please ensure it is installed in the {}.", tool_name, resolved_path, install_dir);
            return;
        }
        run_file(&resolved_path, args, &options);
    } else {
        run_file(&first_arg, args, &options);
    }
}

fn make_vm(args: Vec<String>, options: &RunOptions) -> VM {
    let mut vm = VM::with_arguments(args);
    vm.disable_jit.store(options.disable_jit, std::sync::atomic::Ordering::Release);
    vm.jit_threshold = options.jit_threshold;
    vm
}

fn run_file(filename: &str, args: Vec<String>, options: &RunOptions) {
    let RunOptions { check_only, disable_inline, dump_bytecode_only, .. } = *options;
    let source = match SourceLoader::read_unrestricted(Path::new(filename)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Could not read file {}: {}", filename, e);
            std::process::exit(1);
        }
    };

    let current_dir = Path::new(filename)
        .parent()
        .unwrap_or(Path::new("."));

    let mut parser = Parser::new(&source);
    let program_raw = parser.parse_program();
    if parser.has_error {
        if check_only {
            eprintln!("\n[XCX] Syntax and semantic analysis failed due to syntax errors.");
        }
        std::process::exit(1);
    }
    let mut interner = parser.into_interner();

    let mut expander = Expander::new(&mut interner);

    let mut project_lib: Option<PathBuf> = None;
    if let Ok(cwd) = std::env::current_dir() {
        let lib_path = cwd.join("lib");
        if lib_path.exists() {
            expander.add_include_path(lib_path.clone());
            project_lib = Some(lib_path);
        }
    }
    if let Some(install_lib) = find_install_lib() {
        if project_lib.as_ref() != Some(&install_lib) {
            expander.add_include_path(install_lib);
        }
    }

    let mut program = match expander.expand(program_raw, current_dir) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Expansion error: {}", e);
            if check_only {
                eprintln!("\n[XCX] Syntax and semantic analysis failed due to expansion errors.");
            }
            std::process::exit(1);
        }
    };

    let file_sources = std::mem::take(&mut expander.file_sources);

    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let errors = checker.check(&mut program, &mut symbols);

    if !errors.is_empty() {
        let mut files: Vec<(String, String)> = vec![(filename.to_string(), source.clone())];
        files.extend(file_sources);
        let mut reporter = Reporter::with_files(&files);
        for err in &errors {
            reporter.emit(xcx::error::Diagnostic {
                message: err.kind.to_diagnostic_message(),
                span: err.span,
                severity: xcx::error::Severity::Error,
                hint: None,
            });
        }
        if check_only {
            eprintln!("\n[XCX] Syntax and semantic analysis failed with {} error(s).", errors.len());
        }
        std::process::exit(1);
    }

    let mut compiler = Compiler::new();
    compiler.disable_inline = disable_inline;
    let compiled = match compiler.try_compile_owned(&program, &mut interner) {
        Ok(compiled) => compiled,
        Err(error) => {
            let mut files = vec![(filename.to_string(), source.clone())];
            files.extend(file_sources);
            Reporter::with_files(&files).emit(xcx::error::Diagnostic {
                message: error.to_string(),
                span: error.span.unwrap_or_default(),
                severity: xcx::error::Severity::Error,
                hint: None,
            });
            std::process::exit(1);
        }
    };

    if check_only {
        println!("[XCX] Syntax and semantic analysis passed successfully.");
        std::process::exit(0);
    }

    if dump_bytecode_only {
        println!("=== CONSTANTS DUMP ===");
        for (idx, val) in compiled.constants().iter().enumerate() {
            println!("{:04}: {:?}", idx, val);
        }
        println!("=== BYTECODE DUMP FOR MAIN CHUNK ===");
        for (ip, op) in compiled.entry().bytecode.iter().enumerate() {
            println!("{:04}: {:?}", ip, op);
        }
        for (f_idx, f_chunk) in compiled.functions().iter().enumerate() {
            println!("=== BYTECODE DUMP FOR FUNCTION {} ({}) ===", f_idx, f_chunk.name);
            println!("max_locals: {}", f_chunk.max_locals);
            for (ip, op) in f_chunk.bytecode.iter().enumerate() {
                println!("{:04}: {:?}", ip, op);
            }
        }
    }

    if dump_bytecode_only {
        std::process::exit(0);
    }

    let vm = Arc::new(make_vm(args, options));
    let vm2 = vm.clone();

    start_memory_watchdog();

    let handle = std::thread::Builder::new()
        .name("xcx-executor".to_string())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            vm2.run_compiled(compiled);
        })
        .expect("Failed to spawn VM thread");

    handle.join().expect("VM thread panicked");

    if std::env::var("XCX_WATCHDOG_DEBUG").is_ok() {
        unsafe extern "C" {
            fn mi_stats_print(out: *mut core::ffi::c_void);
        }
        unsafe { mi_stats_print(std::ptr::null_mut()) };
    }
    
    use std::io::Write;
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();

    let error_count = vm.error_count.load(std::sync::atomic::Ordering::SeqCst);
    if SHUTDOWN.load(std::sync::atomic::Ordering::Acquire) {
        eprintln!("[XCX] Execution cancelled during shutdown.");
        xcx::runtime::shutdown::terminate(1);
    }
    if error_count > 0 {
        eprintln!("[XCX] Process failed with {} errors.", error_count);
        std::process::exit(1);
    }
}

const MEMORY_WATCHDOG_DEFAULT_MB: usize = 8 * 1024;

fn start_memory_watchdog() {
    let limit_mb: usize = std::env::var("XCX_MAX_RAM_MB")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(MEMORY_WATCHDOG_DEFAULT_MB);
    if limit_mb == 0 {
        return;
    }

    std::thread::Builder::new()
        .name("xcx-mem-watchdog".to_string())
        .spawn(move || {
            let debug = std::env::var("XCX_WATCHDOG_DEBUG").is_ok();
            loop {
                std::thread::sleep(std::time::Duration::from_millis(100));
                let sample = match xcx::runtime::memory::sample_process_memory() {
                    Ok(sample) => sample,
                    Err(error) => {
                        eprintln!("[XCX] Fatal: process memory sampling failed: {error}");
                        xcx::runtime::shutdown::terminate(1);
                    }
                };
                let used_mb = sample.mebibytes();
                if debug {
                    eprintln!("[watchdog] used={}MB metric={}", used_mb, sample.metric.label());
                }
                if used_mb > limit_mb as u64 {
                    flush_all_output();
                    eprintln!(
                        "[XCX] Fatal: memory limit exceeded ({} MB {}, limit {} MB). Terminating to protect the host.",
                        used_mb, sample.metric.label(), limit_mb
                    );
                    xcx::runtime::shutdown::terminate(1);
                }
            }
        })
        .expect("Failed to spawn memory watchdog thread");
}

fn flush_all_output() {
    use std::io::Write;
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
}

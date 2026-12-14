use crossterm::{
    cursor::MoveTo,
    execute,
    style::Stylize,
    terminal::{Clear, ClearType},
};
use std::io::{self, Write};
use crate::error::{Diagnostic, Reporter, Severity};
use crate::frontend::lexer::Lexer;
use crate::frontend::parser::Parser;
use crate::sema::{Checker, SymbolTable, check::checker::FunctionSignature};
use crate::compiler::compiler::SubmissionCompiler;
use crate::vm::VM;
use std::collections::HashMap;
use std::sync::Arc;
use super::{highlighter::Highlighter, input::InputReader, presentation::TerminalView};

pub struct Repl {
    vm: Arc<VM>,
    symbols: SymbolTable<'static>,
    compiler: SubmissionCompiler,
    functions: HashMap<String, FunctionSignature>,
    interner: crate::intern::Interner,
}

impl Repl {
    pub fn new(disable_jit: bool, jit_threshold: u32) -> Self {
        let mut vm = VM::new();
        vm.disable_jit.store(disable_jit, std::sync::atomic::Ordering::Release);
        vm.jit_threshold = jit_threshold;
        Self::with_vm(vm)
    }

    pub fn with_vm(vm: VM) -> Self {
        Self {
            vm: Arc::new(vm),
            symbols: SymbolTable::new(),
            compiler: SubmissionCompiler::default(),
            functions: HashMap::new(),
            interner: crate::intern::Interner::new(),
        }
    }

    pub fn run(&mut self) {
        let view = TerminalView::detect();
        if self.print_welcome(view).is_err() {
            return;
        }

        let reader = InputReader::new();
        loop {
            let input_str = match reader.read_with_view(view) {
                Some(s) => s,
                None => break,
            };

            let trimmed = input_str.trim();
            if trimmed.is_empty() {
                continue;
            }

            if trimmed.starts_with('!') {
                if !matches!(self.handle_command(trimmed, view), Ok(false)) {
                    break;
                }
                continue;
            }

            self.execute(trimmed);
        }
    }

    fn print_welcome(&self, view: TerminalView) -> io::Result<()> {
        let mut out = io::stdout().lock();
        if !view.interactive {
            writeln!(out, "XCX Interactive Mode (REPL)")?;
            writeln!(out, "Type code directly (use arrows to navigate). Type '!exec' on a new line to execute.")?;
            return writeln!(out, "Type '!help' for assistance or '!exit' to quit.");
        }

        writeln!(out)?;
        view.write(&mut out, " XCX ".black().on_cyan().bold())?;
        writeln!(out, "  Interactive REPL")?;
        write!(out, "  ")?;
        self.write_jit_status(&mut out, view)?;
        write!(out, "  ")?;
        view.write(&mut out, "!exec".magenta().bold())?;
        write!(out, "  Run buffer     ")?;
        view.write(&mut out, "!help".magenta().bold())?;
        writeln!(out, "  Commands")?;
        writeln!(out)
    }

    fn handle_command(&mut self, command: &str, view: TerminalView) -> io::Result<bool> {
        let mut out = io::stdout().lock();
        match command {
            "!help" => Self::print_help(&mut out, view)?,
            "!exit" => {
                view.write(&mut out, "Goodbye!".cyan())?;
                writeln!(out)?;
                return Ok(true);
            }
            "!clear" => {
                if view.interactive {
                    execute!(out, Clear(ClearType::All), MoveTo(0, 0))?;
                }
            }
            "!jit" => self.write_jit_status(&mut out, view)?,
            "!reset" => {
                self.reset_state();
                view.write(&mut out, "Session reset.".green().bold())?;
                writeln!(out)?;
            }
            _ => {
                view.write(&mut out, "Unknown REPL command".yellow().bold())?;
                writeln!(out, ": {command}. Type '!help' for available commands.")?;
            }
        }
        Ok(false)
    }

    fn write_jit_status(&self, out: &mut impl Write, view: TerminalView) -> io::Result<()> {
        let disabled = self.vm.disable_jit.load(std::sync::atomic::Ordering::Acquire);
        let status = if disabled { "disabled".yellow() } else { "enabled".green() };
        write!(out, "JIT ")?;
        view.write(out, status.bold())?;
        writeln!(out, "  ·  Warmup threshold {}", self.vm.jit_threshold)
    }

    fn reset_state(&mut self) {
        let disable_jit = self.vm.disable_jit.load(std::sync::atomic::Ordering::Acquire);
        let jit_threshold = self.vm.jit_threshold;
        
        let mut new_vm = VM::with_arguments(self.vm.arguments().to_vec());
        new_vm.disable_jit.store(disable_jit, std::sync::atomic::Ordering::Release);
        new_vm.jit_threshold = jit_threshold;
        
        self.vm = Arc::new(new_vm);
        self.symbols = SymbolTable::new();
        self.compiler = SubmissionCompiler::default();
        self.functions.clear();
        self.interner = crate::intern::Interner::new();
    }

    fn execute(&mut self, input: &str) {
        let scanner = Lexer::new(input);
        let mut parser = Parser::new_with_interner(input, scanner, self.interner.clone());
        let mut program = parser.parse_program();
        if parser.has_error {
            return;
        }
        let mut interner = parser.into_interner();
        let mut symbols = self.symbols.clone();

        let mut checker = Checker::new(&interner);
        checker.functions.clone_from(&self.functions);
        let errors = checker.check(&mut program, &mut symbols);
        let mut reporter = Reporter::new(input);

        if !errors.is_empty() {
            for err in errors {
                reporter.emit(Diagnostic {
                    message: err.kind.to_diagnostic_message(),
                    span: err.span,
                    severity: Severity::Error,
                    hint: None,
                });
            }
            return;
        }

        let functions = checker.functions;
        let compiled = match self.compiler.try_compile(&program, &mut interner) {
            Ok(compiled) => compiled,
            Err(error) => {
                reporter.emit(Diagnostic {
                    message: error.to_string(),
                    span: error.span.unwrap_or_default(),
                    severity: Severity::Error,
                    hint: None,
                });
                return;
            }
        };
        self.interner = interner;
        self.symbols = symbols;
        self.functions = functions;
        
        self.vm.run_compiled(compiled);
        crate::runtime::builtin::io::flush_buffered();
    }

    fn print_help(out: &mut impl Write, view: TerminalView) -> io::Result<()> {
        writeln!(out)?;
        view.write(out, "REPL commands".cyan().bold())?;
        writeln!(out)?;
        for (command, description) in [
            ("!exec", "Run the current block"),
            ("!help", "Show this reference"),
            ("!clear", "Clear the screen"),
            ("!jit", "Show JIT status and warmup threshold"),
            ("!reset", "Reset definitions and values"),
            ("!exit", "Exit the REPL"),
        ] {
            write!(out, "  ")?;
            view.write(out, format!("{command:<8}").magenta().bold())?;
            writeln!(out, "  {description}")?;
        }

        writeln!(out)?;
        view.write(out, "Editing".cyan().bold())?;
        writeln!(out)?;
        writeln!(out, "  Enter adds a line. On a command line, Enter submits the command.")?;
        writeln!(out, "  Arrow keys move through the buffer. Tab inserts four spaces.")?;
        writeln!(out, "  Ctrl+D exits when the buffer is empty.")?;

        writeln!(out)?;
        view.write(out, "Try it".cyan().bold())?;
        writeln!(out)?;
        for line in ["i: count = 2;", ">! count + 3;", "!exec"] {
            write!(out, "  ")?;
            if view.color {
                Highlighter::highlight(out, line)?;
                writeln!(out)?;
            } else {
                writeln!(out, "{line}")?;
            }
        }
        writeln!(out)
    }
}

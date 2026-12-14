use super::*;
use std::sync::atomic::Ordering;
use xcx::compiler::Compiler;
use xcx::frontend::parser::Parser;
use xcx::sema::{Checker, SymbolTable};
use xcx::vm::core::vm::{SharedContext, VM};

#[test]
fn xcx_message_inputs_prepare_and_publish_identically_in_all_execution_modes() {
    for disable_jit in [false, true] {
        for disable_inline in [false, true] {
            let directory = ArtifactDirectory::new("mail_m3a_language");
            let binary = [0x89, 0, 0xff, 0x50, 0x4e, 0x47];
            std::fs::write(directory.join("binary.bin"), binary).unwrap();
            let files = files(&directory);
            let source = include_str!("../fixtures/mail/message_preparation_inputs.xcx");
            let mut parser = Parser::new(source);
            let mut syntax = parser.parse_program();
            assert!(!parser.has_error);
            let mut interner = parser.into_interner();
            let diagnostics = Checker::new(&interner).check(&mut syntax, &mut SymbolTable::new());
            assert!(diagnostics.is_empty(), "{diagnostics:?}");
            let mut compiler = Compiler::new();
            compiler.disable_inline = disable_inline;
            let (entry, constants, functions) = compiler.try_compile(&syntax, &mut interner).unwrap();
            let vm = Arc::new(VM::new());
            vm.disable_jit.store(disable_jit, Ordering::Release);
            let context = SharedContext { constants, functions, http_req: None };
            if let Some(returned) = vm.run(Arc::new(entry), context.clone(), &[]) { unsafe { returned.dec_ref(); } }
            assert_eq!(vm.error_count.load(Ordering::Acquire), 0);
            let global = |name: &str| vm.get_global(compiler.globals[&interner.get_id(name).unwrap()]);
            let mailer = global("input_mailer").as_mail();
            let mut fields = Fields::new();
            for (field, name) in [
                (Field::To, "input_to"), (Field::Cc, "input_cc"), (Field::Bcc, "input_bcc"),
                (Field::ReplyTo, "input_reply_to"), (Field::Subject, "input_subject"),
                (Field::Text, "input_text"), (Field::Html, "input_html"),
                (Field::Attachments, "input_attachments"),
            ] {
                let value = global(name);
                unsafe { value.inc_ref(); }
                fields.set(field, value);
            }
            let prepared = prepare(&mailer.config, &fields.view(), &files, vm.mail_resources()).unwrap();
            let parsed = mailparse::parse_mail(prepared.bytes()).unwrap();
            assert_eq!(parsed.headers.get_first_value("Subject").unwrap(), "Hello Åsa");
            assert!(parsed.headers.get_first_value("Bcc").is_none());
            assert_eq!(part(&parsed, "application/octet-stream").unwrap().get_body_raw().unwrap(), binary);
            assert_eq!(prepared.recipients().len(), 3);
            let file_id = prepared.file_id().to_owned();
            dry_run::publish(prepared, &files).unwrap();
            assert!(directory.join("mail_outbox").join(format!("{file_id}.eml")).exists());
            assert_eq!(vm.mail_resources().usage(), Usage::default());
            for value in context.constants.iter() { unsafe { value.dec_ref(); } }
            for function in context.functions.iter() {
                if let Some(value) = function.ret_default { unsafe { value.dec_ref(); } }
            }
            directory.complete();
        }
    }
}

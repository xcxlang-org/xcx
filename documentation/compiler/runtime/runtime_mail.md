# Mail implementation

For syntax, examples and error handling, see the [mail language reference](../../language/mail.md).

## From source to bytecode

`src/frontend/ast/mail.rs` represents mail declarations and message fields. `src/sema/resolve_modules` resolves contextual mail syntax. The checker validates fields and the flow of mail handles. `src/mail/contract.rs` defines field identifiers, the field masks used by bytecode and the resource limits shared by the compiler and runtime.

The script emitter under `src/compiler` and the HIR emitter in `src/hir/compile_expr/expr_mail.rs` produce `MailInit`, `MailTemplate` and `MailSend`. Interpreter dispatch and the native entry points in `src/runtime/ffi_helpers/mail_ffi.rs` use the same runtime services.

## Preparation and submission

In `src/runtime/builtin/mail`, `config.rs` constructs the mail handle and stores environment binding names for credentials. `message.rs` validates and captures message fields. `attachments.rs` and `files.rs` own file admission and reads under the rooted filesystem capability. `mime.rs` constructs the bounded message, and `template` handles template parsing and rendering.

`resources.rs` admits up to two concurrent send preparations, including dry runs. It limits each send to 64 MiB of accounted workspace and all mail work on the VM, including template rendering, to 128 MiB. The MIME output cap is 25 MiB. `rate.rs` tracks the live quota by mail declaration.

`service.rs` directs dry runs to `dry_run.rs`, which publishes a complete `.eml` file in the outbox without opening a network connection. `delivery.rs` admits live work on the SMTP lane of the shared network driver. It prepares the message once and reuses it across eligible retries.

## SMTP acceptance

The resolver selects the relay endpoint. The Tokio/Rustls transport handles the socket and TLS, and the wasm-smtp session drives SMTP. For STARTTLS, the session upgrades the connection before loading credentials for authentication.

`transport/session.rs` records progress across envelope handling, message data and the final reply. A temporary SMTP rejection can be retried within the configured budget. If the exchange is interrupted while acceptance is uncertain, it surfaces as R610 without an automatic retry. Once acceptance is confirmed, a subsequent cleanup failure leaves that confirmation intact.

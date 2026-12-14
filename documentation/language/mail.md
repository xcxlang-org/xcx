# Mail

Declare a named SMTP mailer with `mail:`, then call its `send` operation.
The `mail` module also provides HTML escaping and templates for HTML or
plain text.

## Sending a message

```xcx
mail: out {
    host    = "smtp.example.com",
    port    = 587,
    tls     = "starttls",
    user    = env.get("SMTP_USER"),
    pass    = env.get("SMTP_PASS"),
    from    = "Example <noreply@example.com>",
    allow   = ["example.com"],
    rate    = 100,
    retries = 0
}

json: result = out.send {
    to      = ["Alice <alice@example.com>"],
    subject = "Welcome",
    text    = "Your account is ready."
};

>! result.messageId;
```

Set `SMTP_USER` and `SMTP_PASS` in the process environment. Connections
open when a message is sent; credential values are read when a real
connection opens.

## Mailer configuration

| Field | Required | Default | Meaning |
|---|---|---|---|
| `host` | Yes | None | SMTP relay hostname or IP address |
| `port` | Yes | None | TCP port, from 1 through 65535 |
| `tls` | No | Based on port | `"implicit"` or `"starttls"`; ports 465 and 2465 default to implicit TLS, all others to required STARTTLS |
| `allow_plaintext` | No | `false` | Permit an unencrypted connection to a verified loopback peer only; conflicts with explicit `tls`, `user` and `pass` |
| `user`, `pass` | Conditional | None | Supply both or neither. Both are required for real SMTP except loopback plaintext; both may be omitted for dry-run. Supplied values must use `env.get(...)` |
| `from` | Yes | None | Sender address, optionally with a display name |
| `allow` | Yes | None | Exact recipient domains permitted in `to`, `cc` and `bcc` |
| `rate` | No | `100` | Positive maximum logical sends per rolling hour for this declaration |
| `retries` | No | `0` | Additional attempts after eligible transient SMTP replies; from 0 through 3 |
| `dry_run` | No | `false` | Write an `.eml` file locally instead of contacting a relay |

`host`, `tls` and `from` require strings; `port`, `rate` and `retries`
require integers; `allow_plaintext` and `dry_run` require booleans.
`allow` requires an array of strings. A statically known type mismatch
raises `S103`; numeric fields do not implicitly accept floats or dates,
and `allow` does not accept a set. Values obtained dynamically from JSON
are checked when the declaration executes and invalid types raise `R608`.

Credentials are sent only through TLS. Certificates must validate against
the default trust roots and match the configured hostname or IP address.
STARTTLS is required when selected; failure to negotiate it does not cause
a plaintext fallback.

Recipient domains are normalized and compared exactly. Allowing
`example.com` does not allow `sub.example.com`, and wildcards are not
supported. An `allow` list accepts at most 256 domains. Domains and address
local parts must be ASCII; use punycode for internationalized domains.
Local-part case is preserved. Subjects and
display names may contain Unicode.

## Mailer handles

A configured mailer has type `mail`. Initialize every mail variable with a
configuration block or another mail handle; there is no empty default.
Handles can be copied, passed to functions and fibers, returned, captured
and stored in `array:mail`.

```xcx
mail: copied = out;

func reuse_mailer(mail: source -> mail) {
    return source;
}

array:mail: mailers {out, copied};
>! reuse_mailer(copied).type();
```

`.type()` returns `"mail"`. Configuration is fixed when the handle is
created. Copies retain the declaration identity and share its hourly
allowance; repeatedly executing one declaration does not create a new
allowance. Functions returning `mail` must return a handle on every path.

If a declaration triggers `S119`, split the enclosing function or reduce
the number of values it keeps live at once.

Configuration expressions are evaluated in source order. For `user` and
`pass`, only the argument naming the environment variable is evaluated at
declaration time. The outer `env.get(...)` lookup is deferred until a real
connection opens. Creating or copying a handle does not itself resolve DNS,
open a connection or read credential values; explicit configuration
expressions retain their ordinary effects.

## Message fields and result

| Field | Required | Meaning |
|---|---|---|
| `to` | Yes | Non-empty array of recipient addresses |
| `cc`, `bcc` | No | Additional recipient arrays; the same domain and count rules apply |
| `reply_to` | No | One address; checked for syntax and header safety, outside the recipient allowlist |
| `subject` | Yes | Subject text |
| `text` | At least one body | Plain-text body |
| `html` | At least one body | HTML body; supplying both bodies produces a multipart alternative |
| `attachments` | No | Array of relative file paths |

The mailer expression is evaluated first. Message fields are evaluated once
each in the order they are written.

```xcx
json: receipt = out.send {
    to          = ["alice@example.com"],
    cc          = ["manager@example.com"],
    bcc         = ["archive@example.com"],
    reply_to    = "support@example.com",
    subject     = "Your invoice",
    text        = "Your invoice is attached.",
    html        = "<p>Your invoice is attached.</p>",
    attachments = ["invoices/invoice.pdf"]
};
```

The result is JSON with these fields:

| Field | Type | Meaning |
|---|---|---|
| `accepted` | `i` | Number of envelope recipients accepted by the relay; `0` for dry-run |
| `messageId` | `s` | Message identifier, retained across automatic retries |
| `dryRun` | `b` | Whether the message was written locally |

A send succeeds only after the relay's final positive reply to the message
data. This confirms relay acceptance, not final mailbox delivery. Any
recipient rejection aborts the transaction before message data is sent;
an invalid `cc` recipient can therefore block the whole message. The
result has no `rejected` field. BCC recipients are used in the envelope and
are omitted from serialized message headers.

Text, headers and templates must be valid UTF-8. CR or LF in header values,
addresses, display names or attachment filenames raises `R606`.

## Functions, fibers and error handling

Scripts and ordinary functions call `send` synchronously. A direct call
inside a fiber requires `yield`:

```xcx
fiber send_welcome(s: recipient) {
    yield out.send {
        to      = [recipient],
        subject = "Welcome",
        text    = "Your account is ready."
    } as sent;

    >! sent.messageId;
on halt.error as message;
    >! message;
end
}

fiber: delivery = send_welcome("alice@example.com");
while (NOT delivery.isDone()) do
    delivery.run();
end
```

`on halt.error` handles recoverable mail failures, including definitive
authentication rejection (`535`, `R605`). A permanent rejection is not
automatically retried. Certificate or hostname verification failures raise
`halt.fatal` (`R611`); the error arm above does not recover them. File-path
violations also retain fatal handling. See [Error Handling](errors_halt.md)
for recovery rules.

`yield` inside an ordinary function remains a compile error (`S208`).
Rendering and escaping are synchronous string operations and do not
require mail I/O yield syntax.

## Templates

| Operation | Result |
|---|---|
| `mail.escape(value)` | String with `&`, `<`, `>`, `"` and `'` escaped for HTML text |
| `mail.render(template, data)` | String rendered from JSON with HTML escaping |
| `mail.render_text(template, data)` | String rendered from JSON without HTML escaping |

`escape` accepts a string. Both rendering operations accept a string template
and JSON data; arguments are positional. Escaping replaces the five characters
with `&amp;`, `&lt;`, `&gt;`, `&quot;` and `&#39;`, respectively. Already escaped
entities are escaped again.

The module name `mail` is available where no variable, parameter or function
with that name is in scope. A later variable declaration does not change
earlier template calls. An already bound `mail` keeps its ordinary value.

```xcx
json: view <<< {
    "user": {"name": "Alice & Bob"},
    "items": [{"title": "Book", "quantity": 2}]
} >>>;

s: template = "<p>Hello, {{user.name}}.</p><ul>{{#each items}}<li>{{title}}: {{quantity}}</li>{{/each}}</ul>";
s: body = mail.render(template, view);
s: greeting = mail.render_text("Hello, {{user.name}}.", view);
```

| Syntax | Meaning |
|---|---|
| `{{name}}` | Insert a scalar value; HTML-escaped by `render` |
| `{{{name}}}` | Insert a scalar without escaping |
| `{{user.name}}` | Read a nested JSON path |
| `{{#each items}}...{{/each}}` | Iterate an array; paths inside the block refer to the current element |
| `{{this}}` | Use the current scalar element inside `each` |

Inside `each`, element fields are local; outer fields are not available.
Loops cannot be nested, and all loops together allow at most 1,000
iterations per render. Conditions, expressions, function calls and
includes are not supported. There is no escape syntax for a literal `{{`.

Missing paths, malformed or unclosed tags, object/array substitutions and
expansion-limit violations raise `R607`. A present JSON `null` renders as
`null`; numbers and booleans render as scalar text. Rendered output counts
toward the message-size limit.

Paths also accept array indices such as `{{items[0].title}}` and slash notation
such as `{{/user/name}}`, following JSON path access. Opening and closing
`each` tags both count toward the tag limit. Source and output limits count
UTF-8 bytes; invalid UTF-8 template/substitution text raises `R607`.

HTML escaping is intended for HTML text. It does not validate URLs or make
values safe for script, CSS or arbitrary attribute contexts. Raw insertion
with triple braces preserves the supplied content.

## Attachments and limits

| Limit | Value |
|---|---|
| Recipients | 50 entries total across `to`, `cc` and `bcc`, counted before deduplication |
| Attachments | 10 files per message |
| Message size | 25 MiB (26,214,400 bytes) of encoded MIME, including headers, boundaries and Base64 |
| Simultaneous sends | 2 per VM, shared across mailers and workers; excess work fails without waiting in an internal queue |
| Temporary mail workspace | 128 MiB shared across rendering and sending; at most 64 MiB per send |
| Headers | 64 KiB of input in total, at most 8 KiB per value |
| Allowlist | 256 domains per mailer declaration |
| Relay addresses | At most 64 resolved addresses; a larger result is rejected |
| Template size | 256 KiB source, 10 MiB rendered output |
| Template structure | 4,096 tags and 32 path segments |
| Template loops | 1,000 total iterations per render |

Attachment paths are relative to the execution root. Absolute paths, UNC
paths, traversal and symlink or reparse-point escapes are prohibited.
Attachments preserve raw file bytes; MIME types are selected by filename
extension.

Missing, unreadable or non-regular attachment files raise `R608`. A path
violation retains fatal path handling, including during dry-run.

The size limit applies to complete encoded MIME. A 20,000,000-byte
attachment encoded as Base64 needs at least 26,666,668 bytes before line
wrapping and headers, so it cannot fit in one message. Suitable text
attachments can use 7bit or quoted-printable; transfer encoding is selected
automatically while preserving file bytes. Local count or message-size violations
raise `R603`; unavailable workspace capacity also raises `R603` before
reserving delivery quota. The workspace limit does not cap application-held
strings or total process memory. A relay's own size rejection is an SMTP
failure (`R605`).

## Quotas and retries

`rate` limits logical sends per rolling hour. Copies of a mailer share its
quota, and repeatedly executing the same declaration does not create a
fresh allowance. The operator also sets a VM-wide rolling 24-hour ceiling
through the positive integer environment setting `XCX_MAIL_DAILY_LIMIT`,
read at process startup, with a default of 100,000. Application code cannot
raise that ceiling. Operator settings that cannot fit the bounded quota
bookkeeping are rejected rather than silently reduced.

Quota is reserved after local validation and before network access,
including DNS. A failed send consumes its reservation. Automatic retries
reuse the reservation; dry-run consumes none. Quotas are shared by workers
within one VM, reset on VM restart and are independent between processes.
`R604` identifies the exhausted hourly or daily allowance. Changing the
daily setting requires a restart. During an outage, failed attempts can
exhaust the quota and subsequent calls can report `R604`.

Automatic retries apply only to explicit transient SMTP replies when
non-acceptance is known. They reuse the same message bytes and Message-ID.
Connection failures are not automatically retried. A timeout or disconnect
after message data may leave acceptance unknown (`R610`). Check delivery
status or use application-level duplicate protection before retrying such
a failure; blindly resending can deliver the message twice.

## Relay addresses and local testing

Every resolved address is checked. One blocked answer rejects the whole
send with `R608`. The connected peer must satisfy the policy too.

| Relay address | Policy |
|---|---|
| Loopback `127.0.0.0/8`, `::1` | TLS, or explicitly enabled plaintext |
| RFC 1918 private IPv4 and IPv6 ULA | TLS required |
| Public unicast | TLS required |
| CGNAT `100.64.0.0/10` | Blocked, including Tailscale addresses in this range |
| Link-local `169.254.0.0/16`, `fe80::/10` | Blocked |
| AWS metadata `fd00:ec2::254` | Blocked |
| Azure platform `168.63.129.16` | Blocked |
| Unspecified, multicast, broadcast and other special-use addresses | Blocked |

Embedded IPv4 addresses in IPv6 are checked against the same restrictions.
A routed IPv6 address containing loopback bits does not permit plaintext.
`localhost` is checked through its resolved addresses; its name alone does
not establish trust.

For a local SMTP capture service:

```xcx
mail: local {
    host            = "127.0.0.1",
    port            = 1025,
    allow_plaintext = true,
    from            = "test@example.com",
    allow           = ["example.com"]
}
```

Plaintext requires every resolved address and the actual peer to be
loopback. Omit `tls`, `user` and `pass` in this mode. Private LAN addresses
require TLS.

## Dry-run

Set `dry_run = true` in the mailer declaration to write messages under
`mail_outbox/` relative to the execution root. The part of the returned
`messageId` before `@` is the `.eml` filename stem. For example, a receipt
with `messageId` `6fc3490fc7844c67a90d8c41b2c0542a@example.com` identifies
`mail_outbox/6fc3490fc7844c67a90d8c41b2c0542a.eml`. Existing files are never
overwritten.

Dry-run validates message fields, attachment paths, size limits and MIME.
It performs no DNS lookup, SMTP connection, authentication or credential
lookup, and does not consume send quota. Both credential bindings may be
omitted. Conflicting fields remain errors.

The result has `accepted = 0` and `dryRun = true`. Failure to create,
write, close or clean owned partial output raises `R612`. An existing target
is never replaced or deleted during cleanup. These files contain message
content; manage their access and retention as application data.

## Blocking behavior

SMTP sending occupies the current worker. Using `yield` in a handler does
not make the SMTP transport asynchronous. Use at least two HTTP workers
if handlers send mail; simultaneous sends can still occupy all workers.
A database outbox lets applications persist delivery work and process it
separately from requests.

Connect, read and write operations have a 30-second timeout. A send has no
overall deadline. DNS, repeated operations, slow-progress peers and retries can
keep a worker occupied longer than an individual socket timeout.

## Domain authentication

Configure SPF, DKIM and DMARC through your mail provider and domain DNS.
Sending through XCX does not configure these domain policies automatically.

## Diagnostics

| Code | Meaning |
|---|---|
| `S103` | Statically known configuration field type mismatch |
| `S119` | Enclosing function exceeds compiler register capacity |
| `S501` | Supplied credentials do not use permitted `env.get(...)` bindings |
| `S502` | A literal recipient is outside a statically known allowlist |
| `S503` | Neither `text` nor `html` is supplied |
| `S504` | Statically provable configuration conflict or unsupported field |
| `S505` | Direct `send` inside a fiber without `yield` |
| `R601` | Invalid address, including a non-ASCII local part or domain |
| `R602` | Recipient domain outside `allow` |
| `R603` | Local size/count limit exceeded or resource capacity unavailable |
| `R604` | Hourly or daily send quota exhausted |
| `R605` | Explicit negative SMTP reply, including relay size rejection or temporary/permanent authentication failure |
| `R606` | Header injection |
| `R607` | Template syntax, lookup, substitution or expansion failure |
| `R608` | Runtime configuration or relay policy failure, including a blocked address, missing credentials, disallowed plaintext or unreadable attachment |
| `R609` | DNS, connection, transient TLS or socket failure with known non-acceptance |
| `R610` | Unknown acceptance; no automatic retry |
| `R611` | Fatal certificate or hostname verification failure |
| `R612` | Dry-run output failure |

Compile-time checks use statically available information. Failures that
depend on evaluated configuration or resolved addresses use runtime
diagnostics. `R610` takes precedence over `R609` when acceptance is
uncertain. A final positive acceptance reply already received remains
success even if connection cleanup later fails.

Runtime diagnostics omit raw server replies, recipient addresses, BCC,
message bodies and credentials. They identify failures by code and safe
phase; retain `messageId` in application delivery records for correlation.

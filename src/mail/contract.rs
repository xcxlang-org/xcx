pub const WORKSPACE_LIMIT: usize = 128 * 1024 * 1024;
pub const SEND_WORKSPACE_LIMIT: usize = 64 * 1024 * 1024;
pub const CONCURRENT_SEND_LIMIT: usize = 2;
pub const QUOTA_METADATA_LIMIT: usize = 16 * 1024 * 1024;
pub const TEMPLATE_INPUT_LIMIT: usize = 256 * 1024;
pub const TEMPLATE_OUTPUT_LIMIT: usize = 10 * 1024 * 1024;
pub const TEMPLATE_TAG_LIMIT: usize = 4096;
pub const TEMPLATE_PATH_LIMIT: usize = 32;
pub const TEMPLATE_ITERATION_LIMIT: usize = 1000;
pub const MAIL_FIELD_COUNT: usize = 11;
pub const ALLOW_DOMAIN_LIMIT: usize = 256;
pub const HEADER_VALUE_LIMIT: usize = 8 * 1024;
pub const HEADER_INPUT_LIMIT: usize = 64 * 1024;
pub const MESSAGE_SIZE_LIMIT: usize = 25 * 1024 * 1024;
pub const RECIPIENT_LIMIT: usize = 50;
pub const ATTACHMENT_LIMIT: usize = 10;
pub const MESSAGE_FIELD_COUNT: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MessageFieldKind {
    To, Cc, Bcc, ReplyTo, Subject, Text, Html, Attachments,
}

impl MessageFieldKind {
    pub const ALL: [Self; MESSAGE_FIELD_COUNT] = [
        Self::To, Self::Cc, Self::Bcc, Self::ReplyTo, Self::Subject,
        Self::Text, Self::Html, Self::Attachments,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::To => "to", Self::Cc => "cc", Self::Bcc => "bcc",
            Self::ReplyTo => "reply_to", Self::Subject => "subject",
            Self::Text => "text", Self::Html => "html", Self::Attachments => "attachments",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.name() == name)
    }

    pub fn mask(self) -> u16 { 1 << self as u8 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MailFieldKind {
    Host, Port, Tls, User, Pass, From, Allow, Rate, Retries, AllowPlaintext, DryRun,
}

impl MailFieldKind {
    pub const ALL: [Self; MAIL_FIELD_COUNT] = [
        Self::Host, Self::Port, Self::Tls, Self::User, Self::Pass, Self::From,
        Self::Allow, Self::Rate, Self::Retries, Self::AllowPlaintext, Self::DryRun,
    ];

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Host => "host", Self::Port => "port", Self::Tls => "tls",
            Self::User => "user", Self::Pass => "pass", Self::From => "from",
            Self::Allow => "allow", Self::Rate => "rate", Self::Retries => "retries",
            Self::AllowPlaintext => "allow_plaintext", Self::DryRun => "dry_run",
        }
    }

    pub fn mask(self) -> u16 { 1 << self as u8 }
    pub fn credential(self) -> bool { matches!(self, Self::User | Self::Pass) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(u8)]
pub enum TemplateOperation {
    Escape,
    Render,
    RenderText,
}

impl TemplateOperation {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "escape" => Some(Self::Escape),
            "render" => Some(Self::Render),
            "render_text" => Some(Self::RenderText),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MailError {
    Capacity,
    Template(&'static str),
    Configuration(&'static str),
    HeaderInjection,
}

impl std::fmt::Display for MailError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Capacity => formatter.write_str("R603: mail resource capacity unavailable"),
            Self::Template(reason) => write!(formatter, "R607: mail template {reason}"),
            Self::Configuration(reason) => write!(formatter, "R608: mail configuration {reason}"),
            Self::HeaderInjection => formatter.write_str("R606: mail header contains a prohibited control character"),
        }
    }
}

impl std::error::Error for MailError {}

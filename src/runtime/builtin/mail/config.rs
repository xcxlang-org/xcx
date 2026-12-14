use std::sync::Arc;
use crate::mail::contract::{MailError, MailFieldKind as Field, ALLOW_DOMAIN_LIMIT, HEADER_VALUE_LIMIT, MAIL_FIELD_COUNT};
use crate::mail::policy;
use crate::vm::object::{JsonVal, MailObj, StringObj};
use crate::vm::value::Value;
use super::resources::{MailResources, Workspace};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecurityMode { Implicit, StartTls, PlaintextLoopback }

pub struct EnvBinding {
    name: Arc<StringObj>,
}

impl EnvBinding {
    pub fn name(&self) -> &str {
        std::str::from_utf8(&self.name.data).expect("validated environment binding")
    }
}

pub struct MailConfig {
    pub host: Arc<StringObj>,
    pub port: u16,
    pub security: SecurityMode,
    pub user: Option<EnvBinding>,
    pub pass: Option<EnvBinding>,
    pub from: Arc<StringObj>,
    pub allow: Vec<String>,
    pub rate: u64,
    pub retries: u8,
    pub dry_run: bool,
}

fn string(value: Value) -> Result<Arc<StringObj>, MailError> {
    if !value.is_string() { return Err(MailError::Configuration("requires a string field")); }
    let value = value.as_string();
    std::str::from_utf8(&value.data).map_err(|_| MailError::Configuration("requires UTF-8 fields"))?;
    Ok(value)
}

fn integer(value: Value) -> Result<i64, MailError> {
    if value.is_int() { Ok(value.as_i64()) }
    else { Err(MailError::Configuration("requires an integer field")) }
}

fn boolean(value: Value) -> Result<bool, MailError> {
    if value.is_bool() { Ok(value.as_bool()) }
    else { Err(MailError::Configuration("requires a boolean field")) }
}

fn allowlist(length: usize, sources: impl Iterator<Item = Result<Arc<StringObj>, MailError>>, workspace: &mut Workspace) -> Result<Vec<String>, MailError> {
    if length == 0 { return Err(MailError::Configuration("allow must not be empty")); }
    if length > ALLOW_DOMAIN_LIMIT { return Err(MailError::Capacity); }
    workspace.reserve(length.checked_mul(std::mem::size_of::<String>()).ok_or(MailError::Capacity)?)?;
    let mut allow = Vec::new();
    allow.try_reserve_exact(length).map_err(|_| MailError::Capacity)?;
    for source in sources {
        let source = source?;
        let source = std::str::from_utf8(&source.data).map_err(|_| MailError::Configuration("requires UTF-8 domains"))?;
        let source = policy::domain(source)?;
        workspace.reserve(source.len())?;
        let mut domain = String::new();
        domain.try_reserve_exact(source.len()).map_err(|_| MailError::Capacity)?;
        domain.extend(source.bytes().map(|byte| byte.to_ascii_lowercase() as char));
        if !allow.contains(&domain) { allow.push(domain); }
        else {
            let bytes = domain.capacity();
            drop(domain);
            workspace.release(bytes);
        }
    }
    Ok(allow)
}

pub fn create(identity: u32, mask: u16, values: &[Value], resources: &MailResources) -> Result<Value, MailError> {
    let required = Field::Host.mask() | Field::Port.mask() | Field::From.mask() | Field::Allow.mask();
    if identity == 0 || values.len() < MAIL_FIELD_COUNT || mask & required != required || mask >> MAIL_FIELD_COUNT != 0 {
        return Err(MailError::Configuration("has an invalid declaration layout"));
    }
    let present = |field: Field| mask & field.mask() != 0;
    let value = |field: Field| values[field as usize];
    let mut workspace = resources.workspace();
    workspace.reserve(std::mem::size_of::<MailObj>())?;
    let host = string(value(Field::Host))?;
    let port = integer(value(Field::Port))?;
    if !(1..=65535).contains(&port) { return Err(MailError::Configuration("port must be between 1 and 65535")); }
    let plaintext = if present(Field::AllowPlaintext) { boolean(value(Field::AllowPlaintext))? } else { false };
    let dry_run = if present(Field::DryRun) { boolean(value(Field::DryRun))? } else { false };
    policy::modes(Some(plaintext), Some(dry_run), present(Field::Tls), present(Field::User), present(Field::Pass))?;
    policy::host(std::str::from_utf8(&host.data).expect("validated host"), Some(plaintext))?;
    let security = if plaintext { SecurityMode::PlaintextLoopback }
    else if present(Field::Tls) {
        let tls = string(value(Field::Tls))?;
        match tls.data.as_slice() {
            b"implicit" => SecurityMode::Implicit,
            b"starttls" => SecurityMode::StartTls,
            _ => return Err(MailError::Configuration("TLS must be implicit or starttls")),
        }
    } else if port == 465 || port == 2465 { SecurityMode::Implicit } else { SecurityMode::StartTls };
    let credential = |field| -> Result<Option<EnvBinding>, MailError> {
        if !present(field) { return Ok(None); }
        let name = string(value(field))?;
        policy::env_name(std::str::from_utf8(&name.data).expect("validated binding"))?;
        Ok(Some(EnvBinding { name }))
    };
    let user = credential(Field::User)?;
    let pass = credential(Field::Pass)?;
    let from = string(value(Field::From))?;
    if from.data.is_empty() { return Err(MailError::Configuration("requires a sender")); }
    if from.data.len() > HEADER_VALUE_LIMIT { return Err(MailError::Capacity); }
    if from.data.iter().any(|byte| matches!(byte, 0 | b'\r' | b'\n')) { return Err(MailError::HeaderInjection); }
    let rate = if present(Field::Rate) { integer(value(Field::Rate))? } else { 100 };
    let retries = if present(Field::Retries) { integer(value(Field::Retries))? } else { 0 };
    if rate <= 0 { return Err(MailError::Configuration("rate must be positive")); }
    if !(0..=3).contains(&retries) { return Err(MailError::Configuration("retries must be between 0 and 3")); }
    let domains = value(Field::Allow);
    let allow = if domains.is_array() {
        let domains = domains.as_array();
        let domains = domains.read();
        let sources = domains.elements.iter().map(|source| string(*source));
        allowlist(domains.elements.len(), sources, &mut workspace)?
    } else if domains.is_json() {
        let domains = domains.as_json();
        let JsonVal::Array(domains) = &domains.root else { return Err(MailError::Configuration("allow must be an array of domains")); };
        let domains = domains.read();
        let sources = domains.iter().map(|source| match source {
            JsonVal::String(source) => Ok(Arc::clone(source)),
            _ => Err(MailError::Configuration("allow requires string domains")),
        });
        allowlist(domains.len(), sources, &mut workspace)?
    } else { return Err(MailError::Configuration("allow must be an array of domains")); };
    let config = MailConfig { host, port: port as u16, security, user, pass, from, allow, rate: rate as u64, retries: retries as u8, dry_run };
    Ok(Value::from_mail(Arc::new(MailObj { declaration: identity, config })))
}

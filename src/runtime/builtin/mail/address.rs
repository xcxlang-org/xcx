use email_address::{EmailAddress, Options};
use mailparse::{MailAddr, addrparse};
use crate::mail::{contract::{MailError, HEADER_VALUE_LIMIT}, policy};
use super::error::{PreparationError, PreparationResult};

pub struct Mailbox {
    name: Option<String>,
    address: String,
    domain_start: usize,
}

impl Mailbox {
    pub fn parse(value: &str) -> PreparationResult<Self> {
        if value.len() > HEADER_VALUE_LIMIT { return Err(MailError::Capacity.into()); }
        if value.bytes().any(|byte| byte.is_ascii_control()) {
            return Err(MailError::HeaderInjection.into());
        }
        let mut addresses = addrparse(value).map_err(|_| PreparationError::Address)?.into_inner();
        if addresses.len() != 1 { return Err(PreparationError::Address); }
        let MailAddr::Single(parsed) = addresses.remove(0) else { return Err(PreparationError::Address); };
        if !parsed.addr.is_ascii() { return Err(PreparationError::Address); }
        let (local, domain) = parsed.addr.rsplit_once('@').ok_or(PreparationError::Address)?;
        let domain = policy::domain(domain).map_err(|_| PreparationError::Address)?;
        let length = local.len().checked_add(domain.len() + 1).ok_or(MailError::Capacity)?;
        if length > 254 { return Err(PreparationError::Address); }
        if parsed.display_name.as_ref().is_some_and(|name| name.bytes().any(|byte| byte.is_ascii_control())) {
            return Err(MailError::HeaderInjection.into());
        }
        let mut address = String::new();
        address.try_reserve_exact(length).map_err(|_| MailError::Capacity)?;
        address.push_str(local);
        address.push('@');
        let domain_start = address.len();
        address.extend(domain.bytes().map(|byte| byte.to_ascii_lowercase() as char));
        EmailAddress::parse_with_options(&address, Options::default().without_display_text().without_domain_literal())
            .map_err(|_| PreparationError::Address)?;
        Ok(Self { name: parsed.display_name, address, domain_start })
    }

    pub fn name(&self) -> Option<&str> { self.name.as_deref() }
    pub fn address(&self) -> &str { &self.address }
    pub fn domain(&self) -> &str { &self.address[self.domain_start..] }

    pub fn check_allowed(&self, domains: &[String]) -> PreparationResult<()> {
        if domains.iter().any(|domain| domain == self.domain()) { Ok(()) }
        else { Err(PreparationError::RecipientDomain) }
    }
}

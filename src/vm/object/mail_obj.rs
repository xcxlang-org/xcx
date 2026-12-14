use crate::runtime::builtin::mail::config::MailConfig;

pub struct MailObj {
    pub declaration: u32,
    pub config: MailConfig,
}

impl std::fmt::Debug for MailObj {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("MailObj")
    }
}

use std::collections::HashMap;
use std::sync::Arc;
use super::symbol::Symbol;

#[derive(Clone)]
pub struct Scope {
    pub symbols: HashMap<String, Symbol>,
    pub(super) mail_domains: Option<Box<HashMap<String, Arc<[String]>>>>,
}

impl Scope {
    pub fn new() -> Self {
        Self {
            symbols: HashMap::new(),
            mail_domains: None,
        }
    }

    pub fn define(&mut self, name: String, symbol: Symbol) {
        self.symbols.insert(name, symbol);
    }

    pub fn lookup(&self, name: &str) -> Option<&Symbol> {
        self.symbols.get(name)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.symbols.contains_key(name)
    }
}

pub mod check;
pub mod symbol;
pub mod types;
pub mod error;
mod resolve_modules;

pub use check::checker::Checker;
pub use symbol::symbol_table::SymbolTable;

#[cfg(test)]
mod tests;

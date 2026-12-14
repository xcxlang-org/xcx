pub mod lexer;
pub mod cursor;
pub mod token;
pub mod token_kind;
pub mod keyword;
pub mod number;
pub mod string_lit;
pub mod trivia;

#[derive(Clone)]
pub struct LexError {
    pub line: usize,
    pub col: usize,
    pub len: usize,
    pub message: String,
}

pub use lexer::Lexer;
pub use token::Token;
pub use token_kind::TokenKind;

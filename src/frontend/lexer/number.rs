use super::cursor::Cursor;
use super::LexError;
use super::token::Token;
use super::token_kind::TokenKind;

pub fn lex(cursor: &mut Cursor, line: usize, col: usize, errors: &mut Vec<LexError>) -> Token {
    let start_pos = cursor.pos();
    let start_char_pos = cursor.char_pos();
    let mut is_float = false;

    while cursor.peek().is_ascii_digit() {
        cursor.advance();
    }

    if cursor.peek() == b'.' && cursor.peek_next().is_ascii_digit() {
        is_float = true;
        cursor.advance();
        while cursor.peek().is_ascii_digit() {
            cursor.advance();
        }
    }

    let num_bytes = cursor.slice_from(start_pos);
    let num_str = std::str::from_utf8(num_bytes).unwrap_or("0");
    let len = cursor.char_pos() - start_char_pos;

    if is_float {
        match num_str.parse::<f64>() {
            Ok(v) => Token::new(TokenKind::FloatLiteral(v), line, col, len),
            Err(_) => {
                errors.push(LexError {
                    line,
                    col,
                    len,
                    message: format!("Float literal out of range: \"{}\"", num_str),
                });
                Token::new(TokenKind::FloatLiteral(0.0), line, col, len)
            }
        }
    } else {
        match num_str.parse::<i64>() {
            Ok(v) => Token::new(TokenKind::IntLiteral(v), line, col, len),
            Err(_) => {
                errors.push(LexError {
                    line,
                    col,
                    len,
                    message: format!("Integer literal out of range: \"{}\"", num_str),
                });
                Token::new(TokenKind::IntLiteral(0), line, col, len)
            }
        }
    }
}

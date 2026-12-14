use super::cursor::Cursor;

pub fn skip(cursor: &mut Cursor) {
    loop {
        let c = cursor.peek();
        if c.is_ascii_whitespace() {
            cursor.advance();
        } else if cursor.remain().starts_with(b"---") {
            cursor.advance(); cursor.advance(); cursor.advance();


            let mut is_multi = true;
            let mut offset = 0;
            while cursor.peek_at(offset) != b'\n' && cursor.peek_at(offset) != b'\0' {
                if !cursor.peek_at(offset).is_ascii_whitespace() {
                    is_multi = false;
                    break;
                }
                offset += 1;
            }

            if is_multi {

                let mut scan = 0usize;
                let mut in_string = false;
                let mut at_line_start = false;
                let mut closed = false;
                while cursor.peek_at(scan) != b'\0' {
                    let byte = cursor.peek_at(scan);
                    if in_string {
                        if byte == b'\\' {
                            scan += 2;
                            continue;
                        }
                        if byte == b'"' {
                            in_string = false;
                        }
                        scan += 1;
                        continue;
                    }
                    if byte == b'"' {
                        in_string = true;
                        scan += 1;
                        continue;
                    }
                    if byte == b'\n' {
                        at_line_start = true;
                        scan += 1;
                        continue;
                    }
                    if byte.is_ascii_whitespace() {
                        scan += 1;
                        continue;
                    }
                    if at_line_start && byte == b'*'
                        && cursor.peek_at(scan + 1) == b'-'
                        && cursor.peek_at(scan + 2) == b'-'
                        && cursor.peek_at(scan + 3) == b'-'
                    {
                        scan += 4;
                        closed = true;
                        break;
                    }
                    if byte == b'-'
                        && cursor.peek_at(scan + 1) == b'-'
                        && cursor.peek_at(scan + 2) == b'-'
                    {
                        if at_line_start {

                            break;
                        }
                        scan += 3;
                        continue;
                    }
                    at_line_start = false;
                    scan += 1;
                }
                if closed {
                    for _ in 0..scan {
                        cursor.advance();
                    }
                } else {
                    while cursor.peek() != b'\n' && cursor.peek() != b'\0' {
                        cursor.advance();
                    }
                }
            } else {
                while cursor.peek() != b'\n' && cursor.peek() != b'\0' {
                    cursor.advance();
                }
            }
        } else {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::lexer::Lexer;
    use super::super::token_kind::TokenKind;
    use crate::intern::Interner;


    fn string_literals(src: &str) -> Vec<String> {
        let mut interner = Interner::new();
        let mut lexer = Lexer::new(src);
        let mut out = Vec::new();
        loop {
            let token = lexer.next_token(&mut interner);
            if matches!(token.kind, TokenKind::EOF) {
                break;
            }
            if let TokenKind::StringLiteral(id) = token.kind {
                out.push(interner.lookup(id).to_string());
            }
        }
        out
    }

    #[test]
    fn dashes_in_string_survive_bare_comment_opener() {

        let src = "---\nstr: r = \"aaa*---bbb\";\n>! r;\n";
        assert_eq!(string_literals(src), vec!["aaa*---bbb".to_string()]);
    }

    #[test]
    fn real_terminator_closes_multiline_comment() {
        let src = "---\ncomment text\n*---\nstr: r = \"ok\";\n";
        assert_eq!(string_literals(src), vec!["ok".to_string()]);
    }

    #[test]
    fn own_line_dash_falls_back_to_single_line() {
        let src = "---\n---\nstr: r = \"ok\";\n";
        assert_eq!(string_literals(src), vec!["ok".to_string()]);
    }

    #[test]
    fn no_terminator_anywhere_falls_back_at_eof() {
        let src = "---\nstr: r = \"ok\";";
        assert_eq!(string_literals(src), vec!["ok".to_string()]);
    }

    #[test]
    fn terminator_inside_string_is_not_the_close() {

        let src = "---\nstr: r = \"a*---b\";\n*---\nstr: q = \"z\";\n";
        assert_eq!(string_literals(src), vec!["z".to_string()]);
    }

    #[test]
    fn escaped_quote_does_not_flip_terminator_scan() {
        let src = "---\nstr: r = \"say \\\"x*---y\\\" loud\";\nint: n = 7;\n";
        assert_eq!(string_literals(src), vec!["say \"x*---y\" loud".to_string()]);
    }

    #[test]
    fn dashes_in_string_without_bare_comment_opener() {
        let src = "str: r = \"aaa*---bbb\";\n";
        assert_eq!(string_literals(src), vec!["aaa*---bbb".to_string()]);
    }
}

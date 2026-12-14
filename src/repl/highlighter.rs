use crossterm::style::{Color, Stylize};
use std::io::{self, Write};

pub struct Highlighter;

impl Highlighter {
    pub fn highlight(out: &mut impl Write, mut line: &str) -> io::Result<()> {
        if line.trim_start().starts_with('!') {
            return write!(out, "{}", line.magenta().bold());
        }

        while let Some(first) = line.chars().next() {
            let (len, color) = match first {
                '-' if line.starts_with("---") => (line.len(), Some(Color::DarkCyan)),
                '>' if line.starts_with(">!") || line.starts_with(">?") => (2, Some(Color::Cyan)),
                '"' => (string_len(line), Some(Color::Green)),
                ch if ch.is_ascii_digit() => {
                    let len = line.bytes().take_while(|ch| ch.is_ascii_digit() || *ch == b'.').count();
                    (len, Some(Color::Yellow))
                }
                ch if ch.is_ascii_alphabetic() || ch == '_' => {
                    let len = word_len(line);
                    (len, word_color(&line[..len], &line[len..]))
                }
                '@' => (1 + word_len(&line[1..]), Some(Color::Cyan)),
                ch => (ch.len_utf8(), None),
            };

            let (text, rest) = line.split_at(len);
            if let Some(color) = color {
                write!(out, "{}", text.with(color))?;
            } else {
                out.write_all(text.as_bytes())?;
            }
            line = rest;
        }
        Ok(())
    }
}

fn word_len(text: &str) -> usize {
    text.bytes().take_while(|ch| ch.is_ascii_alphanumeric() || *ch == b'_').count()
}

fn string_len(text: &str) -> usize {
    let mut escaped = false;
    for (index, ch) in text.char_indices().skip(1) {
        match (escaped, ch) {
            (true, _) => escaped = false,
            (false, '\\') => escaped = true,
            (false, '"') => return index + 1,
            _ => {}
        }
    }
    text.len()
}

fn word_color(word: &str, rest: &str) -> Option<Color> {
    match word.to_ascii_lowercase().as_str() {
        "func" | "function" | "fun" | "if" | "then" | "elseif" | "elif" | "else" | "end"
        | "match" | "when" | "while" | "do" | "for" | "in" | "to" | "break" | "continue"
        | "return" | "const" | "yield" | "halt" | "on" | "include" | "as" | "serve"
        | "and" | "or" | "not" | "has" => Some(Color::Magenta),
        "true" | "false" | "null" | "empty" => Some(Color::Yellow),
        "array" | "set" | "map" | "table" | "database" | "json" | "date" | "fiber" => Some(Color::Cyan),
        "int" | "i" | "float" | "f" | "str" | "string" | "s" | "bool" | "boolean" | "b"
            if rest.trim_start().starts_with(':') => Some(Color::Cyan),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Highlighter, string_len, word_color};
    use crossterm::style::Color;

    #[test]
    fn highlights_unstyled_utf8_text() {
        let line = "aą🙂";
        let mut output = Vec::new();
        Highlighter::highlight(&mut output, line).unwrap();
        assert_eq!(output, line.as_bytes());
    }

    #[test]
    fn styles_modern_keywords_and_preserves_identifier_boundaries() {
        assert_eq!(word_color("match", ""), Some(Color::Magenta));
        assert_eq!(word_color("when", ""), Some(Color::Magenta));
        assert_eq!(word_color("matchbox", ""), None);
        assert_eq!(word_color("i", ": count"), Some(Color::Cyan));
        assert_eq!(word_color("i", " + 1"), None);
        let string = r#""ą\"🙂""#;
        assert_eq!(string_len(&format!("{string} --- note")), string.len());
    }
}

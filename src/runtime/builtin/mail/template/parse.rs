use crate::mail::contract::{MailError, TEMPLATE_INPUT_LIMIT, TEMPLATE_PATH_LIMIT, TEMPLATE_TAG_LIMIT};

#[derive(Clone, Copy)]
pub(super) enum Tag<'a> {
    Value { path: &'a str, raw: bool },
    Each(&'a str),
    End,
}

pub(super) struct Token<'a> {
    pub start: usize,
    pub end: usize,
    pub tag: Tag<'a>,
}

pub(super) fn next(source: &str, offset: usize) -> Result<Option<Token<'_>>, MailError> {
    let Some(relative) = source[offset..].find("{{") else { return Ok(None); };
    let start = offset + relative;
    let raw = source[start..].starts_with("{{{");
    let width = if raw { 3 } else { 2 };
    let close = if raw { "}}}" } else { "}}" };
    let content = start + width;
    let length = source[content..].find(close).ok_or(MailError::Template("has an unclosed tag"))?;
    let end = content + length + width;
    let value = source[content..content + length].trim();
    let tag = if !raw && value == "/each" {
        Tag::End
    } else if !raw && value.starts_with("#each ") {
        let path = value[6..].trim();
        validate_path(path)?;
        Tag::Each(path)
    } else {
        validate_path(value)?;
        Tag::Value { path: value, raw }
    };
    Ok(Some(Token { start, end, tag }))
}

pub(super) fn segments(path: &str) -> impl Iterator<Item = &str> {
    path.split(['.', '/', '[', ']']).filter(|segment| !segment.is_empty())
}

fn validate_path(path: &str) -> Result<(), MailError> {
    if path.is_empty() || path.chars().any(|character| {
        character.is_whitespace() || matches!(character, '{' | '}' | '#' | '(' | ')' | '"' | '\'' | '=' | '+' | '*' | '\\')
    }) {
        return Err(MailError::Template("has an invalid path"));
    }
    let count = segments(path).count();
    if count == 0 || count > TEMPLATE_PATH_LIMIT {
        return Err(MailError::Template("exceeds the path limit"));
    }
    Ok(())
}

pub(super) fn validate(source: &str) -> Result<(), MailError> {
    if source.len() > TEMPLATE_INPUT_LIMIT {
        return Err(MailError::Template("exceeds the input limit"));
    }
    let mut offset = 0;
    let mut count = 0;
    let mut inside_each = false;
    while let Some(token) = next(source, offset)? {
        count += 1;
        if count > TEMPLATE_TAG_LIMIT {
            return Err(MailError::Template("exceeds the tag limit"));
        }
        match token.tag {
            Tag::Each(_) if inside_each => return Err(MailError::Template("cannot nest each blocks")),
            Tag::Each(_) => inside_each = true,
            Tag::End if !inside_each => return Err(MailError::Template("has an unmatched each terminator")),
            Tag::End => inside_each = false,
            Tag::Value { .. } => {}
        }
        offset = token.end;
    }
    if inside_each {
        return Err(MailError::Template("has an unclosed each block"));
    }
    Ok(())
}

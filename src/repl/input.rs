use crossterm::{
    cursor,
    event::{self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyModifiers},
    style::{Color, Print, Stylize},
    terminal::{self, ClearType},
    ExecutableCommand, QueueableCommand,
};
use std::io::{stdin, stdout, Write};
use std::time::Duration;
use super::highlighter::Highlighter;
use super::presentation::{CONTINUATION, PROMPT, TerminalView};

pub struct InputReader;

struct EditorBuffer {
    lines: Vec<String>,
    row: usize,
    col: usize,
}

enum InputAction {
    Continue,
    Submit,
    Eof,
    Interrupt,
}

enum RenderedItem<'a> {
    Banner(String),
    Line { first: bool, text: &'a str },
}

struct RenderedFrame<'a> {
    items: Vec<RenderedItem<'a>>,
    cursor_item: usize,
    cursor_char_in_line: usize,
}

impl EditorBuffer {
    fn new() -> Self {
        Self {
            lines: vec![String::new()],
            row: 0,
            col: 0,
        }
    }

    fn insert_char(&mut self, ch: char) {
        if ch.is_control() {
            return;
        }
        self.lines[self.row].insert(self.col, ch);
        self.col += ch.len_utf8();
    }

    fn insert_pasted_text(&mut self, text: &str) {
        let mut normalized = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    normalized.push('\n');
                }
                '\n' => normalized.push('\n'),
                '\t' => normalized.push_str("    "),
                ch if ch.is_control() => {}
                ch => normalized.push(ch),
            }
        }
        if normalized.is_empty() {
            return;
        }

        let suffix = self.lines[self.row].split_off(self.col);
        let mut segments = normalized.split('\n');
        if let Some(first) = segments.next() {
            self.lines[self.row].push_str(first);
        }
        let rest: Vec<&str> = segments.collect();
        if rest.is_empty() {
            self.col = self.lines[self.row].len();
            self.lines[self.row].push_str(&suffix);
            return;
        }

        let last_idx = rest.len() - 1;
        for (offset, seg) in rest.into_iter().enumerate() {
            let target_row = self.row + 1 + offset;
            let mut line = String::from(seg);
            if offset == last_idx {
                self.col = line.len();
                line.push_str(&suffix);
            }
            self.lines.insert(target_row, line);
        }
        self.row += 1 + last_idx;
    }

    fn handle_event(&mut self, ev: Event) -> InputAction {
        match ev {
            Event::Paste(text) => {
                self.insert_pasted_text(&text);
                InputAction::Continue
            }
            Event::Key(key) => {
                if key.kind == event::KeyEventKind::Release {
                    return InputAction::Continue;
                }
                match key.code {
                    KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        return InputAction::Interrupt;
                    }
                    KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        if self.lines.len() == 1 && self.lines[0].is_empty() {
                            return InputAction::Eof;
                        }
                    }
                    KeyCode::Char('a') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        self.col = 0;
                    }
                    KeyCode::Char('e') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        self.col = self.lines[self.row].len();
                    }
                    KeyCode::Tab => self.insert_pasted_text("    "),
                    KeyCode::Char(ch) => self.insert_char(ch),
                    KeyCode::Enter => {
                        let trimmed = self.lines[self.row].trim();
                        if trimmed.starts_with('!') {
                            if trimmed == "!exec" {
                                self.lines[self.row].clear();
                            }
                            return InputAction::Submit;
                        }
                        let remaining = self.lines[self.row].split_off(self.col);
                        self.lines.insert(self.row + 1, remaining);
                        self.row += 1;
                        self.col = 0;
                    }
                    KeyCode::Backspace => {
                        if self.col > 0 {
                            let prev = prev_boundary(&self.lines[self.row], self.col);
                            self.lines[self.row].remove(prev);
                            self.col = prev;
                        } else if self.row > 0 {
                            let curr = self.lines.remove(self.row);
                            self.row -= 1;
                            self.col = self.lines[self.row].len();
                            self.lines[self.row].push_str(&curr);
                        }
                    }
                    KeyCode::Delete => {
                        if self.col < self.lines[self.row].len() {
                            self.lines[self.row].remove(self.col);
                        } else if self.row + 1 < self.lines.len() {
                            let next = self.lines.remove(self.row + 1);
                            self.lines[self.row].push_str(&next);
                        }
                    }
                    KeyCode::Left => {
                        if self.col > 0 {
                            self.col = prev_boundary(&self.lines[self.row], self.col);
                        } else if self.row > 0 {
                            self.row -= 1;
                            self.col = self.lines[self.row].len();
                        }
                    }
                    KeyCode::Right => {
                        if self.col < self.lines[self.row].len() {
                            self.col = next_boundary(&self.lines[self.row], self.col);
                        } else if self.row + 1 < self.lines.len() {
                            self.row += 1;
                            self.col = 0;
                        }
                    }
                    KeyCode::Up => {
                        if self.row > 0 {
                            self.row -= 1;
                            self.col = clamp_boundary(&self.lines[self.row], self.col);
                        }
                    }
                    KeyCode::Down => {
                        if self.row + 1 < self.lines.len() {
                            self.row += 1;
                            self.col = clamp_boundary(&self.lines[self.row], self.col);
                        }
                    }
                    KeyCode::Home => self.col = 0,
                    KeyCode::End => self.col = self.lines[self.row].len(),
                    _ => {}
                }
                InputAction::Continue
            }
            _ => InputAction::Continue,
        }
    }

    fn into_submission(mut self) -> Option<String> {
        if self.lines.len() == 1 && self.lines[0].trim().starts_with('!') {
            return Some(self.lines[0].clone());
        }
        while self.lines.last().is_some_and(|s| s.trim().is_empty()) {
            self.lines.pop();
        }
        if self.lines.is_empty() {
            Some(String::new())
        } else {
            Some(self.lines.join("\n"))
        }
    }
}

fn visual_rows(char_count: usize, term_cols: usize) -> usize {
    if char_count == 0 {
        1
    } else {
        (char_count - 1) / term_cols + 1
    }
}

fn clip_line_to_budget<'a>(
    line: &'a str,
    cursor_byte_col: Option<usize>,
    prompt_width: usize,
    max_rows: usize,
    term_cols: usize,
) -> (&'a str, usize) {
    let max_total_chars = max_rows.saturating_mul(term_cols);
    let max_content_chars = max_total_chars.saturating_sub(prompt_width);
    let total_chars = line.chars().count();
    let cursor_char = cursor_byte_col.map_or(0, |c| line[..c].chars().count());

    if total_chars <= max_content_chars {
        return (line, cursor_char);
    }
    if max_content_chars == 0 {
        return ("", 0);
    }

    let half = max_content_chars / 2;
    let start_char = if cursor_char <= half {
        0
    } else if cursor_char + (max_content_chars - half) >= total_chars {
        total_chars - max_content_chars
    } else {
        cursor_char - half
    };
    let end_char = (start_char + max_content_chars).min(total_chars);

    let start_byte = line
        .char_indices()
        .nth(start_char)
        .map_or(line.len(), |(idx, _)| idx);
    let end_byte = line
        .char_indices()
        .nth(end_char)
        .map_or(line.len(), |(idx, _)| idx);

    (&line[start_byte..end_byte], cursor_char - start_char)
}

fn build_frame<'a>(
    lines: &'a [String],
    cursor_row: usize,
    cursor_col: usize,
    term_cols: usize,
    term_rows: usize,
) -> RenderedFrame<'a> {
    let cols = term_cols.max(1);
    let rows = term_rows.max(1);
    let prompt_width = PROMPT.chars().count();

    let cursor_rows = visual_rows(prompt_width + lines[cursor_row].chars().count(), cols);
    let mut start = cursor_row;
    let mut end = cursor_row + 1;

    if cursor_rows >= rows {
        let (clipped, rel_cursor) =
            clip_line_to_budget(&lines[cursor_row], Some(cursor_col), prompt_width, rows, cols);
        return RenderedFrame {
            items: vec![RenderedItem::Line {
                first: cursor_row == 0,
                text: clipped,
            }],
            cursor_item: 0,
            cursor_char_in_line: rel_cursor,
        };
    }

    let mut used_rows = cursor_rows;
    while start > 0 {
        let prev = start - 1;
        let prev_rows = visual_rows(prompt_width + lines[prev].chars().count(), cols);
        let banner_cost = usize::from(prev > 0 && rows >= 3);
        if used_rows + prev_rows + banner_cost <= rows {
            used_rows += prev_rows;
            start = prev;
        } else {
            break;
        }
    }

    let banner_cost = usize::from(start > 0 && rows >= 3);
    while end < lines.len() {
        let next_rows = visual_rows(prompt_width + lines[end].chars().count(), cols);
        if used_rows + banner_cost + next_rows <= rows {
            used_rows += next_rows;
            end += 1;
        } else {
            break;
        }
    }

    let mut items = Vec::with_capacity((end - start) + banner_cost);
    if banner_cost > 0 {
        let banner = format!("{CONTINUATION}… ({start} earlier lines)");
        let banner_trimmed: String = banner.chars().take(cols).collect();
        items.push(RenderedItem::Banner(banner_trimmed));
    }

    let mut cursor_item = 0;
    for (idx, line) in lines[start..end].iter().enumerate() {
        let line_idx = start + idx;
        if line_idx == cursor_row {
            cursor_item = items.len();
        }
        items.push(RenderedItem::Line {
            first: line_idx == 0,
            text: line.as_str(),
        });
    }

    let cursor_char_in_line = lines[cursor_row][..cursor_col].chars().count();
    RenderedFrame {
        items,
        cursor_item,
        cursor_char_in_line,
    }
}

fn measure_cursor(
    frame: &RenderedFrame<'_>,
    term_cols: usize,
) -> (usize, usize, usize) {
    let cols = term_cols.max(1);
    let prompt_width = PROMPT.chars().count();
    let mut current_row = 0usize;
    let mut target_row = 0usize;
    let mut target_col = 0usize;
    let mut end_row = 0usize;

    for (idx, item) in frame.items.iter().enumerate() {
        let (char_len, is_line) = match item {
            RenderedItem::Banner(text) => (text.chars().count(), false),
            RenderedItem::Line { text, .. } => (prompt_width + text.chars().count(), true),
        };
        let rows = visual_rows(char_len, cols);
        if is_line && idx == frame.cursor_item {
            let offset = prompt_width + frame.cursor_char_in_line;
            if offset >= char_len {
                target_row = current_row + rows - 1;
                target_col = if char_len == 0 {
                    0
                } else if char_len % cols == 0 {
                    cols
                } else {
                    char_len % cols
                };
            } else {
                target_row = current_row + offset / cols;
                target_col = offset % cols;
            }
        }
        if idx + 1 == frame.items.len() {
            end_row = current_row + rows - 1;
        } else {
            current_row += rows;
        }
    }

    (target_row, target_col, end_row)
}

fn redraw(
    out: &mut impl Write,
    view: TerminalView,
    buf: &EditorBuffer,
    prev_cursor_visual_row: usize,
    term_cols: usize,
    term_rows: usize,
) -> std::io::Result<(usize, usize)> {
    let cols = term_cols.max(1);
    let rows = term_rows.max(1);
    let clamped_up = prev_cursor_visual_row.min(rows - 1);
    if clamped_up > 0 {
        out.queue(cursor::MoveUp(clamped_up as u16))?;
    }
    out.queue(cursor::MoveToColumn(0))?;
    out.queue(terminal::Clear(ClearType::FromCursorDown))?;

    let frame = build_frame(&buf.lines, buf.row, buf.col, cols, rows);
    let last_idx = frame.items.len() - 1;

    for (idx, item) in frame.items.iter().enumerate() {
        match item {
            RenderedItem::Banner(text) => {
                if view.color {
                    write!(out, "{}", text.as_str().with(Color::DarkGrey))?;
                } else {
                    out.queue(Print(text))?;
                }
            }
            RenderedItem::Line { first, text } => {
                view.write_prompt(out, *first)?;
                if view.color {
                    Highlighter::highlight(out, text)?;
                } else {
                    out.queue(Print(text))?;
                }
            }
        }
        if idx < last_idx {
            out.queue(Print("\r\n"))?;
        }
    }

    let (target_row, target_col, end_row) = measure_cursor(&frame, cols);
    let moves_up = end_row.saturating_sub(target_row);
    if moves_up > 0 {
        out.queue(cursor::MoveUp(moves_up as u16))?;
    }
    out.queue(cursor::MoveToColumn(target_col as u16))?;
    out.flush()?;
    Ok((target_row, end_row))
}

impl InputReader {
    pub fn new() -> Self {
        Self
    }

    pub fn read_input(&self) -> Option<String> {
        self.read_with_view(TerminalView::detect())
    }

    pub(super) fn read_with_view(&self, view: TerminalView) -> Option<String> {
        let mut buf = EditorBuffer::new();

        let raw_mode = match view.interactive.then(RawModeGuard::enable).flatten() {
            Some(guard) => guard,
            None => {
                let mut line = String::new();
                if stdin().read_line(&mut line).ok()? == 0 {
                    return None;
                }
                return Some(line);
            }
        };

        let mut out = stdout();
        let (cols, rows) = terminal_dims();
        let (mut cursor_visual_row, _) = redraw(&mut out, view, &buf, 0, cols, rows).ok()?;

        let end_visual_row = loop {
            let first_ev = event::read().ok()?;
            let mut action = buf.handle_event(first_ev);

            while matches!(action, InputAction::Continue)
                && event::poll(Duration::ZERO).ok().unwrap_or(false)
            {
                let next_ev = event::read().ok()?;
                action = buf.handle_event(next_ev);
            }

            match action {
                InputAction::Interrupt => {
                    drop(raw_mode);
                    let _ = out.queue(Print("\r\n"));
                    let _ = out.flush();
                    std::process::exit(0);
                }
                InputAction::Eof => {
                    let _ = out.queue(Print("\r\n"));
                    let _ = out.flush();
                    return None;
                }
                InputAction::Submit => {
                    let (cols, rows) = terminal_dims();
                    let (target, end) =
                        redraw(&mut out, view, &buf, cursor_visual_row, cols, rows).ok()?;
                    cursor_visual_row = target;
                    break end;
                }
                InputAction::Continue => {
                    let (cols, rows) = terminal_dims();
                    let (target, _) =
                        redraw(&mut out, view, &buf, cursor_visual_row, cols, rows).ok()?;
                    cursor_visual_row = target;
                }
            }
        };

        let moves_down = end_visual_row.saturating_sub(cursor_visual_row);
        if moves_down > 0 {
            let _ = out.queue(cursor::MoveDown(moves_down as u16));
        }
        let _ = out.queue(Print("\r\n"));
        let _ = out.flush();

        buf.into_submission()
    }
}

fn terminal_dims() -> (usize, usize) {
    match terminal::size() {
        Ok((cols, rows)) => (cols.max(1) as usize, rows.max(1) as usize),
        Err(_) => (80, 24),
    }
}

struct RawModeGuard;

impl RawModeGuard {
    fn enable() -> Option<Self> {
        terminal::enable_raw_mode().ok()?;
        let _ = stdout().execute(EnableBracketedPaste);
        Some(RawModeGuard)
    }
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        let _ = stdout().execute(DisableBracketedPaste);
        let _ = terminal::disable_raw_mode();
    }
}

fn prev_boundary(s: &str, i: usize) -> usize {
    s[..i].char_indices().next_back().map_or(0, |(offset, _)| offset)
}

fn next_boundary(s: &str, i: usize) -> usize {
    s[i..].chars().next().map_or(i, |ch| i + ch.len_utf8())
}

fn clamp_boundary(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::{
        EditorBuffer, InputAction, RenderedItem, build_frame, clamp_boundary, measure_cursor,
        next_boundary, prev_boundary, redraw, visual_rows,
    };
    use crate::repl::presentation::TerminalView;
    use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

    #[test]
    fn cursor_moves_and_clamps_at_utf8_boundaries() {
        let line = "aą🙂";
        assert_eq!(prev_boundary(line, 0), 0);
        assert_eq!(prev_boundary(line, 3), 1);
        assert_eq!(prev_boundary(line, line.len()), 3);
        assert_eq!(next_boundary(line, 1), 3);
        assert_eq!(next_boundary(line, 3), line.len());
        assert_eq!(next_boundary(line, line.len()), line.len());
        assert_eq!(clamp_boundary(line, 5), 3);
        assert_eq!(clamp_boundary(line, 99), line.len());
    }

    #[test]
    fn bracketed_paste_inserts_multiline_crlf_tabs_and_preserves_suffix() {
        let mut buf = EditorBuffer::new();
        buf.lines = vec!["hello world".to_string()];
        buf.row = 0;
        buf.col = 5;

        let action = buf.handle_event(Event::Paste("\t1\r\nline2\rline3\x00!".to_string()));
        assert!(matches!(action, InputAction::Continue));
        assert_eq!(buf.lines, vec!["hello    1", "line2", "line3! world"]);
        assert_eq!(buf.row, 2);
        assert_eq!(buf.col, 6);
    }

    #[test]
    fn bracketed_paste_containing_bang_line_does_not_prematurely_submit() {
        let mut buf = EditorBuffer::new();
        let action = buf.handle_event(Event::Paste("i: x = 1;\n!exec\ni: y = 2;".to_string()));
        assert!(matches!(action, InputAction::Continue));
        assert_eq!(buf.lines, vec!["i: x = 1;", "!exec", "i: y = 2;"]);

        let submit = buf.handle_event(Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)));
        assert!(matches!(submit, InputAction::Continue));
        buf.handle_event(Event::Paste("!exec".to_string()));
        let submit = buf.handle_event(Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)));
        assert!(matches!(submit, InputAction::Submit));
        assert_eq!(buf.into_submission().as_deref(), Some("i: x = 1;\n!exec\ni: y = 2;"));
    }

    #[test]
    fn wrapped_and_tall_buffers_never_exceed_terminal_rows() {
        let lines: Vec<String> = (0..100).map(|i| format!("i: var_{i} = \"{}\";", "x".repeat(50))).collect();
        let term_cols = 40;
        let term_rows = 12;
        let frame = build_frame(&lines, 99, lines[99].len(), term_cols, term_rows);
        assert!(matches!(frame.items.first(), Some(RenderedItem::Banner(_))));

        let total_rows: usize = frame
            .items
            .iter()
            .map(|item| match item {
                RenderedItem::Banner(text) => visual_rows(text.chars().count(), term_cols),
                RenderedItem::Line { text, .. } => visual_rows(6 + text.chars().count(), term_cols),
            })
            .sum();
        assert!(total_rows <= term_rows, "rendered rows {total_rows} exceeded {term_rows}");

        let (target_row, _target_col, end_row) = measure_cursor(&frame, term_cols);
        assert!(end_row < term_rows);
        assert!(target_row <= end_row);
    }

    #[test]
    fn single_oversized_line_is_clipped_within_terminal_rows() {
        let long = "a".repeat(2000);
        let lines = vec![long];
        let term_cols = 40;
        let term_rows = 8;
        let frame = build_frame(&lines, 0, 1500, term_cols, term_rows);
        assert_eq!(frame.items.len(), 1);
        let (target_row, target_col, end_row) = measure_cursor(&frame, term_cols);
        assert!(end_row < term_rows);
        assert!(target_row <= end_row);
        assert!(target_col <= term_cols);
    }

    #[test]
    fn redraw_moves_up_by_visual_rows_on_wrapped_line() {
        let mut buf = EditorBuffer::new();
        buf.lines = vec!["x".repeat(45)];
        buf.row = 0;
        buf.col = 45;

        let view = TerminalView {
            interactive: true,
            color: false,
        };
        let mut out = Vec::new();
        let (target, end) = redraw(&mut out, view, &buf, 0, 20, 24).unwrap();
        assert_eq!(target, 2);
        assert_eq!(end, 2);

        out.clear();
        buf.insert_char('y');
        let (target2, _) = redraw(&mut out, view, &buf, target, 20, 24).unwrap();
        assert_eq!(target2, 2);
        let ansi = String::from_utf8(out).unwrap();
        assert!(ansi.contains("\x1b[2A"), "expected MoveUp(2) for wrapped line, got {ansi:?}");
    }
}

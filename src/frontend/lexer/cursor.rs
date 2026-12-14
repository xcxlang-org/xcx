#[derive(Clone)]
pub struct Cursor<'a> {
    pub(crate) source: &'a [u8],
    pub(crate) pos: usize,
    pub(crate) char_pos: usize,
    pub(crate) line: usize,
    pub(crate) col: usize,
}

impl<'a> Cursor<'a> {
    pub fn new(source: &'a str) -> Self {
        Self {
            source: source.as_bytes(),
            pos: 0,
            char_pos: 0,
            line: 1,
            col: 1,
        }
    }

    pub fn line(&self) -> usize { self.line }

    pub fn col(&self) -> usize { self.col }

    pub fn peek_at(&self, offset: usize) -> u8 {
        if self.pos + offset >= self.source.len() {
            b'\0'
        } else {
            self.source[self.pos + offset]
        }
    }

    pub fn peek(&self) -> u8 { self.peek_at(0) }

    pub fn peek_next(&self) -> u8 { self.peek_at(1) }

    pub fn remain(&self) -> &'a [u8] {
        &self.source[self.pos..]
    }

    pub fn slice_from(&self, start_pos: usize) -> &'a [u8] {
        &self.source[start_pos..self.pos]
    }

    pub fn pos(&self) -> usize { self.pos }

    pub fn char_pos(&self) -> usize { self.char_pos }

    pub fn is_at_end(&self) -> bool {
        self.pos >= self.source.len()
    }

    pub fn advance(&mut self) -> u8 {
        let c = self.source[self.pos];
        self.pos += 1;
        if c < 128 || (c & 0b1100_0000) != 0b1000_0000 {
            self.char_pos += 1;
            if c == b'\n' {
                self.line += 1;
                self.col = 1;
            } else {
                self.col += 1;
            }
        }
        c
    }

    pub fn backtrack(&mut self, n: usize) {
        self.pos -= n;
        self.char_pos -= n;
        self.col -= n;
    }
}

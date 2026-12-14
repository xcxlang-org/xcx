use crossterm::style::{StyledContent, Stylize};
use std::fmt::Display;
use std::io::{self, IsTerminal, Write};

pub(super) const PROMPT: &str = "xcx › ";
pub(super) const CONTINUATION: &str = "    │ ";

#[derive(Clone, Copy)]
pub(super) struct TerminalView {
    pub(super) interactive: bool,
    pub(super) color: bool,
}

impl TerminalView {
    pub(super) fn detect() -> Self {
        let interactive = io::stdin().is_terminal()
            && io::stdout().is_terminal()
            && std::env::var_os("TERM").as_deref() != Some(std::ffi::OsStr::new("dumb"));
        let no_color = std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty());
        let color = interactive && !no_color;
        #[cfg(windows)]
        let color = color && crossterm::ansi_support::supports_ansi();
        Self { interactive, color }
    }

    pub(super) fn write(
        self,
        out: &mut impl Write,
        text: StyledContent<impl Display>,
    ) -> io::Result<()> {
        if self.color {
            write!(out, "{text}")
        } else {
            write!(out, "{}", text.content())
        }
    }

    pub(super) fn write_prompt(self, out: &mut impl Write, first_line: bool) -> io::Result<()> {
        let text = if first_line { PROMPT.cyan().bold() } else { CONTINUATION.dark_cyan() };
        self.write(out, text)
    }
}

#[cfg(test)]
mod tests {
    use super::{CONTINUATION, PROMPT, TerminalView};

    #[test]
    fn monochrome_prompts_have_equal_width_and_no_escape_codes() {
        let view = TerminalView { interactive: true, color: false };
        let mut output = Vec::new();
        view.write_prompt(&mut output, true).unwrap();
        view.write_prompt(&mut output, false).unwrap();
        assert_eq!(PROMPT.chars().count(), CONTINUATION.chars().count());
        assert_eq!(String::from_utf8(output).unwrap(), format!("{PROMPT}{CONTINUATION}"));
    }
}

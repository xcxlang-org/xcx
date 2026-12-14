const ANSI_CYAN: &str = "\x1b[36m";
const ANSI_BOLD: &str = "\x1b[1m";
const ANSI_RESET: &str = "\x1b[0m";

pub fn format_hint(hint: &str) -> String {
    format!("{}{}HINT{}: {}", ANSI_CYAN, ANSI_BOLD, ANSI_RESET, hint)
}

pub fn print_hint(hint: &str) {
    println!("{}", format_hint(hint));
}

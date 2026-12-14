#[derive(Debug, PartialEq, Eq)]
enum Flag {
    Help,
    Version,
    NoJit,
    NoInline,
    Check,
    Bytecode,
    Threshold(u32),
}

impl Flag {
    fn parse(arg: &str, before_entry: bool) -> Option<Result<Self, &'static str>> {
        let flag = match arg {
            "--help" | "-h" | "help" if before_entry => Self::Help,
            "--version" | "-v" | "version" if before_entry => Self::Version,
            "--no-jit" => Self::NoJit,
            "--no-inline" => Self::NoInline,
            "--check" => Self::Check,
            "--bytecode" => Self::Bytecode,
            _ => {
                let (name, value) = arg.split_once('=')?;
                let error = match name {
                    "--threshold" => "--threshold requires a valid unsigned integer.",
                    "--th" => "--th requires a valid unsigned integer.",
                    _ => return None,
                };
                return Some(value.parse().map(Self::Threshold).map_err(|_| error));
            }
        };
        Some(Ok(flag))
    }
}

#[derive(Debug)]
pub struct RunOptions {
    pub disable_jit: bool,
    pub disable_inline: bool,
    pub check_only: bool,
    pub dump_bytecode_only: bool,
    pub jit_threshold: u32,
}

#[derive(Debug)]
pub struct CliArgs {
    pub help: bool,
    pub version: bool,
    pub tool: bool,
    pub options: RunOptions,
    pub arguments: Vec<String>,
}

impl CliArgs {
    pub fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, &'static str> {
        let mut cli = Self {
            help: false,
            version: false,
            tool: false,
            options: RunOptions {
                disable_jit: false,
                disable_inline: false,
                check_only: false,
                dump_bytecode_only: false,
                jit_threshold: 50,
            },
            arguments: args.next().into_iter().collect(),
        };
        let mut before_entry = true;
        while let Some(arg) = args.next() {
            if arg == "--" {
                cli.arguments.extend(args);
                break;
            }
            if cli.read_flags(&arg, before_entry)? {
                continue;
            }
            if before_entry {
                cli.tool = matches!(arg.as_str(), "pax" | "doc");
                cli.arguments.push(arg);
                if !cli.tool {
                    before_entry = false;
                    continue;
                }
            } else {
                cli.arguments.push(arg);
            }
            cli.arguments.extend(args);
            break;
        }
        Ok(cli)
    }

    fn read_flags(&mut self, arg: &str, before_entry: bool) -> Result<bool, &'static str> {
        let flags = if arg.contains('|') {
            arg.split('|')
                .map(|part| Flag::parse(part.trim(), before_entry))
                .collect::<Option<Vec<_>>>()
        } else {
            Flag::parse(arg, before_entry).map(|flag| vec![flag])
        };
        let Some(flags) = flags else { return Ok(false); };

        for flag in flags {
            match flag? {
                Flag::Help => self.help = true,
                Flag::Version => self.version = true,
                Flag::NoJit => self.options.disable_jit = true,
                Flag::NoInline => self.options.disable_inline = true,
                Flag::Check => self.options.check_only = true,
                Flag::Bytecode => self.options.dump_bytecode_only = true,
                Flag::Threshold(value) => self.options.jit_threshold = value,
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::CliArgs;

    fn parse(args: &[&str]) -> CliArgs {
        CliArgs::parse(args.iter().map(|arg| (*arg).to_owned())).unwrap()
    }

    #[test]
    fn runner_flags_end_at_the_first_script_argument() {
        let cli = parse(&["xcx", "--no-inline", "file.xcx", "--no-jit | --th=1", "--version", "a|b", "--check", "--"]);
        assert!(cli.options.disable_jit && cli.options.disable_inline);
        assert_eq!(cli.options.jit_threshold, 1);
        assert!(!cli.version && !cli.options.check_only);
        assert_eq!(cli.arguments, ["xcx", "file.xcx", "--version", "a|b", "--check", "--"]);
    }

    #[test]
    fn explicit_boundary_preserves_runner_like_payload_and_entry_names() {
        let cli = parse(&["xcx", "file.xcx", "--", "--no-jit", "--th=invalid"]);
        assert!(!cli.options.disable_jit);
        assert_eq!(cli.arguments, ["xcx", "file.xcx", "--no-jit", "--th=invalid"]);
        let cli = parse(&["xcx", "--", "pax", "--version"]);
        assert!(!cli.tool && !cli.version);
        assert_eq!(cli.arguments, ["xcx", "pax", "--version"]);
    }

    #[test]
    fn builtin_tools_receive_their_complete_argument_list() {
        for tool in ["pax", "doc"] {
            let cli = parse(&["xcx", "--no-jit", tool, "--help", "--check", "--th=invalid", "a|b"]);
            assert!(cli.tool && cli.options.disable_jit);
            assert!(!cli.help && !cli.options.check_only);
            assert_eq!(cli.arguments, ["xcx", tool, "--help", "--check", "--th=invalid", "a|b"]);
        }
    }
}

use std::path::{Component, PathBuf};

#[derive(Clone, Copy, Default)]
pub enum Expected {
    #[default]
    Success,
    CompileError,
    RuntimeError,
    UnhandledErrors(usize),
}

#[derive(Default)]
pub struct Meta {
    pub expected: Expected,
    pub disable_jit: bool,
    pub server: bool,
    pub http_client: Option<PathBuf>,
    pub expected_passes: Option<usize>,
    pub diagnostics: Vec<String>,
}

impl Meta {
    pub fn parse(source: &str) -> Self {
        let mut meta = Self::default();
        for line in source.lines().map(str::trim_start) {
            if let Some(setting) = line.strip_prefix("--- Runner:") {
                let (key, value) = setting.split_once('=').unwrap_or((setting, "true"));
                let value = value.trim();
                match key.trim() {
                    "expect_compile_error" if value == "true" => meta.expected = Expected::CompileError,
                    "expect_fatal_exit" if value == "true" => meta.expected = Expected::RuntimeError,
                    "disable_jit" if value == "true" => meta.disable_jit = true,
                    "expect_runtime_errors" => {
                        let count = value.parse::<usize>().expect("expected runtime error count");
                        assert!(count > 0, "runtime error count must be positive");
                        meta.expected = Expected::UnhandledErrors(count);
                    }
                    "expect_passes" => meta.expected_passes = Some(value.parse().expect("expected assertion count")),
                    "expect_diagnostic" => {
                        assert!(!value.is_empty(), "expected diagnostic must be nonempty");
                        meta.diagnostics.push(value.to_owned());
                    }
                    "http_client" => {
                        let path = PathBuf::from(value);
                        assert!(
                            !value.is_empty() && path.components().all(|component| matches!(component, Component::Normal(_))),
                            "expected a client fixture path relative to tests"
                        );
                        meta.http_client = Some(path);
                    }
                    _ => {}
                }
            }
            meta.server |= line.strip_prefix("serve").is_some_and(|rest| rest.trim_start().starts_with(':'));
        }
        assert!(
            meta.http_client.is_none() || (meta.server && matches!(meta.expected, Expected::Success)),
            "an HTTP client fixture requires a successful server scenario"
        );
        meta
    }

    pub fn skips_server(&self) -> bool {
        self.server && matches!(self.expected, Expected::Success) && self.http_client.is_none()
    }
}

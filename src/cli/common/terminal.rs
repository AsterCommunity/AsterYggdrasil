//! Terminal-aware output and confirmation helpers for CLI operations.

use std::io::{self, IsTerminal};

use crate::cli::common::error::{CliError, CliResult};

pub(in crate::cli) struct CliTerminalPalette {
    enabled: bool,
}

impl CliTerminalPalette {
    pub(in crate::cli) fn new(enabled: bool) -> Self {
        Self { enabled }
    }

    pub(in crate::cli) fn stdout() -> Self {
        Self::new(cli_colors_enabled(io::stdout().is_terminal()))
    }

    pub(in crate::cli) fn stderr() -> Self {
        Self::new(cli_colors_enabled(io::stderr().is_terminal()))
    }

    fn wrap(&self, codes: &str, text: &str) -> String {
        if self.enabled {
            format!("\x1b[{codes}m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    pub(in crate::cli) fn title(&self, text: &str) -> String {
        self.wrap("1;36", text)
    }

    pub(in crate::cli) fn label(&self, text: &str) -> String {
        self.wrap("1;36", text)
    }

    pub(in crate::cli) fn accent(&self, text: &str) -> String {
        self.wrap("36", text)
    }

    pub(in crate::cli) fn good(&self, text: &str) -> String {
        self.wrap("32", text)
    }

    pub(in crate::cli) fn warn(&self, text: &str) -> String {
        self.wrap("33", text)
    }

    pub(in crate::cli) fn bad(&self, text: &str) -> String {
        self.wrap("31", text)
    }

    pub(in crate::cli) fn dim(&self, text: &str) -> String {
        self.wrap("2", text)
    }
}

pub(in crate::cli) fn cli_colors_enabled(is_terminal: bool) -> bool {
    if cli_env_truthy("CLICOLOR_FORCE") {
        return true;
    }
    if std::env::var_os("NO_COLOR").is_some()
        || std::env::var_os("TERM")
            .is_some_and(|value| value.to_string_lossy().eq_ignore_ascii_case("dumb"))
    {
        return false;
    }
    // A Windows console can be a terminal without supporting VT sequences.
    // Default to plain text there; explicit CLICOLOR_FORCE remains available.
    is_terminal && !cfg!(windows)
}

pub(in crate::cli) fn cli_env_truthy(name: &str) -> bool {
    std::env::var(name).is_ok_and(|value| {
        matches!(
            value.to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

pub(in crate::cli) fn confirm_write(message: &str, yes: bool) -> CliResult<()> {
    if yes {
        return Ok(());
    }
    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        return Err(crate::errors::AsterError::validation_error(
            "this write requires an interactive terminal; pass --yes to confirm in automation",
        )
        .into());
    }
    if inquire::Confirm::new(message)
        .with_default(false)
        .prompt()
        .map_err(super::input::terminal_error)?
    {
        Ok(())
    } else {
        Err(CliError::Canceled)
    }
}

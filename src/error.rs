//! Typed exit codes (SPEC §6): usage 2, safety 3, paused 4, anything else 1.

use std::fmt;

use anyhow::{Result, anyhow};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    Usage,
    Safety,
    Paused,
}

/// An error that carries an exit code. Find it anywhere in an anyhow chain with `exit_code`.
#[derive(Debug)]
pub struct Coded {
    pub code: Code,
    pub msg: String,
}

impl fmt::Display for Coded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.msg)
    }
}

impl std::error::Error for Coded {}

fn coded(code: Code, msg: impl Into<String>) -> anyhow::Error {
    anyhow::Error::new(Coded {
        code,
        msg: msg.into(),
    })
}

/// Bad input or a missing value on a non-interactive run (exit 2).
pub fn usage(msg: impl Into<String>) -> anyhow::Error {
    coded(Code::Usage, msg)
}

/// Refused because it would lose work or touch something protected (exit 3).
pub fn safety(msg: impl Into<String>) -> anyhow::Error {
    coded(Code::Safety, msg)
}

/// Paused, waiting for the user (exit 4).
pub fn paused(msg: impl Into<String>) -> anyhow::Error {
    coded(Code::Paused, msg)
}

/// The stub every unimplemented handler returns (exit 1).
pub fn todo(cmd: &str) -> Result<()> {
    Err(anyhow!("`projectash {cmd}` is not yet implemented"))
}

pub fn exit_code(e: &anyhow::Error) -> u8 {
    for cause in e.chain() {
        if let Some(c) = cause.downcast_ref::<Coded>() {
            return match c.code {
                Code::Usage => 2,
                Code::Safety => 3,
                Code::Paused => 4,
            };
        }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;

    fn wrapped(e: anyhow::Error) -> anyhow::Error {
        let r: Result<()> = Err(e);
        match r.context("inner step").context("outer step") {
            Err(e) => e,
            Ok(()) => unreachable!(),
        }
    }

    #[test]
    fn exit_code_finds_the_code_through_context() {
        assert_eq!(exit_code(&wrapped(usage("u"))), 2);
        assert_eq!(exit_code(&wrapped(safety("s"))), 3);
        assert_eq!(exit_code(&wrapped(paused("p"))), 4);
        assert_eq!(exit_code(&wrapped(anyhow!("plain"))), 1);
        assert_eq!(exit_code(&usage("bare")), 2);
    }

    #[test]
    fn todo_names_the_command() {
        let e = todo("schedule on").unwrap_err();
        assert_eq!(
            e.to_string(),
            "`projectash schedule on` is not yet implemented"
        );
        assert_eq!(exit_code(&e), 1);
    }
}

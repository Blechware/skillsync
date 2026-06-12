//! Error handling.
//!
//! There are two kinds of failure in skillsync:
//!
//! - [`UserError`]: something the user can fix themselves (dirty working
//!   tree, name collision, missing config). These print a friendly message
//!   and exit with code 1.
//! - Everything else (I/O failures, git blowing up unexpectedly) bubbles up
//!   as a plain `anyhow::Error` and exits with code 2.

/// An error caused by user state or input, with a suggested fix in the
/// message. Always exits with code 1.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct UserError(pub String);

/// Return early with a [`UserError`] built from a format string.
#[macro_export]
macro_rules! user_bail {
    ($($arg:tt)*) => {
        return Err($crate::errors::UserError(format!($($arg)*)).into())
    };
}

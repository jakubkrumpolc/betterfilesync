//! The pieces of the `filesync` command-line tool that tests reach directly.

mod fmt;
pub mod output;
pub mod progress;

pub use fmt::{fmt_bytes, plural};

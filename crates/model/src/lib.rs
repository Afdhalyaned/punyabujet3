//! Model layer: the plain data types every other layer talks about.
//!
//! Responsibility: describe money, dates, profiles, master data and statements.
//! Boundary: no file access, no database, no screen text, and no dependency on
//! any other crate. Rules that need more than one record live in `logic`.

pub mod book;
pub mod date;
pub mod money;
pub mod profile;
pub mod statement;

pub use book::*;
pub use date::{Date, MONTH_NAMES};
pub use money::Money;
pub use profile::*;
pub use statement::*;

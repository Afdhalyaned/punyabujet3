//! Logic layer: one function per feature of the functional spec (FSD).
//!
//! Responsibility: every rule and every calculation. The functions take plain
//! data and return plain data, so they can be tested without files or screens.
//! Boundary: talks to the outside only through the traits in [`ports`].

pub mod categories;
pub mod completeness;
pub mod corrections;
pub mod dashboard;
pub mod detection;
pub mod error;
pub mod files;
pub mod imports;
pub mod insights;
pub mod manual;
pub mod masters;
pub mod money_flow;
pub mod ports;
pub mod posting;
pub mod profiles;
pub mod reports;
pub mod review;
pub mod rule_list;
pub mod settings;
pub mod templates;
pub mod transactions;
pub mod upload;

pub use error::AppError;

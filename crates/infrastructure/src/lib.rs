//! Infrastructure layer: the real world behind the contracts in `logic::ports`.
//!
//! Responsibility: read statement files, encrypt and store profiles, supply the default
//! master data, and hand out ids and time.
//! Boundary: no business rules. A reader reports what a file says, `logic` decides what it means.

pub mod columns;
pub mod defaults;
pub mod key_protection;
pub mod master_excel;
pub mod pdf;
pub mod readers;
mod recovery;
pub mod store;
pub mod system;

mod database;
mod encryption;

pub use defaults::BuiltInDefaults;
pub use readers::StatementFileReader;
pub use store::FileProfileStore;
pub use system::RealSystem;

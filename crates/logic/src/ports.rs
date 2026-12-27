//! Contracts for everything that may be swapped: reading files, storing data, ids and time.

use crate::AppError;
use model::{Book, ParsedStatement, Profile, ReadError, StatementTemplate, TemplateConfig};

/// Ids, time and hashing. Tests replace it to get predictable values.
pub trait System {
    /// Returns a new unique id.
    fn new_id(&self) -> String;
    /// Returns the current UTC time as `2026-12-31T23:59:59Z`.
    fn now(&self) -> String;
    /// Returns the SHA-256 of some bytes as lowercase hex.
    fn sha256(&self, bytes: &[u8]) -> String;
}

/// A statement plus the password that opened it.
#[derive(Clone, Debug)]
pub struct OpenedStatement {
    /// What the file says.
    pub statement: ParsedStatement,
    /// Password that worked, or empty when the file was not locked.
    pub password: String,
}

/// What a sample of an unknown layout looks like.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SampleAnalysis {
    /// `pdf`, `csv` or `xlsx`.
    pub file_type: String,
    /// Titles of the columns.
    pub titles: Vec<String>,
    /// First lines as printed, to compare the result with.
    pub lines: Vec<Vec<String>>,
    /// Best guess.
    pub config: TemplateConfig,
}

/// An older copy of a profile's database.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backup {
    /// File name, which is also its id.
    pub name: String,
    /// When it was written, UTC.
    pub created_at: String,
    /// Size in bytes.
    pub size: u64,
}

/// Turns the bytes of a file into a statement.
pub trait StatementReader {
    /// Reads one file, trying the given passwords when it is locked. The templates of the user
    /// are only tried when no built-in reader knows the layout.
    ///
    /// # Errors
    /// Returns why the file cannot be used, see [`ReadError`].
    fn read(&self, content: &[u8], passwords: &[String], templates: &[StatementTemplate]) -> Result<OpenedStatement, ReadError>;

    /// Looks at a sample of an unknown layout and guesses where everything stands. (FSD 2.4)
    ///
    /// # Errors
    /// Returns why the file cannot be used, see [`ReadError`].
    fn analyze_sample(&self, content: &[u8], password: &str) -> Result<SampleAnalysis, ReadError>;
}

/// Supplies the categories, rules, banks and settings a new profile starts with.
pub trait Defaults {
    /// Returns a book that holds master data only.
    fn starting_book(&self) -> Book;
}

/// Keeps profiles, each in its own encrypted database.
pub trait ProfileStore {
    /// Lists all profiles without unlocking any of them.
    ///
    /// # Errors
    /// Fails when the list exists but cannot be read.
    fn list(&self) -> Result<Vec<Profile>, AppError>;
    /// Replaces the list of profiles.
    ///
    /// # Errors
    /// Fails when the disk refuses.
    fn save_list(&self, profiles: &[Profile]) -> Result<(), AppError>;
    /// Creates the key and database of a new profile.
    ///
    /// # Errors
    /// Fails when the disk or the operating system's key protection refuses.
    fn create(&self, profile_id: &str, book: &Book) -> Result<(), AppError>;
    /// Unlocks and reads a profile.
    ///
    /// # Errors
    /// Fails when the key, the database or its version cannot be used.
    fn load(&self, profile_id: &str) -> Result<Book, AppError>;
    /// Writes a profile. Either everything is stored or nothing changes.
    ///
    /// # Errors
    /// Fails when the disk refuses.
    fn save(&self, profile_id: &str, book: &Book) -> Result<(), AppError>;
    /// Copies the stored database to the backup folder and keeps only the newest ones.
    ///
    /// # Errors
    /// Fails when the disk refuses.
    fn backup(&self, profile_id: &str, keep_count: usize) -> Result<(), AppError>;
    /// Lists the backups of a profile, newest first.
    ///
    /// # Errors
    /// Fails when the disk refuses.
    fn list_backups(&self, profile_id: &str) -> Result<Vec<Backup>, AppError>;

    /// Reads one backup.
    ///
    /// # Errors
    /// Fails when it is gone or damaged.
    fn load_backup(&self, profile_id: &str, name: &str) -> Result<Book, AppError>;

    /// Returns the key of a profile as text that can be written down. It opens exported files on
    /// any computer.
    ///
    /// # Errors
    /// Fails when the operating system does not hand out the key.
    fn recovery_code(&self, profile_id: &str) -> Result<String, AppError>;

    /// Writes a profile with its protected key into one file in a folder.
    ///
    /// # Errors
    /// Fails when the disk refuses.
    fn export(&self, profile: &Profile, folder: &str) -> Result<(), AppError>;
    /// Reads which profile an exported file holds.
    ///
    /// # Errors
    /// Fails when the file is not such an export.
    fn read_export(&self, path: &str) -> Result<Profile, AppError>;
    /// Puts the key and database of an exported file back in place. With a recovery code, that
    /// key is used and protected for this computer.
    ///
    /// # Errors
    /// Fails when the file is damaged or the disk refuses.
    fn import(&self, path: &str, recovery_code: &str) -> Result<(), AppError>;
    /// Deletes a profile with its key and backups.
    ///
    /// # Errors
    /// Fails when the disk refuses.
    fn remove(&self, profile_id: &str) -> Result<(), AppError>;
}

//! Keeps profiles as folders on disk.
//!
//! ```text
//! <data folder>/profiles.json
//! <data folder>/profiles/<profile id>/key.bin       key, protected by the operating system
//! <data folder>/profiles/<profile id>/data.pb3      encrypted database
//! <data folder>/profiles/<profile id>/backups/      older copies of data.pb3
//! ```

use crate::database::{read_book, write_book};
use crate::encryption::{create_key, decrypt, encrypt};
use crate::recovery::{read_recovery_code, write_recovery_code};
use crate::key_protection::KeyProtection;
use logic::AppError;
use logic::ports::{Backup, ProfileStore};
use model::{Book, Profile, ProfileKind};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// File with the list of profiles.
const LIST_FILE: &str = "profiles.json";
/// Folder with one folder per profile.
const PROFILE_FOLDER: &str = "profiles";
/// File with the protected key.
const KEY_FILE: &str = "key.bin";
/// File with the encrypted database.
const DATA_FILE: &str = "data.pb3";
/// Mark of an exported profile, so any other file is recognised at once.
const EXPORT_FORMAT: &str = "punya-bujet-backup-1";
/// Extension of an exported profile.
const EXPORT_EXTENSION: &str = "pb3backup";
/// Folder with older copies.
const BACKUP_FOLDER: &str = "backups";

/// Profile store on the local disk.
pub struct FileProfileStore {
    /// The app's data folder.
    root: PathBuf,
    /// Protects the keys.
    protection: Box<dyn KeyProtection>,
}

impl FileProfileStore {
    /// Uses a folder, which is created when needed.
    pub fn new(root: PathBuf, protection: Box<dyn KeyProtection>) -> FileProfileStore {
        FileProfileStore { root, protection }
    }

    /// Returns the folder of a profile.
    ///
    /// Rules: only ids made of letters, digits and dashes are accepted, so an id can never
    /// point outside the data folder.
    fn folder(&self, profile_id: &str) -> Result<PathBuf, AppError> {
        let is_safe = !profile_id.is_empty() && profile_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if is_safe { Ok(self.root.join(PROFILE_FOLDER).join(profile_id)) } else { Err(AppError::new("profile_not_found")) }
    }

    /// Reads and unwraps the key of a profile.
    fn key(&self, folder: &Path) -> Result<Vec<u8>, AppError> {
        let stored = fs::read(folder.join(KEY_FILE)).map_err(|error| AppError::with_hint("key_unavailable", error.kind()))?;
        self.protection.unprotect(&stored)
    }
}

impl ProfileStore for FileProfileStore {
    /// Reads `profiles.json`. A missing file means no profile exists yet.
    fn list(&self) -> Result<Vec<Profile>, AppError> {
        let path = self.root.join(LIST_FILE);
        if !path.exists() {
            return Ok(Vec::new());
        }
        let content = fs::read(path).map_err(disk_error)?;
        let damaged = || AppError::new("profile_list_damaged");
        let list: Vec<Value> = serde_json::from_slice(&content).map_err(|_| damaged())?;
        list.iter().map(|item| profile_from_json(item).ok_or_else(damaged)).collect()
    }

    /// Writes `profiles.json`.
    fn save_list(&self, profiles: &[Profile]) -> Result<(), AppError> {
        fs::create_dir_all(&self.root).map_err(disk_error)?;
        let list: Vec<Value> = profiles.iter().map(profile_to_json).collect();
        write_safely(&self.root.join(LIST_FILE), format!("{:#}", Value::from(list)).as_bytes())
    }

    /// Creates the folder, the key and the first database.
    fn create(&self, profile_id: &str, book: &Book) -> Result<(), AppError> {
        let folder = self.folder(profile_id)?;
        fs::create_dir_all(&folder).map_err(disk_error)?;
        write_safely(&folder.join(KEY_FILE), &self.protection.protect(&create_key()?)?)?;
        self.save(profile_id, book)
    }

    /// Unlocks, decrypts and reads the database.
    fn load(&self, profile_id: &str) -> Result<Book, AppError> {
        let folder = self.folder(profile_id)?;
        let stored = fs::read(folder.join(DATA_FILE)).map_err(disk_error)?;
        read_book(&decrypt(&self.key(&folder)?, profile_id, &stored)?)
    }

    /// Encrypts and writes the database.
    fn save(&self, profile_id: &str, book: &Book) -> Result<(), AppError> {
        let folder = self.folder(profile_id)?;
        write_safely(&folder.join(DATA_FILE), &encrypt(&self.key(&folder)?, profile_id, &write_book(book)?)?)
    }

    /// Copies the encrypted database under the current time and drops the oldest copies.
    fn backup(&self, profile_id: &str, keep_count: usize) -> Result<(), AppError> {
        let folder = self.folder(profile_id)?;
        let backups = folder.join(BACKUP_FOLDER);
        fs::create_dir_all(&backups).map_err(disk_error)?;
        let mut names: Vec<PathBuf> = fs::read_dir(&backups).map_err(disk_error)?.filter_map(|entry| Some(entry.ok()?.path())).collect();
        names.sort();
        // The counter keeps the order right even when two backups fall into the same second.
        let last_number = names.last().and_then(|path| path.file_stem()?.to_str()?.split('-').next()?.parse::<u32>().ok()).unwrap_or(0);
        let time: String = logic::ports::System::now(&crate::RealSystem).chars().filter(char::is_ascii_digit).collect();
        let name = backups.join(format!("{:06}-{time}.pb3", last_number + 1));
        fs::copy(folder.join(DATA_FILE), &name).map_err(disk_error)?;
        names.push(name);
        for old in &names[..names.len().saturating_sub(keep_count.max(1))] {
            fs::remove_file(old).map_err(disk_error)?;
        }
        Ok(())
    }

    /// Lists the files in the backup folder. Their names hold number and time.
    fn list_backups(&self, profile_id: &str) -> Result<Vec<Backup>, AppError> {
        let folder = self.folder(profile_id)?.join(BACKUP_FOLDER);
        if !folder.exists() {
            return Ok(Vec::new());
        }
        let mut found: Vec<Backup> = fs::read_dir(folder).map_err(disk_error)?.filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let digits = name.strip_suffix(".pb3")?.split_once('-')?.1.to_string();
            let part = |from: usize, to: usize| digits.get(from..to);
            let created_at = format!("{}-{}-{}T{}:{}:{}Z", part(0, 4)?, part(4, 6)?, part(6, 8)?, part(8, 10)?, part(10, 12)?, part(12, 14)?);
            Some(Backup { name, created_at, size: entry.metadata().ok()?.len() })
        }).collect();
        found.sort_by(|a, b| b.name.cmp(&a.name));
        Ok(found)
    }

    /// Decrypts one backup. Only names from the list are accepted, so none can lead elsewhere.
    fn load_backup(&self, profile_id: &str, name: &str) -> Result<Book, AppError> {
        if !self.list_backups(profile_id)?.iter().any(|backup| backup.name == name) {
            return Err(AppError::new("backup_not_found"));
        }
        let folder = self.folder(profile_id)?;
        let stored = fs::read(folder.join(BACKUP_FOLDER).join(name)).map_err(disk_error)?;
        read_book(&decrypt(&self.key(&folder)?, profile_id, &stored)?)
    }

    /// Unwraps the key and writes it with a checksum.
    fn recovery_code(&self, profile_id: &str) -> Result<String, AppError> {
        Ok(write_recovery_code(&self.key(&self.folder(profile_id)?)?))
    }

    /// Writes key and database as they are on the disk, so both stay encrypted in the file.
    ///
    /// Rules: an older export of the same day is not overwritten, it gets a number.
    fn export(&self, profile: &Profile, folder: &str) -> Result<(), AppError> {
        let source = self.folder(&profile.id)?;
        let read = |name: &str| fs::read(source.join(name)).map(|content| to_hex(&content)).map_err(disk_error);
        let content = json!({ "format": EXPORT_FORMAT, "profile": profile_to_json(profile), "key": read(KEY_FILE)?, "data": read(DATA_FILE)? });
        let safe_name: String = profile.name.chars().filter(|letter| letter.is_alphanumeric() || matches!(letter, ' ' | '-' | '_')).collect();
        let day: String = logic::ports::System::now(&crate::RealSystem).chars().take(10).collect();
        let name = format!("Punya Bujet {} {day}", safe_name.trim());
        let candidates = std::iter::once(format!("{name}.{EXPORT_EXTENSION}")).chain((2..).map(|number| format!("{name} {number}.{EXPORT_EXTENSION}")));
        let path = candidates.map(|name| Path::new(folder).join(name)).find(|path| !path.exists()).ok_or(AppError::new("disk_failed"))?;
        write_safely(&path, content.to_string().as_bytes())
    }

    /// Reads the description of the profile inside an export.
    fn read_export(&self, path: &str) -> Result<Profile, AppError> {
        let content = open_export(path)?;
        profile_from_json(&content["profile"]).ok_or(AppError::new("backup_damaged"))
    }

    /// Creates the profile's folder from an export.
    fn import(&self, path: &str, recovery_code: &str) -> Result<(), AppError> {
        let content = open_export(path)?;
        let profile = profile_from_json(&content["profile"]).ok_or(AppError::new("backup_damaged"))?;
        let part = |key: &str| content[key].as_str().and_then(from_hex).ok_or(AppError::new("backup_damaged"));
        let (mut key, data) = (part("key")?, part("data")?);
        if !recovery_code.trim().is_empty() {
            let plain = read_recovery_code(recovery_code).ok_or(AppError::new("invalid_recovery_code"))?;
            // Tried before anything is written, so a wrong code leaves no trace.
            decrypt(&plain, &profile.id, &data).map_err(|_| AppError::new("invalid_recovery_code"))?;
            key = self.protection.protect(&plain)?;
        }
        let folder = self.folder(&profile.id)?;
        fs::create_dir_all(&folder).map_err(disk_error)?;
        write_safely(&folder.join(KEY_FILE), &key)?;
        write_safely(&folder.join(DATA_FILE), &data)
    }

    /// Deletes the whole folder of a profile.
    fn remove(&self, profile_id: &str) -> Result<(), AppError> {
        fs::remove_dir_all(self.folder(profile_id)?).map_err(disk_error)
    }
}

/// Reads an exported profile and checks its mark.
fn open_export(path: &str) -> Result<Value, AppError> {
    let content: Value = serde_json::from_slice(&fs::read(path).map_err(disk_error)?).map_err(|_| AppError::new("backup_damaged"))?;
    if content["format"] == EXPORT_FORMAT { Ok(content) } else { Err(AppError::new("backup_damaged")) }
}

/// Writes bytes as lowercase hex.
fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut text, byte| {
        // Writing to a String cannot fail.
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// Reads hex back, or `None` when it is damaged.
fn from_hex(text: &str) -> Option<Vec<u8>> {
    let digits: Vec<u8> = text.chars().map(|letter| letter.to_digit(16).map(|digit| digit as u8)).collect::<Option<_>>()?;
    digits.len().is_multiple_of(2).then(|| digits.chunks(2).map(|pair| pair[0] * 16 + pair[1]).collect())
}

/// Writes a file so that a crash leaves either the old or the new content, never half of it.
fn write_safely(path: &Path, content: &[u8]) -> Result<(), AppError> {
    let temporary = path.with_extension("tmp");
    let write = || -> std::io::Result<()> {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(content)?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    };
    write().map_err(disk_error)
}

/// Reports a disk problem by its kind only, because the full text holds folder names.
fn disk_error(error: std::io::Error) -> AppError {
    AppError::with_hint("disk_failed", error.kind())
}

/// Writes one entry of the profile list.
fn profile_to_json(profile: &Profile) -> Value {
    json!({
        "id": profile.id, "name": profile.name, "color": profile.color, "type": profile.kind.as_str(),
        "schema_version": profile.schema_version, "created_at": profile.created_at, "last_opened_at": profile.last_opened_at,
    })
}

/// Reads one entry of the profile list.
fn profile_from_json(item: &Value) -> Option<Profile> {
    let text = |key: &str| item[key].as_str().map(str::to_string);
    Some(Profile {
        id: text("id")?,
        name: text("name")?,
        color: text("color")?,
        kind: ProfileKind::parse(item["type"].as_str()?)?,
        schema_version: item["schema_version"].as_u64()?.try_into().ok()?,
        created_at: text("created_at")?,
        last_opened_at: text("last_opened_at")?,
    })
}

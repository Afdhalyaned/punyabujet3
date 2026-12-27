//! Module 1, profiles: list, create, open, copy, clear and delete.

use crate::AppError;
use crate::ports::{Defaults, ProfileStore, System};
use model::{Book, Profile, ProfileKind};

/// Version of the database structure this app writes.
pub const SCHEMA_VERSION: u32 = 2;
/// Longest profile name that still fits the sidebar.
const MAX_NAME_LENGTH: usize = 40;
/// Backups kept while a profile is brought up to date.
const UPGRADE_BACKUP_COUNT: usize = 30;
/// Marker color of real profiles.
const REAL_COLOR: &str = "#1ed960";
/// Marker color of test profiles.
const TEST_COLOR: &str = "#ffd25e";

/// Lists the profiles, last opened first. (FSD 1.1)
///
/// # Errors
/// Fails when the list cannot be read.
pub fn list_profiles(store: &dyn ProfileStore) -> Result<Vec<Profile>, AppError> {
    let mut profiles = store.list()?;
    profiles.sort_by(|a, b| b.last_opened_at.cmp(&a.last_opened_at).then_with(|| a.name.cmp(&b.name)));
    Ok(profiles)
}

/// Creates a profile that starts with the default categories and rules. (FSD 1.2)
///
/// # Errors
/// Refuses an empty, too long or already used name.
pub fn create_profile(store: &dyn ProfileStore, defaults: &dyn Defaults, system: &dyn System, name: &str, kind: ProfileKind) -> Result<Profile, AppError> {
    add_profile(store, system, name, kind, &defaults.starting_book())
}

/// Opens a profile and notes the time. (FSD 1.1)
///
/// Rules: a profile of an older app is copied to the backups before its structure changes,
/// and its journal is built again.
///
/// # Errors
/// Fails when the profile is gone or cannot be unlocked.
pub fn open_profile(store: &dyn ProfileStore, system: &dyn System, profile_id: &str) -> Result<(Profile, Book), AppError> {
    let mut profiles = store.list()?;
    let profile = profiles.iter_mut().find(|profile| profile.id == profile_id).ok_or(AppError::new("profile_not_found"))?;
    let mut book = store.load(profile_id)?;
    if profile.schema_version < SCHEMA_VERSION {
        store.backup(profile_id, UPGRADE_BACKUP_COUNT)?;
        // Newer rules apply to old records, too.
        crate::posting::rebuild_journals(&mut book, system);
        store.save(profile_id, &book)?;
        profile.schema_version = SCHEMA_VERSION;
    }
    profile.last_opened_at = system.now();
    let opened = profile.clone();
    store.save_list(&profiles)?;
    Ok((opened, book))
}

/// Copies a profile into a new test profile. (FSD 1.2)
///
/// Why: a copy is always a test profile, so two "real" records can never drift apart.
///
/// # Errors
/// Same as [`create_profile`], plus when the source cannot be unlocked.
pub fn copy_profile(store: &dyn ProfileStore, system: &dyn System, source_id: &str, name: &str, has_transactions: bool) -> Result<Profile, AppError> {
    let mut book = store.load(source_id)?;
    if !has_transactions {
        remove_transactions(&mut book);
    }
    add_profile(store, system, name, ProfileKind::Test, &book)
}

/// Removes the transactions and manual data of a test profile but keeps its master data. (FSD 1.3)
///
/// # Errors
/// Refuses real profiles.
pub fn clear_profile(store: &dyn ProfileStore, system: &dyn System, profile_id: &str) -> Result<Book, AppError> {
    let profile = find_profile(store, profile_id)?;
    if profile.kind != ProfileKind::Test {
        return Err(AppError::new("real_profile_protected"));
    }
    let mut book = store.load(profile_id)?;
    remove_transactions(&mut book);
    crate::files::add_audit_log(&mut book, system, "profile_cleared", "");
    store.save(profile_id, &book)?;
    Ok(book)
}

/// Deletes a profile with everything in it. (FSD 1.3)
///
/// Rules: a real profile is only deleted when its name was typed correctly and a backup was
/// written to the folder the user chose. A failed backup keeps the profile.
///
/// # Errors
/// Refuses when the typed name differs, the folder is missing or the profile is gone.
pub fn delete_profile(store: &dyn ProfileStore, profile_id: &str, typed_name: &str, backup_folder: &str) -> Result<(), AppError> {
    let profile = find_profile(store, profile_id)?;
    if profile.kind == ProfileKind::Real && typed_name.trim() != profile.name {
        return Err(AppError::new("profile_name_mismatch"));
    }
    if profile.kind == ProfileKind::Real {
        if backup_folder.is_empty() {
            return Err(AppError::new("backup_folder_missing"));
        }
        store.export(&profile, backup_folder)?;
    }
    let remaining: Vec<Profile> = store.list()?.into_iter().filter(|other| other.id != profile_id).collect();
    // The list goes first: a leftover folder is harmless, a listed profile without data is not.
    store.save_list(&remaining)?;
    store.remove(profile_id)
}

/// Brings back a deleted profile from its backup file. (FSD 1.3)
///
/// Rules: the backup is opened before it joins the list, so a damaged one changes nothing. One
/// that was written on another computer needs its recovery code.
///
/// # Errors
/// Refuses when the profile still exists or the file cannot be unlocked on this computer.
pub fn restore_profile(store: &dyn ProfileStore, path: &str, recovery_code: &str) -> Result<Profile, AppError> {
    let mut profiles = store.list()?;
    let mut profile = store.read_export(path)?;
    if profiles.iter().any(|other| other.id == profile.id) {
        return Err(AppError::new("profile_exists"));
    }
    store.import(path, recovery_code)?;
    if let Err(error) = store.load(&profile.id) {
        store.remove(&profile.id)?;
        return Err(error);
    }
    if profiles.iter().any(|other| other.name.eq_ignore_ascii_case(&profile.name)) {
        profile.name = format!("{} (2)", profile.name.chars().take(MAX_NAME_LENGTH - 4).collect::<String>());
    }
    profiles.push(profile.clone());
    store.save_list(&profiles)?;
    Ok(profile)
}

/// Finds a profile in the list.
fn find_profile(store: &dyn ProfileStore, profile_id: &str) -> Result<Profile, AppError> {
    store.list()?.into_iter().find(|profile| profile.id == profile_id).ok_or(AppError::new("profile_not_found"))
}

/// Checks the name, stores the book and adds the profile to the list.
///
/// Rules: the database is written before the list, so a listed profile can always be opened.
fn add_profile(store: &dyn ProfileStore, system: &dyn System, name: &str, kind: ProfileKind, book: &Book) -> Result<Profile, AppError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_LENGTH {
        return Err(AppError::new("invalid_name"));
    }
    let mut profiles = store.list()?;
    if profiles.iter().any(|other| other.name.to_lowercase() == name.to_lowercase()) {
        return Err(AppError::new("profile_name_taken"));
    }
    let color = if kind == ProfileKind::Real { REAL_COLOR } else { TEST_COLOR };
    let profile = Profile {
        id: system.new_id(),
        name: name.to_string(),
        color: color.to_string(),
        kind,
        schema_version: SCHEMA_VERSION,
        created_at: system.now(),
        last_opened_at: String::new(),
    };
    store.create(&profile.id, book)?;
    profiles.push(profile.clone());
    store.save_list(&profiles)?;
    Ok(profile)
}

/// Empties every table that comes from statements or manual input.
fn remove_transactions(book: &mut Book) {
    book.statement_files.clear();
    book.statement_lines.clear();
    book.statement_file_lines.clear();
    book.statement_balances.clear();
    book.posting_overrides.clear();
    book.audit_logs.clear();
    book.balance_snapshots.clear();
    book.recurring_incomes.clear();
    book.period_notes.clear();
    // The journal points at the rows, so it goes with them.
    book.journal_entries.clear();
    book.journal_lines.clear();
    book.journal_entry_sources.clear();
}

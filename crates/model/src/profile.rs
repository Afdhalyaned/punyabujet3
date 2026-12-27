//! Profiles: fully separate sets of books, for example real records and a playground.

/// What a profile is for. Chosen once at creation and never changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileKind {
    /// The family's real records.
    Real,
    /// A playground that may be cleared at any time.
    Test,
}

impl ProfileKind {
    /// Returns the value stored in `profiles.json`.
    pub fn as_str(self) -> &'static str {
        match self {
            ProfileKind::Real => "real",
            ProfileKind::Test => "test",
        }
    }

    /// Reads the stored value.
    pub fn parse(text: &str) -> Option<ProfileKind> {
        [ProfileKind::Real, ProfileKind::Test].into_iter().find(|kind| kind.as_str() == text)
    }
}

/// One entry of the profile list. Kept outside the encrypted database so the list
/// can be shown before anything is unlocked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// UUID, also the name of the profile's folder.
    pub id: String,
    /// Name typed by the user.
    pub name: String,
    /// Marker color as a hex code.
    pub color: String,
    /// Real or test.
    pub kind: ProfileKind,
    /// Version of the database structure inside.
    pub schema_version: u32,
    /// Creation time, UTC.
    pub created_at: String,
    /// Last time it was opened, UTC. Empty until the first time.
    pub last_opened_at: String,
}

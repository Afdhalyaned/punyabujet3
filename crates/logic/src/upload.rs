//! Features 3.1 to 3.6: check files, show a preview, then store them.
//!
//! The preview lives in memory only. It works on a draft copy of the book, so a preview that
//! is closed leaves nothing behind, not even the accounts it would have created.

use crate::AppError;
use crate::detection::{Detection, detect_account, list_possible_accounts};
use crate::files::{add_audit_log, build_dedup_key};
use crate::masters::{create_bank_account, ensure_member, ensure_number};
use crate::ports::{StatementReader, System};
use model::{
    Book, Date, DetectedBy, LineResolution, Money, ParsedStatement, ReadError, StatementBalance, StatementFile, StatementFileLine, StatementLine, StatementTemplate, TotalIssue,
};
use std::collections::{HashMap, HashSet};

/// Upload limit used when the setting is missing, in megabytes.
const DEFAULT_MAX_SIZE_MB: u64 = 30;
/// Bytes in one megabyte.
const BYTES_PER_MB: u64 = 1024 * 1024;

/// A file as picked by the user.
#[derive(Clone, Debug)]
pub struct UploadedFile {
    /// File name without folder.
    pub name: String,
    /// Full content.
    pub content: Vec<u8>,
}

/// What the preview says about one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileStatus {
    /// Can be stored.
    Ready,
    /// The same content is already stored.
    Duplicate,
    /// The same content appears twice in this upload.
    DuplicateInUpload,
    /// Needs a password. True when one was tried and was wrong.
    Locked(bool),
    /// Cannot be used, with the reason code.
    Rejected(&'static str),
    /// Readable, but the totals show that something is missing.
    Held(Vec<TotalIssue>),
    /// Readable, but the file holds nothing to check it with, so the user has to look at it.
    Unverified,
    /// Fits several accounts.
    NeedsAccount(Vec<String>),
}

/// What will happen to one row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinePlan {
    /// Stored as a new row.
    New,
    /// Already stored under this id.
    Existing(String),
    /// Looks like a stored row. The user decides whether it is the same.
    Possible {
        /// Id of the stored row.
        existing_id: String,
        /// `Some(true)` means the same, `Some(false)` means different, `None` means not answered.
        is_same: Option<bool>,
    },
}

/// One file inside the preview.
#[derive(Clone, Debug)]
pub struct PreviewFile {
    /// File name.
    pub name: String,
    /// SHA-256 of the content.
    pub fingerprint: String,
    /// Result of the checks.
    pub status: FileStatus,
    /// Content, kept only while the file is locked and has to be read again.
    content: Vec<u8>,
    /// What the file says, once it could be read.
    pub statement: Option<ParsedStatement>,
    /// Password that opened it, or empty.
    password: String,
    /// Account it goes to.
    pub account_id: String,
    /// How that account was found.
    pub detected_by: DetectedBy,
    /// Pocket id for each pocket of the statement.
    number_ids: Vec<String>,
    /// Rows ready to be stored, each with its plan.
    pub lines: Vec<(StatementLine, LinePlan)>,
}

/// Result of checking a batch of files.
#[derive(Clone, Debug)]
pub struct Preview {
    /// The files in upload order.
    pub files: Vec<PreviewFile>,
    /// Copy of the book, plus the members and accounts this upload would add.
    pub draft: Book,
}

/// Counts shown after storing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CommitResult {
    /// Files stored.
    pub file_count: usize,
    /// Rows that were not there before.
    pub new_line_count: usize,
}

/// Checks all files and builds the preview. Nothing is stored. (FSD 3.1 to 3.5)
pub fn preview_statements(book: &Book, reader: &dyn StatementReader, system: &dyn System, uploads: Vec<UploadedFile>) -> Preview {
    let mut preview = Preview { files: Vec::new(), draft: book.clone() };
    let stored: HashSet<&String> = book.statement_files.iter().map(|file| &file.fingerprint).collect();
    let max_size = book.setting_number("max_upload_size_mb", DEFAULT_MAX_SIZE_MB) * BYTES_PER_MB;
    let passwords = saved_passwords(book);
    for upload in uploads {
        let fingerprint = system.sha256(&upload.content);
        let mut file = PreviewFile::empty(upload.name, fingerprint);
        if upload.content.is_empty() {
            // Moved, deleted or locked by another program. Two such files are no twins.
            file.status = FileStatus::Rejected("unreadable_file");
        } else if stored.contains(&file.fingerprint) {
            file.status = FileStatus::Duplicate;
        } else if preview.files.iter().any(|other| other.fingerprint == file.fingerprint) {
            file.status = FileStatus::DuplicateInUpload;
        } else if upload.content.len() as u64 > max_size {
            file.status = FileStatus::Rejected("file_too_large");
        } else {
            file.content = upload.content;
            read_file(&mut file, reader, &passwords, &book.statement_templates, false);
        }
        plan_file(&mut preview, system, file);
    }
    preview
}

/// Tries a typed password on every locked file. (FSD 3.2)
///
/// Why every file: people usually have one password for all statements of a bank.
/// Returns how many files it opened. The first file the user typed it for is marked as wrong
/// when nothing opened.
pub fn unlock_files(preview: &mut Preview, reader: &dyn StatementReader, system: &dyn System, file_index: usize, password: &str) -> usize {
    let mut opened = 0;
    for index in 0..preview.files.len() {
        if !matches!(preview.files[index].status, FileStatus::Locked(_)) {
            continue;
        }
        let mut file = preview.files[index].clone();
        read_file(&mut file, reader, &[password.to_string()], &preview.draft.statement_templates, index == file_index);
        opened += usize::from(!matches!(file.status, FileStatus::Locked(_)));
        plan_account_and_lines(preview, system, &mut file);
        preview.files[index] = file;
    }
    opened
}

/// Accepts a file the user compared with the original, because nothing in it proves it complete. (FSD 2.4)
///
/// # Errors
/// Fails when the file does not wait for this.
pub fn confirm_file(preview: &mut Preview, system: &dyn System, file_index: usize) -> Result<(), AppError> {
    let mut file = preview.files.get(file_index).cloned().ok_or(AppError::new("file_not_found"))?;
    if file.status != FileStatus::Unverified {
        return Err(AppError::new("file_not_waiting"));
    }
    file.status = FileStatus::Ready;
    plan_account_and_lines(preview, system, &mut file);
    preview.files[file_index] = file;
    Ok(())
}

/// Applies the user's choice for a file that fits several accounts. (FSD 3.3)
///
/// # Errors
/// Fails when the file does not wait for a choice or the account does not fit its bank.
pub fn choose_account(preview: &mut Preview, system: &dyn System, file_index: usize, account_id: &str) -> Result<(), AppError> {
    let mut file = preview.files.get(file_index).cloned().ok_or(AppError::new("file_not_found"))?;
    let (FileStatus::NeedsAccount(_), Some(statement)) = (&file.status, &file.statement) else {
        return Err(AppError::new("file_not_waiting"));
    };
    if !list_possible_accounts(&preview.draft, statement.reader, statement.template_id.as_deref()).contains(&account_id.to_string()) {
        return Err(AppError::new("account_not_found"));
    }
    file.status = FileStatus::Ready;
    file.account_id = account_id.to_string();
    file.detected_by = DetectedBy::User;
    plan_lines(preview, system, &mut file);
    preview.files[file_index] = file;
    Ok(())
}

/// Records whether look-alike rows are the same transaction. (FSD 3.4)
///
/// Rules: a row index answers one row, `None` answers every open question of the file.
pub fn answer_possible_duplicate(preview: &mut Preview, file_index: usize, line_index: Option<usize>, same: bool) {
    let Some(file) = preview.files.get_mut(file_index) else { return };
    for (index, (_, plan)) in file.lines.iter_mut().enumerate() {
        if let LinePlan::Possible { is_same, .. } = plan
            && line_index.map_or(is_same.is_none(), |wanted| wanted == index)
        {
            *is_same = Some(same);
        }
    }
}

/// Stores every ready file. (FSD 3.6)
///
/// Rules: all or nothing. The new book is built next to the old one, and only a complete one
/// is returned. Files that still wait for a password or an account come back as a new preview.
///
/// # Errors
/// Refuses while a look-alike row is unanswered, or when no file is ready.
pub fn commit_preview(preview: Preview, system: &dyn System) -> Result<(Book, CommitResult, Preview), AppError> {
    let is_open = |file: &PreviewFile| file.lines.iter().any(|(_, plan)| matches!(plan, LinePlan::Possible { is_same: None, .. }));
    if preview.files.iter().any(is_open) {
        return Err(AppError::new("decisions_open"));
    }
    if !preview.files.iter().any(|file| file.status == FileStatus::Ready) {
        return Err(AppError::new("nothing_to_save"));
    }
    let same_rows = collect_same_rows(&preview.files);
    let mut book = preview.draft;
    let mut result = CommitResult::default();
    let (ready, waiting): (Vec<PreviewFile>, Vec<PreviewFile>) = preview.files.into_iter().partition(|file| file.status == FileStatus::Ready);
    for file in ready {
        result.file_count += 1;
        result.new_line_count += store_file(&mut book, system, file, &same_rows);
    }
    add_audit_log(&mut book, system, "statements_saved", &format!("{}|{}", result.file_count, result.new_line_count));
    let rest = keep_waiting_files(Preview { files: waiting, draft: Book::default() }, &book, system);
    Ok((book, result, rest))
}

/// Plans the files that still wait for a password or an account on a newer book.
pub fn keep_waiting_files(preview: Preview, book: &Book, system: &dyn System) -> Preview {
    let mut rest = Preview { files: Vec::new(), draft: book.clone() };
    for file in preview.files.into_iter().filter(|file| matches!(file.status, FileStatus::Locked(_) | FileStatus::NeedsAccount(_) | FileStatus::Unverified)) {
        plan_file(&mut rest, system, file);
    }
    rest
}

impl PreviewFile {
    /// Starts a file that passed no check yet.
    fn empty(name: String, fingerprint: String) -> PreviewFile {
        PreviewFile {
            name,
            fingerprint,
            status: FileStatus::Ready,
            content: Vec::new(),
            statement: None,
            password: String::new(),
            account_id: String::new(),
            detected_by: DetectedBy::NewAccount,
            number_ids: Vec::new(),
            lines: Vec::new(),
        }
    }

    /// Counts the rows that will be stored, unanswered look-alikes excluded.
    pub fn new_line_count(&self) -> usize {
        self.lines.iter().filter(|(_, plan)| matches!(plan, LinePlan::New | LinePlan::Possible { is_same: Some(false), .. })).count()
    }

    /// Counts the rows that are already there.
    pub fn existing_line_count(&self) -> usize {
        self.lines.iter().filter(|(_, plan)| matches!(plan, LinePlan::Existing(_) | LinePlan::Possible { is_same: Some(true), .. })).count()
    }
}

/// Lists every PDF password that worked before, without repeats.
fn saved_passwords(book: &Book) -> Vec<String> {
    let mut passwords: Vec<String> = book.bank_accounts.iter().map(|account| account.pdf_password.clone()).filter(|password| !password.is_empty()).collect();
    passwords.sort();
    passwords.dedup();
    passwords
}

/// Reads the content of a file and sets its status. (FSD 3.2)
///
/// Rules: a file with failed totals is held, because a missing row would make every report wrong.
fn read_file(file: &mut PreviewFile, reader: &dyn StatementReader, passwords: &[String], templates: &[StatementTemplate], was_typed: bool) {
    match reader.read(&file.content, passwords, templates) {
        Err(ReadError::Locked) => {
            file.status = FileStatus::Locked(was_typed);
            return;
        }
        Err(error) => file.status = FileStatus::Rejected(error.code()),
        Ok(opened) => {
            file.status = match opened.statement.issues.as_slice() {
                [] => FileStatus::Ready,
                [TotalIssue::Unverified] => FileStatus::Unverified,
                issues => FileStatus::Held(issues.to_vec()),
            };
            file.password = opened.password;
            file.statement = Some(opened.statement);
        }
    }
    file.content = Vec::new();
}

/// Plans a file and appends it to the preview.
fn plan_file(preview: &mut Preview, system: &dyn System, mut file: PreviewFile) {
    plan_account_and_lines(preview, system, &mut file);
    preview.files.push(file);
}

/// Finds or creates the account of a readable file, then compares its rows. (FSD 3.3)
fn plan_account_and_lines(preview: &mut Preview, system: &dyn System, file: &mut PreviewFile) {
    let Some(statement) = file.statement.clone() else { return };
    if !matches!(file.status, FileStatus::Ready | FileStatus::NeedsAccount(_)) {
        return;
    }
    let Some(first_pocket) = statement.pockets.first() else {
        file.status = FileStatus::Rejected(ReadError::LayoutChanged.code());
        return;
    };
    match detect_account(&preview.draft, &statement, &file.name) {
        Detection::Ambiguous(candidates) => {
            file.status = FileStatus::NeedsAccount(candidates);
            return;
        }
        Detection::Found(account_id, by) => {
            file.account_id = account_id;
            file.detected_by = by;
        }
        Detection::New => match create_bank_account(&mut preview.draft, system, &statement, first_pocket) {
            Ok(account_id) => {
                file.account_id = account_id;
                file.detected_by = DetectedBy::NewAccount;
            }
            Err(error) => {
                file.status = FileStatus::Rejected(error.code);
                return;
            }
        },
    }
    file.status = FileStatus::Ready;
    plan_lines(preview, system, file);
}

/// Compares every row of a file with the stored rows and with earlier files. (FSD 3.4)
///
/// Rules:
/// 1. Identical rows inside one file are numbered, so two equal purchases both stay.
/// 2. Hash and number already known means the same transaction.
/// 3. Same pocket, date and amount but another time or text is a question for the user.
///    Each stored row can answer for one new row only, and not when this file already holds it.
fn plan_lines(preview: &mut Preview, system: &dyn System, file: &mut PreviewFile) {
    let Some(statement) = &file.statement else { return };
    learn_from_statement(&mut preview.draft, system, file, statement);
    file.number_ids = statement.pockets.iter().map(|pocket| ensure_number(&mut preview.draft, system, &file.account_id, pocket)).collect();

    let mut by_key: HashMap<(&str, u32), &str> = HashMap::new();
    let mut by_look: HashMap<(&str, Date, Money), Vec<&str>> = HashMap::new();
    let planned = preview.files.iter().filter(|other| other.status == FileStatus::Ready).flat_map(|other| &other.lines)
        .filter(|(_, plan)| matches!(plan, LinePlan::New | LinePlan::Possible { .. })).map(|(line, _)| line);
    for line in preview.draft.statement_lines.iter().chain(planned) {
        by_key.insert((&line.dedup_key, line.occurrence), &line.id);
        by_look.entry((&line.bank_account_number_id, line.date, line.amount)).or_default().push(&line.id);
    }

    let mut seen: HashMap<String, u32> = HashMap::new();
    let mut lines: Vec<(StatementLine, LinePlan)> = Vec::new();
    for (index, row) in statement.lines.iter().enumerate() {
        let mut line = StatementLine {
            id: system.new_id(),
            bank_account_id: file.account_id.clone(),
            bank_account_number_id: file.number_ids[row.pocket].clone(),
            dedup_key: String::new(),
            occurrence: 0,
            date: row.date,
            time: row.time.clone(),
            amount: row.amount,
            description: row.description.clone(),
            line_type: row.line_type.clone(),
            note: row.note.clone(),
            balance_after: row.balance_after,
            external_id: row.external_id.clone(),
            payment_method: row.payment_method.clone(),
            units: row.units.clone(),
            unit_price: row.unit_price.clone(),
            sort_order: index as u32,
        };
        line.dedup_key = build_dedup_key(system, &line);
        let count = seen.entry(line.dedup_key.clone()).or_default();
        *count += 1;
        line.occurrence = *count;
        let plan = by_key.get(&(line.dedup_key.as_str(), line.occurrence)).map_or(LinePlan::New, |id| LinePlan::Existing(id.to_string()));
        lines.push((line, plan));
    }

    let mut taken: HashSet<String> = lines.iter().filter_map(|(_, plan)| if let LinePlan::Existing(id) = plan { Some(id.clone()) } else { None }).collect();
    for (line, plan) in lines.iter_mut().filter(|(_, plan)| *plan == LinePlan::New) {
        let look = (line.bank_account_number_id.as_str(), line.date, line.amount);
        let free = by_look.get(&look).and_then(|ids| ids.iter().find(|id| !taken.contains(**id)));
        if let Some(existing_id) = free {
            taken.insert(existing_id.to_string());
            *plan = LinePlan::Possible { existing_id: existing_id.to_string(), is_same: None };
        }
    }
    file.lines = lines;
}

/// Fills in what a statement reveals about its account: the PDF password and a missing owner.
///
/// Rules: the owner is only filled in while nobody has checked the account, so a choice of the
/// user is never overwritten.
fn learn_from_statement(draft: &mut Book, system: &dyn System, file: &PreviewFile, statement: &ParsedStatement) {
    let needs_owner = draft.account(&file.account_id).is_some_and(|account| account.member_id.is_none() && !account.is_confirmed);
    let member_id = if needs_owner { ensure_member(draft, system, &statement.owner_name) } else { None };
    if let Some(account) = draft.account_mut(&file.account_id) {
        if !file.password.is_empty() {
            account.pdf_password.clone_from(&file.password);
        }
        if needs_owner {
            account.member_id = member_id;
        }
    }
}

/// Maps every skipped row to the row that replaces it.
///
/// Why: another file of the same upload may point at a row that the user then called a
/// duplicate. That row is never stored, so the pointer has to continue to the stored one.
fn collect_same_rows(files: &[PreviewFile]) -> HashMap<String, String> {
    files.iter().flat_map(|file| &file.lines).filter_map(|(line, plan)| match plan {
        LinePlan::Possible { existing_id, is_same: Some(true) } => Some((line.id.clone(), existing_id.clone())),
        _ => None,
    }).collect()
}

/// Follows skipped rows until a stored one is reached.
///
/// Rules: at most one step per skipped row, so even a circle of pointers ends.
fn find_stored_row(mut id: String, same_rows: &HashMap<String, String>) -> String {
    for _ in 0..same_rows.len() {
        match same_rows.get(&id) {
            Some(next) => id.clone_from(next),
            None => break,
        }
    }
    id
}

/// Writes one ready file into the book and returns how many rows were new.
fn store_file(book: &mut Book, system: &dyn System, file: PreviewFile, same_rows: &HashMap<String, String>) -> usize {
    let (new_line_count, existing_line_count) = (file.new_line_count(), file.existing_line_count());
    let Some(statement) = file.statement else { return 0 };
    let file_id = system.new_id();
    for (line, plan) in file.lines {
        let (line_id, resolution) = match plan {
            LinePlan::Existing(id) => (find_stored_row(id, same_rows), LineResolution::Existing),
            LinePlan::Possible { existing_id, is_same: Some(true) } => (find_stored_row(existing_id, same_rows), LineResolution::Skipped),
            LinePlan::New | LinePlan::Possible { .. } => {
                let id = line.id.clone();
                book.statement_lines.push(line);
                (id, LineResolution::New)
            }
        };
        book.statement_file_lines.push(StatementFileLine { statement_file_id: file_id.clone(), statement_line_id: line_id, resolution });
    }
    for (pocket, number_id) in statement.pockets.iter().zip(file.number_ids) {
        book.statement_balances.push(StatementBalance {
            id: system.new_id(),
            statement_file_id: file_id.clone(),
            bank_account_number_id: number_id,
            period_start: statement.period_start,
            period_end: statement.period_end,
            opening_balance: pocket.opening_balance,
            closing_balance: pocket.closing_balance,
        });
    }
    book.statement_files.push(StatementFile {
        id: file_id,
        bank_account_id: file.account_id,
        statement_template_id: statement.template_id,
        fingerprint: file.fingerprint,
        file_name: file.name,
        reader: statement.reader,
        detected_by: file.detected_by,
        period_start: statement.period_start,
        period_end: statement.period_end,
        new_line_count,
        existing_line_count,
        totals: statement.totals,
        uploaded_at: system.now(),
    });
    new_line_count
}

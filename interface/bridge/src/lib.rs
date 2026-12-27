//! Interface layer, shared part: one entry point for every command of the screen.
//!
//! Responsibility: hold the open profile and the current preview, call the use cases, save
//! after a change, and build the fields listed under "Data mapping" in the FSD.
//! Boundary: no rules and no sentences. The screen gets codes and picks the text itself.

mod categories;
mod dashboard;
mod manual;
mod reports;
mod settings;
mod templates;
mod transactions;
mod views;

use infrastructure::key_protection::platform_key_protection;
use infrastructure::master_excel::{read_master_sheet, write_master_sheet};
use infrastructure::pdf::PdfEngine;
use infrastructure::{BuiltInDefaults, FileProfileStore, RealSystem, StatementFileReader};
use logic::ports::{ProfileStore, StatementReader};
use logic::upload::{Preview, UploadedFile};
use logic::{AppError, categories as category_logic, corrections, files, imports, masters, posting, profiles, rule_list, upload};
use model::{AccountKind, Book, Profile, ProfileKind};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Backups kept when the setting is missing.
const DEFAULT_BACKUP_COUNT: u64 = 30;
/// File types offered when a folder is scanned.
const STATEMENT_EXTENSIONS: [&str; 3] = ["pdf", "xlsx", "csv"];
/// Folders inside folders are followed this deep.
const MAX_FOLDER_DEPTH: usize = 5;
/// Empty Excel template for accounts without a downloadable statement.
const TEMPLATE_FILE: &[u8] = include_bytes!("../../../data/statement_template.xlsx");
/// Made-up statements for a playground, read through the normal upload.
const SAMPLE_FILES: [(&str, &[u8]); 5] = [
    ("jago_monthly_two_pockets.pdf", include_bytes!("../../../tests/statements/jago_monthly_two_pockets.pdf")),
    ("mandiri_savings.pdf", include_bytes!("../../../tests/statements/mandiri_savings.pdf")),
    ("mandiri_credit_card.pdf", include_bytes!("../../../tests/statements/mandiri_credit_card.pdf")),
    ("gopay.pdf", include_bytes!("../../../tests/statements/gopay.pdf")),
    ("bibit.pdf", include_bytes!("../../../tests/statements/bibit.pdf")),
];

/// The open profile with everything that only lives in memory.
struct Session {
    /// The profile.
    profile: Profile,
    /// Its records.
    book: Book,
    /// Files waiting for the user's decision.
    preview: Option<Preview>,
}

/// The running app.
pub struct App {
    /// Profiles on disk.
    store: FileProfileStore,
    /// Statement reader, or the reason it could not start.
    reader: Result<StatementFileReader, String>,
    /// The open profile.
    session: Option<Session>,
}

impl App {
    /// Starts the app with a data folder and the PDF library.
    ///
    /// Rules: a missing PDF library does not stop the app, because everything except
    /// uploading still works.
    pub fn new(data_folder: PathBuf, pdf_library: &Path) -> App {
        App {
            store: FileProfileStore::new(data_folder, platform_key_protection()),
            reader: PdfEngine::load(pdf_library).map(StatementFileReader::new),
            session: None,
        }
    }

    /// Runs one command and returns its result as JSON.
    ///
    /// # Errors
    /// Returns the code of the refusal, which is also the key of its sentence.
    pub fn run(&mut self, command: &str, arguments: &Value) -> Result<Value, AppError> {
        match command {
            "list_profiles" => self.list_profiles(),
            "create_profile" => self.create_profile(arguments),
            "open_profile" => self.open_profile(text(arguments, "id")),
            "close_profile" => {
                self.session = None;
                Ok(Value::Null)
            }
            "copy_profile" => {
                profiles::copy_profile(&self.store, &RealSystem, text(arguments, "id"), text(arguments, "name"), flag(arguments, "has_transactions"))?;
                self.list_profiles()
            }
            "clear_profile" => self.clear_profile(text(arguments, "id")),
            "delete_profile" => self.delete_profile(text(arguments, "id"), text(arguments, "typed_name"), text(arguments, "backup_folder")),
            "restore_profile" => {
                profiles::restore_profile(&self.store, text(arguments, "path"), text(arguments, "recovery_code"))?;
                self.list_profiles()
            }
            "get_upload_page" => Ok(views::upload_page(&self.session()?.book)),
            "get_master_page" => Ok(views::master_page(&self.session()?.book)),
            "get_preview" => self.show_preview(),
            "preview_files" => self.preview_files(read_paths(arguments)?),
            "preview_folder" => self.preview_folder(text(arguments, "folder")),
            "close_preview" => {
                self.session_mut()?.preview = None;
                Ok(Value::Null)
            }
            "unlock_files" => self.unlock_files(index(arguments, "file_index")?, text(arguments, "password")),
            "choose_account" => {
                let file_index = index(arguments, "file_index")?;
                upload::choose_account(self.preview_mut()?, &RealSystem, file_index, text(arguments, "account_id"))?;
                self.show_preview()
            }
            "confirm_file" => {
                let file_index = index(arguments, "file_index")?;
                upload::confirm_file(self.preview_mut()?, &RealSystem, file_index)?;
                self.show_preview()
            }
            "answer_possible_duplicate" => {
                let file_index = index(arguments, "file_index")?;
                upload::answer_possible_duplicate(self.preview_mut()?, file_index, index(arguments, "line_index").ok(), flag(arguments, "is_same"));
                self.show_preview()
            }
            "get_reports" => reports::reports_page(&self.session()?.book, text(arguments, "from"), text(arguments, "to"), text(arguments, "member_id")),
            "get_dashboard" => dashboard::dashboard_page(&self.session()?.book, text(arguments, "to"), text(arguments, "member_id")),
            "save_budget" => {
                let amount = dashboard::read_budget_amount(text(arguments, "amount"))?;
                self.change(true, |book| logic::dashboard::save_budget(book, &RealSystem, text(arguments, "group"), text(arguments, "kind"), amount))?;
                Ok(Value::Null)
            }
            "get_transactions" => Ok(transactions::transactions_page(&self.session()?.book, &arguments["filter"], arguments["count"].as_u64().unwrap_or_default() as usize)),
            "export_transactions" => {
                let content = transactions::export_transactions(&self.session()?.book, &arguments["filter"], &arguments["words"])?;
                std::fs::write(text(arguments, "path"), content).map_err(|error| AppError::with_hint("disk_failed", error.kind()))?;
                Ok(Value::Null)
            }
            "save_filter" => {
                self.change(false, |book| logic::transactions::save_filter(book, &RealSystem, text(arguments, "name"), &arguments["filter"].to_string()))?;
                Ok(Value::Null)
            }
            "delete_filter" => {
                self.change(false, |book| {
                    book.saved_filters.retain(|filter| filter.id != text(arguments, "id"));
                    Ok(())
                })?;
                Ok(Value::Null)
            }
            "count_rule_matches" => Ok(json!({ "count": corrections::count_rule_matches(&self.session()?.book, &transactions::read_rule(arguments)) })),
            "save_corrections" => {
                let (keys, correction) = (transactions::read_keys(arguments), transactions::read_correction(arguments));
                let rule = Some(&arguments["rule"]).filter(|rule| rule.is_object()).map(transactions::read_rule);
                self.change(true, |book| {
                    corrections::save_overrides(book, &RealSystem, &keys, &correction)?;
                    rule.map_or(Ok(()), |rule| corrections::create_rule(book, &RealSystem, &rule))
                })?;
                Ok(Value::Null)
            }
            "clear_corrections" => {
                self.change(true, |book| {
                    corrections::clear_overrides(book, &RealSystem, &transactions::read_keys(arguments));
                    Ok(())
                })?;
                Ok(Value::Null)
            }
            "get_review_count" => {
                let count = self.session()?.book.journal_entries.iter().filter(|entry| entry.status == "needs_review").count();
                Ok(json!({ "review_count": count }))
            }
            "get_review_page" => Ok(transactions::review_page(&self.session()?.book)),
            "classify_untracked" => {
                self.change(true, |book| {
                    let rows = logic::transactions::list_transactions(book);
                    logic::review::classify_untracked(book, &RealSystem, &rows, text(arguments, "account_id"), text(arguments, "category_id"))
                })?;
                Ok(Value::Null)
            }
            "register_own_account" => {
                let [number, account_id, member_id, bank] = ["number", "account_id", "member_id", "bank_name"].map(|key| text(arguments, key));
                self.change(true, |book| logic::review::register_own_account(book, &RealSystem, number, account_id, member_id, bank))?;
                Ok(Value::Null)
            }
            "preview_master_import" => self.import_masters(text(arguments, "path"), false),
            "import_master_data" => self.import_masters(text(arguments, "path"), true),
            "export_master_data" => {
                let content = write_master_sheet(&imports::export_master_data(&self.session()?.book))?;
                std::fs::write(text(arguments, "path"), content).map_err(|error| AppError::with_hint("disk_failed", error.kind()))?;
                Ok(Value::Null)
            }
            "commit_preview" => self.commit_preview(),
            "save_template" => {
                std::fs::write(text(arguments, "path"), TEMPLATE_FILE).map_err(|error| AppError::with_hint("disk_failed", error.kind()))?;
                Ok(Value::Null)
            }
            "preview_void" => Ok(json!({ "line_count": files::count_void_lines(&self.session()?.book, text(arguments, "file_id")) })),
            "void_statement" => {
                let count = self.change(true, |book| files::void_statement(book, &RealSystem, text(arguments, "file_id")))?;
                Ok(json!({ "line_count": count }))
            }
            "reassign_statement" => {
                self.change(true, |book| files::reassign_statement(book, &RealSystem, text(arguments, "file_id"), text(arguments, "account_id")))?;
                Ok(Value::Null)
            }
            "save_member" => self.change_masters(|book| masters::save_member(book, text(arguments, "id"), text(arguments, "name"))),
            "merge_members" => self.change_masters(|book| masters::merge_members(book, &RealSystem, text(arguments, "id"), text(arguments, "target_id"))),
            "split_member" => {
                let account_ids: Vec<String> = arguments["account_ids"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
                self.change_masters(|book| masters::split_member(book, &RealSystem, text(arguments, "id"), text(arguments, "printed_name"), &account_ids))
            }
            "save_bank_account" => {
                let member_id = Some(text(arguments, "member_id").to_string()).filter(|id| !id.is_empty());
                let change = masters::AccountChange { name: text(arguments, "name").to_string(), member_id, is_required: flag(arguments, "is_required") };
                let keywords = arguments["file_keywords"].as_str().map(|typed| typed.split(',').collect::<Vec<_>>());
                self.change_masters(|book| {
                    masters::save_bank_account(book, text(arguments, "id"), &change)?;
                    keywords.map_or(Ok(()), |keywords| masters::save_file_keywords(book, &RealSystem, text(arguments, "id"), &keywords))
                })
            }
            "merge_bank_accounts" => self.change_masters(|book| masters::merge_bank_accounts(book, &RealSystem, text(arguments, "id"), text(arguments, "target_id"))),
            "get_manual_page" => Ok(manual::manual_page(&self.session()?.book)),
            "add_manual_account" => {
                let kind = AccountKind::parse(text(arguments, "kind")).ok_or(AppError::with_hint("invalid_argument", "kind"))?;
                let member_id = Some(text(arguments, "member_id").to_string()).filter(|id| !id.is_empty());
                self.change_manual(|book| logic::manual::add_manual_account(book, &RealSystem, text(arguments, "name"), kind, member_id).map(|_| ()))
            }
            "save_balance_snapshot" => {
                let (day, balance) = (manual::read_day(arguments, "date")?, manual::read_money(arguments, "balance")?);
                self.change_manual(|book| logic::manual::save_balance_snapshot(book, &RealSystem, text(arguments, "account_id"), day, balance))
            }
            "delete_balance_snapshot" => self.change_manual(|book| logic::manual::delete_balance_snapshot(book, &RealSystem, text(arguments, "id"))),
            "set_estimated_spending" => self.change_manual(|book| logic::manual::set_estimated_spending(book, &RealSystem, text(arguments, "account_id"), manual::is_ticked(arguments))),
            "set_emergency_fund" => self.change_manual(|book| logic::manual::set_emergency_fund(book, &RealSystem, text(arguments, "pocket_id"), manual::is_ticked(arguments))),
            "save_recurring_income" => {
                let draft = manual::read_income(arguments)?;
                self.change_manual(|book| logic::manual::save_recurring_income(book, &RealSystem, text(arguments, "id"), draft))
            }
            "delete_recurring_income" => self.change_manual(|book| logic::manual::delete_recurring_income(book, &RealSystem, text(arguments, "id"))),
            "save_period_note" => self.change_manual(|book| logic::manual::save_period_note(book, &RealSystem, text(arguments, "period"), text(arguments, "kind"), text(arguments, "note"))),
            "get_templates" => Ok(json!({ "templates": templates::template_list(&self.session()?.book) })),
            "analyze_sample" => templates::analyze(self.reader()?, arguments),
            "test_template" => templates::test(self.reader()?, arguments),
            "save_statement_template" => {
                let kind = AccountKind::parse(text(arguments, "kind")).ok_or(AppError::with_hint("invalid_argument", "kind"))?;
                templates::test(self.reader()?, arguments)?;
                self.change(true, |book| logic::templates::save_template(book, &RealSystem, text(arguments, "bank_name"), kind, text(arguments, "file_type"), templates::read_config(arguments)))?;
                Ok(Value::Null)
            }
            "remove_statement_template" => {
                self.change(true, |book| logic::templates::remove_template(book, &RealSystem, text(arguments, "id")))?;
                Ok(Value::Null)
            }
            "get_settings_page" => {
                let session = self.session()?;
                Ok(settings::settings_page(&session.book, &self.store.list_backups(&session.profile.id)?))
            }
            "save_setting" => {
                self.change(true, |book| logic::settings::save_setting(book, &RealSystem, text(arguments, "key"), text(arguments, "value")))?;
                Ok(Value::Null)
            }
            "reset_setting" => {
                self.change(true, |book| logic::settings::reset_setting(book, &RealSystem, text(arguments, "key")))?;
                Ok(Value::Null)
            }
            "create_backup" => {
                self.back_up()?;
                Ok(Value::Null)
            }
            "restore_backup" => self.restore_backup(text(arguments, "name")),
            "export_profile" => {
                self.store.export(&self.session()?.profile, text(arguments, "folder"))?;
                Ok(Value::Null)
            }
            "get_recovery_code" => Ok(json!({ "code": self.store.recovery_code(&self.session()?.profile.id)? })),
            "get_category_page" => Ok(categories::category_page(&self.session()?.book, &BuiltInDefaults(RealSystem))),
            "test_rule" => categories::rule_test(&self.session()?.book, arguments),
            "save_category" => {
                let draft = categories::read_category(arguments);
                self.change_categories(|book| category_logic::save_category(book, &RealSystem, text(arguments, "id"), &draft).map(|_| ()))
            }
            "set_category_active" => self.change_categories(|book| category_logic::set_category_active(book, &RealSystem, text(arguments, "id"), flag(arguments, "is_active"))),
            "merge_categories" => self.change_categories(|book| category_logic::merge_categories(book, &RealSystem, text(arguments, "id"), text(arguments, "target_id"))),
            "delete_category" => self.change_categories(|book| category_logic::delete_category(book, &RealSystem, text(arguments, "id"))),
            "save_rule" => {
                let rule = categories::read_posting_rule(arguments)?;
                self.change_categories(|book| rule_list::save_rule(book, &RealSystem, text(arguments, "id"), &rule))
            }
            "set_rule_active" => self.change_categories(|book| rule_list::set_rule_active(book, &RealSystem, text(arguments, "id"), flag(arguments, "is_active"))),
            "move_rule" => self.change_categories(|book| rule_list::move_rule(book, &RealSystem, text(arguments, "id"), flag(arguments, "is_up"))),
            "delete_rule" => self.change_categories(|book| rule_list::delete_rule(book, &RealSystem, text(arguments, "id"))),
            "reset_default_rules" => self.change_categories(|book| {
                rule_list::reset_default_rules(book, &RealSystem, &BuiltInDefaults(RealSystem));
                Ok(())
            }),
            _ => Err(AppError::with_hint("unknown_command", command)),
        }
    }

    /// Lists profiles for the start screen. (FSD 1.1)
    fn list_profiles(&self) -> Result<Value, AppError> {
        Ok(profiles::list_profiles(&self.store)?.iter().map(views::profile).collect())
    }

    /// Creates a profile and opens it. A test profile may start with sample data. (FSD 1.2)
    fn create_profile(&mut self, arguments: &Value) -> Result<Value, AppError> {
        let kind = ProfileKind::parse(text(arguments, "type")).ok_or(AppError::new("invalid_profile_type"))?;
        let profile = profiles::create_profile(&self.store, &BuiltInDefaults(RealSystem), &RealSystem, text(arguments, "name"), kind)?;
        let opened = self.open_profile(&profile.id)?;
        if kind == ProfileKind::Test && flag(arguments, "has_sample_data") {
            let samples = SAMPLE_FILES.map(|(name, content)| UploadedFile { name: name.to_string(), content: content.to_vec() });
            self.preview_uploads(samples.to_vec())?;
            self.commit_preview()?;
        }
        Ok(opened)
    }

    /// Opens a profile. The one open before is closed together with its preview. (FSD 1.1)
    fn open_profile(&mut self, id: &str) -> Result<Value, AppError> {
        self.session = None;
        let (profile, mut book) = profiles::open_profile(&self.store, &RealSystem, id)?;
        if book.journal_entries.is_empty() && !book.statement_lines.is_empty() {
            // Copies without journal and profiles of older versions catch up here.
            posting::rebuild_journals(&mut book, &RealSystem);
        }
        let shown = views::profile(&profile);
        self.session = Some(Session { profile, book, preview: None });
        Ok(shown)
    }

    /// Empties a test profile. (FSD 1.3)
    fn clear_profile(&mut self, id: &str) -> Result<Value, AppError> {
        let book = profiles::clear_profile(&self.store, &RealSystem, id)?;
        if let Some(session) = self.session.as_mut().filter(|session| session.profile.id == id) {
            session.book = book;
            session.preview = None;
        }
        Ok(Value::Null)
    }

    /// Deletes a profile that is not open. (FSD 1.3)
    fn delete_profile(&mut self, id: &str, typed_name: &str, backup_folder: &str) -> Result<Value, AppError> {
        if self.session.as_ref().is_some_and(|session| session.profile.id == id) {
            return Err(AppError::new("profile_open"));
        }
        profiles::delete_profile(&self.store, id, typed_name, backup_folder)?;
        self.list_profiles()
    }

    /// Reads the chosen files from disk and checks them. (FSD 3.1)
    ///
    /// Rules: one unreadable file becomes a problem of that file only, shown in the preview.
    fn preview_files(&mut self, paths: Vec<PathBuf>) -> Result<Value, AppError> {
        let uploads = paths.iter().map(|path| UploadedFile {
            name: path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
            content: std::fs::read(path).unwrap_or_default(),
        });
        let uploads: Vec<UploadedFile> = uploads.collect();
        self.preview_uploads(uploads)
    }

    /// Checks every statement in a folder and remembers the folder. (FSD 3.1, `scan_statement_folder`)
    fn preview_folder(&mut self, folder: &str) -> Result<Value, AppError> {
        self.session_mut()?.preview = None;
        self.change(false, |book| {
            if let Some(setting) = book.settings.iter_mut().find(|setting| setting.key == "statement_folder") {
                setting.value = folder.to_string();
            }
            Ok(())
        })?;
        let mut paths = Vec::new();
        find_statements(Path::new(folder), 0, &mut paths);
        paths.sort();
        self.preview_files(paths)
    }

    /// Builds the preview and shows it. (FSD 3.5)
    fn preview_uploads(&mut self, uploads: Vec<UploadedFile>) -> Result<Value, AppError> {
        let reader = self.reader.as_ref().map_err(|hint| AppError::with_hint("pdf_engine_missing", hint))?;
        if uploads.is_empty() {
            return Err(AppError::new("no_files"));
        }
        let session = self.session.as_mut().ok_or(AppError::new("no_profile_open"))?;
        session.preview = Some(upload::preview_statements(&session.book, reader, &RealSystem, uploads));
        self.show_preview()
    }

    /// Tries a password on the locked files. (FSD 3.2)
    fn unlock_files(&mut self, file_index: usize, password: &str) -> Result<Value, AppError> {
        let reader: &dyn StatementReader = self.reader.as_ref().map_err(|hint| AppError::with_hint("pdf_engine_missing", hint))?;
        let preview = self.session.as_mut().and_then(|session| session.preview.as_mut()).ok_or(AppError::new("preview_expired"))?;
        upload::unlock_files(preview, reader, &RealSystem, file_index, password);
        self.show_preview()
    }

    /// Stores the ready files, writes a backup and keeps the files that still wait. (FSD 3.6)
    fn commit_preview(&mut self) -> Result<Value, AppError> {
        let session = self.session.as_mut().ok_or(AppError::new("no_profile_open"))?;
        let preview = session.preview.clone().ok_or(AppError::new("preview_expired"))?;
        let (mut book, result, _) = upload::commit_preview(preview.clone(), &RealSystem)?;
        posting::rebuild_journals(&mut book, &RealSystem);
        // The files that still wait are planned again on the finished book, which may know new accounts.
        let rest = upload::keep_waiting_files(preview, &book, &RealSystem);
        self.store.save(&session.profile.id, &book)?;
        session.book = book;
        session.preview = Some(rest).filter(|rest| !rest.files.is_empty());
        self.back_up()?;
        Ok(json!({ "file_count": result.file_count, "new_line_count": result.new_line_count }))
    }

    /// Shows the current preview, or nothing when there is none.
    fn show_preview(&self) -> Result<Value, AppError> {
        Ok(self.session()?.preview.as_ref().map_or(Value::Null, views::preview))
    }

    /// Changes master data and returns the refreshed page.
    fn change_masters(&mut self, action: impl FnOnce(&mut Book) -> Result<(), AppError>) -> Result<Value, AppError> {
        self.change(false, action)?;
        Ok(views::master_page(&self.session()?.book))
    }

    /// Changes categories or rules and tells how many transactions got another category. (FSD 2.5)
    fn change_categories(&mut self, action: impl FnOnce(&mut Book) -> Result<(), AppError>) -> Result<Value, AppError> {
        let before = categories::categories_by_transaction(&self.session()?.book);
        self.change(true, action)?;
        let after = categories::categories_by_transaction(&self.session()?.book);
        Ok(json!({ "moved_count": after.iter().filter(|(key, category_id)| before.get(*key) != Some(*category_id)).count() }))
    }

    /// Changes data typed in by the user and returns the refreshed page. (FSD module 9)
    fn change_manual(&mut self, action: impl FnOnce(&mut Book) -> Result<(), AppError>) -> Result<Value, AppError> {
        self.change(true, action)?;
        Ok(manual::manual_page(&self.session()?.book))
    }

    /// Goes back to an older copy. (FSD 10.2, `restore_backup`)
    ///
    /// Rules: today's data is copied first, so going back can itself be undone. The backup is
    /// read before that, so a damaged one changes nothing.
    fn restore_backup(&mut self, name: &str) -> Result<Value, AppError> {
        let session = self.session()?;
        if session.preview.is_some() {
            return Err(AppError::new("preview_open"));
        }
        let restored = self.store.load_backup(&session.profile.id, name)?;
        self.back_up()?;
        self.change(true, |book| {
            *book = restored;
            files::add_audit_log(book, &RealSystem, "backup_restored", "");
            Ok(())
        })?;
        Ok(Value::Null)
    }

    /// Imports master data, or only counts what an import would do. (FSD 2.6)
    fn import_masters(&mut self, path: &str, is_final: bool) -> Result<Value, AppError> {
        let content = std::fs::read(path).map_err(|error| AppError::with_hint("disk_failed", error.kind()))?;
        let sheet = read_master_sheet(&content)?;
        let report = if is_final {
            self.change(true, |book| Ok(imports::import_master_data(book, &RealSystem, &sheet)))?
        } else {
            imports::import_master_data(&mut self.session()?.book.clone(), &RealSystem, &sheet)
        };
        Ok(views::import_report(&report))
    }

    /// Applies a change to a copy of the book, saves it, and only then uses it.
    ///
    /// Rules: a failed change or a failed save leaves both memory and disk as they were. While a
    /// preview is open nothing may change, because the preview was built on the current book.
    fn change<T>(&mut self, needs_backup: bool, action: impl FnOnce(&mut Book) -> Result<T, AppError>) -> Result<T, AppError> {
        let session = self.session.as_mut().ok_or(AppError::new("no_profile_open"))?;
        if session.preview.is_some() {
            return Err(AppError::new("preview_open"));
        }
        let mut book = session.book.clone();
        let result = action(&mut book)?;
        posting::rebuild_journals(&mut book, &RealSystem);
        self.store.save(&session.profile.id, &book)?;
        session.book = book;
        if needs_backup {
            self.back_up()?;
        }
        Ok(result)
    }

    /// Copies the saved database to the backup folder.
    fn back_up(&self) -> Result<(), AppError> {
        let session = self.session()?;
        let keep_count = session.book.setting_number("backup_keep_count", DEFAULT_BACKUP_COUNT);
        self.store.backup(&session.profile.id, keep_count as usize)
    }

    /// Returns the statement reader.
    fn reader(&self) -> Result<&dyn StatementReader, AppError> {
        self.reader.as_ref().map(|reader| reader as &dyn StatementReader).map_err(|hint| AppError::with_hint("pdf_engine_missing", hint))
    }

    /// Returns the open profile.
    fn session(&self) -> Result<&Session, AppError> {
        self.session.as_ref().ok_or(AppError::new("no_profile_open"))
    }

    /// Returns the open profile for changing.
    fn session_mut(&mut self) -> Result<&mut Session, AppError> {
        self.session.as_mut().ok_or(AppError::new("no_profile_open"))
    }

    /// Returns the current preview for changing.
    fn preview_mut(&mut self) -> Result<&mut Preview, AppError> {
        self.session_mut()?.preview.as_mut().ok_or(AppError::new("preview_expired"))
    }
}

/// Reads a text argument, empty when missing.
pub(crate) fn text<'a>(arguments: &'a Value, key: &str) -> &'a str {
    arguments[key].as_str().unwrap_or_default()
}

/// Reads a yes or no argument, no when missing.
pub(crate) fn flag(arguments: &Value, key: &str) -> bool {
    arguments[key].as_bool().unwrap_or(false)
}

/// Reads a position argument.
fn index(arguments: &Value, key: &str) -> Result<usize, AppError> {
    arguments[key].as_u64().map(|number| number as usize).ok_or(AppError::with_hint("invalid_argument", key))
}

/// Reads the list of file paths.
fn read_paths(arguments: &Value) -> Result<Vec<PathBuf>, AppError> {
    let paths = arguments["paths"].as_array().ok_or(AppError::with_hint("invalid_argument", "paths"))?;
    Ok(paths.iter().filter_map(Value::as_str).map(PathBuf::from).collect())
}

/// Collects all statements in a folder and its subfolders. Unreadable folders are skipped.
fn find_statements(folder: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for path in entries.filter_map(|entry| Some(entry.ok()?.path())) {
        let extension = path.extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default();
        if path.is_dir() {
            if depth < MAX_FOLDER_DEPTH {
                find_statements(&path, depth + 1, found);
            }
        } else if STATEMENT_EXTENSIONS.contains(&extension.as_str()) {
            found.push(path);
        }
    }
}

//! Turns a book into an SQLite database and back.
//!
//! The database only ever exists in memory. What reaches the disk is its encrypted image, so
//! no plain copy or temporary file of the family's finances is left behind.

use crate::columns::Column;
use logic::AppError;
use logic::profiles::SCHEMA_VERSION;
use model::*;
use rusqlite::types::Value;
use rusqlite::{Connection, MAIN_DB, Row, params_from_iter};

/// Structure of all 25 tables.
const SCHEMA: &str = include_str!("schema.sql");

/// Changes that bring an older image up to date. The first entry leads from version 1 to 2.
///
/// Only the copy in memory is changed. The new structure reaches the disk with the next save.
const UPGRADES: [&str; 1] = [
    "ALTER TABLE bank_account_numbers ADD COLUMN is_registered INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE posting_overrides ADD COLUMN is_note_cleared INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE posting_overrides ADD COLUMN is_provisional INTEGER NOT NULL DEFAULT 0;",
];

/// A struct that is stored as one table row.
trait Record: Sized {
    /// Table name.
    const TABLE: &'static str;
    /// Column names in the order of [`Record::values`].
    const COLUMNS: &'static [&'static str];
    /// Returns the values of one row.
    fn values(&self) -> Vec<Value>;
    /// Builds the struct from a row selected with [`Record::COLUMNS`].
    fn from_row(row: &Row<'_>) -> Option<Self>;
}

/// Connects a struct to its table. `field as "column"` is for names that differ.
macro_rules! record {
    ($kind:ident in $table:literal { $($field:ident $(as $column:literal)?),+ $(,)? }) => {
        impl Record for $kind {
            const TABLE: &'static str = $table;
            const COLUMNS: &'static [&'static str] = &[$(record!(@name $field $($column)?)),+];
            /// Lists the fields in column order.
            fn values(&self) -> Vec<Value> {
                vec![$(self.$field.to_value()),+]
            }
            /// Reads the fields in column order.
            #[allow(unused_assignments, reason = "the last step of the counter is not read")]
            fn from_row(row: &Row<'_>) -> Option<Self> {
                let mut index = 0;
                $(let $field = Column::from_value(row.get_ref(index).ok()?)?; index += 1;)+
                Some($kind { $($field),+ })
            }
        }
    };
    (@name $field:ident) => { stringify!($field) };
    (@name $field:ident $column:literal) => { $column };
}

record!(Member in "members" { id, display_name, color, sort_order, is_confirmed, is_active });
record!(MemberAlias in "member_aliases" { id, member_id, printed_name });
record!(LedgerAccount in "ledger_accounts" {
    id, parent_id, code, key, name, account_type as "type", cash_flow_activity, frequency, spending_group, report_group, is_reducible, icon, is_system, is_active,
});
record!(Bank in "banks" { id, name, statement_type, reader, is_active });
record!(BankKeyword in "bank_keywords" { id, bank_id, keyword });
record!(StatementTemplate in "statement_templates" { id, bank_id, version, file_type, config, status });
record!(BankAccount in "bank_accounts" {
    id, member_id, bank_id, ledger_account_id, name, kind, pdf_password, is_required, has_estimated_spending, is_confirmed, is_active,
});
record!(BankAccountNumber in "bank_account_numbers" { id, bank_account_id, number, label, default_ledger_account_id, is_emergency_fund, is_registered, is_active });
record!(BankAccountKeyword in "bank_account_keywords" { id, bank_account_id, keyword });
record!(PostingRule in "posting_rules" {
    id, priority, bank_id, bank_account_number_id, line_type, keyword, match_type, note_keyword, direction, amount, ledger_account_id, frequency,
    is_review_required, origin, is_active,
});
record!(Setting in "settings" { key, value, default_value });
record!(StatementFile in "statement_files" {
    id, bank_account_id, statement_template_id, fingerprint, file_name, reader, detected_by, period_start, period_end, new_line_count, existing_line_count,
    totals as "metadata", uploaded_at,
});
record!(StatementLine in "statement_lines" {
    id, bank_account_id, bank_account_number_id, dedup_key, occurrence, date as "transaction_date", time as "transaction_time", amount, description,
    line_type, note, balance_after, external_id, payment_method, units, unit_price, sort_order,
});
record!(StatementFileLine in "statement_file_lines" { statement_file_id, statement_line_id, resolution });
record!(StatementBalance in "statement_balances" {
    id, statement_file_id, bank_account_number_id, period_start, period_end, opening_balance, closing_balance,
});
record!(PostingOverride in "posting_overrides" { id, dedup_key, occurrence, ledger_account_id, frequency, period, note, is_note_cleared, is_reviewed, is_provisional, updated_at });
record!(JournalEntry in "journal_entries" {
    id, posting_rule_id, entry_date, period, description, note, frequency, posted_by, category_source, status, review_reason,
});
record!(JournalLine in "journal_lines" { id, journal_entry_id, ledger_account_id, bank_account_id, bank_account_number_id, member_id, debit, credit });
record!(JournalEntrySource in "journal_entry_sources" { journal_entry_id, statement_line_id });
record!(BalanceSnapshot in "balance_snapshots" { id, bank_account_id, balance, snapshot_date });
record!(RecurringIncome in "recurring_incomes" { id, member_id, bank_account_id, ledger_account_id, effective_from, amount });
record!(Budget in "budgets" { id, report_group, kind, amount });
record!(PeriodNote in "period_notes" { id, period, kind, note });
record!(SavedFilter in "saved_filters" { id, name, criteria });
record!(AuditLog in "audit_logs" { id, action, detail, created_at });

/// Writes a book into a new database and returns its image.
///
/// Rules: foreign keys are checked on every row, so a book with a broken link is never stored.
///
/// # Errors
/// Fails when a record points at something that does not exist.
pub fn write_book(book: &Book) -> Result<Vec<u8>, AppError> {
    build_image(book).map_err(|error| AppError::with_hint("database_write_failed", describe(&error)))
}

/// Reads a book from a database image.
///
/// # Errors
/// Fails when the image is damaged or was written by a newer app.
pub fn read_book(image: &[u8]) -> Result<Book, AppError> {
    let damaged = |error: rusqlite::Error| AppError::with_hint("database_damaged", describe(&error));
    let mut connection = Connection::open_in_memory().map_err(damaged)?;
    connection.deserialize_read_exact(MAIN_DB, image, image.len(), false).map_err(damaged)?;
    let version: u32 = connection.pragma_query_value(None, "user_version", |row| row.get(0)).map_err(damaged)?;
    if version > SCHEMA_VERSION {
        return Err(AppError::new("database_too_new"));
    }
    for upgrade in UPGRADES.iter().skip(version.saturating_sub(1) as usize) {
        connection.execute_batch(upgrade).map_err(damaged)?;
    }
    load_tables(&connection).map_err(damaged)
}

/// Creates the tables, fills them and copies the finished database out of memory.
fn build_image(book: &Book) -> rusqlite::Result<Vec<u8>> {
    let mut connection = Connection::open_in_memory()?;
    connection.pragma_update(None, "foreign_keys", true)?;
    let transaction = connection.transaction()?;
    transaction.execute_batch(SCHEMA)?;
    // Links are checked at the end, because a joined category may point at a later one.
    transaction.pragma_update(None, "defer_foreign_keys", true)?;
    // The order follows the foreign keys: what is pointed at comes first.
    insert(&transaction, &book.members)?;
    insert(&transaction, &book.member_aliases)?;
    insert(&transaction, &book.ledger_accounts)?;
    insert(&transaction, &book.banks)?;
    insert(&transaction, &book.bank_keywords)?;
    insert(&transaction, &book.statement_templates)?;
    insert(&transaction, &book.bank_accounts)?;
    insert(&transaction, &book.bank_account_numbers)?;
    insert(&transaction, &book.bank_account_keywords)?;
    insert(&transaction, &book.posting_rules)?;
    insert(&transaction, &book.settings)?;
    insert(&transaction, &book.statement_files)?;
    insert(&transaction, &book.statement_lines)?;
    insert(&transaction, &book.statement_file_lines)?;
    insert(&transaction, &book.statement_balances)?;
    insert(&transaction, &book.posting_overrides)?;
    insert(&transaction, &book.journal_entries)?;
    insert(&transaction, &book.journal_lines)?;
    insert(&transaction, &book.journal_entry_sources)?;
    insert(&transaction, &book.balance_snapshots)?;
    insert(&transaction, &book.recurring_incomes)?;
    insert(&transaction, &book.budgets)?;
    insert(&transaction, &book.period_notes)?;
    insert(&transaction, &book.saved_filters)?;
    insert(&transaction, &book.audit_logs)?;
    transaction.commit()?;
    connection.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(connection.serialize(MAIN_DB)?.to_vec())
}

/// Reads all tables.
fn load_tables(connection: &Connection) -> rusqlite::Result<Book> {
    Ok(Book {
        members: select(connection)?,
        member_aliases: select(connection)?,
        ledger_accounts: select(connection)?,
        banks: select(connection)?,
        bank_keywords: select(connection)?,
        statement_templates: select(connection)?,
        bank_accounts: select(connection)?,
        bank_account_numbers: select(connection)?,
        bank_account_keywords: select(connection)?,
        posting_rules: select(connection)?,
        settings: select(connection)?,
        statement_files: select(connection)?,
        statement_lines: select(connection)?,
        statement_file_lines: select(connection)?,
        statement_balances: select(connection)?,
        posting_overrides: select(connection)?,
        journal_entries: select(connection)?,
        journal_lines: select(connection)?,
        journal_entry_sources: select(connection)?,
        balance_snapshots: select(connection)?,
        recurring_incomes: select(connection)?,
        budgets: select(connection)?,
        period_notes: select(connection)?,
        saved_filters: select(connection)?,
        audit_logs: select(connection)?,
    })
}

/// Inserts a list of records.
fn insert<R: Record>(connection: &Connection, records: &[R]) -> rusqlite::Result<()> {
    let marks = vec!["?"; R::COLUMNS.len()].join(",");
    let mut statement = connection.prepare(&format!("INSERT INTO {} ({}) VALUES ({marks})", R::TABLE, R::COLUMNS.join(",")))?;
    for record in records {
        statement.execute(params_from_iter(record.values()))?;
    }
    Ok(())
}

/// Reads a whole table in the order it was written.
fn select<R: Record>(connection: &Connection) -> rusqlite::Result<Vec<R>> {
    let mut statement = connection.prepare(&format!("SELECT {} FROM {} ORDER BY rowid", R::COLUMNS.join(","), R::TABLE))?;
    let mut rows = statement.query([])?;
    let mut records = Vec::new();
    while let Some(row) = rows.next()? {
        records.push(R::from_row(row).ok_or(rusqlite::Error::InvalidQuery)?);
    }
    Ok(records)
}

/// Describes a database error by its code only, because the full text may quote stored data.
fn describe(error: &rusqlite::Error) -> String {
    error.sqlite_error_code().map_or_else(|| "unreadable value".to_string(), |code| format!("{code:?}"))
}

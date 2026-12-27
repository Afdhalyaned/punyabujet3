//! Everything stored inside one profile. Each struct mirrors one table of the data dictionary.

use crate::{Date, Money, ReaderKind, TemplateConfig};

/// A family member who owns accounts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// UUID.
    pub id: String,
    /// Name shown on screen.
    pub display_name: String,
    /// Marker color as a hex code.
    pub color: String,
    /// Position in lists.
    pub sort_order: u32,
    /// False while the app created it and nobody has checked it.
    pub is_confirmed: bool,
    /// False hides the member from choices.
    pub is_active: bool,
}

/// A name as banks print it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberAlias {
    /// UUID.
    pub id: String,
    /// Owner of the name.
    pub member_id: String,
    /// The printed name.
    pub printed_name: String,
}

/// One statement type of one bank.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bank {
    /// UUID.
    pub id: String,
    /// Bank or wallet name.
    pub name: String,
    /// Kind of statement, for example `savings`.
    pub statement_type: String,
    /// Reader for this type.
    pub reader: ReaderKind,
    /// False stops it from being offered.
    pub is_active: bool,
}

/// A piece of file name that hints at a statement type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankKeyword {
    /// UUID.
    pub id: String,
    /// Statement type it hints at.
    pub bank_id: String,
    /// The text to look for.
    pub keyword: String,
}

/// How to read the statements of a bank that has no built-in reader. (FSD 2.4)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatementTemplate {
    /// UUID.
    pub id: String,
    /// Statement type it reads.
    pub bank_id: String,
    /// Grows by one whenever the bank changes its layout.
    pub version: u32,
    /// `pdf`, `csv` or `xlsx`.
    pub file_type: String,
    /// Where everything stands.
    pub config: TemplateConfig,
    /// `active`, or `replaced` by a newer version.
    pub status: String,
}

/// Nature of an account, which decides where it lands in reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountKind {
    /// Bank account.
    Bank,
    /// Wallet such as GoPay.
    EWallet,
    /// Credit card.
    CreditCard,
    /// Investment account.
    Investment,
    /// A thing of value, such as gold or a vehicle.
    Valuable,
}

impl AccountKind {
    /// Every kind.
    pub const ALL: [AccountKind; 5] =
        [AccountKind::Bank, AccountKind::EWallet, AccountKind::CreditCard, AccountKind::Investment, AccountKind::Valuable];

    /// Returns the stored value.
    pub fn as_str(self) -> &'static str {
        match self {
            AccountKind::Bank => "bank",
            AccountKind::EWallet => "e_wallet",
            AccountKind::CreditCard => "credit_card",
            AccountKind::Investment => "investment",
            AccountKind::Valuable => "valuable",
        }
    }

    /// Reads the stored value.
    pub fn parse(text: &str) -> Option<AccountKind> {
        AccountKind::ALL.into_iter().find(|kind| kind.as_str() == text)
    }
}

/// An account at a bank, wallet, card or investment platform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankAccount {
    /// UUID.
    pub id: String,
    /// Owner. Empty until known.
    pub member_id: Option<String>,
    /// Statement type that first created it.
    pub bank_id: String,
    /// Its own ledger account for bookkeeping.
    pub ledger_account_id: String,
    /// Name shown on screen.
    pub name: String,
    /// Nature of the account.
    pub kind: AccountKind,
    /// Password that opened its PDFs. Only ever stored inside the encrypted database.
    pub pdf_password: String,
    /// Whether a missing statement holds the dashboard back.
    pub is_required: bool,
    /// Whether spending is estimated from balance changes.
    pub has_estimated_spending: bool,
    /// False while the app created it and nobody has checked it.
    pub is_confirmed: bool,
    /// False hides the account.
    pub is_active: bool,
}

/// An account number or pocket inside an account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankAccountNumber {
    /// UUID.
    pub id: String,
    /// Account it belongs to.
    pub bank_account_id: String,
    /// Printed number, or empty when the bank prints none.
    pub number: String,
    /// Printed name.
    pub label: String,
    /// Category for spending that nothing else explains.
    pub default_ledger_account_id: Option<String>,
    /// Whether it holds the emergency fund.
    pub is_emergency_fund: bool,
    /// Whether the user said that this number is an own account, which is proof on its own.
    pub is_registered: bool,
    /// False hides it.
    pub is_active: bool,
}

/// A piece of file name the user tied to one account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankAccountKeyword {
    /// UUID.
    pub id: String,
    /// Account it points at.
    pub bank_account_id: String,
    /// The text to look for.
    pub keyword: String,
}

/// One bookkeeping account. Income and expense accounts are the categories on screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LedgerAccount {
    /// UUID.
    pub id: String,
    /// Group it sits under. A category that was joined into another points at the other.
    pub parent_id: Option<String>,
    /// Four-digit code. Accounts of the user get a dash and a number behind the group code.
    pub code: String,
    /// Stable key of built-in accounts, or empty.
    pub key: String,
    /// Name shown on screen.
    pub name: String,
    /// `asset`, `liability`, `net_worth`, `income` or `expense`.
    pub account_type: String,
    /// `operating`, `investing`, `financing` or empty.
    pub cash_flow_activity: String,
    /// `monthly`, `occasional` or empty.
    pub frequency: String,
    /// `need`, `want`, `social`, `unclear` or empty.
    pub spending_group: String,
    /// Group used in reports.
    pub report_group: String,
    /// Whether tips may suggest spending less on it.
    pub is_reducible: bool,
    /// Icon name.
    pub icon: String,
    /// True for built-in accounts.
    pub is_system: bool,
    /// False hides it.
    pub is_active: bool,
}

impl LedgerAccount {
    /// Tells whether it is an income or expense category that was not joined into another.
    pub fn is_category(&self) -> bool {
        self.parent_id.is_none() && matches!(self.account_type.as_str(), "income" | "expense")
    }
}

/// A rule that turns a statement line into a category.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PostingRule {
    /// UUID.
    pub id: String,
    /// Lower runs first.
    pub priority: u32,
    /// Bank the rule is limited to.
    pub bank_id: Option<String>,
    /// Pocket the rule is limited to.
    pub bank_account_number_id: Option<String>,
    /// Start of the bank's transaction type, or empty.
    pub line_type: String,
    /// Text to look for in the description and note, or empty.
    pub keyword: String,
    /// `prefix`, `word` or `contains`.
    pub match_type: String,
    /// Text the note must hold too, or empty.
    pub note_keyword: String,
    /// `in`, `out` or empty for both.
    pub direction: String,
    /// Exact amount, when the rule needs one.
    pub amount: Option<Money>,
    /// Resulting category.
    pub ledger_account_id: String,
    /// Frequency that replaces the category's own, or empty.
    pub frequency: String,
    /// Whether matches also go to the review box.
    pub is_review_required: bool,
    /// `default` or `user`.
    pub origin: String,
    /// False switches the rule off.
    pub is_active: bool,
}

/// One number or choice the app can be tuned with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    /// Stable name.
    pub key: String,
    /// Current value.
    pub value: String,
    /// Value to return to.
    pub default_value: String,
}

/// How the app knew which account a file belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetectedBy {
    /// Account number in the file.
    Number,
    /// Owner name in the file.
    PrintedName,
    /// Keyword in the file name.
    Keyword,
    /// The user chose.
    User,
    /// Nothing matched, so the account was created.
    NewAccount,
}

impl DetectedBy {
    /// Every way.
    pub const ALL: [DetectedBy; 5] =
        [DetectedBy::Number, DetectedBy::PrintedName, DetectedBy::Keyword, DetectedBy::User, DetectedBy::NewAccount];

    /// Returns the stored value.
    pub fn as_str(self) -> &'static str {
        match self {
            DetectedBy::Number => "number",
            DetectedBy::PrintedName => "printed_name",
            DetectedBy::Keyword => "keyword",
            DetectedBy::User => "user",
            DetectedBy::NewAccount => "new_account",
        }
    }

    /// Reads the stored value.
    pub fn parse(text: &str) -> Option<DetectedBy> {
        DetectedBy::ALL.into_iter().find(|way| way.as_str() == text)
    }
}

/// One uploaded file. The file itself is never stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatementFile {
    /// UUID.
    pub id: String,
    /// Account it belongs to.
    pub bank_account_id: String,
    /// The user's template that read it, if one did.
    pub statement_template_id: Option<String>,
    /// SHA-256 of the content.
    pub fingerprint: String,
    /// Name at upload time.
    pub file_name: String,
    /// Reader that understood it.
    pub reader: ReaderKind,
    /// How the account was found.
    pub detected_by: DetectedBy,
    /// First day covered.
    pub period_start: Date,
    /// Last day covered.
    pub period_end: Date,
    /// Lines this file added.
    pub new_line_count: usize,
    /// Lines that were already there, skipped ones included.
    pub existing_line_count: usize,
    /// Extra printed totals.
    pub totals: crate::StatementTotals,
    /// Upload time, UTC.
    pub uploaded_at: String,
}

/// One raw transaction row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatementLine {
    /// UUID.
    pub id: String,
    /// Account it belongs to.
    pub bank_account_id: String,
    /// Number or pocket it belongs to.
    pub bank_account_number_id: String,
    /// Hash that is equal for equal rows.
    pub dedup_key: String,
    /// 1 for the first identical row, 2 for its twin, and so on.
    pub occurrence: u32,
    /// Transaction date.
    pub date: Date,
    /// `HH:MM` or empty.
    pub time: String,
    /// Plus is money in, minus is money out.
    pub amount: Money,
    /// Who or what the transaction was with.
    pub description: String,
    /// Transaction type as named by the bank.
    pub line_type: String,
    /// Note typed by the user in the bank app.
    pub note: String,
    /// Balance after this row, when printed.
    pub balance_after: Option<Money>,
    /// The bank's own transaction id, or empty.
    pub external_id: String,
    /// How it was paid.
    pub payment_method: String,
    /// Investment units as printed, or empty.
    pub units: String,
    /// Price per unit as printed, or empty.
    pub unit_price: String,
    /// Position in the file it came from.
    pub sort_order: u32,
}

/// What happened to a row of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineResolution {
    /// Stored for the first time.
    New,
    /// The same row was already stored.
    Existing,
    /// The user said it equals another stored row.
    Skipped,
}

impl LineResolution {
    /// Every outcome.
    pub const ALL: [LineResolution; 3] = [LineResolution::New, LineResolution::Existing, LineResolution::Skipped];

    /// Returns the stored value.
    pub fn as_str(self) -> &'static str {
        match self {
            LineResolution::New => "new",
            LineResolution::Existing => "existing",
            LineResolution::Skipped => "skipped",
        }
    }

    /// Reads the stored value.
    pub fn parse(text: &str) -> Option<LineResolution> {
        LineResolution::ALL.into_iter().find(|outcome| outcome.as_str() == text)
    }
}

/// Which file holds which row. One row can sit in many files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatementFileLine {
    /// The file.
    pub statement_file_id: String,
    /// The stored row.
    pub statement_line_id: String,
    /// What happened to it.
    pub resolution: LineResolution,
}

/// Period and balances of one number in one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatementBalance {
    /// UUID.
    pub id: String,
    /// The file.
    pub statement_file_id: String,
    /// The number or pocket.
    pub bank_account_number_id: String,
    /// First day covered.
    pub period_start: Date,
    /// Last day covered.
    pub period_end: Date,
    /// Balance at the start, when printed.
    pub opening_balance: Option<Money>,
    /// Balance at the end, when printed.
    pub closing_balance: Option<Money>,
}

/// A correction by the user, tied to the row's hash so it survives a new upload.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PostingOverride {
    /// UUID.
    pub id: String,
    /// Hash of the corrected row.
    pub dedup_key: String,
    /// Which twin was corrected.
    pub occurrence: u32,
    /// Replacement category.
    pub ledger_account_id: Option<String>,
    /// Replacement frequency, or empty.
    pub frequency: String,
    /// Month the spending belongs to, or empty.
    pub period: String,
    /// Note, or empty.
    pub note: String,
    /// Whether the user removed the bank's note.
    pub is_note_cleared: bool,
    /// Whether the user marked it as checked.
    pub is_reviewed: bool,
    /// Whether it only holds until the other side of the transfer turns up.
    pub is_provisional: bool,
    /// Last change, UTC.
    pub updated_at: String,
}

/// One event in the books. Its lines always add up to zero. (FSD 4.1)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalEntry {
    /// UUID.
    pub id: String,
    /// Rule that chose the category, if one did.
    pub posting_rule_id: Option<String>,
    /// Day the money moved, or the first day of the month it is counted in.
    pub entry_date: Date,
    /// Month it is counted in, as `2026-12`.
    pub period: String,
    /// Who or what it was with. Entries the app computed hold a text key that starts with `calculated.`.
    pub description: String,
    /// Note from the bank app or the user.
    pub note: String,
    /// `monthly`, `occasional`, or empty when it is neither income nor expense.
    pub frequency: String,
    /// `system` or `user`.
    pub posted_by: String,
    /// What decided the category.
    pub category_source: String,
    /// `posted` or `needs_review`.
    pub status: String,
    /// Why it needs a look, or empty.
    pub review_reason: String,
}

/// One side of an event. (FSD 4.1)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalLine {
    /// UUID.
    pub id: String,
    /// The event.
    pub journal_entry_id: String,
    /// Bookkeeping account that changes.
    pub ledger_account_id: String,
    /// Bank account behind it. For transfers without a statement: the account the money went to.
    pub bank_account_id: Option<String>,
    /// Pocket behind it.
    pub bank_account_number_id: Option<String>,
    /// Whose money it is.
    pub member_id: Option<String>,
    /// Amount on the debit side, never negative.
    pub debit: Money,
    /// Amount on the credit side, never negative.
    pub credit: Money,
}

impl JournalLine {
    /// Returns debit minus credit, the growth of an asset or an expense.
    pub fn change(&self) -> Money {
        self.debit - self.credit
    }
}

/// Which statement rows an event is based on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalEntrySource {
    /// The event.
    pub journal_entry_id: String,
    /// The row.
    pub statement_line_id: String,
}

/// A balance typed in by the user, for accounts without statements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BalanceSnapshot {
    /// UUID.
    pub id: String,
    /// The account.
    pub bank_account_id: String,
    /// The balance.
    pub balance: Money,
    /// Day of the balance.
    pub snapshot_date: Date,
}

/// A salary that arrives every month in an account without statements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecurringIncome {
    /// UUID.
    pub id: String,
    /// Who earns it.
    pub member_id: Option<String>,
    /// Where it arrives.
    pub bank_account_id: String,
    /// Income category.
    pub ledger_account_id: String,
    /// First month with this amount, as its first day.
    pub effective_from: Date,
    /// Amount per month.
    pub amount: Money,
}

/// A monthly limit or saving target for a group of categories. (FSD 9.1)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Budget {
    /// UUID.
    pub id: String,
    /// The group, as in [`LedgerAccount::report_group`].
    pub report_group: String,
    /// `limit` or `saving_target`.
    pub kind: String,
    /// Amount per month.
    pub amount: Money,
}

/// What the user wrote about an unusual month. (FSD 9.1)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodNote {
    /// UUID.
    pub id: String,
    /// Month as `2026-12`.
    pub period: String,
    /// `income` or `expense`.
    pub kind: String,
    /// The text.
    pub note: String,
}

/// A combination of filters the user wants to use again. (FSD 5.1)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedFilter {
    /// UUID.
    pub id: String,
    /// Name typed by the user.
    pub name: String,
    /// The filters as the screen sends them, in JSON.
    pub criteria: String,
}

/// One entry of the change history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditLog {
    /// UUID.
    pub id: String,
    /// Stable action code.
    pub action: String,
    /// File or account name and counts, separated by `|`.
    pub detail: String,
    /// Time, UTC.
    pub created_at: String,
}

/// All records of one open profile.
///
/// The whole book fits in memory easily: ten busy years are about 50,000 rows. That lets
/// every rule run as plain code on plain data, and a failed step simply drops the copy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs, reason = "each field is a table described on its struct")]
pub struct Book {
    pub members: Vec<Member>,
    pub member_aliases: Vec<MemberAlias>,
    pub banks: Vec<Bank>,
    pub bank_keywords: Vec<BankKeyword>,
    pub statement_templates: Vec<StatementTemplate>,
    pub bank_accounts: Vec<BankAccount>,
    pub bank_account_numbers: Vec<BankAccountNumber>,
    pub bank_account_keywords: Vec<BankAccountKeyword>,
    pub ledger_accounts: Vec<LedgerAccount>,
    pub posting_rules: Vec<PostingRule>,
    pub settings: Vec<Setting>,
    pub statement_files: Vec<StatementFile>,
    pub statement_lines: Vec<StatementLine>,
    pub statement_file_lines: Vec<StatementFileLine>,
    pub statement_balances: Vec<StatementBalance>,
    pub posting_overrides: Vec<PostingOverride>,
    pub journal_entries: Vec<JournalEntry>,
    pub journal_lines: Vec<JournalLine>,
    pub journal_entry_sources: Vec<JournalEntrySource>,
    pub balance_snapshots: Vec<BalanceSnapshot>,
    pub recurring_incomes: Vec<RecurringIncome>,
    pub budgets: Vec<Budget>,
    pub period_notes: Vec<PeriodNote>,
    pub saved_filters: Vec<SavedFilter>,
    pub audit_logs: Vec<AuditLog>,
}

impl Book {
    /// Finds an account by id.
    pub fn account(&self, id: &str) -> Option<&BankAccount> {
        self.bank_accounts.iter().find(|account| account.id == id)
    }

    /// Finds an account by id for changing.
    pub fn account_mut(&mut self, id: &str) -> Option<&mut BankAccount> {
        self.bank_accounts.iter_mut().find(|account| account.id == id)
    }

    /// Finds a member by id.
    pub fn member(&self, id: &str) -> Option<&Member> {
        self.members.iter().find(|member| member.id == id)
    }

    /// Finds a statement type by id.
    pub fn bank(&self, id: &str) -> Option<&Bank> {
        self.banks.iter().find(|bank| bank.id == id)
    }

    /// Finds a built-in bookkeeping account by its key.
    pub fn ledger_by_key(&self, key: &str) -> Option<&LedgerAccount> {
        self.ledger_accounts.iter().find(|ledger| ledger.key == key)
    }

    /// Reads a setting as text, empty when missing.
    pub fn setting_text(&self, key: &str) -> &str {
        self.settings.iter().find(|setting| setting.key == key).map_or("", |setting| setting.value.as_str())
    }

    /// Reads a setting as a whole number, or the fallback when it is missing or unreadable.
    pub fn setting_number(&self, key: &str, fallback: u64) -> u64 {
        self.settings.iter().find(|setting| setting.key == key).and_then(|setting| setting.value.parse().ok()).unwrap_or(fallback)
    }
}

//! Feature 2.6: bring in and take out master data as one Excel file.
//!
//! The rows here are plain text and numbers as typed. This module finds what they mean.

use crate::categories::{CategoryDraft, find_category_by_name, list_categories, save_category};
use crate::corrections::MIN_KEYWORD_LENGTH;
use crate::files::add_audit_log;
use crate::masters::{add_account, ensure_bank, ensure_member, ensure_number, guess_account_kind};
use crate::ports::System;
use crate::rule_list::PRIORITY_STEP;
use model::{AccountKind, BalanceSnapshot, Book, Date, Money, ParsedPocket, PostingRule, RecurringIncome};

/// One member. Printed names are separate entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs, reason = "each field is a column with the same name in the FSD")]
pub struct MemberRow {
    pub name: String,
    pub printed_names: Vec<String>,
}

/// One account number or pocket. Rows with the same account name and bank form one account.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs, reason = "each field is a column with the same name in the FSD")]
pub struct AccountRow {
    pub owner: String,
    pub bank: String,
    pub kind: Option<AccountKind>,
    pub account_name: String,
    pub number: String,
    pub pocket: String,
    pub is_emergency_fund: bool,
    pub default_category: String,
    pub is_required: bool,
    pub has_estimated_spending: bool,
}

/// One category of the user.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs, reason = "each field is a column with the same name in the FSD")]
pub struct CategoryRow {
    pub name: String,
    pub category_type: String,
    pub frequency: String,
    pub spending_group: String,
}

/// One rule of the user.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs, reason = "each field is a column with the same name in the FSD")]
pub struct RuleRow {
    pub keyword: String,
    pub note_keyword: String,
    pub match_type: String,
    pub direction: String,
    pub amount: Option<Money>,
    pub bank: String,
    pub pocket: String,
    pub category: String,
    pub frequency: String,
    pub is_review_required: bool,
}

/// One typed-in balance.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(missing_docs, reason = "each field is a column with the same name in the FSD")]
pub struct BalanceRow {
    pub owner: String,
    pub account_name: String,
    pub date: Option<Date>,
    pub balance: Option<Money>,
}

/// One monthly salary.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(missing_docs, reason = "each field is a column with the same name in the FSD")]
pub struct IncomeRow {
    pub owner: String,
    pub account_name: String,
    pub category: String,
    pub effective_from: Option<Date>,
    pub amount: Option<Money>,
}

/// One correction of a transaction, found again by what the statement says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs, reason = "each field is a column with the same name in the FSD")]
pub struct CorrectionRow {
    pub date: Option<Date>,
    pub time: String,
    pub amount: Option<Money>,
    pub description: String,
    pub category: String,
    pub frequency: String,
    pub period: String,
    pub note: String,
    pub is_provisional: bool,
}

/// The whole file. Every row carries its row number in the sheet for messages.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs, reason = "each field is a sheet")]
pub struct MasterSheet {
    pub members: Vec<(usize, MemberRow)>,
    pub accounts: Vec<(usize, AccountRow)>,
    pub categories: Vec<(usize, CategoryRow)>,
    pub rules: Vec<(usize, RuleRow)>,
    pub balances: Vec<(usize, BalanceRow)>,
    pub incomes: Vec<(usize, IncomeRow)>,
    pub corrections: Vec<(usize, CorrectionRow)>,
}

/// How many records of one sheet are new or changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportCount {
    /// New records.
    pub added: usize,
    /// Records that existed and got new values.
    pub updated: usize,
}

/// A row that cannot be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportProblem {
    /// Sheet code.
    pub sheet: &'static str,
    /// Row number in the sheet.
    pub row: usize,
    /// What is wrong, as a screen text key.
    pub code: &'static str,
}

/// Result of an import or its preview.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    /// Counts per sheet code, in sheet order.
    pub counts: Vec<(&'static str, ImportCount)>,
    /// Rows that were left out.
    pub problems: Vec<ImportProblem>,
}

/// Adds and updates master data. (FSD 2.6, `import_master_data`)
///
/// Rules: records are matched by number, name or keyword, so importing the same file twice
/// changes nothing. Rows that cannot be understood are left out and reported. Nothing is ever
/// deleted. A preview runs this on a copy of the book.
pub fn import_master_data(book: &mut Book, system: &dyn System, sheet: &MasterSheet) -> ImportReport {
    let mut report = ImportReport::default();
    let names: Vec<String> = sheet.members.iter().map(|(_, row)| row.name.clone()).collect();
    let mut claimed = Vec::new();
    report.run("members", &sheet.members, |row| import_member(book, system, row, &names, &mut claimed));
    // Accounts and rules name their category, so the categories come first.
    report.run("categories", &sheet.categories, |row| import_category(book, system, row));
    report.run("accounts", &sheet.accounts, |row| import_account(book, system, row));
    // The order in the sheet is the order in which the rules are tried.
    let mut priority = 0;
    report.run("rules", &sheet.rules, |row| {
        priority += PRIORITY_STEP;
        import_rule(book, system, row, priority)
    });
    report.run("balances", &sheet.balances, |row| import_balance(book, system, row));
    report.run("incomes", &sheet.incomes, |row| import_income(book, system, row));
    let mut used = Vec::new();
    report.run("corrections", &sheet.corrections, |row| import_correction(book, system, row, &mut used));
    let total: usize = report.counts.iter().map(|(_, count)| count.added + count.updated).sum();
    add_audit_log(book, system, "master_data_imported", &total.to_string());
    report
}

/// Collects the master data of a book for the Excel file. (FSD 2.6, `export_master_data`)
///
/// Rules: account numbers are complete, because the file must be able to rebuild everything.
/// Built-in rules are left out.
pub fn export_master_data(book: &Book) -> MasterSheet {
    let member_name = |id: &Option<String>| id.as_ref().and_then(|id| book.member(id)).map(|member| member.display_name.clone()).unwrap_or_default();
    let ledger_name = |id: &str| book.ledger_accounts.iter().find(|ledger| ledger.id == id).map(|ledger| ledger.name.clone()).unwrap_or_default();
    let account_name = |id: &str| book.account(id).map(|account| (member_name(&account.member_id), account.name.clone())).unwrap_or_default();
    let mut sheet = MasterSheet::default();
    for member in &book.members {
        let printed_names = book.member_aliases.iter().filter(|alias| alias.member_id == member.id).map(|alias| alias.printed_name.clone()).collect();
        sheet.members.push((0, MemberRow { name: member.display_name.clone(), printed_names }));
    }
    for account in &book.bank_accounts {
        let base = AccountRow {
            owner: member_name(&account.member_id),
            bank: book.bank(&account.bank_id).map(|bank| bank.name.clone()).unwrap_or_default(),
            kind: Some(account.kind),
            account_name: account.name.clone(),
            is_required: account.is_required,
            has_estimated_spending: account.has_estimated_spending,
            ..AccountRow::default()
        };
        let numbers: Vec<AccountRow> = book.bank_account_numbers.iter().filter(|number| number.bank_account_id == account.id).map(|number| AccountRow {
            number: number.number.clone(),
            pocket: number.label.clone(),
            is_emergency_fund: number.is_emergency_fund,
            default_category: number.default_ledger_account_id.as_deref().map(ledger_name).unwrap_or_default(),
            ..base.clone()
        }).collect();
        sheet.accounts.extend(if numbers.is_empty() { vec![base] } else { numbers }.into_iter().map(|row| (0, row)));
    }
    for category in list_categories(book).into_iter().filter(|category| !category.is_system) {
        sheet.categories.push((0, CategoryRow {
            name: category.name.clone(), category_type: category.account_type.clone(), frequency: category.frequency.clone(), spending_group: category.spending_group.clone(),
        }));
    }
    let mut rules: Vec<&PostingRule> = book.posting_rules.iter().filter(|rule| rule.origin == "user" && rule.is_active).collect();
    rules.sort_by_key(|rule| rule.priority);
    for rule in rules {
        let pocket = book.bank_account_numbers.iter().find(|number| Some(&number.id) == rule.bank_account_number_id.as_ref());
        sheet.rules.push((0, RuleRow {
            keyword: rule.keyword.clone(),
            note_keyword: rule.note_keyword.clone(),
            match_type: rule.match_type.clone(),
            direction: rule.direction.clone(),
            amount: rule.amount,
            bank: rule.bank_id.as_ref().and_then(|id| book.bank(id)).map(|bank| if bank.reader == model::ReaderKind::Template { bank.name.clone() } else { bank.reader.as_str().to_string() }).unwrap_or_default(),
            pocket: pocket.map(|number| if number.number.is_empty() { number.label.clone() } else { number.number.clone() }).unwrap_or_default(),
            category: ledger_name(&rule.ledger_account_id),
            frequency: rule.frequency.clone(),
            is_review_required: rule.is_review_required,
        }));
    }
    for snapshot in &book.balance_snapshots {
        let (owner, account_name) = account_name(&snapshot.bank_account_id);
        sheet.balances.push((0, BalanceRow { owner, account_name, date: Some(snapshot.snapshot_date), balance: Some(snapshot.balance) }));
    }
    for income in &book.recurring_incomes {
        let (_, account_name) = account_name(&income.bank_account_id);
        sheet.incomes.push((0, IncomeRow {
            owner: member_name(&income.member_id), account_name, category: ledger_name(&income.ledger_account_id), effective_from: Some(income.effective_from), amount: Some(income.amount),
        }));
    }
    for item in &book.posting_overrides {
        // Corrections of computed entries have no statement row to be found again by.
        let Some(line) = book.statement_lines.iter().find(|line| line.dedup_key == item.dedup_key && line.occurrence == item.occurrence) else { continue };
        sheet.corrections.push((0, CorrectionRow {
            date: Some(line.date),
            time: line.time.clone(),
            amount: Some(line.amount),
            description: line.description.clone(),
            category: item.ledger_account_id.as_deref().map(ledger_name).unwrap_or_default(),
            frequency: item.frequency.clone(),
            period: item.period.clone(),
            note: item.note.clone(),
            is_provisional: item.is_provisional,
        }));
    }
    sheet
}

/// What happened to one row.
enum Outcome {
    /// A new record.
    Added,
    /// An existing record changed.
    Updated,
    /// Everything was already like that.
    Same,
}

impl ImportReport {
    /// Runs all rows of one sheet and counts what happened.
    fn run<Row>(&mut self, sheet: &'static str, rows: &[(usize, Row)], mut import: impl FnMut(&Row) -> Result<Outcome, &'static str>) {
        let mut count = ImportCount::default();
        for (number, row) in rows {
            match import(row) {
                Ok(Outcome::Added) => count.added += 1,
                Ok(Outcome::Updated) => count.updated += 1,
                Ok(Outcome::Same) => {}
                Err(code) => self.problems.push(ImportProblem { sheet, row: *number, code }),
            }
        }
        self.counts.push((sheet, count));
    }
}

/// Adds a member or gives an automatic one its chosen name.
///
/// Rules: a printed name belongs to one person. A row is refused when its printed name leads to
/// a member that another row of the sheet describes, because it would overwrite that member.
fn import_member(book: &mut Book, system: &dyn System, row: &MemberRow, names: &[String], claimed: &mut Vec<String>) -> Result<Outcome, &'static str> {
    if row.name.is_empty() {
        return Err("name_missing");
    }
    let is_taken = |id: &String| {
        let shown = book.member(id).map(|member| member.display_name.as_str()).unwrap_or_default();
        !shown.eq_ignore_ascii_case(&row.name) && (claimed.contains(id) || names.iter().any(|name| name.eq_ignore_ascii_case(shown)))
    };
    if row.printed_names.iter().filter_map(|name| crate::masters::find_members_by_name(book, name).first().cloned()).any(|id| is_taken(&id)) {
        return Err("printed_name_taken");
    }
    let before = (book.members.clone(), book.member_aliases.clone());
    let count = book.members.len();
    // Printed names first: they are what an earlier upload may have used.
    let printed = row.printed_names.iter().chain([&row.name]);
    let mut found = printed.clone().find_map(|name| crate::masters::find_members_by_name(book, name).first().cloned());
    for name in printed {
        if let Some(id) = &found {
            let is_known = book.member_aliases.iter().any(|alias| alias.printed_name.eq_ignore_ascii_case(name));
            if !is_known && name != &row.name {
                book.member_aliases.push(model::MemberAlias { id: system.new_id(), member_id: id.clone(), printed_name: name.clone() });
            }
        } else {
            found = ensure_member(book, system, name);
        }
    }
    let id = found.ok_or("name_missing")?;
    claimed.push(id.clone());
    if let Some(member) = book.members.iter_mut().find(|member| member.id == id) {
        member.display_name.clone_from(&row.name);
        member.is_confirmed = true;
    }
    Ok(outcome(book.members.len() > count, before != (book.members.clone(), book.member_aliases.clone())))
}

/// Adds an account or pocket, or updates the one with the same number.
fn import_account(book: &mut Book, system: &dyn System, row: &AccountRow) -> Result<Outcome, &'static str> {
    if row.bank.is_empty() {
        return Err("bank_missing");
    }
    let default_ledger_account_id = if row.default_category.is_empty() { None } else { Some(find_category_by_name(book, &row.default_category).ok_or("category_not_found")?) };
    let member_id = find_member(book, &row.owner)?;
    let before = (book.bank_accounts.clone(), book.bank_account_numbers.clone());
    let kind = row.kind.unwrap_or_else(|| guess_account_kind(book, &row.bank));
    let bank = ensure_bank(book, system, &row.bank, kind);
    let name = if row.account_name.is_empty() { bank.name.clone() } else { row.account_name.clone() };
    let is_same_bank = |account: &&model::BankAccount| account.kind == kind && book.bank(&account.bank_id).is_some_and(|other| other.name.eq_ignore_ascii_case(&bank.name));
    let by_number = book.bank_accounts.iter().filter(is_same_bank).find(|account| {
        !row.number.is_empty() && book.bank_account_numbers.iter().any(|number| number.bank_account_id == account.id && number.number == row.number)
    });
    let by_name = || book.bank_accounts.iter().filter(is_same_bank).find(|account| account.member_id == member_id && (account.name.eq_ignore_ascii_case(&name) || row.number.is_empty()));
    // The first row of an account that uploads created may carry another name but the same owner.
    let by_owner = || book.bank_accounts.iter().filter(is_same_bank).find(|account| account.member_id == member_id && !account.is_confirmed && matches!(bank.reader, model::ReaderKind::JagoPocket | model::ReaderKind::JagoMonthly));
    let existing = by_number.or_else(by_name).or_else(by_owner).map(|account| account.id.clone());
    let is_new = existing.is_none();
    let account_id = existing.unwrap_or_else(|| add_account(book, system, &bank, member_id.clone(), kind, &name, None));
    let mut ledger_account_id = String::new();
    if let Some(account) = book.account_mut(&account_id) {
        account.name.clone_from(&name);
        account.member_id = member_id.or(account.member_id.take());
        account.is_required = row.is_required;
        account.has_estimated_spending = row.has_estimated_spending;
        account.is_confirmed = true;
        ledger_account_id.clone_from(&account.ledger_account_id);
    }
    if let Some(ledger) = book.ledger_accounts.iter_mut().find(|ledger| ledger.id == ledger_account_id) {
        ledger.name = name;
    }
    let count = book.bank_account_numbers.len();
    if !row.number.is_empty() || !row.pocket.is_empty() {
        let label = if row.pocket.is_empty() { bank.name.clone() } else { row.pocket.clone() };
        let pocket = ParsedPocket { number: Some(row.number.clone()).filter(|number| !number.is_empty()), label, opening_balance: None, closing_balance: None };
        let is_known = book.bank_account_numbers.iter().find(|number| number.bank_account_id == account_id && number.number == row.number && !row.number.is_empty()).map(|number| number.id.clone());
        let has_other = is_known.is_none() && !row.number.is_empty() && book.bank_account_numbers.iter().any(|number| number.bank_account_id == account_id && !number.number.is_empty());
        let number_id = match is_known {
            Some(id) => id,
            // A second number of an account with the Excel template must not replace the first.
            None if has_other => add_number(book, system, &account_id, &pocket),
            None => ensure_number(book, system, &account_id, &pocket),
        };
        if let Some(number) = book.bank_account_numbers.iter_mut().find(|number| number.id == number_id) {
            number.is_emergency_fund = row.is_emergency_fund;
            number.default_ledger_account_id = default_ledger_account_id;
        }
    }
    let is_added = is_new || book.bank_account_numbers.len() > count;
    Ok(outcome(is_added, before != (book.bank_accounts.clone(), book.bank_account_numbers.clone())))
}

/// Adds a number without looking for a similar one.
fn add_number(book: &mut Book, system: &dyn System, account_id: &str, pocket: &ParsedPocket) -> String {
    let id = system.new_id();
    book.bank_account_numbers.push(model::BankAccountNumber {
        id: id.clone(), bank_account_id: account_id.to_string(), number: pocket.number.clone().unwrap_or_default(), label: pocket.label.clone(),
        default_ledger_account_id: None, is_emergency_fund: false, is_registered: false, is_active: true,
    });
    id
}

/// Adds a category or updates the one with the same name. Missing choices get the usual ones.
fn import_category(book: &mut Book, system: &dyn System, row: &CategoryRow) -> Result<Outcome, &'static str> {
    let or = |text: &str, usual: &str| if text.is_empty() { usual } else { text }.to_string();
    let draft = CategoryDraft { name: row.name.clone(), account_type: or(&row.category_type, "expense"), frequency: or(&row.frequency, "occasional"), spending_group: or(&row.spending_group, "unclear") };
    let existing = list_categories(book).into_iter().find(|category| category.name.eq_ignore_ascii_case(row.name.trim())).cloned();
    let id = existing.as_ref().map(|category| category.id.clone()).unwrap_or_default();
    if existing.as_ref().is_some_and(|category| category.account_type != draft.account_type) {
        return Err("category_type_differs");
    }
    if existing.is_none() && find_category_by_name(book, row.name.trim()).is_some() {
        // It was joined into another category here, and stays so.
        return Ok(outcome(false, false));
    }
    let id = save_category(book, system, &id, &draft).map_err(|error| error.code)?;
    let is_changed = existing.as_ref() != book.ledger_accounts.iter().find(|ledger| ledger.id == id);
    Ok(outcome(existing.is_none(), is_changed))
}

/// Adds a rule or updates the one with the same conditions.
fn import_rule(book: &mut Book, system: &dyn System, row: &RuleRow, priority: u32) -> Result<Outcome, &'static str> {
    if row.keyword.chars().count().max(row.note_keyword.chars().count()) < MIN_KEYWORD_LENGTH && row.amount.is_none() {
        return Err("keyword_too_short");
    }
    let bank_id = if row.bank.is_empty() { None } else { Some(find_bank(book, &row.bank).ok_or("bank_not_found")?) };
    let bank_account_number_id = if row.pocket.is_empty() { None } else {
        let fits = |number: &&model::BankAccountNumber| number.number == row.pocket || number.label.eq_ignore_ascii_case(&row.pocket);
        Some(book.bank_account_numbers.iter().find(fits).ok_or("pocket_not_found")?.id.clone())
    };
    let rule = PostingRule {
        id: system.new_id(),
        priority,
        bank_id,
        bank_account_number_id,
        line_type: String::new(),
        keyword: row.keyword.clone(),
        match_type: row.match_type.clone(),
        note_keyword: row.note_keyword.clone(),
        direction: row.direction.clone(),
        amount: row.amount,
        ledger_account_id: find_category_by_name(book, &row.category).ok_or("category_not_found")?,
        frequency: row.frequency.clone(),
        is_review_required: row.is_review_required,
        origin: "user".to_string(),
        is_active: true,
    };
    let conditions = |rule: &PostingRule| (rule.keyword.to_lowercase(), rule.note_keyword.to_lowercase(), rule.direction.clone(), rule.amount, rule.bank_id.clone(), rule.bank_account_number_id.clone());
    let existing = book.posting_rules.iter_mut().find(|other| other.origin == "user" && conditions(other) == conditions(&rule));
    let Some(existing) = existing else {
        book.posting_rules.push(rule);
        return Ok(Outcome::Added);
    };
    let updated = PostingRule { id: existing.id.clone(), ..rule };
    let is_changed = *existing != updated;
    *existing = updated;
    Ok(outcome(false, is_changed))
}

/// Adds a balance or corrects the one of the same day.
fn import_balance(book: &mut Book, system: &dyn System, row: &BalanceRow) -> Result<Outcome, &'static str> {
    let bank_account_id = find_account(book, &row.owner, &row.account_name)?;
    let (snapshot_date, balance) = (row.date.ok_or("date_missing")?, row.balance.ok_or("amount_missing")?);
    if let Some(existing) = book.balance_snapshots.iter_mut().find(|snapshot| snapshot.bank_account_id == bank_account_id && snapshot.snapshot_date == snapshot_date) {
        let is_changed = existing.balance != balance;
        existing.balance = balance;
        return Ok(outcome(false, is_changed));
    }
    book.balance_snapshots.push(BalanceSnapshot { id: system.new_id(), bank_account_id, balance, snapshot_date });
    Ok(Outcome::Added)
}

/// Adds a salary or corrects the one that starts in the same month.
fn import_income(book: &mut Book, system: &dyn System, row: &IncomeRow) -> Result<Outcome, &'static str> {
    let bank_account_id = find_account(book, &row.owner, &row.account_name)?;
    let member_id = find_member(book, &row.owner)?;
    let ledger_account_id = find_category_by_name(book, &row.category).ok_or("category_not_found")?;
    let effective_from = row.effective_from.ok_or("date_missing")?.first_of_month();
    let amount = row.amount.filter(|amount| *amount > Money::ZERO).ok_or("amount_missing")?;
    let is_same = |income: &&mut RecurringIncome| income.bank_account_id == bank_account_id && income.ledger_account_id == ledger_account_id && income.effective_from == effective_from;
    if let Some(existing) = book.recurring_incomes.iter_mut().find(is_same) {
        let is_changed = existing.amount != amount;
        existing.amount = amount;
        return Ok(outcome(false, is_changed));
    }
    book.recurring_incomes.push(RecurringIncome { id: system.new_id(), member_id, bank_account_id, ledger_account_id, effective_from, amount });
    Ok(Outcome::Added)
}

/// Applies a correction to the row with the same date, time, amount and text.
///
/// Rules: of identical rows each is used once per import, so twins can be corrected separately.
/// A twin that already has this very correction comes first, so a second import changes nothing.
/// Needs the statement to be uploaded first.
fn import_correction(book: &mut Book, system: &dyn System, row: &CorrectionRow, used: &mut Vec<String>) -> Result<Outcome, &'static str> {
    let (date, amount) = (row.date.ok_or("date_missing")?, row.amount.ok_or("amount_missing")?);
    let ledger_account_id = if row.category.is_empty() { None } else { Some(find_category_by_name(book, &row.category).ok_or("category_not_found")?) };
    if !row.period.is_empty() && Date::parse_period(&row.period).is_none() {
        return Err("date_missing");
    }
    let is_same = |line: &&model::StatementLine| line.date == date && line.time == row.time && line.amount == amount && line.description.eq_ignore_ascii_case(&row.description) && !used.contains(&line.id);
    let has_same_correction = |line: &&model::StatementLine| book.posting_overrides.iter().any(|item| {
        item.dedup_key == line.dedup_key && item.occurrence == line.occurrence && item.ledger_account_id == ledger_account_id && item.frequency == row.frequency && item.period == row.period && item.note == row.note
    });
    let twins: Vec<&model::StatementLine> = book.statement_lines.iter().filter(is_same).collect();
    let line = twins.iter().copied().find(has_same_correction).or(twins.first().copied()).ok_or("transaction_not_found")?;
    let (id, key, occurrence) = (line.id.clone(), line.dedup_key.clone(), line.occurrence);
    used.push(id);
    let before = book.posting_overrides.iter().find(|item| item.dedup_key == key && item.occurrence == occurrence).cloned();
    let item = crate::corrections::ensure_override(book, system, &key, occurrence);
    let updated = model::PostingOverride { ledger_account_id, frequency: row.frequency.clone(), period: row.period.clone(), note: row.note.clone(), is_reviewed: true, is_provisional: row.is_provisional, ..item.clone() };
    let is_changed = before.as_ref().is_none_or(|old| model::PostingOverride { updated_at: updated.updated_at.clone(), ..old.clone() } != updated);
    *item = if is_changed { updated } else { before.clone().unwrap_or(updated) };
    Ok(outcome(before.is_none(), is_changed))
}

/// Turns two yes or no answers into an outcome.
fn outcome(is_added: bool, is_changed: bool) -> Outcome {
    if is_added { Outcome::Added } else if is_changed { Outcome::Updated } else { Outcome::Same }
}

/// Finds a member by the name on screen or a printed name. An empty name means unknown owner.
fn find_member(book: &Book, name: &str) -> Result<Option<String>, &'static str> {
    if name.is_empty() {
        return Ok(None);
    }
    let by_screen_name = book.members.iter().find(|member| member.display_name.eq_ignore_ascii_case(name)).map(|member| member.id.clone());
    by_screen_name.or_else(|| crate::masters::find_members_by_name(book, name).first().cloned()).map(Some).ok_or("member_not_found")
}

/// Finds a statement type by its reader code or the bank's name.
fn find_bank(book: &Book, name: &str) -> Option<String> {
    let by_reader = book.banks.iter().find(|bank| bank.reader.as_str().eq_ignore_ascii_case(name));
    by_reader.or_else(|| book.banks.iter().find(|bank| bank.name.eq_ignore_ascii_case(name))).map(|bank| bank.id.clone())
}

/// Finds an account by name and, when given, its owner.
fn find_account(book: &Book, owner: &str, name: &str) -> Result<String, &'static str> {
    let member_id = find_member(book, owner)?;
    let fits = |account: &&model::BankAccount| account.name.eq_ignore_ascii_case(name) && (member_id.is_none() || account.member_id == member_id);
    book.bank_accounts.iter().find(fits).map(|account| account.id.clone()).ok_or("account_not_found")
}

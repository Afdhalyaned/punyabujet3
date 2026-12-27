//! Module 2, master data: members, accounts and pockets.
//!
//! None of it has to exist before the first upload. The `ensure_*` functions create
//! what a statement needs, the others let the user tidy up later.

use crate::AppError;
use crate::corrections::MIN_KEYWORD_LENGTH;
use crate::files::{add_audit_log, move_lines};
use crate::ports::System;
use model::{AccountKind, Bank, BankAccount, BankAccountKeyword, BankAccountNumber, Book, LedgerAccount, Member, MemberAlias, ParsedPocket, ParsedStatement, ReaderKind};

/// Banks cut long names, so a shorter name still counts as the same person from this length on.
/// Below it, two different people could easily share the beginning.
const MIN_CUT_NAME_LENGTH: usize = 10;
/// Digits shown when an account has to be told apart from another one.
const VISIBLE_DIGITS: usize = 4;
/// Titles some banks print in front of a name. They say nothing about who it is.
const TITLES: [&str; 12] = ["bapak", "bpk", "bpk.", "ibu", "sdr", "sdr.", "sdri", "sdri.", "tn", "tn.", "ny", "ny."];
/// Marker colors handed out to new members, repeated when they run out.
const MEMBER_COLORS: [&str; 6] = ["#1ed960", "#7cc4ff", "#ffb37c", "#c7a6ff", "#ff9ebb", "#ffd25e"];
/// Longest name that still fits the lists.
const MAX_NAME_LENGTH: usize = 60;

/// New values for one account, typed by the user.
#[derive(Clone, Debug, Default)]
pub struct AccountChange {
    /// Name on screen.
    pub name: String,
    /// Owner, or `None` when unknown.
    pub member_id: Option<String>,
    /// Whether a missing statement holds the dashboard back.
    pub is_required: bool,
}

/// Tells whether two printed names mean the same person.
///
/// Rules: spaces, letter case and titles do not matter. The names are equal, or the shorter
/// one is the beginning of the longer one. It then has to end at a whole word, as wallets
/// often only know the first name, or be long enough to be a name the bank cut off.
pub fn is_same_person(a: &str, b: &str) -> bool {
    let (a, b) = (normalize_name(a), normalize_name(b));
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    !short.is_empty() && (short == long || long.strip_prefix(&short).is_some_and(|rest| rest.starts_with(' ') || short.chars().count() >= MIN_CUT_NAME_LENGTH))
}

/// Finds every member a printed name could mean.
///
/// Rules: a first name alone may later turn out to be longer. Once a longer spelling is known,
/// another longer spelling with the same first name is somebody else.
pub fn find_members_by_name(book: &Book, printed_name: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for alias in &book.member_aliases {
        if is_same_person(&alias.printed_name, printed_name) && !ids.contains(&alias.member_id) && !is_other_relative(book, alias, printed_name) {
            ids.push(alias.member_id.clone());
        }
    }
    ids
}

/// Tells whether a short alias only fits by accident, because its member has another full name.
fn is_other_relative(book: &Book, short: &MemberAlias, printed_name: &str) -> bool {
    let (short_name, name) = (normalize_name(&short.printed_name), normalize_name(printed_name));
    if short_name.len() >= name.len() {
        return false;
    }
    let longer: Vec<&MemberAlias> = book.member_aliases.iter()
        .filter(|alias| alias.member_id == short.member_id && normalize_name(&alias.printed_name).strip_prefix(&short_name).is_some_and(|rest| rest.starts_with(' '))).collect();
    !longer.is_empty() && !longer.iter().any(|alias| is_same_person(&alias.printed_name, printed_name))
}

/// Tells whether words behind a bank's name only say whose account it is, as in "BCA Dinda".
pub fn is_owner_part(book: &Book, member_id: Option<&String>, owner_name: &str, words: &str) -> bool {
    let mut names = normalize_name(owner_name);
    for alias in book.member_aliases.iter().filter(|alias| Some(&alias.member_id) == member_id) {
        names.push(' ');
        names.push_str(&normalize_name(&alias.printed_name));
    }
    words.split_whitespace().all(|word| names.split_whitespace().any(|name| name.eq_ignore_ascii_case(word)))
}

/// Finds or creates the member behind a printed name. (FSD 2.2)
///
/// Rules: one match is used, and a new spelling is remembered. While nobody has checked the
/// member, a more complete spelling also becomes the name on screen. No match creates a member.
/// Several matches or an empty name return `None`, because guessing would mix up two people.
pub fn ensure_member(book: &mut Book, system: &dyn System, printed_name: &str) -> Option<String> {
    let printed_name = printed_name.split_whitespace().collect::<Vec<_>>().join(" ");
    if printed_name.is_empty() {
        return None;
    }
    let found = find_members_by_name(book, &printed_name);
    let member_id = match found.as_slice() {
        [] => {
            let count = book.members.len();
            let member = Member {
                id: system.new_id(),
                display_name: capitalize_words(&strip_title(&printed_name)),
                color: MEMBER_COLORS[count % MEMBER_COLORS.len()].to_string(),
                sort_order: count as u32 + 1,
                is_confirmed: false,
                is_active: true,
            };
            book.members.push(member.clone());
            member.id
        }
        [only] => {
            let full_name = capitalize_words(&strip_title(&printed_name));
            if let Some(member) = book.members.iter_mut().find(|member| member.id == *only && !member.is_confirmed && member.display_name.len() < full_name.len()) {
                member.display_name = full_name;
            }
            only.clone()
        }
        _ => return None,
    };
    let is_known = book.member_aliases.iter().any(|alias| normalize_name(&alias.printed_name) == normalize_name(&printed_name));
    if !is_known {
        book.member_aliases.push(MemberAlias { id: system.new_id(), member_id: member_id.clone(), printed_name });
    }
    Some(member_id)
}

/// Renames a member and marks it as checked. (FSD 2.2)
///
/// # Errors
/// Refuses an empty or too long name, or a member that is gone.
pub fn save_member(book: &mut Book, member_id: &str, display_name: &str) -> Result<(), AppError> {
    let name = checked_name(display_name)?;
    let member = book.members.iter_mut().find(|member| member.id == member_id).ok_or(AppError::new("member_not_found"))?;
    member.display_name = name;
    member.is_confirmed = true;
    Ok(())
}

/// Gives one printed name its own member, when two people were taken for one. (FSD 2.2)
///
/// Rules: at least one name stays with the old member. The chosen accounts move along.
///
/// # Errors
/// Refuses the only name of a member, or an account of somebody else.
pub fn split_member(book: &mut Book, system: &dyn System, member_id: &str, printed_name: &str, account_ids: &[String]) -> Result<(), AppError> {
    let names = book.member_aliases.iter().filter(|alias| alias.member_id == member_id).count();
    let position = book.member_aliases.iter().position(|alias| alias.member_id == member_id && alias.printed_name == printed_name).ok_or(AppError::new("member_not_found"))?;
    if names < 2 {
        return Err(AppError::new("only_name"));
    }
    if account_ids.iter().any(|id| book.account(id).is_none_or(|account| account.member_id.as_deref() != Some(member_id))) {
        return Err(AppError::new("account_not_found"));
    }
    let count = book.members.len();
    let member = Member {
        id: system.new_id(),
        display_name: capitalize_words(&strip_title(printed_name)),
        color: MEMBER_COLORS[count % MEMBER_COLORS.len()].to_string(),
        sort_order: book.members.iter().map(|member| member.sort_order).max().unwrap_or(0) + 1,
        is_confirmed: true,
        is_active: true,
    };
    book.member_aliases[position].member_id.clone_from(&member.id);
    for account in book.bank_accounts.iter_mut().filter(|account| account_ids.contains(&account.id)) {
        account.member_id = Some(member.id.clone());
    }
    for income in book.recurring_incomes.iter_mut().filter(|income| account_ids.contains(&income.bank_account_id)) {
        income.member_id = Some(member.id.clone());
    }
    book.members.push(member);
    add_audit_log(book, system, "member_split", "");
    Ok(())
}

/// Joins two members who turned out to be one person. (FSD 2.2)
///
/// # Errors
/// Refuses joining a member with itself, or a member that is gone.
pub fn merge_members(book: &mut Book, system: &dyn System, source_id: &str, target_id: &str) -> Result<(), AppError> {
    if source_id == target_id {
        return Err(AppError::new("same_member"));
    }
    if book.member(source_id).is_none() || book.member(target_id).is_none() {
        return Err(AppError::new("member_not_found"));
    }
    for alias in book.member_aliases.iter_mut().filter(|alias| alias.member_id == source_id) {
        alias.member_id = target_id.to_string();
    }
    for account in book.bank_accounts.iter_mut().filter(|account| account.member_id.as_deref() == Some(source_id)) {
        account.member_id = Some(target_id.to_string());
    }
    for income in book.recurring_incomes.iter_mut().filter(|income| income.member_id.as_deref() == Some(source_id)) {
        income.member_id = Some(target_id.to_string());
    }
    book.members.retain(|member| member.id != source_id);
    add_audit_log(book, system, "members_merged", "");
    Ok(())
}

/// Returns the nature of the account behind a statement layout.
pub fn account_kind(reader: ReaderKind) -> AccountKind {
    match reader {
        ReaderKind::MandiriCreditCard => AccountKind::CreditCard,
        ReaderKind::Gopay => AccountKind::EWallet,
        ReaderKind::Bibit => AccountKind::Investment,
        ReaderKind::JagoPocket | ReaderKind::JagoMonthly | ReaderKind::Mandiri | ReaderKind::ExcelTemplate | ReaderKind::Template => AccountKind::Bank,
    }
}

/// Returns the nature of accounts that a statement type is made for.
///
/// Rules: a layout described by the user carries it in its statement type.
pub fn bank_kind(bank: &Bank) -> AccountKind {
    if bank.reader == ReaderKind::Template { AccountKind::parse(&bank.statement_type).unwrap_or(AccountKind::Bank) } else { account_kind(bank.reader) }
}

/// Finds the statement type a file belongs to: by its reader, or by the template that read it.
pub fn find_source_bank<'a>(book: &'a Book, reader: ReaderKind, template_id: Option<&str>) -> Option<&'a Bank> {
    match template_id {
        Some(id) => book.statement_templates.iter().find(|template| template.id == id).and_then(|template| book.bank(&template.bank_id)),
        None => book.banks.iter().find(|bank| bank.reader == reader),
    }
}

/// Creates an account from what a statement says. (FSD 2.3, `ensure_bank_account`)
///
/// Rules: the name is the bank's name, or the typed name in the Excel template. It stays
/// unconfirmed until the user checks it.
///
/// # Errors
/// Fails when the book has no statement type for this reader.
pub fn create_bank_account(book: &mut Book, system: &dyn System, statement: &ParsedStatement, pocket: &ParsedPocket) -> Result<String, AppError> {
    let bank = find_source_bank(book, statement.reader, statement.template_id.as_deref()).cloned().ok_or(AppError::new("bank_not_found"))?;
    let member_id = ensure_member(book, system, &statement.owner_name);
    let kind = bank_kind(&bank);
    let base = if statement.reader == ReaderKind::ExcelTemplate { pocket.label.clone() } else { bank.name.clone() };
    Ok(add_account(book, system, &bank, member_id, kind, &base, pocket.number.as_deref()))
}

/// Adds an account with its bookkeeping account and returns its id.
///
/// Rules: the last digits join the name for credit cards and when the owner already has an
/// account with that name.
pub fn add_account(book: &mut Book, system: &dyn System, bank: &Bank, member_id: Option<String>, kind: AccountKind, base: &str, number: Option<&str>) -> String {
    let is_taken = book.bank_accounts.iter().any(|account| account.name == base && account.member_id == member_id);
    let digits: String = number.map(last_digits).unwrap_or_default();
    let name = if (is_taken || kind == AccountKind::CreditCard) && !digits.is_empty() { format!("{base} {digits}") } else { base.to_string() };
    let ledger_account_id = create_ledger_account(book, system, kind, &name);
    let account = BankAccount {
        id: system.new_id(),
        member_id,
        bank_id: bank.id.clone(),
        ledger_account_id,
        name,
        kind,
        pdf_password: String::new(),
        is_required: true,
        has_estimated_spending: false,
        is_confirmed: false,
        is_active: true,
    };
    let id = account.id.clone();
    book.bank_accounts.push(account);
    id
}

/// Tells whether an account is the kind a statement type of a bank is made for.
///
/// Compared by bank name and nature, because one bank may offer several layouts for one account.
pub fn is_same_bank_type(book: &Book, account: &BankAccount, bank_id: &str) -> bool {
    let (Some(own), Some(other)) = (book.bank(&account.bank_id), book.bank(bank_id)) else { return false };
    own.name == other.name && account.kind == bank_kind(other)
}

/// Finds the member who has exactly this printed name, cut-off names included.
///
/// Stricter than [`find_members_by_name`]: a first name alone is not enough here, because a
/// relative with the same first name would be mistaken for the member.
pub fn find_owner_by_exact_name(book: &Book, name: &str) -> Option<String> {
    let name = normalize_name(name);
    let fits = |alias: &&MemberAlias| {
        let alias = normalize_name(&alias.printed_name);
        alias == name || (name.chars().count() >= MIN_CUT_NAME_LENGTH && alias.starts_with(&name))
    };
    // A single word is too common to prove anything.
    if !name.contains(' ') { None } else { book.member_aliases.iter().find(fits).map(|alias| alias.member_id.clone()) }
}

/// Creates an own account that is only known from transfers. (FSD 2.3)
///
/// Rules: a new pocket of a known Jago account joins that account. A bank without its own
/// reader is added to the list of banks and can be filled with the Excel template later.
pub fn create_own_account(book: &mut Book, system: &dyn System, member_id: &str, bank_name: &str, number: &str) {
    let kind = guess_account_kind(book, bank_name);
    let pocket = ParsedPocket { number: Some(number.to_string()), label: bank_name.to_string(), opening_balance: None, closing_balance: None };
    if let Some(number_id) = find_unnumbered_account(book, member_id, bank_name) {
        if let Some(item) = book.bank_account_numbers.iter_mut().find(|item| item.id == number_id) {
            item.number = number.to_string();
        }
        return;
    }
    let bank = ensure_bank(book, system, bank_name, kind);
    if matches!(bank.reader, ReaderKind::JagoPocket | ReaderKind::JagoMonthly) {
        let account = book.bank_accounts.iter().find(|account| account.member_id.as_deref() == Some(member_id) && is_same_bank_type(book, account, &bank.id)).map(|account| account.id.clone());
        if let Some(account_id) = account {
            ensure_number(book, system, &account_id, &pocket);
            return;
        }
    }
    let account_id = add_account(book, system, &bank, Some(member_id.to_string()), kind, &bank.name, Some(number));
    if let Some(account) = book.account_mut(&account_id) {
        account.is_required = false;
    }
    ensure_number(book, system, &account_id, &pocket);
}

/// Finds an account that came from the Excel template and only misses its number.
///
/// "BCA Dinda" and a transfer to "Dinda, BCA" are the same account, whichever came first.
/// Returns the id of its number record.
fn find_unnumbered_account(book: &Book, member_id: &str, bank_name: &str) -> Option<String> {
    let bank_name = bank_name.to_lowercase();
    book.bank_accounts.iter().filter(|account| account.member_id.as_deref() == Some(member_id))
        .filter(|account| book.bank(&account.bank_id).is_some_and(|bank| bank.reader == ReaderKind::ExcelTemplate))
        .filter(|account| account.name.to_lowercase().strip_prefix(&bank_name).is_some_and(|rest| rest.is_empty() || (rest.starts_with(' ') && is_owner_part(book, account.member_id.as_ref(), "", rest))))
        .find_map(|account| {
            let numbers: Vec<&BankAccountNumber> = book.bank_account_numbers.iter().filter(|number| number.bank_account_id == account.id).collect();
            if let [only] = numbers.as_slice() && only.number.is_empty() { Some(only.id.clone()) } else { None }
        })
}

/// Guesses the nature of an account from the bank's name. The wallets are listed in the settings.
pub fn guess_account_kind(book: &Book, bank_name: &str) -> AccountKind {
    let is_wallet = book.setting_text("wallet_names").split(',').any(|name| name.trim().eq_ignore_ascii_case(bank_name));
    if is_wallet { AccountKind::EWallet } else { AccountKind::Bank }
}

/// Finds the bank for an account, or adds it to the list as one that uses the Excel template.
pub fn ensure_bank(book: &mut Book, system: &dyn System, name: &str, kind: AccountKind) -> Bank {
    let is_match = |bank: &&Bank| bank.name.eq_ignore_ascii_case(name) && (bank.reader == ReaderKind::ExcelTemplate || bank_kind(bank) == kind);
    if let Some(bank) = book.banks.iter().find(is_match) {
        return bank.clone();
    }
    let bank = Bank { id: system.new_id(), name: name.to_string(), statement_type: "template".to_string(), reader: ReaderKind::ExcelTemplate, is_active: true };
    book.banks.push(bank.clone());
    bank
}

/// Finds or creates a number or pocket inside an account. (FSD 2.3)
///
/// Rules: a printed number is compared by number. Without one, the printed name decides.
/// A pocket that was renamed in the bank app takes over its new name.
pub fn ensure_number(book: &mut Book, system: &dyn System, account_id: &str, pocket: &ParsedPocket) -> String {
    let number = pocket.number.clone().unwrap_or_default();
    let uses_template = book.account(account_id).and_then(|account| book.bank(&account.bank_id)).is_some_and(|bank| bank.reader == ReaderKind::ExcelTemplate);
    let own: Vec<&BankAccountNumber> = book.bank_account_numbers.iter().filter(|item| item.bank_account_id == account_id).collect();
    if let [only] = own.as_slice() && uses_template && (number.is_empty() || only.number == number) {
        // The Excel template prints no number, so it fills the number that transfers revealed.
        return only.id.clone();
    }
    if let [only] = own.as_slice() && uses_template && only.number.is_empty() {
        // The other way round: a statement now prints the number of an account typed in before.
        let id = only.id.clone();
        if let Some(item) = book.bank_account_numbers.iter_mut().find(|item| item.id == id) {
            item.number = number;
        }
        return id;
    }
    let existing = book.bank_account_numbers.iter_mut().find(|item| {
        item.bank_account_id == account_id && if number.is_empty() { item.number.is_empty() && item.label == pocket.label } else { item.number == number }
    });
    if let Some(item) = existing {
        if !pocket.label.is_empty() {
            item.label = pocket.label.clone();
        }
        return item.id.clone();
    }
    let item = BankAccountNumber {
        id: system.new_id(),
        bank_account_id: account_id.to_string(),
        number,
        label: pocket.label.clone(),
        default_ledger_account_id: None,
        is_emergency_fund: false,
        is_registered: false,
        is_active: true,
    };
    book.bank_account_numbers.push(item.clone());
    item.id
}

/// Changes the name, owner or importance of an account and marks it as checked. (FSD 2.3)
///
/// # Errors
/// Refuses an empty or too long name, or an account or member that is gone.
pub fn save_bank_account(book: &mut Book, account_id: &str, change: &AccountChange) -> Result<(), AppError> {
    let name = checked_name(&change.name)?;
    if change.member_id.as_ref().is_some_and(|id| book.member(id).is_none()) {
        return Err(AppError::new("member_not_found"));
    }
    let account = book.account_mut(account_id).ok_or(AppError::new("account_not_found"))?;
    account.name.clone_from(&name);
    account.member_id.clone_from(&change.member_id);
    account.is_required = change.is_required;
    account.is_confirmed = true;
    let ledger_account_id = account.ledger_account_id.clone();
    if let Some(ledger) = book.ledger_accounts.iter_mut().find(|ledger| ledger.id == ledger_account_id) {
        ledger.name = name;
    }
    Ok(())
}

/// Replaces the pieces of file name that point at an account. (FSD 2.3)
///
/// Rules: spaces around a keyword and repeated keywords are dropped. Two accounts may share one,
/// then the upload asks which account is meant.
///
/// # Errors
/// Refuses a keyword that is too short to be telling, or an account that is gone.
pub fn save_file_keywords(book: &mut Book, system: &dyn System, account_id: &str, keywords: &[&str]) -> Result<(), AppError> {
    book.account(account_id).ok_or(AppError::new("account_not_found"))?;
    let mut kept: Vec<&str> = Vec::new();
    for keyword in keywords.iter().map(|keyword| keyword.trim()).filter(|keyword| !keyword.is_empty()) {
        if keyword.chars().count() < MIN_KEYWORD_LENGTH {
            return Err(AppError::new("keyword_too_short"));
        }
        if !kept.iter().any(|other| other.to_lowercase() == keyword.to_lowercase()) {
            kept.push(keyword);
        }
    }
    book.bank_account_keywords.retain(|item| item.bank_account_id != account_id);
    book.bank_account_keywords.extend(kept.into_iter().map(|keyword| BankAccountKeyword { id: system.new_id(), bank_account_id: account_id.to_string(), keyword: keyword.to_string() }));
    Ok(())
}

/// Joins an account that was recorded twice into another one. (FSD 2.3)
///
/// Rules: both must be of the same nature. Transactions and corrections move along,
/// and rows that exist in both are kept once.
///
/// # Errors
/// Refuses joining an account with itself, with another nature, or when one is gone.
pub fn merge_bank_accounts(book: &mut Book, system: &dyn System, source_id: &str, target_id: &str) -> Result<(), AppError> {
    if source_id == target_id {
        return Err(AppError::new("same_account"));
    }
    let not_found = AppError::new("account_not_found");
    let source = book.account(source_id).cloned().ok_or(not_found.clone())?;
    let target = book.account(target_id).cloned().ok_or(not_found)?;
    if source.kind != target.kind {
        return Err(AppError::new("different_account_kind"));
    }
    let line_ids: Vec<String> = book.statement_lines.iter().filter(|line| line.bank_account_id == source_id).map(|line| line.id.clone()).collect();
    move_lines(book, system, &line_ids, target_id);
    for file in book.statement_files.iter_mut().filter(|file| file.bank_account_id == source_id) {
        file.bank_account_id = target_id.to_string();
    }
    // Corrections of computed entries carry the account in their key.
    for correction in &mut book.posting_overrides {
        correction.dedup_key = correction.dedup_key.replace(source_id, target_id);
    }
    for snapshot in book.balance_snapshots.iter_mut().filter(|snapshot| snapshot.bank_account_id == source_id) {
        snapshot.bank_account_id = target_id.to_string();
    }
    for income in book.recurring_incomes.iter_mut().filter(|income| income.bank_account_id == source_id) {
        income.bank_account_id = target_id.to_string();
    }
    // The journal is rebuilt after every change. Until then nothing may point at the old account.
    book.journal_entries.retain(|entry| entry.posted_by != "system");
    let kept: std::collections::HashSet<&String> = book.journal_entries.iter().map(|entry| &entry.id).collect();
    book.journal_lines.retain(|line| kept.contains(&line.journal_entry_id));
    book.journal_entry_sources.retain(|source| kept.contains(&source.journal_entry_id));
    for rule in &mut book.posting_rules {
        let is_gone = |number: &BankAccountNumber| Some(&number.id) == rule.bank_account_number_id.as_ref() && number.bank_account_id == source_id;
        if let Some(old) = book.bank_account_numbers.iter().find(|number| is_gone(number)) {
            let same = |number: &&BankAccountNumber| number.bank_account_id == target_id && number.number == old.number && number.label == old.label;
            rule.bank_account_number_id = book.bank_account_numbers.iter().find(same).map(|number| number.id.clone());
        }
    }
    for keyword in book.bank_account_keywords.iter_mut().filter(|keyword| keyword.bank_account_id == source_id) {
        keyword.bank_account_id = target_id.to_string();
    }
    if target.pdf_password.is_empty() && let Some(account) = book.account_mut(target_id) {
        account.pdf_password.clone_from(&source.pdf_password);
    }
    book.bank_account_numbers.retain(|number| number.bank_account_id != source_id);
    book.bank_accounts.retain(|account| account.id != source_id);
    book.ledger_accounts.retain(|ledger| ledger.id != source.ledger_account_id);
    add_audit_log(book, system, "accounts_merged", &format!("{}|{}", source.name, target.name));
    Ok(())
}

/// Returns the last digits of a number, the only part ever shown on screen.
pub fn last_digits(number: &str) -> String {
    let digits: Vec<char> = number.chars().filter(char::is_ascii_digit).collect();
    digits[digits.len().saturating_sub(VISIBLE_DIGITS)..].iter().collect()
}

/// Adds the bookkeeping account that belongs to a new bank account.
///
/// Rules: credit cards are a liability, everything else is an asset. The code continues
/// the group's code, for example `1100-3`.
fn create_ledger_account(book: &mut Book, system: &dyn System, kind: AccountKind, name: &str) -> String {
    let group_key = match kind {
        AccountKind::Bank | AccountKind::EWallet => "bank_and_wallet",
        AccountKind::CreditCard => "credit_card",
        AccountKind::Investment => "investment",
        AccountKind::Valuable => "valuables",
    };
    let group = book.ledger_accounts.iter().find(|ledger| ledger.key == group_key).cloned().unwrap_or_default();
    let next_number = book.ledger_accounts.iter().filter(|ledger| ledger.parent_id.as_ref() == Some(&group.id))
        .filter_map(|ledger| ledger.code.rsplit('-').next()?.parse::<u32>().ok()).max().unwrap_or(0) + 1;
    let ledger = LedgerAccount {
        id: system.new_id(),
        parent_id: Some(group.id),
        code: format!("{}-{next_number}", group.code),
        name: name.to_string(),
        account_type: group.account_type,
        cash_flow_activity: group.cash_flow_activity,
        is_active: true,
        ..LedgerAccount::default()
    };
    let id = ledger.id.clone();
    book.ledger_accounts.push(ledger);
    id
}

/// Trims a typed name and refuses empty or too long ones.
pub(crate) fn checked_name(name: &str) -> Result<String, AppError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_LENGTH {
        return Err(AppError::new("invalid_name"));
    }
    Ok(name.to_string())
}

/// Brings a name to one form for comparing: lowercase, single spaces, no title.
fn normalize_name(name: &str) -> String {
    strip_title(name).to_lowercase()
}

/// Removes a leading title, unless the title is all there is.
fn strip_title(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let has_title = words.len() > 1 && TITLES.contains(&words[0].to_lowercase().as_str());
    words[usize::from(has_title)..].join(" ")
}

/// Writes `DINDA PRAMESWA` as `Dinda Prameswa`.
fn capitalize_words(name: &str) -> String {
    let capitalize = |word: &str| {
        let mut letters = word.chars();
        letters.next().map(|first| first.to_uppercase().collect::<String>() + &letters.as_str().to_lowercase()).unwrap_or_default()
    };
    name.split_whitespace().map(capitalize).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cut-off names match, short shared beginnings do not.
    #[test]
    fn compares_printed_names() {
        assert!(is_same_person("DINDA PRAMESWA", "Dinda  Prameswa"));
        assert!(is_same_person("DINDA PRAMES", "Dinda Prameswa Putri"));
        assert!(is_same_person("Raka", "BAPAK RAKA ADITAMA"));
        assert!(!is_same_person("Rak", "Raka Aditama"));
        assert!(!is_same_person("Muhammad Rizki", "Muhammad Rahman"));
        assert!(!is_same_person("", ""));
    }
}

//! Master data every new profile starts with. The content lives in `/data`, not in code.

use logic::ports::{Defaults, System};
use model::{Bank, BankKeyword, Book, LedgerAccount, Money, PostingRule, ReaderKind, Setting};
use serde_json::Value;
use std::collections::HashMap;

/// Categories and other bookkeeping accounts.
const LEDGER_ACCOUNTS: &str = include_str!("../../../data/ledger_accounts.json");
/// Category rules for common merchants.
const POSTING_RULES: &str = include_str!("../../../data/posting_rules.json");
/// Supported statement types.
const BANKS: &str = include_str!("../../../data/banks.json");
/// Limits and targets.
const SETTINGS: &str = include_str!("../../../data/settings.json");

/// Builds the starting book from the files in `/data`.
#[derive(Clone, Copy, Debug)]
pub struct BuiltInDefaults<S>(pub S);

impl<S: System> Defaults for BuiltInDefaults<S> {
    /// Returns a book with banks, categories, rules and settings, each with its own new ids.
    fn starting_book(&self) -> Book {
        let mut book = Book::default();
        for item in parse_list(BANKS) {
            let bank_id = self.0.new_id();
            for keyword in item["file_name_keywords"].as_array().into_iter().flatten() {
                book.bank_keywords.push(BankKeyword { id: self.0.new_id(), bank_id: bank_id.clone(), keyword: text(keyword) });
            }
            let reader = ReaderKind::parse(&text(&item["reader"])).expect("bank list names a known reader");
            book.banks.push(Bank { id: bank_id, name: text(&item["name"]), statement_type: text(&item["statement_type"]), reader, is_active: true });
        }
        for item in parse_list(LEDGER_ACCOUNTS) {
            book.ledger_accounts.push(LedgerAccount {
                id: self.0.new_id(),
                parent_id: None,
                code: text(&item["code"]),
                key: text(&item["key"]),
                name: text(&item["name"]),
                account_type: text(&item["type"]),
                cash_flow_activity: text(&item["cash_flow_activity"]),
                frequency: text(&item["frequency"]),
                spending_group: text(&item["spending_group"]),
                report_group: text(&item["report_group"]),
                is_reducible: item["is_reducible"].as_bool().unwrap_or(false),
                icon: text(&item["icon"]),
                is_system: true,
                is_active: true,
            });
        }
        let ledger_ids: HashMap<&str, &str> = book.ledger_accounts.iter().map(|ledger| (ledger.key.as_str(), ledger.id.as_str())).collect();
        for item in parse_list(POSTING_RULES) {
            let ledger_key = text(&item["ledger_account"]);
            book.posting_rules.push(PostingRule {
                id: self.0.new_id(),
                priority: item["priority"].as_u64().unwrap_or_default() as u32,
                bank_id: find_bank_id(&book.banks, &text(&item["bank"])),
                bank_account_number_id: None,
                line_type: text(&item["line_type"]),
                keyword: text(&item["keyword"]),
                match_type: text(&item["match_type"]),
                note_keyword: text(&item["note_keyword"]),
                direction: text(&item["direction"]),
                amount: item["amount"].as_i64().map(Money),
                ledger_account_id: ledger_ids.get(ledger_key.as_str()).expect("rule names a known category").to_string(),
                frequency: String::new(),
                is_review_required: item["is_review_required"].as_bool().unwrap_or(false),
                origin: "default".to_string(),
                is_active: true,
            });
        }
        let settings: serde_json::Map<String, Value> = serde_json::from_str(SETTINGS).expect("settings file is valid");
        for (key, value) in settings {
            let value = text(&value);
            book.settings.push(Setting { key, value: value.clone(), default_value: value });
        }
        book
    }
}

/// Parses one of the built-in lists. They are part of the program, so a mistake is a build error
/// that the first test run shows.
fn parse_list(content: &str) -> Vec<Value> {
    serde_json::from_str(content).expect("built-in data file is valid")
}

/// Returns text as it is, numbers as digits, and nothing for missing values.
fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(content) => content.clone(),
        other => other.to_string(),
    }
}

/// Finds the bank a rule is written for. A short name such as `jago` covers all its layouts.
fn find_bank_id(banks: &[Bank], name: &str) -> Option<String> {
    let exact = banks.iter().find(|bank| bank.reader.as_str() == name);
    exact.or_else(|| banks.iter().find(|bank| !name.is_empty() && bank.reader.as_str().starts_with(name))).map(|bank| bank.id.clone())
}

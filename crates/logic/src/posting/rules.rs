//! Feature 4.2: choose the category of a statement row.

use crate::masters::is_same_bank_type;
use model::{AccountKind, Book, Money, PostingOverride, PostingRule, StatementLine};
use std::collections::HashMap;

/// What decided a category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CategorySource {
    /// Both sides of a transfer between own accounts were found.
    MatchedTransfer,
    /// Money went to or came from an own account whose side is not known.
    OwnTransfer,
    /// The user corrected this transaction.
    Override,
    /// A rule of the user.
    UserRule,
    /// A built-in rule.
    DefaultRule,
    /// The category set for the pocket.
    PocketDefault,
    /// Nothing fitted.
    Fallback,
    /// The app computed the whole entry.
    Calculated,
}

impl CategorySource {
    /// Returns the stored value.
    pub fn as_str(self) -> &'static str {
        match self {
            CategorySource::MatchedTransfer => "matched_transfer",
            CategorySource::OwnTransfer => "own_transfer",
            CategorySource::Override => "override",
            CategorySource::UserRule => "user_rule",
            CategorySource::DefaultRule => "default_rule",
            CategorySource::PocketDefault => "pocket_default",
            CategorySource::Fallback => "fallback",
            CategorySource::Calculated => "calculated",
        }
    }
}

/// The chosen category of one row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Category {
    /// Income or expense account.
    pub ledger_account_id: String,
    /// What decided it.
    pub source: CategorySource,
    /// Rule behind it, if any.
    pub rule_id: Option<String>,
    /// `monthly` or `occasional`.
    pub frequency: String,
    /// Reason for a look by the user, or empty.
    pub review_reason: &'static str,
}

/// The parts of a row that rules look at, prepared once for speed.
#[derive(Clone, Debug)]
pub struct RuleInput<'a> {
    /// Account the row is on.
    pub account_id: &'a str,
    /// Pocket the row is on.
    pub number_id: &'a str,
    /// Bank's transaction type in lowercase.
    line_type: String,
    /// Description and note in lowercase.
    text: String,
    /// Note in lowercase.
    note: String,
    /// Amount.
    amount: Money,
}

impl<'a> RuleInput<'a> {
    /// Prepares a row.
    pub fn new(line: &'a StatementLine) -> RuleInput<'a> {
        RuleInput {
            account_id: &line.bank_account_id,
            number_id: &line.bank_account_number_id,
            line_type: line.line_type.to_lowercase(),
            text: format!("{} {}", line.description, line.note).to_lowercase(),
            note: line.note.to_lowercase(),
            amount: line.amount,
        }
    }

    /// Returns description and note in lowercase.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Returns the same row with only the user's note as text.
    ///
    /// Why: for a transfer to an own account the description names the account, not the purpose.
    pub fn only_note(&self) -> RuleInput<'a> {
        RuleInput { text: self.note.clone(), line_type: String::new(), ..self.clone() }
    }
}

/// A rule with its texts in lowercase and its links resolved.
struct PreparedRule<'a> {
    /// The rule.
    rule: &'a PostingRule,
    /// Keyword in lowercase.
    keyword: String,
    /// Note keyword in lowercase.
    note_keyword: String,
    /// Transaction type in lowercase.
    line_type: String,
    /// Type of the resulting account, for example `expense`.
    result_type: &'a str,
}

impl<'a> PreparedRule<'a> {
    /// Prepares a rule. `result_type` is the type of the account it leads to.
    fn new(rule: &'a PostingRule, result_type: &'a str) -> PreparedRule<'a> {
        PreparedRule { rule, keyword: rule.keyword.to_lowercase(), note_keyword: rule.note_keyword.to_lowercase(), line_type: rule.line_type.to_lowercase(), result_type }
    }
}

/// All active rules in the order they are tried.
pub struct RuleBook<'a> {
    /// The records.
    book: &'a Book,
    /// Rules of the user first, then by priority.
    rules: Vec<PreparedRule<'a>>,
    /// Corrections by row hash and twin number.
    overrides: HashMap<(&'a str, u32), &'a PostingOverride>,
    /// Smallest uncategorised amount that is worth a look.
    review_min_amount: Money,
}

impl<'a> RuleBook<'a> {
    /// Prepares the rules of a book.
    pub fn new(book: &'a Book) -> RuleBook<'a> {
        let types: HashMap<&str, &str> = book.ledger_accounts.iter().map(|ledger| (ledger.id.as_str(), ledger.account_type.as_str())).collect();
        let mut rules: Vec<PreparedRule<'a>> = book.posting_rules.iter().filter(|rule| rule.is_active)
            .map(|rule| PreparedRule::new(rule, types.get(rule.ledger_account_id.as_str()).copied().unwrap_or_default())).collect();
        rules.sort_by_key(|prepared| (prepared.rule.origin != "user", prepared.rule.priority));
        RuleBook {
            book,
            rules,
            overrides: book.posting_overrides.iter().map(|item| ((item.dedup_key.as_str(), item.occurrence), item)).collect(),
            review_min_amount: Money(book.setting_number("review_min_amount", 0) as i64),
        }
    }

    /// Finds the user's correction of a row.
    pub fn find_override(&self, line: &StatementLine) -> Option<&'a PostingOverride> {
        self.overrides.get(&(line.dedup_key.as_str(), line.occurrence)).copied()
    }

    /// Tells whether the user chose the category of a row for good.
    ///
    /// A provisional choice, made while a statement was missing, gives way to the real transfer.
    pub fn has_final_category(&self, line: &StatementLine) -> bool {
        self.find_override(line).is_some_and(|item| item.ledger_account_id.is_some() && !item.is_provisional)
    }

    /// Finds the user's correction of an entry the app computed, see [`calculated_key`].
    pub fn find_calculated_override(&self, key: &str, occurrence: u32) -> Option<&'a PostingOverride> {
        self.overrides.get(&(key, occurrence)).copied()
    }

    /// Finds a rule that says the money only moved, for example to a credit card or an investment.
    pub fn find_movement_rule(&self, input: &RuleInput<'_>) -> Option<&'a PostingRule> {
        self.find_rule(input, |prepared| matches!(prepared.result_type, "asset" | "liability"))
    }

    /// Tells whether the bank's own transaction type already settles the category, as for fees.
    pub fn is_settled_by_type(&self, input: &RuleInput<'_>) -> bool {
        self.find_rule(input, |prepared| !prepared.line_type.is_empty() && !prepared.rule.is_review_required && matches!(prepared.result_type, "income" | "expense")).is_some()
    }

    /// Chooses the category of a row. (FSD 4.2, `resolve_category`)
    ///
    /// Rules, the first that fits wins: correction, user rule, built-in rule, category of the
    /// pocket, and last the catch-all for spending or for incoming money.
    pub fn resolve_category(&self, line: &StatementLine, input: &RuleInput<'_>) -> Category {
        if let Some(category) = self.find_explanation(line, input, true) {
            return category;
        }
        let pocket_default = self.book.bank_account_numbers.iter().find(|number| number.id == input.number_id).and_then(|number| number.default_ledger_account_id.clone());
        if let Some(ledger_account_id) = pocket_default.filter(|_| input.amount < Money::ZERO) {
            return self.finish(ledger_account_id, CategorySource::PocketDefault, None, "", "");
        }
        let key = if input.amount < Money::ZERO { "other_expense" } else { "other_income" };
        let ledger_account_id = self.book.ledger_by_key(key).map(|ledger| ledger.id.clone()).unwrap_or_default();
        let is_large = input.amount.abs() >= self.review_min_amount;
        self.finish(ledger_account_id, CategorySource::Fallback, None, "", if is_large { "no_category" } else { "" })
    }

    /// Chooses a category only when a correction or a rule really explains the row.
    ///
    /// With `accepts_unclear` false, rules that ask for a look do not count as an explanation.
    pub fn find_explanation(&self, line: &StatementLine, input: &RuleInput<'_>, accepts_unclear: bool) -> Option<Category> {
        let correction = self.find_override(line);
        if let Some(item) = correction && let Some(ledger_account_id) = &item.ledger_account_id {
            return Some(self.finish(ledger_account_id.clone(), CategorySource::Override, None, &item.frequency, ""));
        }
        let rule = self.find_rule(input, |prepared| matches!(prepared.result_type, "income" | "expense") && (accepts_unclear || !prepared.rule.is_review_required))?;
        let source = if rule.origin == "user" { CategorySource::UserRule } else { CategorySource::DefaultRule };
        let unspecified = self.book.ledger_by_key("unspecified").map(|ledger| ledger.id.as_str());
        let reason = match (rule.is_review_required, unspecified == Some(rule.ledger_account_id.as_str())) {
            (false, _) => "",
            (true, true) => "unknown_purpose",
            (true, false) => "rule_requires_review",
        };
        let frequency = correction.map(|item| item.frequency.as_str()).filter(|text| !text.is_empty()).unwrap_or(&rule.frequency);
        Some(self.finish(rule.ledger_account_id.clone(), source, Some(rule.id.clone()), frequency, reason))
    }

    /// Finds the first rule that fits a row.
    fn find_rule(&self, input: &RuleInput<'_>, is_wanted: impl Fn(&PreparedRule<'a>) -> bool) -> Option<&'a PostingRule> {
        self.rules.iter().find(|prepared| is_wanted(prepared) && self.is_match(prepared, input)).map(|prepared| prepared.rule)
    }

    /// Checks every condition of a rule. Empty conditions always hold.
    ///
    /// Money coming in to a bank account is never a purchase, so expense rules are skipped there
    /// unless they ask for incoming money. On wallets and cards it is a refund. An amount without
    /// a sign fits both ways, because the direction is a condition of its own.
    fn is_match(&self, prepared: &PreparedRule<'_>, input: &RuleInput<'_>) -> bool {
        let rule = prepared.rule;
        let is_incoming = input.amount > Money::ZERO;
        let account = self.book.account(input.account_id);
        let is_bank_account = account.is_some_and(|account| account.kind == AccountKind::Bank);
        if (rule.direction == "in" && !is_incoming) || (rule.direction == "out" && is_incoming) {
            return false;
        }
        if prepared.result_type == "expense" && is_incoming && is_bank_account && rule.direction != "in" {
            return false;
        }
        (prepared.line_type.is_empty() || input.line_type.starts_with(&prepared.line_type))
            && rule.amount.is_none_or(|amount| amount == input.amount || (amount > Money::ZERO && amount == input.amount.abs()))
            && rule.bank_account_number_id.as_ref().is_none_or(|id| id == input.number_id)
            && (prepared.note_keyword.is_empty() || has_keyword(&input.note, &prepared.note_keyword, &rule.match_type))
            && (prepared.keyword.is_empty() || has_keyword(&input.text, &prepared.keyword, &rule.match_type))
            && rule.bank_id.as_ref().is_none_or(|id| account.is_some_and(|account| is_same_bank_type(self.book, account, id)))
    }

    /// Completes a category with its frequency.
    fn finish(&self, ledger_account_id: String, source: CategorySource, rule_id: Option<String>, frequency: &str, review_reason: &'static str) -> Category {
        let own = self.book.ledger_accounts.iter().find(|ledger| ledger.id == ledger_account_id).map(|ledger| ledger.frequency.as_str()).unwrap_or_default();
        Category { ledger_account_id, source, rule_id, frequency: if frequency.is_empty() { own } else { frequency }.to_string(), review_reason }
    }
}

/// Lists the statement rows whose conditions a rule meets, whether or not another rule wins. (FSD 2.5)
pub fn find_matching_lines<'a>(book: &'a Book, rule: &'a PostingRule) -> Vec<&'a StatementLine> {
    let result_type = book.ledger_accounts.iter().find(|ledger| ledger.id == rule.ledger_account_id).map_or("", |ledger| ledger.account_type.as_str());
    let (prepared, rules) = (PreparedRule::new(rule, result_type), RuleBook::new(book));
    book.statement_lines.iter().filter(|line| rules.is_match(&prepared, &RuleInput::new(line))).collect()
}

/// Builds the key under which a computed entry can be corrected.
///
/// Why: computed entries have no statement row, and they get new ids at every rebuild. Their
/// text key, account, pocket number and day stay the same. The number is used instead of the id of
/// the pocket, because merging accounts gives pockets new ids.
pub fn calculated_key(book: &Book, text: &str, account_id: &str, number_id: Option<&str>, date: model::Date) -> String {
    let number = book.bank_account_numbers.iter().find(|number| Some(number.id.as_str()) == number_id).map_or("", |number| number.number.as_str());
    format!("{text}|{account_id}|{number}|{date}")
}

/// Looks for a keyword. Both texts are lowercase already.
///
/// Rules: `contains` fits anywhere, `prefix` at the start of a word, `word` only as a whole word.
pub fn has_keyword(text: &str, keyword: &str, match_type: &str) -> bool {
    if match_type == "contains" {
        return text.contains(keyword);
    }
    let is_letter = |letter: Option<char>| letter.is_some_and(|letter| letter.is_ascii_alphanumeric());
    text.match_indices(keyword).any(|(start, found)| {
        let starts_word = !is_letter(text[..start].chars().next_back());
        let ends_word = !is_letter(text[start + found.len()..].chars().next());
        starts_word && (match_type != "word" || ends_word)
    })
}

#[cfg(test)]
mod tests {
    use super::has_keyword;

    /// The three ways of matching differ exactly at word borders.
    #[test]
    fn respects_word_borders() {
        assert!(has_keyword("beli di alfamart", "alfa", "prefix"));
        assert!(!has_keyword("beli di alfamart", "alfa", "word"));
        assert!(!has_keyword("solaris", "ari", "prefix"));
        assert!(has_keyword("solaris", "ari", "contains"));
        assert!(has_keyword("makan es, teh", "es", "word"));
    }
}

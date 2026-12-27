//! Feature 8.2, page "Arus uang": where money came from, which accounts it passed, and where it went.
//!
//! Boundary: only adds up journal entries. The picture itself is drawn by the screen.

use crate::posting::UNTRACKED_KEY;
use crate::reports::{Posting, Reports};
use model::{AccountKind, Book, Money};
use std::collections::{BTreeMap, HashMap};

/// A place money comes from or goes to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FlowNode {
    /// An income category, by its id.
    Income(String),
    /// A bank, wallet or card, by the id of the account.
    Account(String),
    /// An investment or a thing of value, by the id of the account.
    Investment(String),
    /// A group of spending, by its key.
    Expense(String),
    /// Own accounts whose statement is missing.
    Untracked,
}

/// Money that went from one place to another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowLink {
    /// Where it came from.
    pub from: FlowNode,
    /// Where it went.
    pub to: FlowNode,
    /// How much.
    pub amount: Money,
}

/// All movements of a period.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MoneyFlow {
    /// Income into accounts and spending out of them, largest first. Refunds are taken off.
    pub links: Vec<FlowLink>,
    /// Moves between own accounts, largest first. Each direction counts on its own.
    pub moves: Vec<FlowLink>,
}

/// Adds up who paid whom in some months. (FSD 8.2, `money_flow_links`)
///
/// Rules: every entry leads from its credit side to its debit side. Entries with several lines
/// are split in proportion. Balances that only start an account or correct one are no movement.
/// For one member, the half of an entry that belongs to somebody else is left out.
pub fn build_money_flow(book: &Book, reports: &Reports<'_>, periods: &[String]) -> MoneyFlow {
    let mut entries: BTreeMap<&str, Vec<(FlowNode, Money)>> = BTreeMap::new();
    for posting in reports.postings.iter().filter(|posting| periods.contains(&posting.entry.period)) {
        if let Some(node) = find_node(book, posting) {
            entries.entry(&posting.entry.id).or_default().push((node, posting.line.change()));
        }
    }
    let mut sums: HashMap<(FlowNode, FlowNode), Money> = HashMap::new();
    for lines in entries.into_values() {
        for (from, to, amount) in pair_lines(&lines) {
            *sums.entry((from, to)).or_default() += amount;
        }
    }
    let is_own = |node: &FlowNode| matches!(node, FlowNode::Account(_));
    let mut flow = MoneyFlow::default();
    for ((from, to), amount) in &sums {
        if is_own(from) && is_own(to) {
            flow.moves.push(FlowLink { from: from.clone(), to: to.clone(), amount: *amount });
            continue;
        }
        // A refund runs the other way and makes the purchase smaller.
        let net = *amount - sums.get(&(to.clone(), from.clone())).copied().unwrap_or_default();
        if net > Money::ZERO {
            flow.links.push(FlowLink { from: from.clone(), to: to.clone(), amount: net });
        }
    }
    for links in [&mut flow.links, &mut flow.moves] {
        links.sort_by(|a, b| b.amount.cmp(&a.amount).then_with(|| (&a.from, &a.to).cmp(&(&b.from, &b.to))));
    }
    flow
}

/// Finds the place a journal line stands for, or nothing for corrections of balances.
fn find_node(book: &Book, posting: &Posting<'_>) -> Option<FlowNode> {
    match posting.ledger.account_type.as_str() {
        "income" => Some(FlowNode::Income(posting.ledger.id.clone())),
        "expense" => Some(FlowNode::Expense(crate::dashboard::group_key(posting.ledger).to_string())),
        "asset" | "liability" if posting.group == UNTRACKED_KEY => Some(FlowNode::Untracked),
        "asset" | "liability" => {
            let account = book.account(posting.line.bank_account_id.as_ref()?)?;
            let is_investment = matches!(account.kind, AccountKind::Investment | AccountKind::Valuable);
            Some(if is_investment { FlowNode::Investment(account.id.clone()) } else { FlowNode::Account(account.id.clone()) })
        }
        _ => None,
    }
}

/// Connects the credit lines of one entry with its debit lines, in proportion.
///
/// Moves inside one account, as between pockets, are left out.
fn pair_lines(lines: &[(FlowNode, Money)]) -> Vec<(FlowNode, FlowNode, Money)> {
    let credits: Vec<(&FlowNode, i64)> = lines.iter().filter(|(_, change)| *change < Money::ZERO).map(|(node, change)| (node, -change.0)).collect();
    let debits: Vec<(&FlowNode, i64)> = lines.iter().filter(|(_, change)| *change > Money::ZERO).map(|(node, change)| (node, change.0)).collect();
    let total = credits.iter().map(|(_, amount)| amount).sum::<i64>().max(debits.iter().map(|(_, amount)| amount).sum());
    let mut pairs = Vec::new();
    for (from, credit) in &credits {
        for (to, debit) in debits.iter().filter(|(to, _)| to != from) {
            let amount = i128::from(*credit) * i128::from(*debit) / i128::from(total);
            pairs.push(((*from).clone(), (*to).clone(), Money(amount as i64)));
        }
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One payment for two purposes is split, and a move inside an account is none.
    #[test]
    fn splits_entries_in_proportion() {
        let (bank, food, fee) = (FlowNode::Account("a".into()), FlowNode::Expense("food".into()), FlowNode::Expense("fee".into()));
        let pairs = pair_lines(&[(bank.clone(), Money(-1000)), (food.clone(), Money(900)), (fee.clone(), Money(100))]);
        assert_eq!(pairs, [(bank.clone(), food, Money(900)), (bank.clone(), fee, Money(100))]);
        assert_eq!(pair_lines(&[(bank.clone(), Money(-5)), (bank, Money(5))]), []);
    }
}

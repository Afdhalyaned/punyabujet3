//! Checks bookkeeping and reports with made-up statements. No real name or number appears here.

mod support;

use infrastructure::{BuiltInDefaults, RealSystem};
use infrastructure::master_excel::{read_master_sheet, write_master_sheet};
use logic::categories::{CategoryDraft, delete_category, find_category, find_category_by_name, merge_categories, save_category, set_category_active};
use logic::completeness::{MonthState, build_coverage};
use logic::dashboard::{build_dashboard, save_budget};
use logic::corrections::{Correction, RuleDraft, clear_overrides, count_rule_matches, create_rule, save_overrides};
use logic::imports::{AccountRow, BalanceRow, IncomeRow, MasterSheet, RuleRow, export_master_data, import_master_data};
use logic::ports::{ProfileStore, System};
use logic::posting::rebuild_journals;
use logic::reports::{CashFlow, Reports};
use logic::review::{classify_untracked, list_review_groups, list_untracked_accounts, register_own_account};
use logic::rule_list::{delete_rule, list_changed_default_rules, list_default_rules, list_user_rules, move_rule, reset_default_rules, save_rule, set_rule_active};
use logic::transactions::{Transaction, TransactionFilter, TransactionKind, list_transactions, search_transactions, sum_transactions};
use logic::upload::UploadedFile;
use model::{AccountKind, Book, Date, Money, PostingOverride, PostingRule, ReaderKind, RecurringIncome, StatementBalance};
use support::*;

/// Every sample of December 2026.
const FILES: [&str; 6] = ["jago_pocket_full.pdf", "jago_monthly_two_pockets.pdf", "mandiri_savings.pdf", "mandiri_credit_card.pdf", "gopay.pdf", "bibit.pdf"];

/// Uploads all samples and builds the journal.
fn sample_book() -> Book {
    let (mut book, _, _) = upload(&empty_book(), reader(), sample_files(&FILES), false);
    rebuild_journals(&mut book, &RealSystem);
    book
}

/// Returns a day of December 2026.
fn december(day: u8) -> Date {
    Date::new(2026, 12, day).unwrap()
}

/// Fails when any check of FSD 7.5 fails, for the family and for each member.
fn assert_reports_fit(book: &Book) {
    for member in std::iter::once(None).chain(book.members.iter().map(|member| Some(member.id.as_str()))) {
        for day in [december(10), december(31)] {
            assert_eq!(Reports::new(book, member).run_checks(december(1), day), [], "member {member:?} on {day}");
        }
    }
}

/// Adds up one category of November, which the card bill reaches into, and December.
fn category(book: &Book, name: &str) -> Money {
    let report = Reports::new(book, None).build_income_expense(Date::new(2026, 11, 1).unwrap(), december(31));
    report.income.iter().chain(&report.expense).find(|row| row.name == name).map(|row| row.amount).unwrap_or_default()
}

/// FSD 7.5: the four checks hold for the samples.
#[test]
fn all_checks_hold() {
    let book = sample_book();
    assert_reports_fit(&book);
    let linked: std::collections::HashSet<_> = book.journal_entry_sources.iter().map(|source| &source.statement_line_id).collect();
    let investment = book.bank_accounts.iter().find(|account| account.kind == AccountKind::Investment).unwrap();
    let expected = book.statement_lines.iter().filter(|line| line.bank_account_id != investment.id).count();
    assert_eq!(linked.len(), expected, "every row outside the investment account is posted");
}

/// FSD 4.2: built-in rules find common merchants, the note included.
#[test]
fn finds_categories_of_common_merchants() {
    let book = sample_book();
    assert_eq!(category(&book, "Sekolah"), Money::from_units(1_500_000));
    assert_eq!(category(&book, "Listrik, pulsa, wifi"), Money::from_units(350_000));
    assert_eq!(category(&book, "Belanja dapur"), Money::from_units(85_500 + 412_300));
    assert_eq!(category(&book, "Langganan digital"), Money::from_units(186_000));
}

/// FSD 2.3 and 4.3: a transfer to the own name at a new bank creates that account and is not spent.
#[test]
fn transfers_reveal_accounts_without_statements() {
    let book = sample_book();
    let bca = book.bank_accounts.iter().find(|account| account.name == "BCA").expect("the account appears by itself");
    assert_eq!(book.member(bca.member_id.as_ref().unwrap()).unwrap().display_name, "Dinda Prameswa");
    assert!(!bca.is_required);
    let summary = Reports::new(&book, None).build_asset_summary(december(31));
    let untracked = summary.assets.iter().find(|group| group.key == "untracked_transfer").unwrap();
    assert!(untracked.items.iter().any(|item| item.name == "BCA" && item.amount == Money::from_units(1_000_000)));

    // Its statement arrives in the Excel template, under a slightly longer name.
    let (mut book, _, _) = upload(&book, reader(), sample_files(&["excel_template.xlsx"]), false);
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!(book.bank_accounts.iter().filter(|account| account.name.starts_with("BCA")).count(), 1);
    let summary = Reports::new(&book, None).build_asset_summary(december(31));
    let is_left = summary.assets.iter().filter(|group| group.key == "untracked_transfer").flat_map(|group| &group.items).any(|item| item.name == "BCA");
    assert!(!is_left, "both sides of the transfer are known now");
    assert_reports_fit(&book);
}

/// FSD 4.3: pocket movements and card payments are neither income nor expense.
#[test]
fn own_movements_are_not_spending() {
    let book = sample_book();
    let moved = book.journal_entries.iter().filter(|entry| entry.category_source == "matched_transfer").count();
    assert!(moved >= 1, "the two pockets are paired");
    let flow = Reports::new(&book, None).build_cash_flow(december(1), december(31));
    assert!(flow.operating.iter().all(|item| item.name != "Belanja"), "pocket names never show up as spending");
    assert_eq!(flow.closing_cash, flow.opening_cash + CashFlow::sum(&flow.operating) + CashFlow::sum(&flow.investing) + CashFlow::sum(&flow.financing) + flow.added_opening_balance);
}

/// FSD 4.1: a payment for another month waits as a prepayment and counts in that month.
#[test]
fn splits_a_payment_for_another_month() {
    let mut book = sample_book();
    let line = book.statement_lines.iter().find(|line| line.description.starts_with("SPP TK")).unwrap().clone();
    book.posting_overrides.push(PostingOverride { id: RealSystem.new_id(), dedup_key: line.dedup_key, occurrence: line.occurrence, period: "2027-01".into(), ..PostingOverride::default() });
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!(category(&book, "Sekolah"), Money::ZERO);
    let summary = Reports::new(&book, None).build_asset_summary(december(31));
    assert_eq!(summary.assets.iter().find(|group| group.key == "prepaid").unwrap().amount, Money::from_units(1_500_000));
    let january = Date::new(2027, 1, 1).unwrap();
    assert_eq!(Reports::new(&book, None).build_income_expense(january, january.last_of_month()).total_expense, Money::from_units(1_500_000));
    assert_reports_fit(&book);
}

/// FSD 2.6: rules, balances and salaries come in through Excel, and a second import changes nothing.
#[test]
fn master_data_travels_through_excel() {
    let mut book = sample_book();
    let account = |owner: &str, bank: &str, kind, number: &str| AccountRow { owner: owner.into(), bank: bank.into(), kind: Some(kind), account_name: bank.into(), number: number.into(), ..AccountRow::default() };
    let balance = |name: &str, date, units| (0, BalanceRow { owner: "Dinda Prameswa".into(), account_name: name.into(), date: Some(date), balance: Some(Money::from_units(units)) });
    let sheet = MasterSheet {
        accounts: vec![(2, AccountRow { has_estimated_spending: true, ..account("Dinda Prameswa", "Bank Contoh", AccountKind::Bank, "0011223344") }), (3, account("Dinda Prameswa", "Emas", AccountKind::Valuable, ""))],
        rules: vec![(2, RuleRow { keyword: "pelita".into(), match_type: "word".into(), category: "Sekolah".into(), ..RuleRow::default() }), (3, RuleRow { keyword: "xyz".into(), category: "Tidak ada".into(), ..RuleRow::default() })],
        balances: vec![balance("Bank Contoh", december(31), 3_000_000), balance("Emas", december(1), 4_000_000), balance("Emas", december(31), 4_500_000)],
        incomes: vec![(2, IncomeRow { owner: "Dinda Prameswa".into(), account_name: "Bank Contoh".into(), category: "Gaji".into(), effective_from: Some(december(1)), amount: Some(Money::from_units(5_000_000)) })],
        ..MasterSheet::default()
    };
    let sheet = read_master_sheet(&write_master_sheet(&sheet).unwrap()).unwrap();
    let report = import_master_data(&mut book, &RealSystem, &sheet);
    assert_eq!(report.problems.iter().map(|problem| (problem.sheet, problem.row, problem.code)).collect::<Vec<_>>(), [("rules", 3, "category_not_found")]);
    let before = category(&sample_book(), "Gaji");
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!(category(&book, "Gaji") - before, Money::from_units(5_000_000));
    assert_eq!(category(&book, "Pengeluaran perkiraan"), Money::from_units(2_000_000), "5 million came in, 3 million are left");
    assert_eq!(category(&book, "Sekolah"), Money::from_units(1_500_000 + 240_000));
    let change = Reports::new(&book, None).build_net_worth_change(december(1), december(31)).total;
    assert_eq!((change.added_opening_balance, change.investment_gain), (Money::from_units(4_000_000), Money::from_units(500_000)));
    assert_reports_fit(&book);

    // Computed entries can be corrected like any other.
    let salary = find(&book, "calculated.recurring_income");
    save_overrides(&mut book, &RealSystem, &[(salary.key, salary.occurrence)], &Correction { note: Some("Bulan pertama".into()), ..Correction::default() }).unwrap();
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!(find(&book, "calculated.recurring_income").note, "Bulan pertama");
    assert!(find(&book, "calculated.recurring_income").is_corrected);

    let exported = read_master_sheet(&write_master_sheet(&export_master_data(&book)).unwrap()).unwrap();
    import_master_data(&mut book, &RealSystem, &exported);
    let again = import_master_data(&mut book, &RealSystem, &exported);
    assert!(again.problems.is_empty() && again.counts.iter().all(|(_, count)| count.added + count.updated == 0), "{again:?}");
}

/// FSD 4.1: rebuilding twice gives the same journal, and entries of the user stay.
#[test]
fn rebuilding_is_repeatable() {
    let mut book = sample_book();
    let totals = |book: &Book| Reports::new(book, None).build_asset_summary(december(31));
    let (before, count) = (totals(&book), book.journal_entries.len());
    let own = model::JournalEntry { id: "own".into(), posted_by: "user".into(), ..book.journal_entries[0].clone() };
    book.journal_entries.push(own);
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!((totals(&book), book.journal_entries.len()), (before, count + 1));
}

/// Finds one transaction by the start of its description.
fn find(book: &Book, start: &str) -> Transaction {
    list_transactions(book).into_iter().find(|row| row.description.starts_with(start)).unwrap_or_else(|| panic!("no transaction {start}"))
}

/// FSD 5.1: every row is listed once, totals equal the report, and filters narrow the list.
#[test]
fn lists_and_filters_transactions() {
    let book = sample_book();
    let rows = list_transactions(&book);
    let keys: std::collections::HashSet<_> = rows.iter().map(|row| (&row.key, row.occurrence)).collect();
    assert_eq!(keys.len(), rows.len(), "no transaction shows up twice");
    let report = Reports::new(&book, None).build_income_expense(Date::new(2025, 1, 1).unwrap(), Date::new(2027, 12, 31).unwrap());
    let totals = sum_transactions(&rows);
    assert_eq!(totals.total_in - totals.total_out, report.total_income - report.total_expense);
    let search = |filter: TransactionFilter| search_transactions(rows.clone(), &filter);
    assert!(search(TransactionFilter { text: "spp tk".into(), ..TransactionFilter::default() }).iter().all(|row| row.category_name == "Sekolah"));
    assert_eq!(search(TransactionFilter { text: "Rp1.500.000".into(), ..TransactionFilter::default() }).iter().filter(|row| row.description.starts_with("SPP TK")).count(), 1);
    let big = search(TransactionFilter { min_amount: Some(Money::from_units(1_000_000)), kind: "expense".into(), ..TransactionFilter::default() });
    assert!(!big.is_empty() && big.iter().all(|row| row.amount.abs() >= Money::from_units(1_000_000) && row.kind == TransactionKind::Expense));
    let by_kind: usize = TransactionKind::ALL.iter().map(|kind| search(TransactionFilter { kind: kind.as_str().into(), ..TransactionFilter::default() }).len()).sum();
    assert_eq!(by_kind, rows.len());
}

/// FSD 5.2: a correction moves the amount, survives Excel, and can be taken back.
#[test]
fn corrections_can_be_made_moved_and_removed() {
    let mut book = sample_book();
    let before = list_transactions(&book);
    let row = find(&book, "SPP TK");
    let ledger = |book: &Book, name: &str| book.ledger_accounts.iter().find(|ledger| ledger.name == name).unwrap().id.clone();
    let keys = [(row.key.clone(), row.occurrence)];
    let correction = Correction { category_id: Some(ledger(&book, "Belanja dapur")), period: Some("2027-01".into()), note: Some("Catatan sendiri".into()), frequency: Some("monthly".into()) };
    save_overrides(&mut book, &RealSystem, &keys, &correction).unwrap();
    rebuild_journals(&mut book, &RealSystem);
    let changed = find(&book, "SPP TK");
    assert_eq!((changed.category_name.as_str(), changed.period.as_str(), changed.note.as_str(), changed.is_corrected), ("Belanja dapur", "2027-01", "Catatan sendiri", true));
    assert_eq!(list_transactions(&book).len(), before.len(), "a payment for another month stays one transaction");
    assert_reports_fit(&book);

    // The same correction arrives through Excel in a fresh profile.
    let sheet = read_master_sheet(&write_master_sheet(&export_master_data(&book)).unwrap()).unwrap();
    assert_eq!(sheet.corrections.len(), 1);
    let mut fresh = sample_book();
    assert_eq!(import_master_data(&mut empty_book(), &RealSystem, &sheet).problems.last().unwrap().code, "transaction_not_found");
    assert!(import_master_data(&mut fresh, &RealSystem, &sheet).problems.is_empty());
    assert_eq!(import_master_data(&mut fresh, &RealSystem, &sheet).counts.last().unwrap().1.updated, 0);
    rebuild_journals(&mut fresh, &RealSystem);
    assert_eq!(find(&fresh, "SPP TK").category_name, "Belanja dapur");

    clear_overrides(&mut book, &RealSystem, &keys);
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!(list_transactions(&book), before);
    assert_eq!(save_overrides(&mut book, &RealSystem, &[], &Correction::default()).unwrap_err().code, "nothing_selected");
    assert_eq!(save_overrides(&mut book, &RealSystem, &keys, &Correction { category_id: Some("unknown".into()), ..Correction::default() }).unwrap_err().code, "category_not_found");
}

/// FSD 5.2: a rule made from a correction also decides similar transactions, and wins over built-in ones.
#[test]
fn corrections_become_rules() {
    let mut book = sample_book();
    let category_id = book.ledger_accounts.iter().find(|ledger| ledger.name == "Belanja dapur").unwrap().id.clone();
    let draft = RuleDraft { keyword: "spp tk".into(), direction: "out".into(), category_id };
    assert_eq!(count_rule_matches(&book, &draft), 1);
    assert_eq!(create_rule(&mut book, &RealSystem, &RuleDraft { keyword: "ab".into(), ..draft.clone() }).unwrap_err().code, "keyword_too_short");
    let count = book.posting_rules.len();
    create_rule(&mut book, &RealSystem, &draft).unwrap();
    create_rule(&mut book, &RealSystem, &draft).unwrap();
    assert_eq!(book.posting_rules.len(), count + 1, "the same rule is not kept twice");
    rebuild_journals(&mut book, &RealSystem);
    let row = find(&book, "SPP TK");
    assert_eq!((row.category_name.as_str(), row.source.as_str()), ("Belanja dapur", "user_rule"));
}

/// FSD 6.1 and 6.2: answers empty the review box, and transfers without a statement can become spending.
#[test]
fn review_box_can_be_emptied() {
    let mut book = sample_book();
    let rows = list_transactions(&book);
    let groups = list_review_groups(&rows);
    assert_eq!(groups.iter().map(|group| group.keys.len()).sum::<usize>(), book.journal_entries.iter().filter(|entry| entry.status == "needs_review").count());
    assert!(groups.is_sorted_by_key(|group| -group.total_amount));
    for group in &groups {
        save_overrides(&mut book, &RealSystem, &group.keys, &Correction::default()).unwrap();
    }
    rebuild_journals(&mut book, &RealSystem);
    let rows = list_transactions(&book);
    assert!(list_review_groups(&rows).is_empty(), "{:?}", list_review_groups(&rows));

    let untracked = list_untracked_accounts(&book, &rows);
    assert_eq!(untracked.len(), 1, "answered transfers are not asked again: {untracked:?}");
    let account = untracked.iter().find(|item| book.account(&item.account_id).unwrap().name == "BCA").unwrap();
    assert_eq!(account.amount, Money::from_units(1_000_000));
    let category_id = book.ledger_accounts.iter().find(|ledger| ledger.name == "Sekolah").unwrap().id.clone();
    classify_untracked(&mut book, &RealSystem, &rows, &account.account_id, &category_id).unwrap();
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!(category(&book, "Sekolah"), Money::from_units(2_500_000));
    assert!(!list_untracked_accounts(&book, &list_transactions(&book)).iter().any(|item| item.account_id == account.account_id));
    assert_reports_fit(&book);

    let member = book.members[0].id.clone();
    register_own_account(&mut book, &RealSystem, "99-88-77-66", "", &member, "Bank Contoh").unwrap();
    assert_eq!(register_own_account(&mut book, &RealSystem, "123", "", &member, "Bank Contoh").unwrap_err().code, "number_too_short");
    assert!(book.bank_account_numbers.iter().any(|number| number.number == "99887766"));
}

/// Uploads template files and builds the journal.
fn add_templates(book: &Book, files: Vec<Vec<u8>>) -> Book {
    let files = files.into_iter().enumerate().map(|(index, content)| logic::upload::UploadedFile { name: format!("{index}.xlsx"), content }).collect();
    let (mut book, _, _) = upload(book, reader(), files, false);
    rebuild_journals(&mut book, &RealSystem);
    book
}

/// Returns income and spending of the whole list.
fn totals(book: &Book) -> (Money, Money) {
    let totals = sum_transactions(&list_transactions(book));
    (totals.total_in, totals.total_out)
}

/// FSD 3.3: "BCA Bisnis" is not "BCA", but "BCA Raka" is Raka's BCA.
#[test]
fn template_accounts_are_told_apart() {
    let names = |book: &Book| book.bank_accounts.iter().map(|account| account.name.clone()).collect::<Vec<_>>();
    let row = [(Some(december(3)), "Kopi", -20_000)];
    let file = |label: &str, text| template(label, "Raka Pratama", [None, None], &[(row[0].0, text, row[0].2)]);
    let book = add_templates(&empty_book(), vec![file("BCA", "Satu"), file("BCA Bisnis", "Dua")]);
    assert_eq!(names(&book), ["BCA", "BCA Bisnis"]);
    let book = add_templates(&empty_book(), vec![file("BCA", "Satu"), file("BCA Raka", "Dua")]);
    assert_eq!(names(&book), ["BCA"]);
}

/// FSD 2.2: a shared first name does not make two people one, and names can be taken apart again.
#[test]
fn relatives_with_one_first_name_stay_apart() {
    let mut book = empty_book();
    for name in ["Raka", "Raka Junior", "Raka Senior"] {
        logic::masters::ensure_member(&mut book, &RealSystem, name);
    }
    assert_eq!(book.members.iter().map(|member| member.display_name.as_str()).collect::<Vec<_>>(), ["Raka Junior", "Raka Senior"]);
    let junior = book.members[0].id.clone();
    logic::masters::split_member(&mut book, &RealSystem, &junior, "Raka", &[]).unwrap();
    assert_eq!(book.members.len(), 3);
    assert_eq!(logic::masters::split_member(&mut book, &RealSystem, &junior, "Raka Junior", &[]).unwrap_err().code, "only_name");
}

/// FSD 4.3: a transfer between two accounts from the template is neither income nor spending.
#[test]
fn template_transfers_are_paired() {
    let file = |label, text, amount| template(label, "Raka Pratama", [None, None], &[(Some(december(5)), text, amount)]);
    let book = add_templates(&empty_book(), vec![file("BCA", "Transfer RAKA PRATAMA BNI", -500_000), file("BNI", "Transfer dari RAKA PRATAMA BCA", 500_000)]);
    let rows = list_transactions(&book);
    assert_eq!((rows.len(), rows[0].kind), (1, TransactionKind::Transfer));
    assert_eq!(totals(&book), (Money::ZERO, Money::ZERO));
}

/// FSD 4.3 and 6.2: "no statement" gives way once the statement turns up. A real correction stays.
#[test]
fn provisional_answers_give_way_to_the_statement() {
    let mut book = sample_book();
    let before = totals(&book);
    let bca = book.bank_accounts.iter().find(|account| account.name == "BCA").unwrap().id.clone();
    let groceries = book.ledger_accounts.iter().find(|ledger| ledger.name == "Belanja dapur").unwrap().id.clone();
    let rows = list_transactions(&book);
    classify_untracked(&mut book, &RealSystem, &rows, &bca, &groceries).unwrap();
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!(totals(&book).1, before.1 + Money::from_units(1_000_000));
    let (mut late, _, _) = upload(&book, reader(), sample_files(&["excel_template.xlsx"]), false);
    rebuild_journals(&mut late, &RealSystem);
    assert_eq!(totals(&late), (before.0, before.1 + Money::from_units(350_000)), "the transfer is paired again");
    assert_reports_fit(&late);

    // The user takes the pair apart on purpose.
    let pair = list_transactions(&late).into_iter().find(|row| row.source == "matched_transfer" && row.amount == Money::from_units(1_000_000)).unwrap();
    save_overrides(&mut late, &RealSystem, &[(pair.key.clone(), pair.occurrence)], &Correction { category_id: Some(groceries), ..Correction::default() }).unwrap();
    rebuild_journals(&mut late, &RealSystem);
    let row = list_transactions(&late).into_iter().find(|row| row.key == pair.key).unwrap();
    assert_eq!((row.kind, row.category_name.as_str()), (TransactionKind::Expense, "Belanja dapur"));
    assert_reports_fit(&late);
}

/// FSD 6.2: a wallet number the user registers counts at once, and is never recorded twice.
#[test]
fn registered_wallets_are_own_accounts() {
    let mut book = add_templates(&empty_book(), vec![template("BNI", "Raka Pratama", [None, None], &[(Some(december(5)), "KIRIM KE 081234567890 BUDI", -800_000)])]);
    let member = book.members[0].id.clone();
    assert_eq!(totals(&book).1, Money::from_units(800_000));
    register_own_account(&mut book, &RealSystem, "081234567890", "", &member, "DANA").unwrap();
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!(totals(&book).1, Money::ZERO);
    assert!(list_review_groups(&list_transactions(&book)).is_empty());
    assert_eq!(register_own_account(&mut book, &RealSystem, "081234567890", "", &member, "DANA").unwrap_err().code, "number_known");
}

/// FSD 2.6: amounts of rules need no sign, short keywords and names of other people are refused,
/// and a second import leaves twins alone.
#[test]
fn imports_do_no_harm() {
    let mut book = sample_book();
    let hobby = book.ledger_accounts.iter().find(|ledger| ledger.name == "Hiburan").unwrap().id.clone();
    let twins: Vec<_> = list_transactions(&book).into_iter().filter(|row| row.description == "KOPI SENJA REF 0001").collect();
    let second = twins.iter().find(|row| row.occurrence == 2).or(twins.last()).unwrap();
    save_overrides(&mut book, &RealSystem, &[(second.key.clone(), second.occurrence)], &Correction { category_id: Some(hobby), ..Correction::default() }).unwrap();
    let mut sheet = read_master_sheet(&write_master_sheet(&export_master_data(&book)).unwrap()).unwrap();
    let count = book.posting_overrides.len();
    import_master_data(&mut book, &RealSystem, &sheet);
    assert_eq!(book.posting_overrides.len(), count, "the other twin stays as it was");

    let owner = book.members[0].clone();
    let printed = book.member_aliases.iter().find(|alias| alias.member_id == owner.id).unwrap().printed_name.clone();
    sheet.members.push((9, logic::imports::MemberRow { name: "Orang Lain".into(), printed_names: vec![printed] }));
    let rule = |keyword: &str, amount| RuleRow { keyword: keyword.into(), direction: "out".into(), match_type: "prefix".into(), category: "Donasi dan hadiah".into(), amount, ..RuleRow::default() };
    sheet.rules = vec![(2, rule("ab", None)), (3, rule("spp tk", Some(Money::from_units(1_500_000))))];
    let codes: Vec<_> = import_master_data(&mut book, &RealSystem, &sheet).problems.iter().map(|problem| problem.code).collect();
    assert_eq!(codes, ["printed_name_taken", "keyword_too_short"]);
    assert_eq!(book.member(&owner.id).unwrap().display_name, owner.display_name);
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!(find(&book, "SPP TK").category_name, "Donasi dan hadiah");
}

/// FSD 5.2: the bank's own note can be removed.
#[test]
fn bank_notes_can_be_removed() {
    let mut book = sample_book();
    let row = find(&book, "SPP TK");
    assert!(!row.note.is_empty());
    save_overrides(&mut book, &RealSystem, &[(row.key, row.occurrence)], &Correction { note: Some(String::new()), ..Correction::default() }).unwrap();
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!(find(&book, "SPP TK").note, "");
}

/// Finds a category id by its name.
fn category_id(book: &Book, name: &str) -> String {
    find_category_by_name(book, name).unwrap()
}

/// Names of the categories that hold money, for comparing two books.
fn category_totals(book: &Book) -> Vec<(String, Money)> {
    let report = Reports::new(book, None).build_income_expense(Date::new(2026, 11, 1).unwrap(), december(31));
    let mut totals: Vec<_> = report.income.iter().chain(&report.expense).map(|row| (row.name.clone(), row.amount)).collect();
    totals.sort();
    totals
}

/// FSD 2.5: joining moves money, rules and corrections, and keeps every total.
#[test]
fn joins_categories() {
    let mut book = sample_book();
    let (source, target) = (category_id(&book, "Makan dan jajan"), category_id(&book, "Belanja dapur"));
    let row = list_transactions(&book).into_iter().find(|row| row.category_name == "Transport dan kendaraan").unwrap();
    save_overrides(&mut book, &RealSystem, &[(row.key.clone(), row.occurrence)], &Correction { category_id: Some(source.clone()), ..Correction::default() }).unwrap();
    rebuild_journals(&mut book, &RealSystem);
    let expected = category(&book, "Makan dan jajan") + category(&book, "Belanja dapur");
    assert!(category(&book, "Makan dan jajan") > Money::ZERO);
    merge_categories(&mut book, &RealSystem, &source, &target).unwrap();
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!((category(&book, "Belanja dapur"), category(&book, "Makan dan jajan")), (expected, Money::ZERO));
    assert_reports_fit(&book);
    // Joined into one further down the list, it can still be stored.
    let mut later = sample_book();
    let (from, to) = (category_id(&later, "Belanja dapur"), category_id(&later, "Pajak"));
    merge_categories(&mut later, &RealSystem, &from, &to).unwrap();
    rebuild_journals(&mut later, &RealSystem);
    let (store, folder) = temporary_store("joined");
    store.create("joined", &later).unwrap();
    assert_eq!(store.load("joined").unwrap(), later);
    std::fs::remove_dir_all(folder).unwrap();
    // An older Excel file still names the old category.
    assert_eq!(category_id(&book, "Makan dan jajan"), target);
    assert_eq!(merge_categories(&mut book, &RealSystem, &source, &target).unwrap_err().code, "category_not_found");
    assert_eq!(merge_categories(&mut book, &RealSystem, &target, &category_id(&sample_book(), "Gaji")).unwrap_err().code, "category_not_found");
    // Built-in rules follow the new category after a reset, too.
    let totals = category_totals(&book);
    reset_default_rules(&mut book, &RealSystem, &BuiltInDefaults(RealSystem));
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!(category_totals(&book), totals);
    // Showing it again gives an empty category of its own.
    set_category_active(&mut book, &RealSystem, &source, true).unwrap();
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!((category_id(&book, "Makan dan jajan"), category_totals(&book)), (source, totals));
}

/// FSD 2.5: categories the app needs stay, hiding changes nothing, and only unused ones go.
#[test]
fn protects_categories() {
    let mut book = sample_book();
    let (other, food, salary) = (category_id(&book, "Lainnya"), category_id(&book, "Makan dan jajan"), category_id(&book, "Gaji"));
    assert_eq!(set_category_active(&mut book, &RealSystem, &other, false).unwrap_err().code, "category_needed");
    assert_eq!(merge_categories(&mut book, &RealSystem, &other, &food).unwrap_err().code, "category_needed");
    assert_eq!(merge_categories(&mut book, &RealSystem, &food, &salary).unwrap_err().code, "different_category_type");
    assert_eq!(merge_categories(&mut book, &RealSystem, &food, &food).unwrap_err().code, "same_category");
    let totals = category_totals(&book);
    set_category_active(&mut book, &RealSystem, &food, false).unwrap();
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!(category_totals(&book), totals);

    let draft = CategoryDraft { name: " Hewan peliharaan ".to_string(), account_type: "expense".to_string(), frequency: "monthly".to_string(), spending_group: "want".to_string() };
    let pets = save_category(&mut book, &RealSystem, "", &draft).unwrap();
    assert_eq!(save_category(&mut book, &RealSystem, "", &draft).unwrap_err().code, "category_name_taken");
    assert_eq!(save_category(&mut book, &RealSystem, "", &CategoryDraft { name: "Kucing".to_string(), account_type: "asset".to_string(), ..draft.clone() }).unwrap_err().code, "invalid_category");
    // The type stays, whatever the screen sends.
    save_category(&mut book, &RealSystem, &pets, &CategoryDraft { name: "Kucing".to_string(), account_type: "income".to_string(), ..draft.clone() }).unwrap();
    let saved = book.ledger_accounts.iter().find(|ledger| ledger.id == pets).unwrap();
    assert_eq!((saved.name.as_str(), saved.account_type.as_str(), saved.code.as_str(), saved.is_reducible), ("Kucing", "expense", "5900-1", true));

    save_rule(&mut book, &RealSystem, "", &PostingRule { keyword: "kopi senja".to_string(), match_type: "prefix".to_string(), ledger_account_id: pets.clone(), ..PostingRule::default() }).unwrap();
    rebuild_journals(&mut book, &RealSystem);
    assert!(category(&book, "Kucing") > Money::ZERO);
    assert_eq!(delete_category(&mut book, &RealSystem, &pets).unwrap_err().code, "category_in_use");
    assert_eq!(delete_category(&mut book, &RealSystem, &food).unwrap_err().code, "category_needed");
    let rule_id = list_user_rules(&book)[0].id.clone();
    delete_rule(&mut book, &RealSystem, &rule_id).unwrap();
    rebuild_journals(&mut book, &RealSystem);
    delete_category(&mut book, &RealSystem, &pets).unwrap();
    assert_eq!(category_totals(&book), totals);
}

/// FSD 2.5: order, switch, change and reset of rules decide the category.
#[test]
fn manages_rules() {
    let mut book = sample_book();
    let defaults = BuiltInDefaults(RealSystem);
    let totals = category_totals(&book);
    assert!(list_changed_default_rules(&book, &defaults).is_empty());
    let rule = |book: &Book, keyword: &str, name: &str| PostingRule { keyword: keyword.to_string(), match_type: "prefix".to_string(), direction: "out".to_string(), ledger_account_id: category_id(book, name), ..PostingRule::default() };
    let coffee = |book: &Book| list_transactions(book).into_iter().find(|row| row.description.to_lowercase().contains("kopi senja")).unwrap().category_name;

    for (keyword, name) in [("kopi senja", "Hiburan"), ("kopi", "Kesehatan")] {
        let draft = rule(&book, keyword, name);
        save_rule(&mut book, &RealSystem, "", &draft).unwrap();
    }
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!(coffee(&book), "Kesehatan", "the newest rule is tried first");
    let ids: Vec<String> = list_user_rules(&book).iter().map(|rule| rule.id.clone()).collect();
    move_rule(&mut book, &RealSystem, &ids[0], true).unwrap();
    assert_eq!(list_user_rules(&book)[0].id, ids[0], "the first rule cannot go higher");
    move_rule(&mut book, &RealSystem, &ids[1], true).unwrap();
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!(coffee(&book), "Hiburan");
    set_rule_active(&mut book, &RealSystem, &ids[1], false).unwrap();
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!(coffee(&book), "Kesehatan");

    let refuse = |book: &mut Book, draft: PostingRule| save_rule(book, &RealSystem, "", &draft).unwrap_err().code;
    let (short, twin, empty) = (rule(&book, "ko", "Hiburan"), rule(&book, "KOPI", "Hiburan"), rule(&book, " ", "Hiburan"));
    let odd = PostingRule { match_type: "suffix".to_string(), ..rule(&book, "teh", "Hiburan") };
    assert_eq!([refuse(&mut book, short), refuse(&mut book, twin), refuse(&mut book, empty), refuse(&mut book, odd)], ["keyword_too_short", "rule_exists", "rule_without_condition", "invalid_rule"]);

    // The rules that only move money can be switched off, but not changed or deleted.
    let fixed = list_default_rules(&book).iter().find(|rule| find_category(&book, &rule.ledger_account_id).is_err()).unwrap().id.clone();
    let draft = rule(&book, "pindah", "Hiburan");
    assert_eq!(save_rule(&mut book, &RealSystem, &fixed, &draft).unwrap_err().code, "rule_is_fixed");
    assert_eq!(delete_rule(&mut book, &RealSystem, &fixed).unwrap_err().code, "rule_is_fixed");
    set_rule_active(&mut book, &RealSystem, &fixed, false).unwrap();

    let used = book.journal_entries.iter().filter_map(|entry| entry.posting_rule_id.clone()).find(|id| list_default_rules(&book).iter().any(|rule| rule.id == *id)).unwrap();
    let changed = PostingRule { ledger_account_id: category_id(&book, "Pajak"), ..book.posting_rules.iter().find(|rule| rule.id == used).unwrap().clone() };
    save_rule(&mut book, &RealSystem, &used, &changed).unwrap();
    rebuild_journals(&mut book, &RealSystem);
    assert_ne!(category_totals(&book), totals);
    assert_eq!(list_changed_default_rules(&book, &defaults).len(), 2);
    for id in ids {
        delete_rule(&mut book, &RealSystem, &id).unwrap();
    }
    reset_default_rules(&mut book, &RealSystem, &defaults);
    rebuild_journals(&mut book, &RealSystem);
    assert!(list_changed_default_rules(&book, &defaults).is_empty());
    assert_eq!(category_totals(&book), totals);
}

/// FSD 2.6: own categories travel with the rules that use them.
#[test]
fn exports_own_categories() {
    let mut book = sample_book();
    let draft = CategoryDraft { name: "Hewan peliharaan".to_string(), account_type: "expense".to_string(), frequency: "monthly".to_string(), spending_group: "social".to_string() };
    let pets = save_category(&mut book, &RealSystem, "", &draft).unwrap();
    save_rule(&mut book, &RealSystem, "", &PostingRule { keyword: "kopi senja".to_string(), match_type: "prefix".to_string(), ledger_account_id: pets, ..PostingRule::default() }).unwrap();
    let sheet = read_master_sheet(&write_master_sheet(&export_master_data(&book)).unwrap()).unwrap();
    let mut fresh = empty_book();
    let report = import_master_data(&mut fresh, &RealSystem, &sheet);
    assert_eq!(report.problems, []);
    let copy = fresh.ledger_accounts.iter().find(|ledger| ledger.name == "Hewan peliharaan").unwrap();
    assert_eq!((copy.frequency.as_str(), copy.spending_group.as_str()), ("monthly", "social"));
    assert_eq!(list_user_rules(&fresh)[0].ledger_account_id, copy.id);
    let again = import_master_data(&mut fresh, &RealSystem, &sheet);
    let count = again.counts.iter().find(|(name, _)| *name == "categories").unwrap().1;
    assert_eq!((count.added, count.updated), (0, 0));
}

/// Uploads a year of made-up rows: salary, groceries, dining, a trip and a bonus.
fn year_book() -> Book {
    let day = |month: u8, day: u8| Date::new(2026, month, day).unwrap();
    let mut rows = Vec::new();
    for month in 1..=9 {
        rows.push((Some(day(month, 1)), "Gaji kantor", 10_000_000 + if month == 3 { 6_000_000 } else { 0 }));
        rows.push((Some(day(month, 5)), "Indomaret", if month > 5 { -3_000_000 } else { -2_000_000 }));
        rows.push((Some(day(month, 9)), "Kopi Senja", -1_000_000 - 100_000 * i64::from(month)));
    }
    rows.push((Some(day(4, 20)), "Tiket pesawat garuda", -5_400_000));
    let content = template("Bank Contoh", "Raka", [Some(day(1, 1)), Some(day(9, 30))], &rows);
    let (mut book, _, _) = upload(&empty_book(), reader(), vec![UploadedFile { name: "year.xlsx".to_string(), content }], false);
    let trip = category_id(&book, "Liburan dan mudik");
    save_rule(&mut book, &RealSystem, "", &PostingRule { keyword: "tiket pesawat".to_string(), match_type: "prefix".to_string(), ledger_account_id: trip, ..PostingRule::default() }).unwrap();
    rebuild_journals(&mut book, &RealSystem);
    book
}

/// FSD 8.1 and 8.2: every number of the dashboard follows from the rows above.
#[test]
fn builds_the_dashboard() {
    let mut book = year_book();
    let (from, to) = (Date::new(2026, 1, 1).unwrap(), Date::new(2026, 9, 30).unwrap());
    let units = Money::from_units;
    let page = build_dashboard(&book, None, from, to);
    assert_eq!((page.months.len(), page.total_income, page.total_expense), (9, units(96_000_000), units(22_000_000 + 13_500_000 + 5_400_000)));
    assert!(page.months.iter().all(|month| month.is_complete));
    // Without a known salary all of it is regular, afterwards only up to that amount.
    assert_eq!(page.months[2].regular_income, units(16_000_000));
    let (account, salary) = (book.bank_accounts.last().unwrap().clone(), category_id(&book, "Gaji"));
    book.recurring_incomes.push(RecurringIncome { id: RealSystem.new_id(), member_id: account.member_id.clone(), bank_account_id: account.id, ledger_account_id: salary, effective_from: Date::new(2025, 1, 1).unwrap(), amount: units(10_000_000) });
    let page = build_dashboard(&book, None, from, to);
    assert_eq!((page.months[2].regular_income, page.months[2].extra_income), (units(10_000_000), units(6_000_000)));
    assert_eq!((page.income_by_member[0].regular, page.income_by_member[0].extra), (units(90_000_000), units(6_000_000)));
    let events: Vec<_> = page.events.iter().map(|event| (event.period.as_str(), event.is_income, event.category_name.as_deref())).collect();
    assert_eq!(events, [("2026-03", true, None), ("2026-04", false, Some("Liburan dan mudik"))]);

    // Lately 3,000,000 groceries and 1,750,000 dining, plus 5,400,000 over nine months.
    let need = &page.need;
    assert_eq!((need.monthly, need.occasional, need.untracked, need.total), (units(4_750_000), units(600_000), Money::ZERO, units(5_350_000)));
    assert_eq!(need.total, Reports::new(&book, None).build_asset_summary(to).monthly_need);
    assert_eq!(need.recent_months, ["2026-06", "2026-07", "2026-08", "2026-09"]);
    let changes: Vec<_> = page.changes.iter().map(|change| (change.group.key.as_str(), change.before, change.after)).collect();
    assert_eq!(changes, [("groceries", units(2_000_000), units(3_000_000)), ("dining", units(1_300_000), units(1_750_000))]);
    let dining = page.ideas.iter().find(|idea| idea.group.key == "dining").unwrap();
    assert_eq!((dining.average, dining.target, dining.is_own_target, dining.potential), (units(1_700_000), Some(units(1_200_000)), false, units(500_000)));
    let metrics: Vec<_> = page.metrics.iter().take(4).map(|metric| (metric.code, metric.value, metric.is_good)).collect();
    // 55.1 of 96 million saved, 5.35 of 10 million needed.
    assert_eq!(metrics, [("saving_ratio", Some(574), Some(true)), ("need_ratio", Some(535), Some(true)), ("emergency_months", Some(0), Some(false)), ("untracked_ratio", Some(0), Some(true))]);

    save_budget(&mut book, &RealSystem, "dining", "limit", Some(units(1_500_000))).unwrap();
    save_budget(&mut book, &RealSystem, "dining", "saving_target", Some(units(1_600_000))).unwrap();
    assert_eq!(save_budget(&mut book, &RealSystem, "nothing", "limit", None).unwrap_err().code, "category_not_found");
    assert_eq!(save_budget(&mut book, &RealSystem, "dining", "limit", Some(Money::ZERO)).unwrap_err().code, "unreadable_amount");
    let page = build_dashboard(&book, None, from, to);
    let cost = page.need.monthly_groups.iter().find(|cost| cost.group.key == "dining").unwrap();
    assert_eq!((cost.last_month, cost.over_limit()), (units(1_900_000), Some(units(400_000))));
    assert_eq!(page.ideas.iter().find(|idea| idea.group.key == "dining").unwrap().potential, units(100_000));
    let (store, folder) = temporary_store("budgets");
    store.create("budgets", &book).unwrap();
    assert_eq!(store.load("budgets").unwrap(), book);
    std::fs::remove_dir_all(folder).unwrap();
    // A limit goes together with the last category of its group.
    let (source, target) = (category_id(&book, "Makan dan jajan"), category_id(&book, "Belanja dapur"));
    merge_categories(&mut book, &RealSystem, &source, &target).unwrap();
    assert_eq!(book.budgets, []);
}

/// FSD 8.1: the dashboard never disagrees with the reports, for the family and for each member.
#[test]
fn dashboard_fits_the_reports() {
    let book = sample_book();
    let from = Date::new(2026, 11, 1).unwrap();
    for member in std::iter::once(None).chain(book.members.iter().map(|member| Some(member.id.as_str()))) {
        let (page, reports) = (build_dashboard(&book, member, from, december(31)), Reports::new(&book, member));
        let (report, summary) = (reports.build_income_expense(from, december(31)), reports.build_asset_summary(december(31)));
        assert_eq!((page.total_income, page.total_expense, page.total_untracked), (report.total_income, report.total_expense, report.untracked_total));
        assert_eq!(page.months.iter().map(|month| month.monthly_expense).sum::<Money>(), report.monthly_expense);
        assert_eq!((page.net_worth, page.need.total), (summary.net_worth, summary.monthly_need));
        let groups = [&page.reducible, &page.fixed, &page.unclear].into_iter().flatten().map(|cost| cost.amount).sum::<Money>();
        assert_eq!(groups, report.total_expense);
        assert_eq!(page.income_by_member.iter().map(|row| row.regular + row.extra).sum::<Money>(), report.total_income);
    }
}

/// FSD 3.7: a pocket that ended empty, or that a statement of the whole account no longer lists, is not waited for.
#[test]
fn closed_pockets_do_not_block_a_month() {
    let mut book = sample_book();
    let jago = book.bank_accounts.iter().find(|account| book.bank_account_numbers.iter().filter(|number| number.bank_account_id == account.id).count() > 1).unwrap().id.clone();
    let numbers: Vec<String> = book.bank_account_numbers.iter().filter(|number| number.bank_account_id == jago).map(|number| number.id.clone()).collect();
    let (january, last_day) = (Date::new(2027, 1, 1).unwrap(), Date::new(2027, 1, 31).unwrap());
    let old = book.statement_balances.iter().find(|balance| balance.bank_account_number_id == numbers[0]).unwrap().clone();
    book.statement_balances.push(StatementBalance { id: RealSystem.new_id(), period_start: january, period_end: last_day, ..old });
    let file_id = book.statement_balances.last().unwrap().statement_file_id.clone();
    let set_reader = |book: &mut Book, reader| book.statement_files.iter_mut().filter(|file| file.id == file_id).for_each(|file| file.reader = reader);
    set_reader(&mut book, ReaderKind::JagoPocket);
    for (closing, is_complete) in [(Money::ZERO, true), (Money(100), false)] {
        for balance in book.statement_balances.iter_mut().filter(|balance| numbers[1..].contains(&balance.bank_account_number_id)) {
            balance.closing_balance = Some(closing);
        }
        let coverage = build_coverage(&book);
        let row = coverage.accounts.iter().find(|row| row.account_id == jago).unwrap();
        assert_eq!(row.states.last() == Some(&MonthState::Complete), is_complete);
    }
    set_reader(&mut book, ReaderKind::JagoMonthly);
    assert_eq!(build_coverage(&book).accounts.iter().find(|row| row.account_id == jago).unwrap().states.last(), Some(&MonthState::Complete));
}

//! Checks templates, manual data, settings, backups and the second half of the dashboard. All data is made up.

mod support;

use infrastructure::RealSystem;
use logic::AppError;
use logic::dashboard::{MetricUnit, build_dashboard};
use logic::manual::{IncomeDraft, add_manual_account, delete_balance_snapshot, list_manual_accounts, save_balance_snapshot, save_period_note, save_recurring_income, set_emergency_fund};
use logic::detection::{Detection, detect_account};
use logic::masters::save_file_keywords;
use logic::money_flow::FlowNode;
use logic::ports::{ProfileStore, StatementReader, System};
use logic::posting::rebuild_journals;
use logic::profiles::{create_profile, delete_profile, open_profile, restore_profile};
use logic::reports::Reports;
use logic::settings::{EDITABLE_SETTINGS, reset_setting, save_setting};
use logic::templates::{list_active_templates, remove_template, save_template};
use logic::upload::{FileStatus, UploadedFile, commit_preview, confirm_file, preview_statements};
use model::{AccountKind, Book, Date, DateOrder, DetectedBy, Money, ProfileKind, TemplateConfig};
use support::*;

/// Returns a day of 2026.
fn day(month: u8, day: u8) -> Date {
    Date::new(2026, month, day).unwrap()
}

/// Reads a sample of the unknown bank.
fn sample(name: &str) -> UploadedFile {
    sample_files(&[name]).remove(0)
}

/// Returns the code of a refusal.
fn code<T: std::fmt::Debug>(result: Result<T, AppError>) -> &'static str {
    result.unwrap_err().code
}

/// FSD 2.4: the guess for a PDF is good enough to read it, wrapped lines and missing years included.
#[test]
fn a_template_reads_an_unknown_pdf() {
    let mut book = empty_book();
    let file = sample("unknown_bank.pdf");
    let preview = preview_statements(&book, reader(), &RealSystem, vec![file.clone()]);
    assert_eq!(preview.files[0].status, FileStatus::Rejected("unknown_layout"));
    let analysis = reader().analyze_sample(&file.content, "").unwrap();
    assert_eq!(analysis.titles, ["TANGGAL", "KETERANGAN", "MUTASI", "SALDO"]);
    let config = analysis.config;
    assert_eq!((config.date.as_str(), config.description.as_str(), config.amount.as_str(), config.balance.as_str(), config.has_decimal_comma), ("TANGGAL", "KETERANGAN", "MUTASI", "SALDO", false));
    save_template(&mut book, &RealSystem, "Bank Contoh", AccountKind::Bank, "pdf", config).unwrap();

    let (book, result, _) = upload(&book, reader(), vec![file], false);
    let lines: Vec<_> = book.statement_lines.iter().map(|line| (line.date, line.amount, line.description.as_str())).collect();
    let units = Money::from_units;
    assert_eq!(lines, [
        (day(12, 1), units(7_000_000), "GAJI CV LESTARI"), (day(12, 3), units(-150_000), "TRSF E-BANKING DB 0312/FTSCY WARUNG BU TINI"),
        (day(12, 5), units(-85_500), "KARTU DEBIT INDOMARET MELATI JAKARTA 0512"), (day(12, 31), units(-15_000), "BIAYA ADM"),
    ]);
    assert_eq!(result.new_line_count, 4);
    let (account, balance) = (&book.bank_accounts[0], &book.statement_balances[0]);
    assert_eq!((account.name.as_str(), book.bank_account_numbers[0].number.as_str(), book.members[0].display_name.as_str()), ("Bank Contoh", "7770001234", "Raka Pratama"));
    assert_eq!((balance.period_start, balance.period_end, balance.opening_balance, balance.closing_balance), (day(12, 1), day(12, 31), Some(units(1_250_000)), Some(units(7_999_500))));
    let (store, folder) = temporary_store("templates");
    store.create("templates", &book).unwrap();
    assert_eq!(store.load("templates").unwrap(), book);
    std::fs::remove_dir_all(folder).unwrap();
}

/// FSD 2.4: CSV with two amount columns and the newest row first.
#[test]
fn a_template_reads_an_unknown_csv() {
    let mut book = empty_book();
    let file = sample("unknown_bank.csv");
    let analysis = reader().analyze_sample(&file.content, "").unwrap();
    assert_eq!((analysis.file_type.as_str(), analysis.config.money_out.as_str(), analysis.config.money_in.as_str(), analysis.config.has_decimal_comma), ("csv", "Debet", "Kredit", true));
    save_template(&mut book, &RealSystem, "Bank Contoh", AccountKind::Bank, "csv", analysis.config.clone()).unwrap();
    let (mut book, _, _) = upload(&book, reader(), vec![file], false);
    let amounts: Vec<i64> = book.statement_lines.iter().map(|line| line.amount.0 / 100).collect();
    assert_eq!(amounts, [7_000_000, -150_000, -85_500, -15_000]);
    assert_eq!(book.bank_account_numbers[0].number, "7770005678");

    // A new version replaces the old one, which stays because the file points at it.
    let first = list_active_templates(&book)[0].0.id.clone();
    let second = save_template(&mut book, &RealSystem, "bank contoh", AccountKind::Bank, "csv", analysis.config).unwrap();
    assert_eq!(list_active_templates(&book).iter().map(|(template, _)| (template.id.as_str(), template.version)).collect::<Vec<_>>(), [(second.as_str(), 2)]);
    remove_template(&mut book, &RealSystem, &second).unwrap();
    assert_eq!(book.statement_templates.iter().map(|template| template.id.as_str()).collect::<Vec<_>>(), [first.as_str()]);
    assert_eq!(code(save_template(&mut book, &RealSystem, "X", AccountKind::Bank, "csv", TemplateConfig::default())), "template_incomplete");
}

/// FSD 2.4: a file without balances or totals has to be confirmed by the user.
#[test]
fn an_unproven_file_waits_for_the_user() {
    let mut book = empty_book();
    let config = TemplateConfig { date: "Date".into(), description: "Text".into(), amount: "Amount".into(), date_order: DateOrder::MonthFirst, ..TemplateConfig::default() };
    save_template(&mut book, &RealSystem, "Dompet", AccountKind::EWallet, "csv", config).unwrap();
    let file = UploadedFile { name: "wallet.csv".into(), content: b"Date,Text,Amount\n12/30/2026,Coffee,\"-20,000.00\"\n12/31/2026,Top up,50000\n".to_vec() };
    let mut preview = preview_statements(&book, reader(), &RealSystem, vec![file]);
    assert_eq!(preview.files[0].status, FileStatus::Unverified);
    assert_eq!(code(commit_preview(preview.clone(), &RealSystem)), "nothing_to_save");
    confirm_file(&mut preview, &RealSystem, 0).unwrap();
    let (book, result, _) = commit_preview(preview, &RealSystem).unwrap();
    assert_eq!((result.new_line_count, book.bank_accounts[0].kind, book.statement_lines[0].date), (2, AccountKind::EWallet, day(12, 30)));
}

/// Builds nine months with a salary of 10 million, food and one trip.
fn year_book() -> Book {
    let mut rows = Vec::new();
    for month in 1..=9 {
        rows.push((Some(day(month, 1)), "Gaji kantor", 10_000_000));
        rows.push((Some(day(month, 5)), "Indomaret", if month > 5 { -3_000_000 } else { -2_000_000 }));
        rows.push((Some(day(month, 9)), "Kopi Senja", -1_000_000));
    }
    rows.push((Some(day(4, 20)), "Tiket pesawat garuda", -5_400_000));
    let content = template("Bank Contoh", "Raka", [Some(day(1, 1)), Some(day(9, 30))], &rows);
    let (mut book, _, _) = upload(&empty_book(), reader(), vec![UploadedFile { name: "year.xlsx".into(), content }], false);
    rebuild_journals(&mut book, &RealSystem);
    book
}

/// FSD 8.2: flow, shares, pillars and projection follow from the rows.
#[test]
fn builds_the_rest_of_the_dashboard() {
    let mut book = year_book();
    let units = Money::from_units;
    let page = build_dashboard(&book, None, day(1, 1), day(9, 30));
    let flow = |is_in: bool| page.flow.links.iter().filter(|link| matches!(link.from, FlowNode::Income(_)) == is_in).map(|link| link.amount).sum::<Money>();
    assert_eq!((flow(true), flow(false)), (page.total_income, page.total_expense));
    // 22 million groceries are needs, 9 million coffee and 5.4 million travel are wants.
    let shares: Vec<_> = page.shares.iter().map(|share| (share.code, share.amount, share.share, share.is_good)).collect();
    assert_eq!(shares, [("need", units(22_000_000), Some(244), Some(true)), ("want", units(14_400_000), Some(160), Some(true)), ("saving", units(53_600_000), Some(596), Some(true)), ("social", Money::ZERO, Some(0), None), ("unclear", Money::ZERO, Some(0), None)]);
    // One month needs 3 + 1 + 0.6 million, and three of those make the emergency fund.
    let projection = &page.projection;
    assert_eq!((projection.salary, projection.need, projection.room, projection.emergency_target), (units(10_000_000), units(4_600_000), units(5_400_000), units(13_800_000)));
    assert_eq!(projection.months_to_fund, Some(3));
    assert_eq!(page.pillars.iter().map(|pillar| (pillar.code, pillar.is_good)).collect::<Vec<_>>(), [("spend", Some(true)), ("save", Some(false)), ("borrow", Some(true)), ("plan", None)]);
    let codes: Vec<_> = page.insights.iter().map(|insight| insight.code).collect();
    assert_eq!(codes, ["need_within_salary", "saved", "top_group", "biggest_rise", "occasional", "saving_idea", "emergency_short"]);
    let money: Vec<_> = page.metrics.iter().filter(|metric| metric.unit == MetricUnit::Money).map(|metric| (metric.code, metric.value)).collect();
    assert_eq!(money, [("monthly_expense", Some(400_000_000)), ("occasional_expense", Some(60_000_000)), ("food_expense", Some(380_000_000)), ("subscription_expense", Some(0))]);

    // The user's own words replace the automatic ones, also for a month that seemed normal.
    save_period_note(&mut book, &RealSystem, "2026-04", "expense", " Mudik  ke rumah nenek ").unwrap();
    save_period_note(&mut book, &RealSystem, "2026-06", "income", "Bonus kecil").unwrap();
    let events = |book: &Book| build_dashboard(book, None, day(1, 1), day(9, 30)).events.into_iter().map(|event| (event.period, event.note)).collect::<Vec<_>>();
    assert_eq!(events(&book), [("2026-04".to_string(), Some("Mudik ke rumah nenek".to_string())), ("2026-06".to_string(), Some("Bonus kecil".to_string()))]);
    save_period_note(&mut book, &RealSystem, "2026-06", "income", "").unwrap();
    assert_eq!(events(&book).len(), 1);
    assert_eq!(code(save_period_note(&mut book, &RealSystem, "2026-13", "income", "x")), "invalid_period");
}

/// FSD module 9: typed balances and salaries reach the reports.
#[test]
fn manual_data_reaches_the_reports() {
    let mut book = year_book();
    let units = Money::from_units;
    let raka = book.members[0].id.clone();
    let gold = add_manual_account(&mut book, &RealSystem, "Emas batangan", AccountKind::Valuable, Some(raka.clone())).unwrap();
    assert_eq!(code(add_manual_account(&mut book, &RealSystem, "emas batangan", AccountKind::Valuable, Some(raka.clone()))), "account_name_taken");
    save_balance_snapshot(&mut book, &RealSystem, &gold, day(3, 1), units(5_000_000)).unwrap();
    save_balance_snapshot(&mut book, &RealSystem, &gold, day(8, 1), units(6_000_000)).unwrap();
    rebuild_journals(&mut book, &RealSystem);
    let net_worth = |book: &Book| Reports::new(book, None).build_asset_summary(day(9, 30)).net_worth;
    assert_eq!(net_worth(&book), units(53_600_000 + 6_000_000));
    assert_eq!(Reports::new(&book, None).run_checks(day(1, 1), day(9, 30)), []);
    let last = book.balance_snapshots.last().unwrap().id.clone();
    delete_balance_snapshot(&mut book, &RealSystem, &last).unwrap();
    rebuild_journals(&mut book, &RealSystem);
    assert_eq!(net_worth(&book), units(53_600_000 + 5_000_000));
    // The Excel template prints balances, so its account takes none by hand.
    let printed = book.bank_accounts[0].id.clone();
    assert!(!list_manual_accounts(&book).iter().any(|account| account.id == printed));
    assert_eq!(code(save_balance_snapshot(&mut book, &RealSystem, &printed, day(3, 1), units(1))), "account_not_found");
    assert_eq!(code(save_balance_snapshot(&mut book, &RealSystem, &gold, Date::new(2999, 1, 1).unwrap(), units(1))), "date_in_future");

    let bank = add_manual_account(&mut book, &RealSystem, "Bank Daerah", AccountKind::Bank, Some(raka)).unwrap();
    let salary = book.ledger_by_key("salary").unwrap().id.clone();
    let draft = |month: u8, amount: i64| IncomeDraft { member_id: None, bank_account_id: bank.clone(), ledger_account_id: salary.clone(), effective_from: day(month, 15), amount: units(amount) };
    save_recurring_income(&mut book, &RealSystem, "", draft(1, 1_000_000)).unwrap();
    save_recurring_income(&mut book, &RealSystem, "", draft(7, 2_000_000)).unwrap();
    rebuild_journals(&mut book, &RealSystem);
    let earned = book.journal_entries.iter().filter(|entry| entry.description == "calculated.recurring_income").count();
    assert_eq!(earned, 8, "the salary of September waits until the month is over");
    let typed: Money = book.journal_lines.iter().filter(|line| line.bank_account_id.as_ref() == Some(&bank)).map(model::JournalLine::change).sum();
    assert_eq!(typed, units(6 * 1_000_000 + 2 * 2_000_000));
    assert_eq!(code(save_recurring_income(&mut book, &RealSystem, "", draft(1, 0))), "unreadable_amount");
    // A raise that starts right after the period already counts for the projection.
    let projected = |book: &Book| build_dashboard(book, None, day(1, 1), day(9, 30)).projection.salary;
    let before = projected(&book);
    save_recurring_income(&mut book, &RealSystem, "", draft(10, 5_000_000)).unwrap();
    assert_eq!(projected(&book) - before, units(3_000_000));

    let pocket = book.bank_account_numbers.iter().find(|number| number.bank_account_id == bank).unwrap().id.clone();
    set_emergency_fund(&mut book, &RealSystem, &pocket, true).unwrap();
    assert_eq!(Reports::new(&book, None).build_asset_summary(day(9, 30)).emergency_fund, units(10_000_000));
}

/// FSD 10.2: settings keep to their range and can be put back.
#[test]
fn settings_keep_to_their_range() {
    let mut book = empty_book();
    assert!(EDITABLE_SETTINGS.iter().all(|rule| book.settings.iter().any(|setting| setting.key == rule.key)));
    save_setting(&mut book, &RealSystem, "review_min_amount", "Rp 75.000").unwrap();
    save_setting(&mut book, &RealSystem, "emergency_fund_months", "6").unwrap();
    assert_eq!((book.setting_number("review_min_amount", 0), book.setting_number("emergency_fund_months", 0)), (7_500_000, 6));
    reset_setting(&mut book, &RealSystem, "emergency_fund_months").unwrap();
    assert_eq!(book.setting_number("emergency_fund_months", 0), 3);
    assert_eq!(code(save_setting(&mut book, &RealSystem, "emergency_fund_months", "99")), "setting_out_of_range");
    assert_eq!(code(save_setting(&mut book, &RealSystem, "min_saving_ratio", "banyak")), "invalid_setting");
    assert_eq!(code(save_setting(&mut book, &RealSystem, "statement_folder", "x")), "setting_not_found");
}

/// FSD 10.2: older copies can be read, and a recovery code opens an exported profile.
#[test]
fn backups_and_recovery_codes_open_a_profile() {
    let (store, folder) = temporary_store("recovery");
    let defaults = infrastructure::BuiltInDefaults(RealSystem);
    let profile = create_profile(&store, &defaults, &RealSystem, "Keluarga", ProfileKind::Real).unwrap();
    let (_, mut book) = open_profile(&store, &RealSystem, &profile.id).unwrap();
    store.backup(&profile.id, 5).unwrap();
    let old = book.clone();
    save_setting(&mut book, &RealSystem, "min_saving_ratio", "35").unwrap();
    store.save(&profile.id, &book).unwrap();
    store.backup(&profile.id, 5).unwrap();
    let backups = store.list_backups(&profile.id).unwrap();
    assert_eq!((backups.len(), backups[0].created_at.len()), (2, RealSystem.now().len()));
    assert_eq!(store.load_backup(&profile.id, &backups[1].name).unwrap(), old);
    assert_eq!(store.load_backup(&profile.id, &backups[0].name).unwrap(), book);
    assert_eq!(code(store.load_backup(&profile.id, "../data.pb3")), "backup_not_found");

    let recovery_code = store.recovery_code(&profile.id).unwrap();
    let exports = folder.join("exports");
    std::fs::create_dir_all(&exports).unwrap();
    delete_profile(&store, &profile.id, "Keluarga", exports.to_str().unwrap()).unwrap();
    let file = std::fs::read_dir(&exports).unwrap().next().unwrap().unwrap().path();
    let path = file.to_str().unwrap();
    assert_eq!(code(restore_profile(&store, path, "ABCD-EFGH")), "invalid_recovery_code");
    assert!(store.list().unwrap().is_empty());
    let restored = restore_profile(&store, path, &recovery_code.to_lowercase()).unwrap();
    assert_eq!(store.load(&restored.id).unwrap(), book);
    std::fs::remove_dir_all(folder).unwrap();
}

/// FSD 2.3: a file that names no account is recognised by a word in its file name, and too short words are refused.
#[test]
fn a_file_name_keyword_finds_the_account() {
    let mut book = empty_book();
    let file = sample("unknown_bank.csv");
    let config = reader().analyze_sample(&file.content, "").unwrap().config;
    save_template(&mut book, &RealSystem, "Bank Contoh", AccountKind::Bank, "csv", config).unwrap();
    let (mut book, ..) = upload(&book, reader(), vec![file.clone()], true);
    let id = book.bank_accounts[0].id.clone();
    assert_eq!(code(save_file_keywords(&mut book, &RealSystem, &id, &["ab"])), "keyword_too_short");
    save_file_keywords(&mut book, &RealSystem, &id, &[" tabungan-dapur ", "TABUNGAN-DAPUR", ""]).unwrap();
    assert_eq!(book.bank_account_keywords.iter().map(|item| item.keyword.as_str()).collect::<Vec<_>>(), ["tabungan-dapur"]);
    // The same file without its number and owner, as some banks write it.
    let mut statement = reader().read(&file.content, &[], &book.statement_templates).unwrap().statement;
    statement.owner_name.clear();
    statement.pockets.iter_mut().for_each(|pocket| pocket.number = None);
    assert_eq!(detect_account(&book, &statement, "lainnya.csv"), Detection::New);
    assert_eq!(detect_account(&book, &statement, "Tabungan-Dapur Des.csv"), Detection::Found(id, DetectedBy::Keyword));
}

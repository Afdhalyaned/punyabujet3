//! Compares the app with the family's real statements. Runs on the owner's computer only.
//!
//! Set `PB3_PRIVATE_DIR` to a folder with `statements/*.pdf` and `expected.json`, and
//! `PB3_PDF_PASSWORD` when some files are locked. Without the folder the test does nothing.
//! Nothing private is printed: only counts and masked numbers.

mod support;

use infrastructure::RealSystem;
use logic::masters::last_digits;
use logic::ports::{ProfileStore, System};
use logic::upload::{FileStatus, UploadedFile, commit_preview, preview_statements, unlock_files};
use model::{AccountKind, Book};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use support::*;

/// Finish line of stage 1: from an empty profile, every row and amount equals the old app.
#[test]
fn matches_the_reference_numbers() {
    let Some(folder) = std::env::var_os("PB3_PRIVATE_DIR").map(PathBuf::from) else { return };
    let expected: Value = serde_json::from_slice(&std::fs::read(folder.join("expected.json")).unwrap()).unwrap();
    let mut paths: Vec<PathBuf> = std::fs::read_dir(folder.join("statements")).unwrap().map(|entry| entry.unwrap().path()).collect();
    paths.sort();
    let files = || -> Vec<UploadedFile> {
        paths.iter().map(|path| UploadedFile { name: path.file_name().unwrap().to_string_lossy().into_owned(), content: std::fs::read(path).unwrap() }).collect()
    };
    let started = std::time::Instant::now();
    let mut preview = preview_statements(&empty_book(), reader(), &RealSystem, files());
    if let Some(index) = preview.files.iter().position(|file| matches!(file.status, FileStatus::Locked(_))) {
        unlock_files(&mut preview, reader(), &RealSystem, index, &std::env::var("PB3_PDF_PASSWORD").unwrap_or_default());
    }
    for (index, file) in preview.files.iter().enumerate() {
        assert_eq!(file.status, FileStatus::Ready, "file {index} by {:?}", file.statement.as_ref().map(|statement| statement.reader));
    }
    println!("{} files read in {:?}, {} questions", preview.files.len(), started.elapsed(), count_questions(&preview));
    let (book, result, _) = commit_preview(preview, &RealSystem).unwrap();
    assert_eq!(result.file_count as u64, expected["statement_files"]);
    assert_consistent(&book);

    let actual = summarize(&book);
    let mut wrong = 0;
    for account in expected["accounts"].as_array().unwrap() {
        let key = account["account"].as_str().unwrap().to_string();
        let want = (account["lines"].as_u64().unwrap() as usize, account["total_in_cents"].as_i64().unwrap(), account["total_out_cents"].as_i64().unwrap());
        let found = actual.get(&key);
        let is_equal = found.is_some_and(|(totals, hash)| *totals == want && *hash == account["rows_sha256"].as_str().unwrap());
        if !is_equal {
            wrong += 1;
            println!("differs: account …{} has the same totals: {}", last_digits(&key), found.is_some_and(|(totals, _)| *totals == want));
        }
    }
    println!("{} rows, {} members, {} accounts, {} pockets", book.statement_lines.len(), book.members.len(), book.bank_accounts.len(), book.bank_account_numbers.len());
    assert_eq!(wrong, 0);
    assert_eq!(actual.len(), expected["accounts"].as_array().unwrap().len());
    assert_eq!(book.statement_lines.len() as u64, expected["statement_lines"]);

    let again = preview_statements(&book, reader(), &RealSystem, files());
    assert!(again.files.iter().all(|file| file.status == FileStatus::Duplicate), "a second upload adds nothing");
    let (store, temporary) = temporary_store("private");
    store.create("private", &book).unwrap();
    let started = std::time::Instant::now();
    store.save("private", &book).unwrap();
    assert_eq!(store.load("private").unwrap(), book);
    println!("saved and loaded in {:?}", started.elapsed());
    std::fs::remove_dir_all(temporary).unwrap();
}

/// Finish line of stage 2: the reports fit together, and every number can be compared with the old app.
///
/// Also needs `master.xlsx`, corrections included. Writes `entries.tsv` back into the private
/// folder for a closer look.
#[test]
fn reports_fit_together() {
    let Some(folder) = std::env::var_os("PB3_PRIVATE_DIR").map(PathBuf::from) else { return };
    let mut paths: Vec<PathBuf> = std::fs::read_dir(folder.join("statements")).unwrap().map(|entry| entry.unwrap().path()).collect();
    paths.sort();
    let files = paths.iter().map(|path| UploadedFile { name: path.file_name().unwrap().to_string_lossy().into_owned(), content: std::fs::read(path).unwrap() }).collect();
    let password = std::env::var("PB3_PDF_PASSWORD").unwrap_or_default();
    let sheet = infrastructure::master_excel::read_master_sheet(&std::fs::read(folder.join("master.xlsx")).unwrap()).unwrap();
    let upload_all = |book: &Book, files: Vec<UploadedFile>| {
        let mut preview = preview_statements(book, reader(), &RealSystem, files);
        if let Some(index) = preview.files.iter().position(|file| matches!(file.status, FileStatus::Locked(_))) {
            unlock_files(&mut preview, reader(), &RealSystem, index, &password);
        }
        commit_preview(preview, &RealSystem).unwrap().0
    };
    let files: Vec<UploadedFile> = files;

    let mut late = upload_all(&empty_book(), files.clone());
    logic::posting::rebuild_journals(&mut late, &RealSystem);
    print_report("without master data", &late);
    let report = logic::imports::import_master_data(&mut late, &RealSystem, &sheet);
    println!("import after upload: {:?}, problems {:?}", report.counts, report.problems);
    let again = logic::imports::import_master_data(&mut late.clone(), &RealSystem, &sheet);
    assert!(again.counts.iter().all(|(_, count)| count.added + count.updated == 0), "a second import changes nothing: {:?}", again.counts);
    logic::posting::rebuild_journals(&mut late, &RealSystem);

    let mut early = empty_book();
    let report = logic::imports::import_master_data(&mut early, &RealSystem, &sheet);
    println!("import before upload: {:?}, problems {:?}", report.counts, report.problems);
    let mut early = upload_all(&early, files);
    // Corrections need their rows, so the same file is imported once more after the upload.
    let report = logic::imports::import_master_data(&mut early, &RealSystem, &sheet);
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    logic::posting::rebuild_journals(&mut early, &RealSystem);
    let late_totals = print_report("import after upload", &late);
    let early_totals = print_report("import before upload", &early);
    assert_eq!(late_totals, early_totals, "the order of import and upload makes no difference");

    assert!(late.posting_overrides.len() == sheet.corrections.len(), "every correction finds its row");
    println!("{} corrections moved", late.posting_overrides.len());
    let started = std::time::Instant::now();
    let rows = logic::transactions::list_transactions(&late);
    println!("transactions listed in {:?}", started.elapsed());
    let groups = logic::review::list_review_groups(&rows);
    println!("{} transactions, {} review groups, {} accounts without statement", rows.len(), groups.len(), logic::review::list_untracked_accounts(&late, &rows).len());
    let totals = logic::transactions::sum_transactions(&rows);
    println!("  list totals: in {} out {}", totals.total_in.0 / 100, totals.total_out.0 / 100);
    let started = std::time::Instant::now();
    logic::posting::rebuild_journals(&mut late, &RealSystem);
    println!("journal rebuilt in {:?}", started.elapsed());
    let corrected = print_report("with corrections", &late);
    write_entries(&folder, &late);
    let (store, temporary) = temporary_store("private-journal");
    store.create("private", &late).unwrap();
    assert_eq!(store.load("private").unwrap(), late);
    std::fs::remove_dir_all(temporary).unwrap();
    let written = infrastructure::master_excel::write_master_sheet(&logic::imports::export_master_data(&late)).unwrap();
    let sheet = infrastructure::master_excel::read_master_sheet(&written).unwrap();
    let mut copy = late.clone();
    let first = logic::imports::import_master_data(&mut copy, &RealSystem, &sheet);
    let second = logic::imports::import_master_data(&mut copy, &RealSystem, &sheet);
    assert!(first.problems.is_empty() && first.counts.iter().all(|(_, count)| count.added == 0), "an exported file adds nothing: {first:?}");
    assert!(second.counts.iter().all(|(_, count)| count.updated == 0), "and changes nothing the second time: {second:?}");
    logic::posting::rebuild_journals(&mut copy, &RealSystem);
    assert_eq!(print_report("after export and import", &copy), corrected);
    assert!(late.bank_account_numbers.iter().all(|number| !number.label.is_empty()), "every pocket has a name");
}

/// Prints totals of January to November and returns them. Fails when a check does.
fn print_report(title: &str, book: &Book) -> Vec<i64> {
    let (from, to) = (model::Date::new(2026, 1, 1).unwrap(), model::Date::new(2026, 11, 30).unwrap());
    let reports = logic::reports::Reports::new(book, None);
    let change = reports.build_net_worth_change(from, to);
    let summary = reports.build_asset_summary(to);
    let flow = reports.build_cash_flow(from, to);
    let review = book.journal_entries.iter().filter(|entry| entry.status == "needs_review").count();
    let values = vec![
        change.opening_net_worth.0, change.total.income.0, change.total.expense.0, change.total.investment_gain.0, change.total.added_opening_balance.0,
        change.total.unexplained.0, summary.net_worth.0, summary.untracked_balance.0, flow.opening_cash.0, flow.closing_cash.0, review as i64, book.journal_entries.len() as i64,
    ];
    println!("{title}\n  opening {} income {} expense {} gain {} added {} unexplained {}\n  net worth {} untracked {} cash {} -> {} | review {review}, entries {}",
        values[0] / 100, values[1] / 100, values[2] / 100, values[3] / 100, values[4] / 100, values[5] / 100, values[6] / 100, values[7] / 100, values[8] / 100, values[9] / 100, values[11]);
    let year_end = model::Date::new(2026, 12, 31).unwrap();
    for member in std::iter::once(None).chain(book.members.iter().map(|member| Some(member.id.as_str()))) {
        for day in [to, year_end] {
            let checks = logic::reports::Reports::new(book, member).run_checks(from, day);
            assert!(checks.is_empty(), "{title}: {checks:?}");
        }
    }
    values
}

/// Writes every entry with its category, so differences can be explained outside of this test.
fn write_entries(folder: &std::path::Path, book: &Book) {
    let mut rows = Vec::new();
    for entry in &book.journal_entries {
        for line in book.journal_lines.iter().filter(|line| line.journal_entry_id == entry.id) {
            let ledger = book.ledger_accounts.iter().find(|ledger| ledger.id == line.ledger_account_id).unwrap();
            let source = book.journal_entry_sources.iter().find(|source| source.journal_entry_id == entry.id).and_then(|source| book.statement_lines.iter().find(|row| row.id == source.statement_line_id));
            rows.push([
                entry.id.clone(), entry.entry_date.to_string(), entry.period.clone(), source.map(|row| row.time.clone()).unwrap_or_default(), line.change().0.to_string(), ledger.account_type.clone(),
                ledger.name.clone(), entry.category_source.clone(), entry.review_reason.clone(), entry.frequency.clone(), entry.description.clone(), entry.note.clone(),
                line.member_id.as_ref().and_then(|id| book.member(id)).map(|member| member.display_name.clone()).unwrap_or_default(),
                line.bank_account_id.as_ref().and_then(|id| book.account(id)).map(|account| account.name.clone()).unwrap_or_default(),
            ].join("\t"));
        }
    }
    std::fs::write(folder.join("entries.tsv"), rows.join("\n")).unwrap();
}

/// Rows, incoming cents and outgoing cents of one account number.
type Totals = (usize, i64, i64);

/// Builds the same summary per number that the reference file holds.
fn summarize(book: &Book) -> BTreeMap<String, (Totals, String)> {
    let mut rows: BTreeMap<String, Vec<_>> = BTreeMap::new();
    for line in &book.statement_lines {
        let number = book.bank_account_numbers.iter().find(|number| number.id == line.bank_account_number_id).unwrap();
        let kind = book.account(&line.bank_account_id).unwrap().kind;
        let key = match kind {
            AccountKind::CreditCard => format!("kartu-{}", number.number),
            AccountKind::Investment => "bibit".to_string(),
            _ if number.number.is_empty() => "unnumbered".to_string(),
            _ => number.number.clone(),
        };
        rows.entry(key).or_default().push(line);
    }
    rows.into_iter().map(|(key, mut lines)| {
        let sum = |is_in: bool| lines.iter().map(|line| line.amount.0).filter(|cents| (*cents > 0) == is_in).sum::<i64>().abs();
        let totals = (lines.len(), sum(true), sum(false));
        lines.sort_by(|a, b| (a.date, &a.time, a.amount, &a.description, a.sort_order).cmp(&(b.date, &b.time, b.amount, &b.description, b.sort_order)));
        let decimal = |cents: i64| format!("{}{}.{:02}", if cents < 0 { "-" } else { "" }, cents.abs() / 100, cents.abs() % 100);
        let text: Vec<String> = lines.iter().map(|line| format!("{}|{}|{}|{}", line.date, line.time, decimal(line.amount.0), line.balance_after.map(|money| decimal(money.0)).unwrap_or_default())).collect();
        (key, (totals, RealSystem.sha256(text.join("\n").as_bytes())))
    }).collect()
}

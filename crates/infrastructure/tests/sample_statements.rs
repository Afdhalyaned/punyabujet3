//! Runs the upload with made-up statements. No real name or number appears here.

mod support;

use infrastructure::RealSystem;
use logic::completeness::{MonthState, build_coverage};
use logic::ports::{ProfileStore, StatementReader};
use logic::upload::{FileStatus, commit_preview, preview_statements, unlock_files};
use logic::{files, masters, profiles};
use model::{Date, TotalIssue, AccountKind, Book, DetectedBy, Money, ProfileKind};
use serde_json::Value;
use support::*;

/// Every sample that needs no password and has correct totals.
const GOOD_FILES: [&str; 7] = [
    "jago_pocket_partial.pdf", "jago_monthly_two_pockets.pdf", "mandiri_savings.pdf", "mandiri_credit_card.pdf", "gopay.pdf", "bibit.pdf", "excel_template.xlsx",
];

/// FSD 3.2: every reader finds the rows and totals written down when the samples were made.
#[test]
fn reads_every_sample_as_expected() {
    let reader = reader();
    let expected: Value = serde_json::from_slice(&std::fs::read(repository_root().join("tests/expected_synthetic.json")).unwrap()).unwrap();
    for (name, want) in expected.as_object().unwrap() {
        let content = sample_files(&[name]).remove(0).content;
        let password = want["password"].as_str().unwrap_or_default().to_string();
        if !password.is_empty() {
            assert_eq!(reader.read(&content, &[], &[]).unwrap_err().code(), "locked", "{name}");
        }
        let opened = reader.read(&content, std::slice::from_ref(&password), &[]).unwrap_or_else(|error| panic!("{name}: {error:?}"));
        let statement = opened.statement;
        let sum = |is_in: bool| statement.lines.iter().map(|line| line.amount).filter(|amount| (amount.0 > 0) == is_in).sum::<Money>().abs();
        assert_eq!(statement.reader.as_str(), want["reader"], "{name}");
        assert_eq!(statement.lines.len() as u64, want["lines"], "{name}");
        assert_eq!(statement.issues.is_empty(), want["status"] != "held", "{name}: {:?}", statement.issues);
        for (key, actual) in [("total_in", sum(true)), ("total_out", sum(false)), ("total_buy", sum(true)), ("total_sell", sum(false))] {
            if let Some(units) = want[key].as_i64() {
                assert_eq!(actual, Money::from_units(units), "{name} {key}");
            }
        }
        let pocket = &statement.pockets[0];
        for (key, actual) in [
            ("opening_balance", pocket.opening_balance), ("closing_balance", if want["status"] == "held" { None } else { pocket.closing_balance }),
            ("previous_bill", statement.totals.previous_bill), ("current_bill", statement.totals.current_bill),
        ] {
            if let (Some(units), Some(actual)) = (want[key].as_i64(), actual) {
                assert_eq!(actual, Money::from_units(units), "{name} {key}");
            }
        }
        if let Some(count) = want["pockets"].as_u64() {
            assert_eq!(statement.pockets.len() as u64, count, "{name}");
        }
    }
}

/// FSD 3.3 and the finish line of stage 1: an empty profile takes any statement at once.
#[test]
fn creates_members_and_accounts_from_an_empty_profile() {
    let (book, result, _) = upload(&empty_book(), reader(), sample_files(&GOOD_FILES), false);
    assert_eq!(result.file_count, GOOD_FILES.len());
    assert_consistent(&book);
    let kinds: Vec<AccountKind> = book.bank_accounts.iter().map(|account| account.kind).collect();
    for kind in [AccountKind::Bank, AccountKind::CreditCard, AccountKind::EWallet, AccountKind::Investment] {
        assert!(kinds.contains(&kind), "{kind:?}");
    }
    assert!(book.bank_accounts.iter().all(|account| !account.is_confirmed));
    let card = book.bank_accounts.iter().find(|account| account.kind == AccountKind::CreditCard).unwrap();
    let ledger = book.ledger_accounts.iter().find(|ledger| ledger.id == card.ledger_account_id).unwrap();
    assert_eq!((ledger.account_type.as_str(), ledger.code.as_str()), ("liability", "2100-1"));
}

/// FSD 3.1: the same content is refused, inside one upload and later.
#[test]
fn never_stores_a_file_twice() {
    let reader = reader();
    let mut twice = sample_files(&["gopay.pdf", "gopay.pdf"]);
    twice[1].name = "renamed.pdf".to_string();
    let preview = preview_statements(&empty_book(), reader, &RealSystem, twice);
    assert_eq!(preview.files[1].status, FileStatus::DuplicateInUpload);
    let (book, _, _) = commit_preview(preview, &RealSystem).unwrap();
    let again = preview_statements(&book, reader, &RealSystem, sample_files(&["gopay.pdf"]));
    assert_eq!(again.files[0].status, FileStatus::Duplicate);
    assert_eq!(commit_preview(again, &RealSystem).unwrap_err().code, "nothing_to_save");
}

/// FSD 3.4 and 3.9: overlapping files share rows, and a void keeps what the other file holds.
#[test]
fn overlapping_files_share_rows_and_survive_a_void() {
    let reader = reader();
    let (part, _, _) = upload(&empty_book(), reader, sample_files(&["jago_pocket_partial.pdf"]), false);
    let (full, result, _) = upload(&part, reader, sample_files(&["jago_pocket_full.pdf"]), false);
    assert_eq!((part.statement_lines.len(), result.new_line_count, full.statement_lines.len()), (6, 2, 8));
    assert_eq!(full.bank_accounts.len(), 1);

    let mut book = full.clone();
    let first = book.statement_files[0].id.clone();
    assert_eq!(files::count_void_lines(&book, &first), 0);
    files::void_statement(&mut book, &RealSystem, &first).unwrap();
    assert_eq!(book.statement_lines.len(), 8);
    let second = book.statement_files[0].id.clone();
    assert_eq!(files::void_statement(&mut book, &RealSystem, &second), Ok(8));
    assert!(book.statement_lines.is_empty() && book.statement_file_lines.is_empty() && book.statement_balances.is_empty());

    let (again, _, _) = upload(&book, reader, sample_files(&["jago_pocket_partial.pdf", "jago_pocket_full.pdf"]), false);
    assert_eq!(sorted_keys(&again), sorted_keys(&full), "uploading again gives the same rows");
}

/// FSD 3.2: a file with wrong totals is held, a locked one waits for its password.
#[test]
fn holds_wrong_totals_and_unlocks_with_a_password() {
    let reader = reader();
    let mut preview = preview_statements(&empty_book(), reader, &RealSystem, sample_files(&["jago_pocket_wrong_total.pdf", "mandiri_savings_locked.pdf"]));
    assert!(matches!(preview.files[0].status, FileStatus::Held(_)));
    assert_eq!(preview.files[1].status, FileStatus::Locked(false));
    assert!(preview.draft.bank_accounts.is_empty(), "unusable files create no account");
    assert_eq!(unlock_files(&mut preview, reader, &RealSystem, 1, "wrong"), 0);
    assert_eq!(preview.files[1].status, FileStatus::Locked(true));
    assert_eq!(unlock_files(&mut preview, reader, &RealSystem, 1, "contoh123"), 1);
    let (book, result, _) = commit_preview(preview, &RealSystem).unwrap();
    assert_eq!(result.file_count, 1);
    assert_eq!(book.bank_accounts[0].pdf_password, "contoh123", "the next file opens by itself");
    assert_eq!(book.bank_accounts[0].name, "Mandiri");
}

/// FSD 3.4: look-alikes wait for an answer, and "same" points to the stored row.
#[test]
fn look_alikes_need_an_answer() {
    let reader = reader();
    let (mut book, _, _) = upload(&empty_book(), reader, sample_files(&["jago_pocket_partial.pdf"]), false);
    for line in &mut book.statement_lines {
        line.description.push_str(" lama");
        line.dedup_key = files::build_dedup_key(&RealSystem, line);
    }
    let preview = preview_statements(&book, reader, &RealSystem, sample_files(&["jago_pocket_full.pdf"]));
    assert_eq!(count_questions(&preview), 6);
    assert_eq!(commit_preview(preview, &RealSystem).unwrap_err().code, "decisions_open");
    let (same, _, _) = upload(&book, reader, sample_files(&["jago_pocket_full.pdf"]), true);
    let (different, _, _) = upload(&book, reader, sample_files(&["jago_pocket_full.pdf"]), false);
    assert_eq!((same.statement_lines.len(), different.statement_lines.len()), (8, 14));
    assert_consistent(&same);
    assert_consistent(&different);
}

/// FSD 2.3 and 3.10: moving a file away and joining the accounts again gives the same rows.
#[test]
fn moving_and_merging_accounts_keeps_every_row_once() {
    let reader = reader();
    let (original, _, _) = upload(&empty_book(), reader, sample_files(&["jago_pocket_partial.pdf", "jago_pocket_full.pdf"]), false);
    let mut book = original.clone();
    let source = book.bank_accounts[0].clone();
    let pocket = model::ParsedPocket { number: None, label: "Lain".into(), opening_balance: None, closing_balance: None };
    let content = sample_files(&["jago_pocket_partial.pdf"]).remove(0).content;
    let statement = model::ParsedStatement { owner_name: "Orang Lain".into(), ..reader.read(&content, &[], &[]).unwrap().statement };
    let other = masters::create_bank_account(&mut book, &RealSystem, &statement, &pocket).unwrap();
    let file = book.statement_files[1].id.clone();
    files::reassign_statement(&mut book, &RealSystem, &file, &other).unwrap();
    assert_consistent(&book);
    assert_eq!(book.statement_lines.iter().filter(|line| line.bank_account_id == source.id).count(), 6);
    assert_eq!(book.statement_lines.iter().filter(|line| line.bank_account_id == other).count(), 8);

    masters::merge_bank_accounts(&mut book, &RealSystem, &other, &source.id).unwrap();
    assert_consistent(&book);
    assert_eq!(sorted_keys(&book), sorted_keys(&original));
    assert_eq!(book.bank_accounts.len(), 1);
}

/// FSD 3.7: a partly covered month shows its last day, and a bill completes its month.
#[test]
fn reports_covered_months() {
    let reader = reader();
    let (part, _, _) = upload(&empty_book(), reader, sample_files(&["jago_pocket_partial.pdf"]), false);
    let coverage = build_coverage(&part);
    assert!(matches!(coverage.accounts[0].states[0], MonthState::Partial(_)), "{coverage:?}");
    assert_eq!(coverage.last_complete_month, None);
    let (full, _, _) = upload(&part, reader, sample_files(&["jago_pocket_full.pdf"]), false);
    let coverage = build_coverage(&full);
    assert_eq!(coverage.accounts[0].states, [MonthState::Complete]);
    assert_eq!(coverage.last_complete_month, Some(coverage.months[0]));
}

/// FSD 1.1 to 1.3: the full life of profiles on disk, with nothing readable in the files.
#[test]
fn profiles_are_separate_and_encrypted() {
    let (store, folder) = temporary_store("profiles");
    let defaults = infrastructure::BuiltInDefaults(RealSystem);
    let real = profiles::create_profile(&store, &defaults, &RealSystem, " Keluarga ", ProfileKind::Real).unwrap();
    assert_eq!(profiles::create_profile(&store, &defaults, &RealSystem, "keluarga", ProfileKind::Test).unwrap_err().code, "profile_name_taken");
    let (_, book) = profiles::open_profile(&store, &RealSystem, &real.id).unwrap();
    let (book, _, _) = upload(&book, reader(), sample_files(&GOOD_FILES), false);
    let mut book = book;
    logic::posting::rebuild_journals(&mut book, &RealSystem);
    store.save(&real.id, &book).unwrap();
    for _ in 0..4 {
        store.backup(&real.id, 3).unwrap();
    }
    assert_eq!(store.load(&real.id).unwrap(), book, "everything comes back unchanged");

    let stored = std::fs::read(folder.join("profiles").join(&real.id).join("data.pb3")).unwrap();
    for secret in ["SQLite format", "Mandiri", book.members[0].display_name.as_str()] {
        assert!(!stored.windows(secret.len()).any(|part| part == secret.as_bytes()), "{secret} is readable");
    }
    assert_eq!(std::fs::read_dir(folder.join("profiles").join(&real.id).join("backups")).unwrap().count(), 3);

    let settings_only = profiles::copy_profile(&store, &RealSystem, &real.id, "Coba", false).unwrap();
    let everything = profiles::copy_profile(&store, &RealSystem, &real.id, "Coba lengkap", true).unwrap();
    assert_eq!(settings_only.kind, ProfileKind::Test);
    assert!(store.load(&settings_only.id).unwrap().statement_lines.is_empty());
    assert_eq!(store.load(&everything.id).unwrap().statement_lines, book.statement_lines);
    assert_eq!(profiles::clear_profile(&store, &RealSystem, &real.id).unwrap_err().code, "real_profile_protected");
    let cleared = profiles::clear_profile(&store, &RealSystem, &everything.id).unwrap();
    assert!(cleared.statement_lines.is_empty() && cleared.journal_entries.is_empty() && !cleared.bank_accounts.is_empty());
    assert_eq!(store.load(&real.id).unwrap(), book, "other profiles are untouched");

    let safe_place = folder.join("safe");
    std::fs::create_dir_all(&safe_place).unwrap();
    let safe_place = safe_place.to_str().unwrap().to_string();
    assert_eq!(profiles::delete_profile(&store, &real.id, "salah", &safe_place).unwrap_err().code, "profile_name_mismatch");
    assert_eq!(profiles::delete_profile(&store, &real.id, "Keluarga", "").unwrap_err().code, "backup_folder_missing");
    profiles::delete_profile(&store, &real.id, "Keluarga", &safe_place).unwrap();
    assert_eq!(profiles::list_profiles(&store).unwrap().len(), 2);
    let backup = std::fs::read_dir(&safe_place).unwrap().next().expect("a backup was written").unwrap().path();
    let backup = backup.to_str().unwrap();
    assert_eq!(profiles::restore_profile(&store, backup, "").unwrap().name, "Keluarga");
    assert_eq!(store.load(&real.id).unwrap(), book, "the backup brings everything back");
    assert_eq!(profiles::restore_profile(&store, backup, "").unwrap_err().code, "profile_exists");
    std::fs::write(backup, "x").unwrap();
    assert_eq!(profiles::restore_profile(&store, backup, "").unwrap_err().code, "backup_damaged");
    std::fs::remove_dir_all(folder).unwrap();
}

/// FSD 3.3: a later file is recognised by its number.
#[test]
fn recognises_a_known_number() {
    let reader = reader();
    let (book, _, _) = upload(&empty_book(), reader, sample_files(&["jago_pocket_partial.pdf"]), false);
    let preview = preview_statements(&book, reader, &RealSystem, sample_files(&["jago_pocket_full.pdf", "jago_monthly_two_pockets.pdf"]));
    assert_eq!(preview.files[0].detected_by, DetectedBy::Number);
}

/// Returns date, amount, text and twin number of all rows. Ids differ between runs.
fn sorted_keys(book: &Book) -> Vec<(String, i64, String, u32)> {
    let mut keys: Vec<_> = book.statement_lines.iter().map(|line| (format!("{} {}", line.date, line.time), line.amount.0, line.description.clone(), line.occurrence)).collect();
    keys.sort();
    keys
}

/// FSD 3.2 and 3.7: the template reports rows without a date and takes a typed period.
#[test]
fn template_keeps_every_row_and_its_period() {
    let day = |month, day| Some(Date::new(2026, month, day).unwrap());
    let read = |content: Vec<u8>| preview_statements(&empty_book(), reader(), &RealSystem, vec![logic::upload::UploadedFile { name: "a.xlsx".into(), content }]);
    let preview = read(template("BNI", "Raka Pratama", [None, None], &[(day(12, 3), "Kopi", -20_000), (None, "Terima bonus", 500_000), (None, "Bayar sekolah", -500_000)]));
    let FileStatus::Held(issues) = &preview.files[0].status else { panic!("rows without a date must hold the file") };
    assert_eq!(*issues, [TotalIssue::MissingDate { row: 11 }, TotalIssue::MissingDate { row: 12 }]);

    let rows = [(day(9, 2), "BAYAR 4000123456785678 TOKO", -20_000), (day(12, 5), "Kopi", -10_000)];
    let (book, _, _) = upload(&empty_book(), reader(), vec![
        logic::upload::UploadedFile { name: "a.xlsx".into(), content: template("BNI", "Raka Pratama", [day(9, 1), day(9, 30)], &rows[..1]) },
        logic::upload::UploadedFile { name: "b.xlsx".into(), content: template("BNI", "Raka Pratama", [day(12, 1), day(12, 31)], &rows[1..]) },
    ], false);
    assert!(book.statement_lines.iter().any(|line| line.description == "BAYAR 4000********5678 TOKO"));
    let coverage = build_coverage(&book);
    assert_eq!(coverage.accounts[0].states, [MonthState::Complete, MonthState::Missing, MonthState::Missing, MonthState::Complete]);
    assert_eq!(coverage.gaps, [(book.bank_accounts[0].id.clone(), vec![Date::new(2026, 10, 1).unwrap(), Date::new(2026, 11, 1).unwrap()])]);
}

//! Helpers shared by the tests.
#![allow(dead_code, missing_docs, reason = "not every test file uses every helper")]

use infrastructure::key_protection::platform_key_protection;
use infrastructure::pdf::PdfEngine;
use infrastructure::{BuiltInDefaults, FileProfileStore, RealSystem, StatementFileReader};
use logic::ports::Defaults;
use logic::upload::{LinePlan, Preview, UploadedFile, preview_statements};
use model::Book;
use std::path::{Path, PathBuf};

/// Returns the root of the repository.
pub fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Returns the one reader all tests share, because PDFium can only be loaded once.
///
/// The library comes from `vendor/pdfium` or from `PDFIUM_LIBRARY`.
pub fn reader() -> &'static StatementFileReader {
    static READER: std::sync::OnceLock<StatementFileReader> = std::sync::OnceLock::new();
    READER.get_or_init(load_reader)
}

/// Loads the PDF engine.
fn load_reader() -> StatementFileReader {
    let name = if cfg!(windows) { "pdfium.dll" } else { "libpdfium.so" };
    let path = std::env::var_os("PDFIUM_LIBRARY").map_or_else(|| repository_root().join("vendor/pdfium").join(name), PathBuf::from);
    StatementFileReader::new(PdfEngine::load(&path).expect("PDFium library is available"))
}

/// Reads made-up statements from `/tests/statements`.
pub fn sample_files(names: &[&str]) -> Vec<UploadedFile> {
    let folder = repository_root().join("tests/statements");
    names.iter().map(|name| UploadedFile { name: name.to_string(), content: std::fs::read(folder.join(name)).unwrap() }).collect()
}

/// Returns a new book with default master data only.
pub fn empty_book() -> Book {
    BuiltInDefaults(RealSystem).starting_book()
}

/// Uploads files into a book and answers every look-alike question the same way.
pub fn upload(book: &Book, reader: &StatementFileReader, files: Vec<UploadedFile>, same: bool) -> (Book, logic::upload::CommitResult, Preview) {
    let mut preview = preview_statements(book, reader, &RealSystem, files);
    for index in 0..preview.files.len() {
        logic::upload::answer_possible_duplicate(&mut preview, index, None, same);
    }
    logic::upload::commit_preview(preview, &RealSystem).expect("preview can be stored")
}

/// Counts the unanswered look-alike rows of a preview.
pub fn count_questions(preview: &Preview) -> usize {
    preview.files.iter().flat_map(|file| &file.lines).filter(|(_, plan)| matches!(plan, LinePlan::Possible { is_same: None, .. })).count()
}

/// Creates a store in a new temporary folder.
pub fn temporary_store(name: &str) -> (FileProfileStore, PathBuf) {
    let folder = std::env::temp_dir().join(format!("punya-bujet-3-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    (FileProfileStore::new(folder.clone(), platform_key_protection()), folder)
}

/// Checks the links that must always hold inside a book.
pub fn assert_consistent(book: &Book) {
    use std::collections::HashSet;
    let lines: HashSet<&String> = book.statement_lines.iter().map(|line| &line.id).collect();
    let numbers: std::collections::HashMap<&String, &String> = book.bank_account_numbers.iter().map(|number| (&number.id, &number.bank_account_id)).collect();
    let linked: HashSet<&String> = book.statement_file_lines.iter().map(|link| &link.statement_line_id).collect();
    assert_eq!(linked, lines, "every row belongs to a file and every link has its row");
    for line in &book.statement_lines {
        assert_eq!(numbers.get(&line.bank_account_number_id), Some(&&line.bank_account_id), "pocket and account of a row fit together");
        assert_eq!(line.dedup_key, logic::files::build_dedup_key(&RealSystem, line), "the hash is up to date");
    }
    let keys: HashSet<(&String, u32)> = book.statement_lines.iter().map(|line| (&line.dedup_key, line.occurrence)).collect();
    assert_eq!(keys.len(), lines.len(), "no row exists twice");
}

/// Fills in the Excel template: name, owner, period and rows of day, text and rupiah.
pub fn template(label: &str, owner: &str, period: [Option<model::Date>; 2], rows: &[(Option<model::Date>, &str, i64)]) -> Vec<u8> {
    use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};
    let format = Format::new().set_num_format("dd/mm/yyyy");
    let excel_day = |day: &model::Date| ExcelDateTime::parse_from_str(&day.to_string()).unwrap();
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name("Mutasi").unwrap().write(2, 1, label).unwrap().write(3, 1, owner).unwrap().write(4, 1, 0).unwrap();
    sheet.write(5, 1, rows.iter().map(|(_, _, amount)| *amount as f64).sum::<f64>()).unwrap();
    for (row, day) in [6, 7].into_iter().zip(period.iter().flatten()) {
        sheet.write_datetime_with_format(row, 1, excel_day(day), &format).unwrap();
    }
    for (row, (day, text, amount)) in (9..).zip(rows) {
        if let Some(day) = day {
            sheet.write_datetime_with_format(row, 0, excel_day(day), &format).unwrap();
        }
        sheet.write(row, 1, *text).unwrap().write(row, if *amount > 0 { 3 } else { 4 }, amount.abs() as f64).unwrap();
    }
    workbook.save_to_buffer().unwrap()
}

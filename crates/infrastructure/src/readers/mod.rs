//! Feature 3.2: one reader per statement layout.
//!
//! A reader is chosen by what the first page says, never by the file name.

mod bibit;
mod credit_card;
mod excel;
mod gopay;
mod jago;
mod mandiri;
mod table;
mod template;

use crate::pdf::{PdfContent, PdfEngine};
use logic::ports::{OpenedStatement, SampleAnalysis, StatementReader};
use model::{Date, Money, ParsedLine, ParsedStatement, ReadError, ReaderKind, StatementTemplate};
use regex::Regex;

/// First bytes of every PDF.
const PDF_SIGNATURE: &[u8] = b"%PDF-";
/// First bytes of every XLSX, which is a ZIP file.
const ZIP_SIGNATURE: &[u8] = b"PK";

/// Reads PDFs, the Excel template and the files templates describe, from their bytes.
pub struct StatementFileReader {
    /// The PDF engine.
    engine: PdfEngine,
}

impl StatementFileReader {
    /// Wraps a loaded PDF engine.
    pub fn new(engine: PdfEngine) -> StatementFileReader {
        StatementFileReader { engine }
    }
}

impl StatementReader for StatementFileReader {
    /// Opens a file by its real type and hands it to the matching reader. (FSD 3.2)
    fn read(&self, content: &[u8], passwords: &[String], templates: &[StatementTemplate]) -> Result<OpenedStatement, ReadError> {
        if !content.starts_with(PDF_SIGNATURE) {
            let built_in = if content.starts_with(ZIP_SIGNATURE) { excel::read(content) } else { Err(ReadError::UnsupportedFile) };
            let statement = match built_in {
                Err(ReadError::UnsupportedFile) => template::read(&template::Source::open(content)?, templates)?,
                other => other?,
            };
            return Ok(OpenedStatement { statement, password: String::new() });
        }
        let pdf = self.engine.open(content, passwords)?;
        let statement = match read_pdf(&pdf) {
            Err(ReadError::UnknownLayout) => template::read(&template::Source::Pdf(&pdf), templates)?,
            other => other?,
        };
        Ok(OpenedStatement { statement, password: pdf.password })
    }

    /// Opens a sample and guesses its columns. (FSD 2.4)
    fn analyze_sample(&self, content: &[u8], password: &str) -> Result<SampleAnalysis, ReadError> {
        if !content.starts_with(PDF_SIGNATURE) {
            return Ok(template::analyze(&template::Source::open(content)?));
        }
        let pdf = self.engine.open(content, &[password.to_string()])?;
        Ok(template::analyze(&template::Source::Pdf(&pdf)))
    }
}

/// Picks the reader by the marks on the first page. (FSD 3.2, `select_reader`)
fn read_pdf(pdf: &PdfContent) -> Result<ParsedStatement, ReadError> {
    let first = pdf.pages.first().map(|page| page.text()).unwrap_or_default();
    let has = |mark: &str| first.contains(mark);
    if has("Pocket Transactions History") {
        jago::read(pdf, &first, ReaderKind::JagoPocket)
    } else if has("Monthly Statements") {
        jago::read(pdf, &first, ReaderKind::JagoMonthly)
    } else if has("e-Statement") && has("Menara Mandiri") {
        mandiri::read(pdf)
    } else if has("Lembar Tagihan Kartu Kredit") {
        credit_card::read(pdf, &first)
    } else if has("Total Coins") && has("E-statement") {
        gopay::read(pdf, &first)
    } else if has("PT BIBIT") && has("Transaction History") {
        bibit::read(pdf, &first)
    } else {
        Err(ReadError::UnknownLayout)
    }
}

/// Builds a pattern that is part of the code and therefore known to be valid.
fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("built-in pattern is valid")
}

/// Turns a missing piece into "the bank changed its layout".
fn require<T>(piece: Option<T>) -> Result<T, ReadError> {
    piece.ok_or(ReadError::LayoutChanged)
}

/// Finds a pattern and returns its groups, or reports a changed layout.
fn find_groups<'t>(text: &'t str, expression: &str) -> Result<regex::Captures<'t>, ReadError> {
    require(pattern(expression).captures(text))
}

/// Reads a day, month name and year from three groups, starting at the given one.
fn read_date(groups: &regex::Captures<'_>, first: usize) -> Result<Date, ReadError> {
    require(Date::from_parts(&groups[first], &groups[first + 1], &groups[first + 2]))
}

/// Cleans printed text: single spaces, plain ampersands and a repaired "Gift".
fn clean_text(text: &str) -> String {
    let joined = text.replace("&amp;", "&").split_whitespace().collect::<Vec<_>>().join(" ");
    pattern(r"\bGi ft\b").replace_all(&joined, "Gift").into_owned()
}

/// Hides the middle of a full card number, so it is never stored. (FSD 3.2, `normalize_row`)
fn mask_card_numbers(text: &str) -> String {
    // Built once: the Excel template may hold thousands of rows.
    static CARD_NUMBER: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    CARD_NUMBER.get_or_init(|| pattern(r"\b(\d{4})\d{8}(\d{4})\b")).replace_all(text, "$1********$2").into_owned()
}

/// Starts a row with only the facts every layout has.
fn new_line(pocket: usize, date: Date, amount: Money, description: &str, line_type: &str) -> ParsedLine {
    ParsedLine {
        pocket,
        date,
        time: String::new(),
        amount,
        description: clean_text(description),
        line_type: clean_text(line_type),
        note: String::new(),
        balance_after: None,
        external_id: String::new(),
        payment_method: String::new(),
        units: String::new(),
        unit_price: String::new(),
    }
}

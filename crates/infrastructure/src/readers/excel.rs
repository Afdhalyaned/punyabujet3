//! The Excel template, for accounts whose statements cannot be downloaded.

use super::{mask_card_numbers, new_line};
use calamine::{Data, Range, Reader, Xlsx};
use model::{Date, Money, ParsedLine, ParsedPocket, ParsedStatement, ReadError, ReaderKind, StatementTotals, TotalIssue};
use std::io::Cursor;

/// Name of the sheet that holds the transactions.
const SHEET_NAME: &str = "Mutasi";
/// Column B holds the values of the header.
const HEADER_COLUMN: u32 = 1;
/// Header rows, counted from zero: account name, owner, opening and closing balance.
const HEADER_ROWS: [u32; 4] = [2, 3, 4, 5];
/// Rows with the first and last day the file covers, counted from zero. Both may stay empty.
const PERIOD_ROWS: [u32; 2] = [6, 7];
/// First row with a transaction, counted from zero.
const FIRST_ROW: u32 = 9;
/// Last column of a transaction, counted from zero.
const LAST_COLUMN: u32 = 4;
/// Cents in one rupiah, for numbers typed in Excel.
const CENTS_PER_UNIT: f64 = 100.0;

/// Reads a filled-in template.
///
/// Rules: the owner and the period may stay empty, everything else in the header is needed.
/// Without a period the first and last transaction decide. A filled row without a date is
/// reported by its number, because leaving it out would lose a transaction.
/// Check: opening balance + all rows = closing balance.
///
/// # Errors
/// `UnsupportedFile` for any other workbook, `IncompleteTemplate` when a needed cell is empty
/// or a date is not a real Excel date.
pub fn read(content: &[u8]) -> Result<ParsedStatement, ReadError> {
    let mut workbook: Xlsx<_> = Xlsx::new(Cursor::new(content)).map_err(|_| ReadError::UnsupportedFile)?;
    let sheet = workbook.worksheet_range(SHEET_NAME).map_err(|_| ReadError::UnsupportedFile)?;
    let label = read_text(&sheet, HEADER_ROWS[0], HEADER_COLUMN);
    let owner_name = read_text(&sheet, HEADER_ROWS[1], HEADER_COLUMN);
    let opening = read_money(&sheet, HEADER_ROWS[2], HEADER_COLUMN);
    let closing = read_money(&sheet, HEADER_ROWS[3], HEADER_COLUMN);
    let (Some(opening), Some(closing), false) = (opening, closing, label.is_empty()) else { return Err(ReadError::IncompleteTemplate) };

    let mut lines: Vec<ParsedLine> = Vec::new();
    let mut balance = opening;
    let mut issues = Vec::new();
    for row in FIRST_ROW..=sheet.end().map_or(0, |end| end.0) {
        let Some(date) = read_date(&sheet, row, 0)? else {
            if (1..=LAST_COLUMN).any(|column| !read_text(&sheet, row, column).is_empty()) {
                issues.push(TotalIssue::MissingDate { row: row as usize + 1 });
            }
            continue;
        };
        let amount = read_money(&sheet, row, 3).unwrap_or_default() - read_money(&sheet, row, 4).unwrap_or_default();
        balance += amount;
        let line = new_line(0, date, amount, &mask_card_numbers(&read_text(&sheet, row, 1)), "Template");
        lines.push(ParsedLine { note: mask_card_numbers(&read_text(&sheet, row, 2)), balance_after: Some(balance), ..line });
    }
    let (from, to) = (read_date(&sheet, PERIOD_ROWS[0], HEADER_COLUMN)?, read_date(&sheet, PERIOD_ROWS[1], HEADER_COLUMN)?);
    let dates = || lines.iter().map(|line| line.date);
    // A transaction outside the typed period makes it wider, so no row is left uncovered.
    let (Some(period_start), Some(period_end)) = (dates().chain(from).min(), dates().chain(to).max()) else { return Err(ReadError::IncompleteTemplate) };
    let difference = closing - balance;
    if difference != Money::ZERO {
        issues.push(TotalIssue::TotalMismatch { label: label.clone(), difference });
    }
    Ok(ParsedStatement {
        reader: ReaderKind::ExcelTemplate,
        template_id: None,
        owner_name,
        period_start,
        period_end,
        pockets: vec![ParsedPocket { number: None, label, opening_balance: Some(opening), closing_balance: Some(closing) }],
        lines,
        totals: StatementTotals::default(),
        issues,
    })
}

/// Reads a cell as trimmed text. Missing cells are empty.
fn read_text(sheet: &Range<Data>, row: u32, column: u32) -> String {
    sheet.get_value((row, column)).map(|cell| cell.to_string().trim().to_string()).unwrap_or_default()
}

/// Reads a cell as a day, or `None` when it is empty.
fn read_date(sheet: &Range<Data>, row: u32, column: u32) -> Result<Option<Date>, ReadError> {
    match sheet.get_value((row, column)) {
        None | Some(Data::Empty) => Ok(None),
        Some(Data::DateTime(value)) => {
            let (year, month, day, ..) = value.to_ymd_hms_milli();
            Date::new(i32::from(year), month, day).ok_or(ReadError::IncompleteTemplate).map(Some)
        }
        Some(_) => Err(ReadError::IncompleteTemplate),
    }
}

/// Reads a cell as money, or `None` when it holds no number.
fn read_money(sheet: &Range<Data>, row: u32, column: u32) -> Option<Money> {
    match sheet.get_value((row, column))? {
        Data::Int(units) => Some(Money::from_units(*units)),
        Data::Float(units) => Some(Money((units * CENTS_PER_UNIT).round() as i64)),
        _ => None,
    }
}

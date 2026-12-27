//! Turns any file into rows of cells, the common ground of all layouts described by the user.

use crate::pdf::{PdfContent, Word, group_rows, join_words};
use calamine::{Data, Reader, Xlsx};
use model::ReadError;
use std::io::Cursor;

/// Words of a PDF closer than this many points belong to one cell.
const CELL_GAP: f32 = 7.0;
/// Words of a PDF whose tops are closer than this stand in one row.
const ROW_GAP: f32 = 4.0;
/// Characters that may separate the cells of a text file.
const SEPARATORS: [char; 4] = [',', ';', '\t', '|'];
/// A text file is a table when at least this many lines have at least this many cells.
const MIN_TABLE_SIZE: (usize, usize) = (2, 3);
/// Lines looked at to find the separator.
const SAMPLE_LINES: usize = 200;

/// A piece of a row with its place. In CSV and Excel the place is the number of the column.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    /// The text, trimmed.
    pub text: String,
    /// Left edge.
    pub left: f32,
    /// Right edge.
    pub right: f32,
}

/// One row with the distance to the row above, in points. Zero in CSV and Excel.
#[derive(Clone, Debug, Default)]
pub struct TableRow {
    /// Cells from left to right. Empty ones are left out.
    pub cells: Vec<Cell>,
    /// Page of a PDF, counted from zero.
    pub page: usize,
    /// Height on the page.
    pub top: f32,
}

impl TableRow {
    /// Returns the row as one line of text.
    pub fn text(&self) -> String {
        self.cells.iter().map(|cell| cell.text.as_str()).collect::<Vec<_>>().join(" ")
    }
}

/// Reads the rows of a PDF.
///
/// Rules: `is_split` keeps every word apart. That is what the rows of a table need, because a long
/// description may come close to the next column. Titles are read as whole phrases.
pub fn read_pdf_rows(pdf: &PdfContent, is_split: bool) -> Vec<TableRow> {
    let mut rows = Vec::new();
    for (page, content) in pdf.pages.iter().enumerate() {
        for words in group_rows(content.words(), ROW_GAP) {
            let top = words[0].top;
            let mut groups: Vec<Vec<Word>> = Vec::new();
            for word in words {
                match groups.last_mut() {
                    Some(group) if !is_split && word.left - group[group.len() - 1].right < CELL_GAP => group.push(word),
                    _ => groups.push(vec![word]),
                }
            }
            let cells = groups.iter().map(|group| Cell { text: join_words(group), left: group[0].left, right: group[group.len() - 1].right }).collect();
            rows.push(TableRow { cells, page, top });
        }
    }
    rows
}

/// Reads the rows of a text file such as CSV.
///
/// # Errors
/// `UnsupportedFile` when the content is no table of text.
pub fn read_csv_rows(content: &[u8]) -> Result<Vec<TableRow>, ReadError> {
    if content.contains(&0) {
        return Err(ReadError::UnsupportedFile);
    }
    let text = match std::str::from_utf8(content) {
        Ok(text) => text.trim_start_matches('\u{feff}').to_string(),
        // Older bank exports use one byte per letter.
        Err(_) => content.iter().map(|byte| char::from(*byte)).collect(),
    };
    let count = |separator: char| text.lines().take(SAMPLE_LINES).filter(|line| line.matches(separator).count() + 1 >= MIN_TABLE_SIZE.1).count();
    let separator = SEPARATORS.into_iter().rev().max_by_key(|separator| count(*separator)).filter(|separator| count(*separator) >= MIN_TABLE_SIZE.0).ok_or(ReadError::UnsupportedFile)?;
    Ok(split_csv(&text, separator).into_iter().map(|cells| numbered_row(cells.into_iter())).collect())
}

/// Splits text into lines and cells. Quotes protect separators and line breaks.
fn split_csv(text: &str, separator: char) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell, mut is_quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '"' if is_quoted && letters.peek() == Some(&'"') => {
                cell.push('"');
                letters.next();
            }
            '"' if is_quoted || cell.trim().is_empty() => is_quoted = !is_quoted,
            '\r' if !is_quoted => {}
            '\n' if !is_quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            _ if letter == separator && !is_quoted => row.push(std::mem::take(&mut cell)),
            _ => cell.push(letter),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

/// Reads the rows of the first sheet of an Excel file.
///
/// # Errors
/// `UnsupportedFile` when it cannot be opened as XLSX.
pub fn read_excel_rows(content: &[u8]) -> Result<Vec<TableRow>, ReadError> {
    let mut workbook: Xlsx<_> = Xlsx::new(Cursor::new(content)).map_err(|_| ReadError::UnsupportedFile)?;
    let sheet = workbook.worksheet_range_at(0).and_then(Result::ok).ok_or(ReadError::UnsupportedFile)?;
    Ok(sheet.rows().map(|row| numbered_row(row.iter().map(describe_cell))).collect())
}

/// Writes an Excel cell as text. Numbers get a decimal point and dates the year first, whatever the
/// cell looks like in Excel. [`super::template`] understands both in every template.
fn describe_cell(cell: &Data) -> String {
    match cell {
        Data::DateTime(value) => {
            let (year, month, day, hour, minute, ..) = value.to_ymd_hms_milli();
            if (hour, minute) == (0, 0) { format!("{year:04}-{month:02}-{day:02}") } else { format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}") }
        }
        Data::Float(number) => format!("#{number:.2}"),
        Data::Int(number) => format!("#{number}"),
        other => other.to_string(),
    }
}

/// Builds a row whose places are column numbers. Some exports put an apostrophe in front of text.
fn numbered_row(cells: impl Iterator<Item = String>) -> TableRow {
    let cells = cells.enumerate().map(|(index, text)| Cell { text: text.trim().trim_start_matches('\'').trim().to_string(), left: index as f32, right: index as f32 + 0.5 }).filter(|cell| !cell.text.is_empty()).collect();
    TableRow { cells, ..TableRow::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Quotes, other separators and plain text are told apart.
    #[test]
    fn splits_text_files() {
        let rows = read_csv_rows(b"Tgl;Ket;Jumlah\r\n01/12;\"Kopi; \"\"susu\"\"\";-20.000\n").unwrap();
        assert_eq!(rows[1].text(), "01/12 Kopi; \"susu\" -20.000");
        assert_eq!(rows[1].cells[2].left, 2.0);
        assert!(read_csv_rows(b"just a note\nwith two lines").is_err());
    }
}

//! Bibit investment history.

use super::{clean_text, find_groups, new_line, pattern, read_date, require};
use crate::pdf::PdfContent;
use model::{Money, ParsedLine, ParsedPocket, ParsedStatement, ReadError, ReaderKind, StatementTotals, TotalIssue};

/// Row that holds the owner's name.
const OWNER_ROW: usize = 4;

/// Reads a Bibit history.
///
/// Rules: every transaction is one full row. Money put in is plus, money taken out is minus,
/// seen from the investment account. Check: every row with a date must be readable.
pub fn read(pdf: &PdfContent, first_page: &str) -> Result<ParsedStatement, ReadError> {
    let period = find_groups(first_page, r"(\d\d) (\w{3}) (\d{4}) . (\d\d) (\w{3}) (\d{4})")?;
    let owner_name = clean_text(require(first_page.lines().nth(OWNER_ROW))?);
    let row_pattern = pattern(
        r"^(\d\d) (\w{3}) (\d{4}) (.+?) (Buy|Sell|Unit Dividend\S*|Switch\S*(?: \S+)?) ([\d,.]+) ([\d,.]+) ([\d,.]+|-) ([\d,.]+|-)$",
    );
    let dated = pattern(r"^\d\d \w{3} \d{4} ");
    let mut lines = Vec::new();
    let mut unread = 0;
    for text in pdf.pages.iter().map(|page| page.text()) {
        for row in text.lines().map(str::trim) {
            if let Some(groups) = row_pattern.captures(row) {
                let read = |index: usize| if &groups[index] == "-" { Some(Money::ZERO) } else { Money::parse_english(&groups[index]) };
                if let Some((bought, sold)) = read(8).zip(read(9)) {
                    let line = new_line(0, read_date(&groups, 1)?, bought - sold, &groups[4], &groups[5]);
                    lines.push(ParsedLine { units: groups[6].replace(',', ""), unit_price: groups[7].replace(',', ""), ..line });
                    continue;
                }
            }
            unread += usize::from(dated.is_match(row));
        }
    }
    let issues = if unread == 0 { Vec::new() } else { vec![TotalIssue::UnreadRows { rows: unread }] };
    Ok(ParsedStatement {
        reader: ReaderKind::Bibit,
        template_id: None,
        owner_name,
        period_start: read_date(&period, 1)?,
        period_end: read_date(&period, 4)?,
        pockets: vec![ParsedPocket { number: None, label: "Bibit".to_string(), opening_balance: None, closing_balance: None }],
        lines,
        totals: StatementTotals::default(),
        issues,
    })
}

//! Reads statements by the description a user made. (FSD 2.4)

use super::table::{Cell, TableRow, read_csv_rows, read_excel_rows, read_pdf_rows};
use super::{PDF_SIGNATURE, ZIP_SIGNATURE, mask_card_numbers, new_line, pattern};
use crate::pdf::PdfContent;
use logic::ports::SampleAnalysis;
use model::{Date, DateOrder, Money, ParsedLine, ParsedPocket, ParsedStatement, ReadError, ReaderKind, StatementTemplate, StatementTotals, TemplateConfig, TotalIssue};
use std::sync::OnceLock;

/// Lines of a sample shown to the user.
const SAMPLE_ROWS: usize = 60;
/// Rows of a PDF further apart than this do not belong to one transaction.
const MAX_CONTINUATION_GAP: f32 = 18.0;
/// A money column may start this far right of the word that belongs to it.
const MONEY_REACH: f32 = 70.0;
/// Fewest titles a row needs to be taken for the head of a table.
const MIN_TITLES: usize = 3;
/// Words that give a column away, best ones first. The order of the fields matters: a title is used once.
const TITLE_WORDS: [(&str, &[&str]); 8] = [
    ("date", &["tanggal", "tgl", "date"]),
    ("time", &["jam", "waktu", "time"]),
    ("money_out", &["debit", "debet", "keluar", "withdrawal", "db"]),
    ("money_in", &["kredit", "credit", "masuk", "deposit", "cr"]),
    ("balance", &["saldo", "balance"]),
    ("amount", &["jumlah", "nominal", "mutasi", "amount", "nilai"]),
    ("direction", &["d/k", "db/cr", "dk", "d/c", "jenis"]),
    ("description", &["keterangan", "uraian", "deskripsi", "description", "remark", "transaksi", "berita"]),
];
/// Texts that often stand in front of a value.
const LABEL_WORDS: [(&str, &[&str]); 5] = [
    ("owner_label", &["nama", "name"]),
    ("number_label", &["nomor rekening", "no. rekening", "no rekening", "account number", "account no"]),
    ("period_label", &["periode", "period"]),
    ("opening_label", &["saldo awal", "opening balance", "beginning balance"]),
    ("closing_label", &["saldo akhir", "closing balance", "ending balance"]),
];

/// A file opened far enough to look for a table.
pub enum Source<'a> {
    /// A PDF.
    Pdf(&'a PdfContent),
    /// Rows of a CSV or Excel file with its type.
    Rows(&'static str, Vec<TableRow>),
}

impl Source<'_> {
    /// Opens a CSV or Excel file.
    ///
    /// # Errors
    /// `UnsupportedFile` for anything else.
    pub fn open(content: &[u8]) -> Result<Source<'static>, ReadError> {
        if content.starts_with(PDF_SIGNATURE) {
            return Err(ReadError::UnsupportedFile);
        }
        if content.starts_with(ZIP_SIGNATURE) { Ok(Source::Rows("xlsx", read_excel_rows(content)?)) } else { Ok(Source::Rows("csv", read_csv_rows(content)?)) }
    }

    /// Returns the file type as stored in the template.
    fn file_type(&self) -> &'static str {
        match self {
            Source::Pdf(_) => "pdf",
            Source::Rows(file_type, _) => file_type,
        }
    }

    /// Returns the rows with whole phrases, and the same rows word by word.
    fn rows(&self) -> (Vec<TableRow>, Vec<TableRow>) {
        match self {
            Source::Pdf(pdf) => (read_pdf_rows(pdf, false), read_pdf_rows(pdf, true)),
            Source::Rows(_, rows) => (rows.clone(), rows.clone()),
        }
    }
}

/// Reads a file with the first template that fits.
///
/// # Errors
/// `UnknownLayout` when none fits.
pub fn read(source: &Source<'_>, templates: &[StatementTemplate]) -> Result<ParsedStatement, ReadError> {
    let (phrases, words) = source.rows();
    let fitting = templates.iter().filter(|template| template.status == "active" && template.file_type == source.file_type());
    let mut result = Err(ReadError::UnknownLayout);
    for template in fitting {
        if let Ok(statement) = read_with(&phrases, &words, template) {
            // One without open checks wins over one that only half fits.
            if statement.issues.is_empty() || result.is_err() {
                let is_done = statement.issues.is_empty();
                result = Ok(statement);
                if is_done {
                    break;
                }
            }
        }
    }
    result
}

/// Guesses the columns of a sample. (FSD 2.4, `analyze_sample`)
///
/// Rules: the row with the most known titles is the head of the table. The user checks the guess.
pub fn analyze(source: &Source<'_>) -> SampleAnalysis {
    let (phrases, _) = source.rows();
    let score = |row: &TableRow| row.cells.iter().filter(|cell| TITLE_WORDS.iter().any(|(_, words)| words.iter().any(|word| has_word(&cell.text, word)))).count();
    let head = phrases.iter().enumerate().max_by_key(|(index, row)| (score(row), std::cmp::Reverse(*index))).filter(|(_, row)| score(row) > 1);
    let titles: Vec<String> = head.map(|(_, row)| row.cells.iter().map(|cell| cell.text.clone()).collect()).unwrap_or_default();
    let mut config = TemplateConfig::default();
    let mut used: Vec<&String> = Vec::new();
    for (field, words) in TITLE_WORDS {
        let found = words.iter().find_map(|word| titles.iter().find(|title| !used.contains(title) && has_word(title, word)));
        if let Some(title) = found {
            used.push(title);
            *column_mut(&mut config, field) = title.clone();
        }
    }
    if config.money_in.is_empty() || config.money_out.is_empty() {
        // One of the two alone is a column of amounts under another name.
        let single = std::mem::take(&mut config.money_in) + &std::mem::take(&mut config.money_out);
        if config.amount.is_empty() {
            config.amount = single;
        }
    }
    let head_index = head.map_or(phrases.len(), |(index, _)| index);
    for (field, words) in LABEL_WORDS {
        let printed = words.iter().find_map(|word| phrases.iter().map(TableRow::text).find_map(|line| find_label(&line, word)));
        *label_mut(&mut config, field) = printed.unwrap_or_default();
    }
    let body: Vec<&Cell> = phrases.iter().skip(head_index + 1).flat_map(|row| &row.cells).collect();
    config.date_order = guess_date_order(&body);
    config.has_decimal_comma = guess_decimal_comma(&body);
    SampleAnalysis { file_type: source.file_type().to_string(), titles, lines: phrases.iter().skip(head_index.min(phrases.len().saturating_sub(1)).saturating_sub(4)).take(SAMPLE_ROWS).map(|row| row.cells.iter().map(|cell| cell.text.clone()).collect()).collect(), config }
}

/// Tells whether a title contains a word on its own.
fn has_word(title: &str, word: &str) -> bool {
    let title = title.to_lowercase();
    title == word || (word.len() > 2 && title.split(|letter: char| !letter.is_alphanumeric()).any(|part| part == word)) || (word.contains('/') && title.contains(word))
}

/// Finds a label in a line and returns it as printed.
fn find_label(line: &str, word: &str) -> Option<String> {
    let start = line.to_lowercase().find(word)?;
    line.get(start..start + word.len()).map(str::to_string)
}

/// Returns the column field with a name.
fn column_mut<'a>(config: &'a mut TemplateConfig, field: &str) -> &'a mut String {
    match field {
        "date" => &mut config.date,
        "time" => &mut config.time,
        "money_out" => &mut config.money_out,
        "money_in" => &mut config.money_in,
        "balance" => &mut config.balance,
        "amount" => &mut config.amount,
        "direction" => &mut config.direction,
        _ => &mut config.description,
    }
}

/// Returns the label field with a name.
fn label_mut<'a>(config: &'a mut TemplateConfig, field: &str) -> &'a mut String {
    match field {
        "owner_label" => &mut config.owner_label,
        "number_label" => &mut config.number_label,
        "period_label" => &mut config.period_label,
        "opening_label" => &mut config.opening_label,
        _ => &mut config.closing_label,
    }
}

/// Guesses the order of day and month: a number above twelve gives it away.
fn guess_date_order(cells: &[&Cell]) -> DateOrder {
    static DATE: OnceLock<regex::Regex> = OnceLock::new();
    let date = DATE.get_or_init(|| pattern(r"^(\d{1,4})[/.-](\d{1,2})(?:[/.-]\d{2,4})?\b"));
    let pairs = cells.iter().filter_map(|cell| date.captures(&cell.text)).map(|groups| (groups[1].to_string(), groups[2].parse::<u32>().unwrap_or(0)));
    for (first, second) in pairs {
        if first.len() == 4 {
            return DateOrder::YearFirst;
        }
        if second > 12 {
            return DateOrder::MonthFirst;
        }
    }
    DateOrder::DayFirst
}

/// Guesses the decimal sign by the last separator with two digits behind it.
fn guess_decimal_comma(cells: &[&Cell]) -> bool {
    static AMOUNT: OnceLock<regex::Regex> = OnceLock::new();
    let amount = AMOUNT.get_or_init(|| pattern(r"\d([.,])(\d{2})\b(?:\s*[A-Za-z]{1,2})?$"));
    let grouped = |sign: char| cells.iter().filter(|cell| cell.text.contains(sign) && amount.captures(&cell.text).is_none()).count();
    let decimal = |sign: &str| cells.iter().filter(|cell| amount.captures(&cell.text).is_some_and(|groups| &groups[1] == sign)).count();
    let (commas, points) = (decimal(","), decimal("."));
    // Without cents, `1.234` shows which sign only separates thousands.
    if commas == points { grouped('.') >= grouped(',') } else { commas > points }
}

/// The columns of a table on one page.
struct Columns<'a> {
    /// Title cells in their order.
    cells: Vec<Cell>,
    /// The description behind them.
    config: &'a TemplateConfig,
    /// True for places in points, false for column numbers.
    is_printed: bool,
}

impl Columns<'_> {
    /// Joins the words of a row that belong to a column.
    ///
    /// Rules: a word under a title belongs to it. Otherwise text belongs to the last column that
    /// starts before it, and an amount may reach out to the money column on its right.
    fn value(&self, row: &TableRow, title: &str) -> String {
        let Some(wanted) = self.cells.iter().position(|cell| !title.is_empty() && cell.text.eq_ignore_ascii_case(title)) else { return String::new() };
        row.cells.iter().filter(|cell| self.find_column(cell) == Some(wanted)).map(|cell| cell.text.as_str()).collect::<Vec<_>>().join(" ")
    }

    /// Finds the column a word stands in.
    fn find_column(&self, word: &Cell) -> Option<usize> {
        if !self.is_printed {
            return self.cells.iter().position(|title| title.left == word.left);
        }
        let is_money = |index: usize| [&self.config.amount, &self.config.money_in, &self.config.money_out, &self.config.balance].into_iter().any(|title| title.eq_ignore_ascii_case(&self.cells[index].text));
        let looks_like_money = parse_money(&word.text, self.config.has_decimal_comma).is_some() && word.text.contains(['.', ',']);
        let under = self.cells.iter().position(|title| word.left < title.right && word.right > title.left);
        let before = self.cells.iter().rposition(|title| title.left <= word.left + 2.0);
        if looks_like_money {
            let next = (0..self.cells.len()).find(|index| is_money(*index) && self.cells[*index].right > word.left && self.cells[*index].left - word.right < MONEY_REACH);
            return under.filter(|index| is_money(*index)).or(next).or(before);
        }
        under.or(before).or(Some(0))
    }
}

/// Reads a file with one template.
fn read_with(phrases: &[TableRow], words: &[TableRow], template: &StatementTemplate) -> Result<ParsedStatement, ReadError> {
    let config = &template.config;
    let all_text: Vec<String> = phrases.iter().map(TableRow::text).collect();
    let has = |line: &String, mark: &str| line.to_lowercase().contains(&mark.to_lowercase());
    if !config.bank_marker.is_empty() && !all_text.iter().any(|line| has(line, &config.bank_marker)) {
        return Err(ReadError::UnknownLayout);
    }
    let period = find_period(phrases, config);
    let fallback_year = period.map(|(start, _)| start.year).or_else(|| all_text.iter().find_map(|line| find_year(line)));
    let mut columns: Option<Columns<'_>> = None;
    let (mut lines, mut unread, mut is_over): (Vec<ParsedLine>, usize, bool) = (Vec::new(), 0, false);
    let mut last_place = (usize::MAX, 0.0);
    for ((row, phrase_row), text) in words.iter().zip(phrases).zip(&all_text) {
        if let Some(cells) = match_titles(phrase_row, config) {
            columns = Some(Columns { cells, config, is_printed: template.file_type == "pdf" });
            (is_over, last_place) = (false, (usize::MAX, 0.0));
            continue;
        }
        let Some(columns) = &columns else { continue };
        is_over |= !config.stop_marker.is_empty() && has(text, &config.stop_marker);
        if is_over {
            continue;
        }
        let value = |title: &str| columns.value(row, title);
        let date = parse_date(&value(&config.date), config.date_order, fallback_year);
        let amount = read_amount(&value, config);
        let balance = parse_money(&value(&config.balance), config.has_decimal_comma);
        match (date, amount) {
            (Some(date), Some(amount)) => {
                let description = mask_card_numbers(&value(&config.description));
                let line = new_line(0, date, amount, &description, "Template");
                lines.push(ParsedLine { time: find_time(&value(&config.time)).or_else(|| find_time(&value(&config.date))).unwrap_or_default(), balance_after: balance, ..line });
                last_place = (row.page, row.top);
            }
            // Rows such as "Saldo awal" have a date but move nothing.
            (Some(_), None) => last_place = (usize::MAX, 0.0),
            (None, Some(_)) if !is_total(text, config) => unread += 1,
            (None, None) if columns.is_printed && last_place.0 == row.page && row.top - last_place.1 < MAX_CONTINUATION_GAP => {
                let more = mask_card_numbers(&value(&config.description));
                if let Some(line) = lines.last_mut().filter(|_| !more.is_empty()) {
                    line.description = format!("{} {more}", line.description).trim().to_string();
                    last_place.1 = row.top;
                }
            }
            (None, _) => {}
        }
    }
    if columns.is_none() || lines.is_empty() {
        return Err(ReadError::UnknownLayout);
    }
    finish(phrases, template, lines, unread, period)
}

/// Orders the rows, checks them and builds the statement.
///
/// Rules: some banks print the newest row first, which would turn the balances around. With a
/// balance per row, every row is proven. With printed totals, only the sum is. With neither, the
/// user has to compare.
fn finish(phrases: &[TableRow], template: &StatementTemplate, mut lines: Vec<ParsedLine>, unread: usize, period: Option<(Date, Date)>) -> Result<ParsedStatement, ReadError> {
    let config = &template.config;
    let breaks = |lines: &[ParsedLine]| lines.windows(2).filter(|pair| pair[0].balance_after.zip(pair[1].balance_after).is_some_and(|(before, after)| before + pair[1].amount != after)).count();
    let reversed: Vec<ParsedLine> = lines.iter().rev().cloned().collect();
    let is_newest_first = lines.first().zip(lines.last()).is_some_and(|(first, last)| first.date > last.date);
    if is_newest_first || breaks(&reversed) < breaks(&lines) {
        lines = reversed;
    }
    let find_money = |label: &str| find_value(phrases, label).and_then(|text| find_first_money(&text, config.has_decimal_comma));
    let (first, last) = (&lines[0], &lines[lines.len() - 1]);
    let (printed_opening, printed_closing) = (find_money(&config.opening_label), find_money(&config.closing_label));
    let opening = printed_opening.or_else(|| first.balance_after.map(|balance| balance - first.amount));
    let closing = printed_closing.or(last.balance_after);
    let has_row_balances = lines.iter().all(|line| line.balance_after.is_some());
    let label = find_value(phrases, &config.number_label).map(|text| text.chars().filter(char::is_ascii_digit).collect::<String>()).filter(|number| !number.is_empty());

    let mut issues = Vec::new();
    if unread > 0 {
        issues.push(TotalIssue::UnreadRows { rows: unread });
    }
    let broken = breaks(&lines);
    if broken > 0 {
        issues.push(TotalIssue::BrokenBalance { label: String::new(), rows: broken });
    }
    let total: Money = lines.iter().map(|line| line.amount).sum();
    if let Some((opening, closing)) = opening.zip(closing)
        && opening + total != closing
    {
        issues.push(TotalIssue::TotalMismatch { label: String::new(), difference: closing - opening - total });
    }
    let is_proven = has_row_balances && lines.len() > 1 || (printed_opening.is_some() && printed_closing.is_some());
    if issues.is_empty() && !is_proven {
        issues.push(TotalIssue::Unverified);
    }
    let dates = || lines.iter().map(|line| line.date);
    let (from, to) = (period.map(|period| period.0), period.map(|period| period.1));
    let (Some(period_start), Some(period_end)) = (dates().chain(from).min(), dates().chain(to).max()) else { return Err(ReadError::UnknownLayout) };
    Ok(ParsedStatement {
        reader: ReaderKind::Template,
        template_id: Some(template.id.clone()),
        owner_name: find_value(phrases, &config.owner_label).unwrap_or_default(),
        period_start,
        period_end,
        pockets: vec![ParsedPocket { number: label, label: String::new(), opening_balance: opening, closing_balance: closing }],
        lines,
        totals: StatementTotals::default(),
        issues,
    })
}

/// Returns the title cells of a row when it holds every title the template needs.
fn match_titles(row: &TableRow, config: &TemplateConfig) -> Option<Vec<Cell>> {
    let wanted: Vec<&String> = [&config.date, &config.time, &config.description, &config.amount, &config.direction, &config.money_in, &config.money_out, &config.balance].into_iter().filter(|title| !title.is_empty()).collect();
    let has_all = wanted.len() >= MIN_TITLES.min(wanted.len()) && wanted.iter().all(|title| row.cells.iter().any(|cell| cell.text.eq_ignore_ascii_case(title)));
    has_all.then(|| row.cells.clone())
}

/// Reads the amount of a row with its direction.
fn read_amount(value: &dyn Fn(&str) -> String, config: &TemplateConfig) -> Option<Money> {
    let read = |title: &str| parse_money(&value(title), config.has_decimal_comma);
    if !config.money_in.is_empty() && !config.money_out.is_empty() {
        let (incoming, outgoing) = (read(&config.money_in), read(&config.money_out));
        if incoming.is_none() && outgoing.is_none() {
            return None;
        }
        let amount = incoming.unwrap_or_default().abs() - outgoing.unwrap_or_default().abs();
        return Some(amount).filter(|amount| *amount != Money::ZERO);
    }
    let amount = read(&config.amount).filter(|amount| *amount != Money::ZERO)?;
    let direction = value(&config.direction);
    Some(if is_outgoing(&direction) { -amount.abs() } else { amount })
}

/// Tells whether a mark means money out.
fn is_outgoing(mark: &str) -> bool {
    matches!(mark.trim().to_lowercase().trim_end_matches('.'), "d" | "db" | "dr" | "debit" | "debet" | "keluar" | "out" | "-")
}

/// Reads an amount with currency, sign, brackets or a mark behind it.
///
/// Rules: `DB`, `DR`, `D`, a minus on either side or brackets mean money out. A leading `#` marks a
/// number from Excel, which always has a decimal point.
fn parse_money(text: &str, has_decimal_comma: bool) -> Option<Money> {
    let text = text.trim();
    if let Some(number) = text.strip_prefix('#') {
        return Money::parse_english(number);
    }
    let upper = text.to_uppercase().replace("IDR", "").replace("RP.", "").replace("RP", "");
    let core = upper.trim();
    let mark: String = core.chars().rev().take_while(|letter| letter.is_ascii_alphabetic()).collect::<Vec<_>>().into_iter().rev().collect();
    if !matches!(mark.as_str(), "" | "D" | "DB" | "DR" | "K" | "C" | "CR") {
        return None;
    }
    let number = core[..core.len() - mark.len()].trim();
    let is_out = matches!(mark.as_str(), "D" | "DB" | "DR") || number.starts_with('(') || number.ends_with('-');
    let digits = number.trim_matches(['(', ')']).trim_end_matches('-').replace(' ', "");
    let amount = if has_decimal_comma { Money::parse_indonesian(&digits) } else { Money::parse_english(&digits) }?;
    Some(if is_out { -amount.abs() } else { amount })
}

/// Finds the first amount in a text, for labels such as "Saldo awal : 1.000,00".
fn find_first_money(text: &str, has_decimal_comma: bool) -> Option<Money> {
    parse_money(text, has_decimal_comma).or_else(|| text.split_whitespace().find_map(|word| parse_money(word, has_decimal_comma)))
}

/// Reads a date, numeric or with a month name. Without a year, the year of the statement counts.
fn parse_date(text: &str, order: DateOrder, fallback_year: Option<i32>) -> Option<Date> {
    static NUMERIC: OnceLock<regex::Regex> = OnceLock::new();
    static NAMED: OnceLock<regex::Regex> = OnceLock::new();
    static ISO: OnceLock<regex::Regex> = OnceLock::new();
    if let Some(groups) = ISO.get_or_init(|| pattern(r"^\s*(\d{4})[/.-](\d{1,2})[/.-](\d{1,2})")).captures(text) {
        return Date::new(groups[1].parse().ok()?, groups[2].parse().ok()?, groups[3].parse().ok()?);
    }
    let year = |text: Option<regex::Match<'_>>| text.and_then(|year| year.as_str().parse::<i32>().ok()).map(|year| if year < 100 { 2000 + year } else { year }).or(fallback_year);
    if let Some(groups) = NAMED.get_or_init(|| pattern(r"^\s*(\d{1,2})[\s/-]+([A-Za-z]{3,9})\.?(?:[\s/-]+(\d{4}|\d{2})\b)?")).captures(text) {
        return Date::from_parts(&groups[1], &groups[2], &year(groups.get(3))?.to_string());
    }
    let groups = NUMERIC.get_or_init(|| pattern(r"^\s*(\d{1,2})[/.-](\d{1,2})(?:[/.-](\d{4}|\d{2}))?\b")).captures(text)?;
    let (first, second): (u8, u8) = (groups[1].parse().ok()?, groups[2].parse().ok()?);
    let (day, month) = if order == DateOrder::MonthFirst { (second, first) } else { (first, second) };
    Date::new(year(groups.get(3))?, month, day)
}

/// Finds a time in a text, as `HH:MM`.
fn find_time(text: &str) -> Option<String> {
    static TIME: OnceLock<regex::Regex> = OnceLock::new();
    TIME.get_or_init(|| pattern(r"\b([01]\d|2[0-3])[:.]([0-5]\d)\b")).captures(text).filter(|_| text.contains(':')).map(|groups| format!("{}:{}", &groups[1], &groups[2]))
}

/// Finds the first year of this century in a text.
fn find_year(text: &str) -> Option<i32> {
    static YEAR: OnceLock<regex::Regex> = OnceLock::new();
    YEAR.get_or_init(|| pattern(r"\b(20\d\d)\b")).captures(text).and_then(|groups| groups[1].parse().ok())
}

/// Finds the text behind a label: in the same cell, else in the next one.
fn find_value(rows: &[TableRow], label: &str) -> Option<String> {
    if label.is_empty() {
        return None;
    }
    let label = label.to_lowercase();
    rows.iter().find_map(|row| {
        let index = row.cells.iter().position(|cell| cell.text.to_lowercase().contains(&label))?;
        let cell = &row.cells[index].text;
        // Lowercase letters may be longer than the original, so the end is found by letters.
        let start = cell.to_lowercase().find(&label)?;
        let rest: String = cell.chars().skip(cell.to_lowercase()[..start].chars().count() + label.chars().count()).collect();
        let clean = |text: &str| text.trim_start_matches([' ', ':', '.', '/']).trim().to_string();
        std::iter::once(clean(&rest)).chain(row.cells[index + 1..].iter().map(|cell| clean(&cell.text))).find(|text| !text.is_empty())
    })
}

/// Reads the printed period: two dates, or a month such as "Desember 2026".
fn find_period(rows: &[TableRow], config: &TemplateConfig) -> Option<(Date, Date)> {
    static DATE: OnceLock<regex::Regex> = OnceLock::new();
    static MONTH: OnceLock<regex::Regex> = OnceLock::new();
    let label = config.period_label.to_lowercase();
    if label.is_empty() {
        return None;
    }
    let line = rows.iter().map(TableRow::text).find(|line| line.to_lowercase().contains(&label))?;
    let dates: Vec<Date> = DATE.get_or_init(|| pattern(r"\d{4}[/.-]\d{1,2}[/.-]\d{1,2}|\d{1,2}[/.-]\d{1,2}[/.-]\d{2,4}|\d{1,2}[\s-]+[A-Za-z]{3,9}[\s-]+\d{4}")).find_iter(&line)
        .filter_map(|found| parse_date(found.as_str(), config.date_order, None)).collect();
    if let [start, .., end] = dates.as_slice() {
        return (start <= end).then_some((*start, *end));
    }
    let groups = MONTH.get_or_init(|| pattern(r"([A-Za-z]{3,9})\s+(20\d\d)")).captures(&line)?;
    let start = Date::from_parts("1", &groups[1], &groups[2])?;
    Some((start, start.last_of_month()))
}

/// Tells whether a row only repeats a printed total.
fn is_total(text: &str, config: &TemplateConfig) -> bool {
    let text = text.to_lowercase();
    text.contains("total") || text.contains("saldo") || [&config.opening_label, &config.closing_label].into_iter().any(|label| !label.is_empty() && text.contains(&label.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All the ways banks write an amount.
    #[test]
    fn reads_marked_amounts() {
        for (text, comma, cents) in [("1.234,56 DB", true, -123_456), ("1,234.56 CR", false, 123_456), ("Rp 50.000", true, 5_000_000), ("(2,000.00)", false, -200_000), ("300.000-", true, -30_000_000), ("#-1500.50", true, -150_050)] {
            assert_eq!(parse_money(text, comma), Some(Money(cents)), "{text}");
        }
        assert_eq!(parse_money("12 KOPI", true), None);
    }

    /// Dates with names, short years, no year, and Excel days.
    #[test]
    fn reads_dates_in_every_order() {
        let day = |text, order| parse_date(text, order, Some(2026)).map(|date| date.to_string());
        assert_eq!(day("31/12/26", DateOrder::DayFirst).as_deref(), Some("2026-12-31"));
        assert_eq!(day("12/31/2026", DateOrder::MonthFirst).as_deref(), Some("2026-12-31"));
        assert_eq!(day("05 Des", DateOrder::DayFirst).as_deref(), Some("2026-12-05"));
        assert_eq!(day("01/12", DateOrder::DayFirst).as_deref(), Some("2026-12-01"));
        assert_eq!(day("2026-12-31 08:15", DateOrder::DayFirst).as_deref(), Some("2026-12-31"));
        assert_eq!(day("Total", DateOrder::DayFirst), None);
    }
}

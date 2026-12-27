//! Reads and writes the master data workbook. (FSD 2.6)
//!
//! The words in the sheets are Indonesian because the user fills them in. This file is the only
//! place that knows them. Columns are found by their title, so their order does not matter.

use calamine::{Data, Reader, Xlsx};
use logic::AppError;
use logic::imports::{AccountRow, BalanceRow, CategoryRow, CorrectionRow, IncomeRow, MasterSheet, MemberRow, RuleRow};
use model::{AccountKind, Date, Money};
use rust_xlsxwriter::{Color, ExcelDateTime, Format, Workbook, XlsxError};
use std::io::Cursor;

/// Sheet names.
const SHEETS: [&str; 7] = ["Anggota", "Kategori", "Rekening", "Aturan", "Saldo", "Gaji rutin", "Koreksi"];
/// Column titles of each sheet.
const COLUMNS: [&[&str]; 7] = [
    &["Nama", "Nama di mutasi"],
    &["Nama", "Jenis", "Sifat", "Kelompok"],
    &["Pemilik", "Bank", "Jenis", "Nama rekening", "Nomor", "Kantong", "Dana darurat", "Kategori bawaan", "Tunggu mutasinya", "Perkirakan belanja"],
    &["Keyword", "Catatan memuat", "Cara cocok", "Arah", "Jumlah", "Bank", "Kantong", "Kategori", "Sifat", "Perlu dicek"],
    &["Pemilik", "Rekening", "Tanggal", "Saldo"],
    &["Pemilik", "Rekening", "Kategori", "Mulai", "Jumlah"],
    &["Tanggal", "Jam", "Jumlah", "Keterangan", "Kategori", "Sifat", "Bulan pemakaian", "Catatan", "Sampai mutasinya ada"],
];
/// Words for the nature of an account.
const KINDS: [(&str, AccountKind); 5] = [
    ("Bank", AccountKind::Bank), ("Dompet digital", AccountKind::EWallet), ("Kartu kredit", AccountKind::CreditCard), ("Investasi", AccountKind::Investment), ("Barang berharga", AccountKind::Valuable),
];
/// Words for how a keyword is compared.
const MATCH_TYPES: [(&str, &str); 3] = [("Awal kata", "prefix"), ("Satu kata utuh", "word"), ("Di mana saja", "contains")];
/// Words for the direction of money.
const DIRECTIONS: [(&str, &str); 2] = [("Masuk", "in"), ("Keluar", "out")];
/// Words for how often spending comes back.
const FREQUENCIES: [(&str, &str); 2] = [("Tiap bulan", "monthly"), ("Occasional", "occasional")];
/// Words for the type of a category.
const CATEGORY_TYPES: [(&str, &str); 2] = [("Pengeluaran", "expense"), ("Pemasukan", "income")];
/// Words for what spending is for.
const SPENDING_GROUPS: [(&str, &str); 4] = [("Kebutuhan", "need"), ("Keinginan", "want"), ("Buat orang lain", "social"), ("Belum jelas", "unclear")];
/// The word for yes.
const YES: &str = "Ya";
/// Separates several printed names in one cell.
const NAME_SEPARATOR: char = ';';
/// Cents in one rupiah, for numbers typed in Excel.
const CENTS_PER_UNIT: f64 = 100.0;
/// Width of every column in characters.
const COLUMN_WIDTH: f64 = 22.0;
/// Fill of the title row.
const HEADER_COLOR: u32 = 0x00C9_F5D8;

/// One sheet with its titles in the first row.
struct Sheet {
    /// Row number in Excel and the cells of each row.
    rows: Vec<(usize, Vec<Data>)>,
    /// Titles in lowercase.
    titles: Vec<String>,
}

/// Reads the workbook. Missing sheets count as empty.
///
/// # Errors
/// Fails when the file is not a workbook or has none of the sheets.
pub fn read_master_sheet(content: &[u8]) -> Result<MasterSheet, AppError> {
    let mut workbook: Xlsx<_> = Xlsx::new(Cursor::new(content)).map_err(|_| AppError::new("not_master_file"))?;
    let names = workbook.sheet_names();
    if !SHEETS.iter().any(|sheet| names.iter().any(|name| name == sheet)) {
        return Err(AppError::new("not_master_file"));
    }
    let mut open = |index: usize| Sheet::read(&mut workbook, SHEETS[index]);
    let (members, categories, accounts, rules, balances, incomes, corrections) = (open(0), open(1), open(2), open(3), open(4), open(5), open(6));
    Ok(MasterSheet {
        members: members.map(|cell| MemberRow { name: cell.text("Nama"), printed_names: cell.text("Nama di mutasi").split(NAME_SEPARATOR).map(|name| name.trim().to_string()).filter(|name| !name.is_empty()).collect() }),
        categories: categories.map(|cell| CategoryRow {
            name: cell.text("Nama"),
            category_type: cell.choice("Jenis", &CATEGORY_TYPES).unwrap_or_default().to_string(),
            frequency: cell.choice("Sifat", &FREQUENCIES).unwrap_or_default().to_string(),
            spending_group: cell.choice("Kelompok", &SPENDING_GROUPS).unwrap_or_default().to_string(),
        }),
        accounts: accounts.map(|cell| AccountRow {
            owner: cell.text("Pemilik"),
            bank: cell.text("Bank"),
            kind: KINDS.iter().find(|(word, _)| word.eq_ignore_ascii_case(&cell.text("Jenis"))).map(|(_, kind)| *kind),
            account_name: cell.text("Nama rekening"),
            number: cell.text("Nomor").replace([' ', '-', '.'], ""),
            pocket: cell.text("Kantong"),
            is_emergency_fund: cell.flag("Dana darurat"),
            default_category: cell.text("Kategori bawaan"),
            is_required: cell.flag("Tunggu mutasinya"),
            has_estimated_spending: cell.flag("Perkirakan belanja"),
        }),
        rules: rules.map(|cell| RuleRow {
            keyword: cell.text("Keyword"),
            note_keyword: cell.text("Catatan memuat"),
            match_type: cell.choice("Cara cocok", &MATCH_TYPES).unwrap_or("prefix").to_string(),
            direction: cell.choice("Arah", &DIRECTIONS).unwrap_or_default().to_string(),
            amount: cell.money("Jumlah"),
            bank: cell.text("Bank"),
            pocket: cell.text("Kantong"),
            category: cell.text("Kategori"),
            frequency: cell.choice("Sifat", &FREQUENCIES).unwrap_or_default().to_string(),
            is_review_required: cell.flag("Perlu dicek"),
        }),
        balances: balances.map(|cell| BalanceRow { owner: cell.text("Pemilik"), account_name: cell.text("Rekening"), date: cell.date("Tanggal"), balance: cell.money("Saldo") }),
        incomes: incomes.map(|cell| IncomeRow { owner: cell.text("Pemilik"), account_name: cell.text("Rekening"), category: cell.text("Kategori"), effective_from: cell.date("Mulai"), amount: cell.money("Jumlah") }),
        corrections: corrections.map(|cell| CorrectionRow {
            date: cell.date("Tanggal"),
            time: cell.text("Jam"),
            amount: cell.money("Jumlah"),
            description: cell.text("Keterangan"),
            category: cell.text("Kategori"),
            frequency: cell.choice("Sifat", &FREQUENCIES).unwrap_or_default().to_string(),
            period: cell.text("Bulan pemakaian"),
            note: cell.text("Catatan"),
            is_provisional: cell.flag("Sampai mutasinya ada"),
        }),
    })
}

/// Writes the workbook. Empty sheets still get their titles, so they can be filled in.
///
/// # Errors
/// Fails when a value cannot be written.
pub fn write_master_sheet(sheet: &MasterSheet) -> Result<Vec<u8>, AppError> {
    build_workbook(sheet).map_err(|_| AppError::new("excel_write_failed"))
}

/// Cells of one row, addressed by column title.
struct Cells<'a> {
    /// The sheet.
    sheet: &'a Sheet,
    /// The row.
    row: &'a [Data],
}

impl Sheet {
    /// Reads one sheet, empty when it does not exist.
    fn read(workbook: &mut Xlsx<Cursor<&[u8]>>, name: &str) -> Sheet {
        let range = workbook.worksheet_range(name).unwrap_or_default();
        let first_row = range.start().map_or(0, |start| start.0 as usize) + 1;
        let mut rows = range.rows().enumerate().map(|(index, row)| (index + first_row, row.to_vec()));
        let titles = rows.next().map(|(_, row)| row.iter().map(|cell| cell.to_string().trim().to_lowercase()).collect()).unwrap_or_default();
        Sheet { rows: rows.filter(|(_, row)| row.iter().any(|cell| !cell.to_string().trim().is_empty())).collect(), titles }
    }

    /// Turns every row into a record.
    fn map<Row>(&self, build: impl Fn(Cells<'_>) -> Row) -> Vec<(usize, Row)> {
        self.rows.iter().map(|(number, row)| (*number, build(Cells { sheet: self, row }))).collect()
    }
}

impl Cells<'_> {
    /// Finds the cell under a title.
    fn cell(&self, title: &str) -> Option<&Data> {
        self.sheet.titles.iter().position(|other| *other == title.to_lowercase()).and_then(|index| self.row.get(index))
    }

    /// Reads trimmed text. Numbers come without a decimal point, as account numbers need.
    fn text(&self, title: &str) -> String {
        match self.cell(title) {
            Some(Data::Float(number)) if number.fract() == 0.0 => format!("{number:.0}"),
            Some(cell) => cell.to_string().trim().to_string(),
            None => String::new(),
        }
    }

    /// Reads yes or no.
    fn flag(&self, title: &str) -> bool {
        self.text(title).eq_ignore_ascii_case(YES)
    }

    /// Reads one of several words.
    fn choice(&self, title: &str, words: &[(&str, &'static str)]) -> Option<&'static str> {
        let text = self.text(title);
        words.iter().find(|(word, _)| word.eq_ignore_ascii_case(&text)).map(|(_, value)| *value)
    }

    /// Reads an amount.
    fn money(&self, title: &str) -> Option<Money> {
        match self.cell(title)? {
            Data::Int(units) => Some(Money::from_units(*units)),
            Data::Float(units) => Some(Money((units * CENTS_PER_UNIT).round() as i64)),
            _ => None,
        }
    }

    /// Reads a real Excel date.
    fn date(&self, title: &str) -> Option<Date> {
        let Data::DateTime(value) = self.cell(title)? else { return None };
        let (year, month, day, ..) = value.to_ymd_hms_milli();
        Date::new(i32::from(year), month, day)
    }
}

/// A value to be written.
enum Value {
    /// Text, account numbers included, so leading zeros survive.
    Text(String),
    /// An amount, or an empty cell.
    Amount(Option<Money>),
    /// A date, or an empty cell.
    Day(Option<Date>),
}

/// Name, column titles and rows of one sheet.
type SheetContent<'a> = (&'a str, &'a [&'a str], Vec<Vec<Value>>);

/// Writes all sheets into memory.
fn build_workbook(sheet: &MasterSheet) -> Result<Vec<u8>, XlsxError> {
    let text = |value: &str| Value::Text(value.to_string());
    let flag = |value: bool| Value::Text(if value { YES } else { "" }.to_string());
    let word = |words: &[(&str, &str)], value: &str| Value::Text(words.iter().find(|(_, code)| *code == value).map_or("", |(word, _)| word).to_string());
    let separator = format!("{NAME_SEPARATOR} ");
    let contents: [Vec<Vec<Value>>; 7] = [
        sheet.members.iter().map(|(_, row)| vec![text(&row.name), Value::Text(row.printed_names.join(&separator))]).collect(),
        sheet.categories.iter().map(|(_, row)| vec![text(&row.name), word(&CATEGORY_TYPES, &row.category_type), word(&FREQUENCIES, &row.frequency), word(&SPENDING_GROUPS, &row.spending_group)]).collect(),
        sheet.accounts.iter().map(|(_, row)| vec![
            text(&row.owner), text(&row.bank), Value::Text(KINDS.iter().find(|(_, kind)| Some(*kind) == row.kind).map_or("", |(word, _)| word).to_string()), text(&row.account_name),
            text(&row.number), text(&row.pocket), flag(row.is_emergency_fund), text(&row.default_category), flag(row.is_required), flag(row.has_estimated_spending),
        ]).collect(),
        sheet.rules.iter().map(|(_, row)| vec![
            text(&row.keyword), text(&row.note_keyword), word(&MATCH_TYPES, &row.match_type), word(&DIRECTIONS, &row.direction), Value::Amount(row.amount), text(&row.bank), text(&row.pocket),
            text(&row.category), word(&FREQUENCIES, &row.frequency), flag(row.is_review_required),
        ]).collect(),
        sheet.balances.iter().map(|(_, row)| vec![text(&row.owner), text(&row.account_name), Value::Day(row.date), Value::Amount(row.balance)]).collect(),
        sheet.incomes.iter().map(|(_, row)| vec![text(&row.owner), text(&row.account_name), text(&row.category), Value::Day(row.effective_from), Value::Amount(row.amount)]).collect(),
        sheet.corrections.iter().map(|(_, row)| vec![
            Value::Day(row.date), text(&row.time), Value::Amount(row.amount), text(&row.description), text(&row.category), word(&FREQUENCIES, &row.frequency), text(&row.period), text(&row.note), flag(row.is_provisional),
        ]).collect(),
    ];
    let sheets: Vec<SheetContent<'_>> = contents.into_iter().enumerate().map(|(index, rows)| (SHEETS[index], COLUMNS[index], rows)).collect();
    write_workbook(sheets)
}

/// One transaction as written to Excel, with every code already in words.
#[derive(Clone, Debug, Default)]
#[allow(missing_docs, reason = "each field is a column of the export")]
pub struct TransactionRow {
    pub date: Option<Date>,
    pub time: String,
    pub description: String,
    pub note: String,
    pub account: String,
    pub owner: String,
    pub kind: String,
    pub category: String,
    pub frequency: String,
    pub period: String,
    pub amount: Money,
    pub review: String,
}

/// Writes a list of transactions. (FSD 5.3)
///
/// Rules: the titles come from the screen's text file, so the export uses the same words.
///
/// # Errors
/// Fails when a value cannot be written.
pub fn write_transactions(sheet_name: &str, titles: &[&str], rows: &[TransactionRow]) -> Result<Vec<u8>, AppError> {
    let text = |value: &str| Value::Text(value.to_string());
    let rows = rows.iter().map(|row| vec![
        Value::Day(row.date), text(&row.time), text(&row.description), text(&row.note), text(&row.account), text(&row.owner), text(&row.kind), text(&row.category), text(&row.frequency),
        text(&row.period), Value::Amount(Some(row.amount)), text(&row.review),
    ]).collect();
    write_workbook(vec![(sheet_name, titles, rows)]).map_err(|_| AppError::new("excel_write_failed"))
}

/// Writes sheets with a title row that stays in view.
fn write_workbook(sheets: Vec<SheetContent<'_>>) -> Result<Vec<u8>, XlsxError> {
    let header = Format::new().set_bold().set_background_color(Color::RGB(HEADER_COLOR));
    let (as_text, as_amount, as_day) = (Format::new().set_num_format("@"), Format::new().set_num_format("#,##0"), Format::new().set_num_format("dd/mm/yyyy"));
    let mut workbook = Workbook::new();
    for (name, titles, rows) in sheets {
        let page = workbook.add_worksheet();
        page.set_name(name)?;
        page.set_freeze_panes(1, 0)?;
        for (column, title) in titles.iter().enumerate() {
            page.write_string_with_format(0, column as u16, *title, &header)?;
            page.set_column_width(column as u16, COLUMN_WIDTH)?;
        }
        for (row, values) in rows.into_iter().enumerate() {
            for (column, value) in values.into_iter().enumerate() {
                let (row, column) = (row as u32 + 1, column as u16);
                match value {
                    Value::Text(content) if !content.is_empty() => page.write_string_with_format(row, column, content, &as_text)?,
                    Value::Amount(Some(amount)) => page.write_number_with_format(row, column, amount.0 as f64 / CENTS_PER_UNIT, &as_amount)?,
                    Value::Day(Some(day)) => page.write_datetime_with_format(row, column, ExcelDateTime::from_ymd(day.year as u16, day.month, day.day)?, &as_day)?,
                    _ => continue,
                };
            }
        }
    }
    workbook.save_to_buffer()
}

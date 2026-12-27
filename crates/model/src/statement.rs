//! What a statement file says, before anything about it is stored.

use crate::{Date, Money};

/// Which built-in reader understood a file. One reader per statement layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReaderKind {
    /// Bank Jago, one pocket per file.
    JagoPocket,
    /// Bank Jago, one month with every pocket.
    JagoMonthly,
    /// Bank Mandiri savings.
    Mandiri,
    /// Bank Mandiri credit card bill.
    MandiriCreditCard,
    /// GoPay monthly history.
    Gopay,
    /// Bibit investment history.
    Bibit,
    /// The Excel template for accounts without a downloadable statement.
    ExcelTemplate,
    /// A layout the user described. (FSD 2.4)
    Template,
}

impl ReaderKind {
    /// Every reader, in the order they are tried.
    pub const ALL: [ReaderKind; 8] = [
        ReaderKind::JagoPocket, ReaderKind::JagoMonthly, ReaderKind::Mandiri, ReaderKind::MandiriCreditCard,
        ReaderKind::Gopay, ReaderKind::Bibit, ReaderKind::ExcelTemplate, ReaderKind::Template,
    ];

    /// Returns the value stored in `banks.reader`.
    pub fn as_str(self) -> &'static str {
        match self {
            ReaderKind::JagoPocket => "jago_pocket",
            ReaderKind::JagoMonthly => "jago_monthly",
            ReaderKind::Mandiri => "mandiri",
            ReaderKind::MandiriCreditCard => "mandiri_credit_card",
            ReaderKind::Gopay => "gopay",
            ReaderKind::Bibit => "bibit",
            ReaderKind::ExcelTemplate => "excel_template",
            ReaderKind::Template => "template",
        }
    }

    /// Reads the stored value.
    pub fn parse(text: &str) -> Option<ReaderKind> {
        ReaderKind::ALL.into_iter().find(|kind| kind.as_str() == text)
    }
}

/// One transaction row exactly as printed, with only the format made uniform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedLine {
    /// Index into [`ParsedStatement::pockets`].
    pub pocket: usize,
    /// Transaction date.
    pub date: Date,
    /// `HH:MM`, or empty when the bank does not print a time.
    pub time: String,
    /// Plus is money in, minus is money out.
    pub amount: Money,
    /// Who or what the transaction was with.
    pub description: String,
    /// Transaction type as named by the bank.
    pub line_type: String,
    /// Note typed by the user in the bank app.
    pub note: String,
    /// Balance after this row, when printed.
    pub balance_after: Option<Money>,
    /// The bank's own transaction id, or empty.
    pub external_id: String,
    /// How it was paid, for wallets that can charge another account.
    pub payment_method: String,
    /// Investment units as printed, or empty.
    pub units: String,
    /// Price per unit as printed, or empty.
    pub unit_price: String,
}

/// One account number or pocket covered by a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedPocket {
    /// Printed number. Credit cards only keep the last four digits. `None` when nothing is printed.
    pub number: Option<String>,
    /// Printed name of the pocket, or the bank's name.
    pub label: String,
    /// Balance at the start of the period, when known.
    pub opening_balance: Option<Money>,
    /// Balance at the end of the period, when known.
    pub closing_balance: Option<Money>,
}

/// Totals that some layouts print and later features need.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatementTotals {
    /// Credit card: bill of the month before.
    pub previous_bill: Option<Money>,
    /// Credit card: bill of this month.
    pub current_bill: Option<Money>,
    /// GoPay: spending that coins paid for.
    pub coin_discount: Option<Money>,
}

/// Proof that the reader may have missed something. Any issue holds the file back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TotalIssue {
    /// The computed total differs from the printed one.
    TotalMismatch {
        /// Pocket or total that is off.
        label: String,
        /// Printed amount minus computed amount.
        difference: Money,
    },
    /// Running balances do not connect from row to row.
    BrokenBalance {
        /// Pocket that is off.
        label: String,
        /// How many rows do not connect.
        rows: usize,
    },
    /// A row of the Excel template has content but no date.
    MissingDate {
        /// Row number in Excel.
        row: usize,
    },
    /// Rows that look like transactions but could not be read.
    UnreadRows {
        /// How many rows.
        rows: usize,
    },
    /// The file prints neither balances nor totals, so nothing proves that every row was read.
    Unverified,
}

/// The full content of one statement file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedStatement {
    /// Reader that produced this.
    pub reader: ReaderKind,
    /// The user's template behind it, for [`ReaderKind::Template`] only.
    pub template_id: Option<String>,
    /// Owner as printed, or empty.
    pub owner_name: String,
    /// First day covered.
    pub period_start: Date,
    /// Last day covered.
    pub period_end: Date,
    /// Numbers or pockets in the file.
    pub pockets: Vec<ParsedPocket>,
    /// Transactions in printed order.
    pub lines: Vec<ParsedLine>,
    /// Extra printed totals.
    pub totals: StatementTotals,
    /// Failed checks. Empty means the content is complete.
    pub issues: Vec<TotalIssue>,
}

/// Why a file could not be read at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadError {
    /// The PDF needs a password that is not known yet.
    Locked,
    /// Neither a PDF nor the Excel template.
    UnsupportedFile,
    /// The PDF is damaged.
    Damaged,
    /// The PDF has no text, so it is a scan or a photo.
    NoText,
    /// A readable PDF, but no reader knows its layout.
    UnknownLayout,
    /// A known layout whose details changed.
    LayoutChanged,
    /// The Excel template misses a required cell or has a wrong date.
    IncompleteTemplate,
}

impl ReadError {
    /// Returns the error code used as a screen text key.
    pub fn code(self) -> &'static str {
        match self {
            ReadError::Locked => "locked",
            ReadError::UnsupportedFile => "unsupported_file",
            ReadError::Damaged => "damaged",
            ReadError::NoText => "no_text",
            ReadError::UnknownLayout => "unknown_layout",
            ReadError::LayoutChanged => "layout_changed",
            ReadError::IncompleteTemplate => "incomplete_template",
        }
    }
}

/// Order of day, month and year in a numeric date.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DateOrder {
    /// `31/12/2026`. Printed month names are understood as well.
    #[default]
    DayFirst,
    /// `12/31/2026`.
    MonthFirst,
    /// `2026-12-31`.
    YearFirst,
}

impl DateOrder {
    /// Every order.
    pub const ALL: [DateOrder; 3] = [DateOrder::DayFirst, DateOrder::MonthFirst, DateOrder::YearFirst];

    /// Returns the stored value.
    pub fn as_str(self) -> &'static str {
        match self {
            DateOrder::DayFirst => "day_first",
            DateOrder::MonthFirst => "month_first",
            DateOrder::YearFirst => "year_first",
        }
    }

    /// Reads the stored value.
    pub fn parse(text: &str) -> Option<DateOrder> {
        DateOrder::ALL.into_iter().find(|order| order.as_str() == text)
    }
}

/// Where everything stands in the statements of one bank. (FSD 2.4)
///
/// Column fields hold the printed title of the column, label fields the text in front of a value.
/// Empty means that the statement does not have it. An amount with `DB`, `DR` or `D` behind it,
/// or a minus, is money out. Two columns say the same with [`TemplateConfig::money_in`] and
/// [`TemplateConfig::money_out`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs, reason = "each field is named after the column or label it describes")]
pub struct TemplateConfig {
    pub bank_marker: String,
    pub date: String,
    pub time: String,
    pub description: String,
    pub amount: String,
    pub direction: String,
    pub money_in: String,
    pub money_out: String,
    pub balance: String,
    pub owner_label: String,
    pub number_label: String,
    pub period_label: String,
    pub opening_label: String,
    pub closing_label: String,
    pub stop_marker: String,
    pub date_order: DateOrder,
    /// True for `1.234,56`, false for `1,234.56`.
    pub has_decimal_comma: bool,
}

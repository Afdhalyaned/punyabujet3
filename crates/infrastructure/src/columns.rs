//! Converts model values to database values and back.

use model::{AccountKind, Date, DateOrder, DetectedBy, LineResolution, Money, ReaderKind, StatementTotals, TemplateConfig};
use rusqlite::types::{Value, ValueRef};

/// A value that fits one database column.
pub trait Column: Sized {
    /// Returns the value as stored.
    fn to_value(&self) -> Value;
    /// Reads the stored value, or `None` when it does not fit.
    fn from_value(value: ValueRef<'_>) -> Option<Self>;
}

impl Column for String {
    /// Stores text as text.
    fn to_value(&self) -> Value {
        Value::Text(self.clone())
    }
    /// Reads text.
    fn from_value(value: ValueRef<'_>) -> Option<Self> {
        value.as_str().ok().map(str::to_string)
    }
}

impl Column for bool {
    /// Stores true as 1 and false as 0.
    fn to_value(&self) -> Value {
        Value::Integer(i64::from(*self))
    }
    /// Reads 0 as false and anything else as true.
    fn from_value(value: ValueRef<'_>) -> Option<Self> {
        value.as_i64().ok().map(|number| number != 0)
    }
}

impl Column for Money {
    /// Stores cents.
    fn to_value(&self) -> Value {
        Value::Integer(self.0)
    }
    /// Reads cents.
    fn from_value(value: ValueRef<'_>) -> Option<Self> {
        value.as_i64().ok().map(Money)
    }
}

impl<T: Column> Column for Option<T> {
    /// Stores nothing as NULL.
    fn to_value(&self) -> Value {
        self.as_ref().map_or(Value::Null, Column::to_value)
    }
    /// Reads NULL as nothing.
    fn from_value(value: ValueRef<'_>) -> Option<Self> {
        if value == ValueRef::Null { Some(None) } else { T::from_value(value).map(Some) }
    }
}

impl Column for StatementTotals {
    /// Stores the three totals as JSON, NULL for the missing ones.
    fn to_value(&self) -> Value {
        let cents = |money: Option<Money>| money.map(|money| money.0);
        let json = serde_json::json!({
            "previous_bill": cents(self.previous_bill), "current_bill": cents(self.current_bill), "coin_discount": cents(self.coin_discount),
        });
        Value::Text(json.to_string())
    }
    /// Reads the JSON.
    fn from_value(value: ValueRef<'_>) -> Option<Self> {
        let json: serde_json::Value = serde_json::from_str(value.as_str().ok()?).ok()?;
        let money = |key: &str| json[key].as_i64().map(Money);
        Some(StatementTotals { previous_bill: money("previous_bill"), current_bill: money("current_bill"), coin_discount: money("coin_discount") })
    }
}

impl Column for TemplateConfig {
    /// Stores the description as JSON.
    fn to_value(&self) -> Value {
        Value::Text(template_to_json(self).to_string())
    }
    /// Reads the JSON.
    fn from_value(value: ValueRef<'_>) -> Option<Self> {
        Some(template_from_json(&serde_json::from_str(value.as_str().ok()?).ok()?))
    }
}

/// Lists the text fields of a template, so writing and reading cannot drift apart.
macro_rules! template_fields {
    ($action:ident) => {
        $action!(bank_marker, date, time, description, amount, direction, money_in, money_out, balance, owner_label, number_label, period_label, opening_label, closing_label, stop_marker)
    };
}

/// Writes a template as JSON, for the database and the screen.
pub fn template_to_json(config: &TemplateConfig) -> serde_json::Value {
    macro_rules! write_fields {
        ($($field:ident),+) => { serde_json::json!({ $(stringify!($field): config.$field,)+ "date_order": config.date_order.as_str(), "has_decimal_comma": config.has_decimal_comma }) };
    }
    template_fields!(write_fields)
}

/// Reads a template from JSON. Missing parts stay empty.
pub fn template_from_json(json: &serde_json::Value) -> TemplateConfig {
    macro_rules! read_fields {
        ($($field:ident),+) => {
            TemplateConfig {
                $($field: json[stringify!($field)].as_str().unwrap_or_default().trim().to_string(),)+
                date_order: json["date_order"].as_str().and_then(DateOrder::parse).unwrap_or_default(),
                has_decimal_comma: json["has_decimal_comma"].as_bool().unwrap_or(false),
            }
        };
    }
    template_fields!(read_fields)
}

/// Lets counters be stored as whole numbers.
macro_rules! number_column {
    ($($kind:ty),+) => {$(
        impl Column for $kind {
            /// Stores the number.
            fn to_value(&self) -> Value {
                Value::Integer(*self as i64)
            }
            /// Reads the number, refusing one that does not fit.
            fn from_value(value: ValueRef<'_>) -> Option<Self> {
                value.as_i64().ok()?.try_into().ok()
            }
        }
    )+};
}

/// Lets types with a fixed text form be stored as that text.
macro_rules! text_column {
    ($($kind:ty => $write:expr, $read:expr);+ $(;)?) => {$(
        impl Column for $kind {
            /// Stores the text form.
            fn to_value(&self) -> Value {
                Value::Text($write(self))
            }
            /// Reads the text form.
            fn from_value(value: ValueRef<'_>) -> Option<Self> {
                $read(value.as_str().ok()?)
            }
        }
    )+};
}

number_column!(u32, usize);
text_column! {
    Date => Date::to_string, Date::parse_iso;
    ReaderKind => |kind: &ReaderKind| kind.as_str().to_string(), ReaderKind::parse;
    AccountKind => |kind: &AccountKind| kind.as_str().to_string(), AccountKind::parse;
    DetectedBy => |way: &DetectedBy| way.as_str().to_string(), DetectedBy::parse;
    LineResolution => |outcome: &LineResolution| outcome.as_str().to_string(), LineResolution::parse;
}

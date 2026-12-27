//! Shows samples of unknown layouts and tests their descriptions. (FSD 2.4)

use crate::text;
use infrastructure::columns::{template_from_json, template_to_json};
use logic::AppError;
use logic::ports::{SampleAnalysis, StatementReader};
use logic::templates::{check_config, list_active_templates};
use model::{Book, ParsedStatement, StatementTemplate, TemplateConfig, TotalIssue};
use serde_json::{Value, json};

/// Rows shown when a description is tested.
const VISIBLE_ROWS: usize = 12;

/// The templates in use.
pub fn template_list(book: &Book) -> Vec<Value> {
    list_active_templates(book).into_iter().map(|(template, bank)| json!({
        "id": template.id, "bank_name": bank.name, "kind": bank.statement_type, "file_type": template.file_type, "version": template.version, "config": template_to_json(&template.config),
        "file_count": book.statement_files.iter().filter(|file| file.statement_template_id.as_ref() == Some(&template.id)).count(),
    })).collect()
}

/// Reads a sample and shows it with the best guess.
///
/// # Errors
/// Refuses files that cannot be opened.
pub fn analyze(reader: &dyn StatementReader, arguments: &Value) -> Result<Value, AppError> {
    let SampleAnalysis { file_type, titles, lines, config } = reader.analyze_sample(&read_sample(arguments)?, text(arguments, "password")).map_err(|error| AppError::new(error.code()))?;
    Ok(json!({ "file_type": file_type, "titles": titles, "lines": lines, "config": template_to_json(&config) }))
}

/// Reads a sample with a description that is not stored yet. (FSD 2.4, `test_template`)
///
/// # Errors
/// Refuses incomplete descriptions and samples they do not fit.
pub fn test(reader: &dyn StatementReader, arguments: &Value) -> Result<Value, AppError> {
    let config = read_config(arguments);
    check_config(&config)?;
    let template = StatementTemplate { id: "test".to_string(), bank_id: String::new(), version: 1, file_type: text(arguments, "file_type").to_string(), config, status: "active".to_string() };
    let opened = reader.read(&read_sample(arguments)?, &[text(arguments, "password").to_string()], &[template]).map_err(|_| AppError::new("template_does_not_fit"))?;
    if opened.statement.template_id.is_none() {
        // A built-in reader knows this file already.
        return Err(AppError::new("template_not_needed"));
    }
    Ok(describe(&opened.statement))
}

/// Reads the description from the form.
pub fn read_config(arguments: &Value) -> TemplateConfig {
    template_from_json(&arguments["config"])
}

/// Shows what was read from a sample.
fn describe(statement: &ParsedStatement) -> Value {
    let verdict = match statement.issues.first() {
        None => "proven",
        Some(TotalIssue::Unverified) => "unverified",
        Some(_) => "broken",
    };
    let pocket = statement.pockets.first();
    json!({
        "verdict": verdict, "line_count": statement.lines.len(), "owner_name": statement.owner_name, "number": pocket.and_then(|pocket| pocket.number.clone()).map(|number| logic::masters::last_digits(&number)),
        "period_start": statement.period_start.to_string(), "period_end": statement.period_end.to_string(),
        "opening_balance": pocket.and_then(|pocket| pocket.opening_balance).map(|money| money.0), "closing_balance": pocket.and_then(|pocket| pocket.closing_balance).map(|money| money.0),
        "rows": statement.lines.iter().take(VISIBLE_ROWS).map(|line| json!({ "date": line.date.to_string(), "description": line.description, "amount": line.amount.0, "balance": line.balance_after.map(|money| money.0) })).collect::<Vec<_>>(),
    })
}

/// Loads the sample from the disk.
fn read_sample(arguments: &Value) -> Result<Vec<u8>, AppError> {
    std::fs::read(text(arguments, "path")).map_err(|error| AppError::with_hint("disk_failed", error.kind()))
}

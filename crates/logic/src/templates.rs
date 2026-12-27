//! Feature 2.4: statements of banks without a built-in reader.

use crate::AppError;
use crate::files::add_audit_log;
use crate::masters::checked_name;
use crate::ports::System;
use model::{AccountKind, Bank, Book, ReaderKind, StatementTemplate, TemplateConfig};

/// File types a template can read.
pub const TEMPLATE_FILE_TYPES: [&str; 3] = ["pdf", "csv", "xlsx"];

/// Lists the templates in use, by the name of their bank.
pub fn list_active_templates(book: &Book) -> Vec<(&StatementTemplate, &Bank)> {
    let mut found: Vec<_> = book.statement_templates.iter().filter(|template| template.status == "active").filter_map(|template| Some((template, book.bank(&template.bank_id)?))).collect();
    found.sort_by_key(|(_, bank)| bank.name.to_lowercase());
    found
}

/// Checks that a description is complete enough to read anything.
///
/// # Errors
/// Refuses one without a date, a description or an amount.
pub fn check_config(config: &TemplateConfig) -> Result<(), AppError> {
    let has_amount = !config.amount.is_empty() || (!config.money_in.is_empty() && !config.money_out.is_empty());
    if config.date.is_empty() || config.description.is_empty() || !has_amount { Err(AppError::new("template_incomplete")) } else { Ok(()) }
}

/// Stores a description and starts using it. (FSD 2.4)
///
/// Rules: a bank keeps one active template per file type and nature. A new one replaces it with
/// the next version number, and the old one stays, because stored files point at it.
///
/// # Errors
/// Refuses an incomplete description, a bad bank name and unknown file types.
pub fn save_template(book: &mut Book, system: &dyn System, bank_name: &str, kind: AccountKind, file_type: &str, config: TemplateConfig) -> Result<String, AppError> {
    let bank_name = checked_name(bank_name)?;
    check_config(&config)?;
    if !TEMPLATE_FILE_TYPES.contains(&file_type) || !matches!(kind, AccountKind::Bank | AccountKind::EWallet) {
        return Err(AppError::new("template_incomplete"));
    }
    let bank_id = match book.banks.iter().find(|bank| bank.reader == ReaderKind::Template && bank.name.eq_ignore_ascii_case(&bank_name) && bank.statement_type == kind.as_str()) {
        Some(bank) => bank.id.clone(),
        None => {
            let bank = Bank { id: system.new_id(), name: bank_name.clone(), statement_type: kind.as_str().to_string(), reader: ReaderKind::Template, is_active: true };
            book.banks.push(bank.clone());
            bank.id
        }
    };
    let mut version = 1;
    for old in book.statement_templates.iter_mut().filter(|old| old.bank_id == bank_id && old.file_type == file_type) {
        version = version.max(old.version + 1);
        old.status = "replaced".to_string();
    }
    let template = StatementTemplate { id: system.new_id(), bank_id, version, file_type: file_type.to_string(), config, status: "active".to_string() };
    let id = template.id.clone();
    book.statement_templates.push(template);
    add_audit_log(book, system, "template_saved", &bank_name);
    Ok(id)
}

/// Stops using a template. Transactions it read stay as they are.
///
/// # Errors
/// Fails when it is gone already.
pub fn remove_template(book: &mut Book, system: &dyn System, id: &str) -> Result<(), AppError> {
    let position = book.statement_templates.iter().position(|template| template.id == id && template.status == "active").ok_or(AppError::new("template_not_found"))?;
    let name = book.bank(&book.statement_templates[position].bank_id).map(|bank| bank.name.clone()).unwrap_or_default();
    if book.statement_files.iter().any(|file| file.statement_template_id.as_deref() == Some(id)) {
        book.statement_templates[position].status = "replaced".to_string();
    } else {
        book.statement_templates.remove(position);
    }
    add_audit_log(book, system, "template_removed", &name);
    Ok(())
}

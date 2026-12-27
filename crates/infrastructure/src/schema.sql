-- Structure of one profile. The meaning of every column is in the data dictionary of the FSD.
-- Money is stored in cents, ids are UUIDs, dates are YYYY-MM-DD and times are UTC.

-- Master data
CREATE TABLE members (id TEXT PRIMARY KEY, display_name TEXT NOT NULL, color TEXT NOT NULL, sort_order INTEGER NOT NULL, is_confirmed INTEGER NOT NULL, is_active INTEGER NOT NULL) STRICT;
CREATE TABLE member_aliases (id TEXT PRIMARY KEY, member_id TEXT NOT NULL REFERENCES members, printed_name TEXT NOT NULL) STRICT;
CREATE TABLE ledger_accounts (
  id TEXT PRIMARY KEY, parent_id TEXT REFERENCES ledger_accounts, code TEXT NOT NULL UNIQUE, key TEXT NOT NULL, name TEXT NOT NULL,
  type TEXT NOT NULL CHECK (type IN ('asset', 'liability', 'net_worth', 'income', 'expense')), cash_flow_activity TEXT NOT NULL, frequency TEXT NOT NULL,
  spending_group TEXT NOT NULL, report_group TEXT NOT NULL, is_reducible INTEGER NOT NULL, icon TEXT NOT NULL, is_system INTEGER NOT NULL, is_active INTEGER NOT NULL
) STRICT;
CREATE TABLE banks (id TEXT PRIMARY KEY, name TEXT NOT NULL, statement_type TEXT NOT NULL, reader TEXT NOT NULL, is_active INTEGER NOT NULL) STRICT;
CREATE TABLE bank_keywords (id TEXT PRIMARY KEY, bank_id TEXT NOT NULL REFERENCES banks, keyword TEXT NOT NULL) STRICT;
CREATE TABLE statement_templates (id TEXT PRIMARY KEY, bank_id TEXT NOT NULL REFERENCES banks, version INTEGER NOT NULL, file_type TEXT NOT NULL, config TEXT NOT NULL, status TEXT NOT NULL) STRICT;
CREATE TABLE bank_accounts (
  id TEXT PRIMARY KEY, member_id TEXT REFERENCES members, bank_id TEXT NOT NULL REFERENCES banks, ledger_account_id TEXT NOT NULL REFERENCES ledger_accounts,
  name TEXT NOT NULL, kind TEXT NOT NULL, pdf_password TEXT NOT NULL, is_required INTEGER NOT NULL, has_estimated_spending INTEGER NOT NULL,
  is_confirmed INTEGER NOT NULL, is_active INTEGER NOT NULL
) STRICT;
CREATE TABLE bank_account_numbers (
  id TEXT PRIMARY KEY, bank_account_id TEXT NOT NULL REFERENCES bank_accounts, number TEXT NOT NULL, label TEXT NOT NULL,
  default_ledger_account_id TEXT REFERENCES ledger_accounts, is_emergency_fund INTEGER NOT NULL, is_registered INTEGER NOT NULL, is_active INTEGER NOT NULL
) STRICT;
CREATE TABLE bank_account_keywords (id TEXT PRIMARY KEY, bank_account_id TEXT NOT NULL REFERENCES bank_accounts, keyword TEXT NOT NULL) STRICT;
CREATE TABLE posting_rules (
  id TEXT PRIMARY KEY, priority INTEGER NOT NULL, bank_id TEXT REFERENCES banks, bank_account_number_id TEXT REFERENCES bank_account_numbers, line_type TEXT NOT NULL,
  keyword TEXT NOT NULL, match_type TEXT NOT NULL, note_keyword TEXT NOT NULL, direction TEXT NOT NULL, amount INTEGER,
  ledger_account_id TEXT NOT NULL REFERENCES ledger_accounts, frequency TEXT NOT NULL, is_review_required INTEGER NOT NULL, origin TEXT NOT NULL, is_active INTEGER NOT NULL
) STRICT;
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL, default_value TEXT NOT NULL) STRICT;

-- Statements
CREATE TABLE statement_files (
  id TEXT PRIMARY KEY, bank_account_id TEXT NOT NULL REFERENCES bank_accounts, statement_template_id TEXT REFERENCES statement_templates, fingerprint TEXT NOT NULL UNIQUE,
  file_name TEXT NOT NULL, reader TEXT NOT NULL, detected_by TEXT NOT NULL, period_start TEXT NOT NULL, period_end TEXT NOT NULL,
  new_line_count INTEGER NOT NULL, existing_line_count INTEGER NOT NULL, metadata TEXT NOT NULL, uploaded_at TEXT NOT NULL
) STRICT;
CREATE TABLE statement_lines (
  id TEXT PRIMARY KEY, bank_account_id TEXT NOT NULL REFERENCES bank_accounts, bank_account_number_id TEXT NOT NULL REFERENCES bank_account_numbers,
  dedup_key TEXT NOT NULL, occurrence INTEGER NOT NULL, transaction_date TEXT NOT NULL, transaction_time TEXT NOT NULL, amount INTEGER NOT NULL,
  description TEXT NOT NULL, line_type TEXT NOT NULL, note TEXT NOT NULL, balance_after INTEGER, external_id TEXT NOT NULL, payment_method TEXT NOT NULL,
  units TEXT NOT NULL, unit_price TEXT NOT NULL, sort_order INTEGER NOT NULL, UNIQUE (dedup_key, occurrence)
) STRICT;
CREATE INDEX statement_lines_by_date ON statement_lines (transaction_date);
CREATE TABLE statement_file_lines (
  statement_file_id TEXT NOT NULL REFERENCES statement_files, statement_line_id TEXT NOT NULL REFERENCES statement_lines, resolution TEXT NOT NULL
) STRICT;
CREATE TABLE statement_balances (
  id TEXT PRIMARY KEY, statement_file_id TEXT NOT NULL REFERENCES statement_files, bank_account_number_id TEXT NOT NULL REFERENCES bank_account_numbers,
  period_start TEXT NOT NULL, period_end TEXT NOT NULL, opening_balance INTEGER, closing_balance INTEGER
) STRICT;

-- Bookkeeping
CREATE TABLE journal_entries (
  id TEXT PRIMARY KEY, posting_rule_id TEXT REFERENCES posting_rules, entry_date TEXT NOT NULL, period TEXT NOT NULL, description TEXT NOT NULL, note TEXT NOT NULL,
  frequency TEXT NOT NULL, posted_by TEXT NOT NULL, category_source TEXT NOT NULL, status TEXT NOT NULL, review_reason TEXT NOT NULL
) STRICT;
CREATE TABLE journal_lines (
  id TEXT PRIMARY KEY, journal_entry_id TEXT NOT NULL REFERENCES journal_entries, ledger_account_id TEXT NOT NULL REFERENCES ledger_accounts,
  bank_account_id TEXT REFERENCES bank_accounts, bank_account_number_id TEXT REFERENCES bank_account_numbers, member_id TEXT REFERENCES members,
  debit INTEGER NOT NULL CHECK (debit >= 0), credit INTEGER NOT NULL CHECK (credit >= 0)
) STRICT;
CREATE TABLE journal_entry_sources (journal_entry_id TEXT NOT NULL REFERENCES journal_entries, statement_line_id TEXT NOT NULL REFERENCES statement_lines) STRICT;
CREATE TABLE posting_overrides (
  id TEXT PRIMARY KEY, dedup_key TEXT NOT NULL, occurrence INTEGER NOT NULL, ledger_account_id TEXT REFERENCES ledger_accounts, frequency TEXT NOT NULL,
  period TEXT NOT NULL, note TEXT NOT NULL, is_note_cleared INTEGER NOT NULL, is_reviewed INTEGER NOT NULL, is_provisional INTEGER NOT NULL, updated_at TEXT NOT NULL
) STRICT;

-- Manual data and notes, filled from stage 3 on
CREATE TABLE balance_snapshots (id TEXT PRIMARY KEY, bank_account_id TEXT NOT NULL REFERENCES bank_accounts, balance INTEGER NOT NULL, snapshot_date TEXT NOT NULL) STRICT;
CREATE TABLE recurring_incomes (
  id TEXT PRIMARY KEY, member_id TEXT REFERENCES members, bank_account_id TEXT NOT NULL REFERENCES bank_accounts, ledger_account_id TEXT NOT NULL REFERENCES ledger_accounts,
  effective_from TEXT NOT NULL, amount INTEGER NOT NULL
) STRICT;
CREATE TABLE budgets (id TEXT PRIMARY KEY, report_group TEXT NOT NULL, kind TEXT NOT NULL, amount INTEGER NOT NULL) STRICT;
CREATE TABLE period_notes (id TEXT PRIMARY KEY, period TEXT NOT NULL, kind TEXT NOT NULL, note TEXT NOT NULL) STRICT;
CREATE TABLE saved_filters (id TEXT PRIMARY KEY, name TEXT NOT NULL, criteria TEXT NOT NULL) STRICT;
CREATE TABLE audit_logs (id TEXT PRIMARY KEY, action TEXT NOT NULL, detail TEXT NOT NULL, created_at TEXT NOT NULL) STRICT;

/** Page for what no statement tells: balances, regular income, notes and the emergency fund. (FSD module 9) */

import { ask, button, call, formatDay, formatMoney, formatMonth, h, nameWithOwner, selectField, showToast, t, table, textField } from "./core.js";

const CENTS_PER_UNIT = 100;
const KINDS = ["bank", "e_wallet", "investment", "valuable"];

/** Shows the page. */
export async function showManual(content) {
  const page = await call("get_manual_page");
  const refresh = () => showManual(content);
  content.replaceChildren(h("header", {}, h("h1", {}, t("manual.title")), h("p", { class: "muted", style: "margin-top:2px" }, t("manual.subtitle"))),
    balancesSection(page, refresh), incomesSection(page, refresh), fundSection(page, refresh), notesSection(page, refresh));
}

/** Builds the head of a section with its button. */
function sectionHead(titleKey, textKey, action) {
  return h("div", { class: "row spread", style: "margin-bottom:8px" }, h("div", {}, h("h2", {}, t(titleKey)), h("p", { class: "muted", style: "margin-top:4px" }, t(textKey))), action);
}

/** Runs a change and tells that it is stored. */
async function change(command, args, textKey, refresh) {
  try {
    await call(command, args);
    await refresh();
    showToast(t(textKey));
  } catch (failure) {
    showToast(failure.message);
  }
}

/** Lists accounts with typed balances. (FSD 9.1) */
function balancesSection({ accounts, members }, refresh) {
  const rows = accounts.map((account) => {
    const [latest] = account.balances;
    return h("tr", {}, h("th", { scope: "row" }, account.account_name, h("div", { class: "muted small", style: "font-weight:400" }, [t(`accounts.kind_${account.kind}`), account.owner_name].filter(Boolean).join(", "))),
      h("td", { class: "number" }, latest ? formatMoney(latest.balance) : t("manual.no_balance")), h("td", {}, latest ? formatDay(latest.date) : ""),
      h("td", {}, ["bank", "e_wallet"].includes(account.kind) && h("label", { class: "option small" }, h("input", { type: "checkbox", checked: account.has_estimated_spending, onchange: (event) => change("set_estimated_spending", { account_id: account.id, is_active: event.target.checked }, "manual.saved", refresh) }), h("span", {}, t("manual.estimate")))),
      h("td", { class: "number" }, account.balances.length > 0 && button("manual.history", () => showHistory(account, refresh), { class: "link", "aria-label": `${t("manual.history")} ${account.account_name}` }), button("manual.add_balance", () => askBalance(account, refresh), { class: "link", "aria-label": `${t("manual.add_balance")} ${account.account_name}` })));
  });
  return h("section", { class: "card" }, sectionHead("manual.balances_title", "manual.balances_text", button("manual.add_account", () => askAccount(members, refresh))),
    rows.length ? table([{ label: t("accounts.name") }, { label: t("manual.balance"), class: "number" }, { label: t("manual.date") }, { label: "" }, { label: "" }], rows) : h("p", { class: "muted" }, t("manual.balances_empty")));
}

/** Asks for the balance of an account on a day. */
async function askBalance(account, refresh) {
  const isDone = await ask({
    title: t("manual.balance_title", { name: account.account_name }), text: t("manual.balance_text"), submitKey: "app.save",
    fields: [textField("balance", "manual.balance", "", { inputmode: "numeric", placeholder: "1.500.000", required: true }), textField("date", "manual.date", today(), { type: "date", required: true })],
    submit: (form) => call("save_balance_snapshot", { account_id: account.id, balance: form.balance, date: form.date }),
  });
  if (isDone) { await refresh(); showToast(t("manual.saved")); }
}

/** Returns today as YYYY-MM-DD in local time. */
function today() {
  const now = new Date();
  return `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(now.getDate()).padStart(2, "0")}`;
}

/** Lists all typed balances of an account, each with a way to remove it. */
function showHistory(account, refresh) {
  const dialog = h("dialog", { "aria-labelledby": "history-title", onclose: () => dialog.remove() }, h("div", { class: "stack" }, h("h2", { id: "history-title" }, t("manual.history_title", { name: account.account_name })),
    h("div", {}, account.balances.map((entry) => h("div", { class: "line event" }, h("span", {}, formatDay(entry.date)), h("span", {}, formatMoney(entry.balance), " ", button("manual.delete", () => { dialog.close(); change("delete_balance_snapshot", { id: entry.id }, "manual.deleted", refresh); }, { class: "link", "aria-label": `${t("manual.delete")} ${formatDay(entry.date)}` }))))),
    h("div", { class: "row" }, button("app.close", () => dialog.close()))));
  document.body.append(dialog);
  dialog.showModal();
}

/** Adds an account without statements. */
async function askAccount(members, refresh) {
  const isDone = await ask({
    title: t("manual.account_title"), text: t("manual.account_text"), submitKey: "app.save",
    fields: [textField("name", "accounts.name", "", { required: true, maxlength: 60, placeholder: t("manual.account_example") }), selectField("kind", "accounts.column_kind", KINDS.map((kind) => [kind, t(`accounts.kind_${kind}`)])),
      selectField("member_id", "accounts.owner", [["", t("accounts.owner_none")], ...members.map((member) => [member.id, member.display_name])])],
    submit: (form) => call("add_manual_account", form),
  });
  if (isDone) { await refresh(); showToast(t("manual.account_added")); }
}

/** Lists the regular incomes, newest first. */
function incomesSection(page, refresh) {
  const { incomes, all_accounts: accounts } = page;
  const rows = incomes.map((income) => h("tr", {}, h("th", { scope: "row" }, income.owner_name ?? t("report.no_owner"), h("div", { class: "muted small", style: "font-weight:400" }, `${income.category_name}, ${income.account_name}`)), h("td", { class: "number" }, formatMoney(income.amount)), h("td", {}, formatMonth(`${income.effective_from}-01`, true)),
    h("td", { class: "number" }, button("accounts.edit", () => askIncome(page, income, refresh), { class: "link" }), button("manual.delete", () => askDeleteIncome(income, refresh), { class: "link" }))));
  return h("section", { class: "card" }, sectionHead("manual.incomes_title", "manual.incomes_text", accounts.length > 0 && button("manual.add_income", () => askIncome(page, null, refresh))),
    rows.length ? table([{ label: t("manual.earner") }, { label: t("manual.amount"), class: "number" }, { label: t("manual.from") }, { label: "" }], rows) : h("p", { class: "muted" }, t(accounts.length ? "manual.incomes_empty" : "manual.incomes_no_account")));
}

/** Adds or changes a regular income. */
async function askIncome({ members, all_accounts: accounts, income_categories: categories }, income, refresh) {
  const isDone = await ask({
    title: t(income ? "manual.income_edit" : "manual.add_income"), text: t("manual.income_text"), submitKey: "app.save",
    fields: [selectField("member_id", "manual.earner", [["", t("manual.earner_owner")], ...members.map((member) => [member.id, member.display_name])], income?.member_id ?? ""),
      selectField("account_id", "manual.income_account", accounts.map((account) => [account.id, nameWithOwner(account)]), income?.bank_account_id),
      selectField("category_id", "transaction.category", categories.map((category) => [category.id, category.name]), income?.category_id ?? categories.find((category) => category.is_salary)?.id),
      textField("amount", "manual.amount", income ? (income.amount / CENTS_PER_UNIT).toLocaleString("id-ID") : "", { inputmode: "numeric", placeholder: "7.500.000", required: true }), textField("effective_from", "manual.from", income?.effective_from ?? today().slice(0, 7), { type: "month", required: true })],
    submit: (form) => call("save_recurring_income", { ...form, id: income?.id ?? "" }),
  });
  if (isDone) { await refresh(); showToast(t("manual.saved")); }
}

/** Asks before removing a regular income. */
async function askDeleteIncome(income, refresh) {
  const isDone = await ask({ title: t("manual.income_delete_title"), text: t("manual.income_delete_text"), submitKey: "manual.delete", isDanger: true, submit: () => call("delete_recurring_income", { id: income.id }) });
  if (isDone) { await refresh(); showToast(t("manual.deleted")); }
}

/** Lets the user mark the pockets of the emergency fund. */
function fundSection({ pockets }, refresh) {
  const name = (pocket) => (pocket.label && !pocket.account_name.includes(pocket.label) ? `${nameWithOwner(pocket)}, ${pocket.label}` : nameWithOwner(pocket));
  const box = (pocket) => h("label", { class: "option" }, h("input", { type: "checkbox", checked: pocket.is_emergency_fund, onchange: (event) => change("set_emergency_fund", { pocket_id: pocket.id, is_active: event.target.checked }, "manual.saved", refresh) }), h("span", {}, name(pocket)));
  const [marked, others] = [pockets.filter((pocket) => pocket.is_emergency_fund), pockets.filter((pocket) => !pocket.is_emergency_fund)];
  return h("section", { class: "card" }, sectionHead("manual.fund_title", "manual.fund_text"), pockets.length ? null : h("p", { class: "muted" }, t("manual.incomes_no_account")), h("div", { class: "choices" }, marked.map(box)),
    others.length > 0 && h("details", { open: marked.length === 0 && others.length < 9, style: "margin-top:10px" }, h("summary", {}, t(marked.length ? "manual.fund_more" : "manual.fund_choose")), h("div", { class: "choices", style: "margin-top:10px" }, others.map(box))));
}

/** Lists the user's words about unusual months. */
function notesSection({ notes, months }, refresh) {
  const rows = notes.map((note) => h("tr", {}, h("th", { scope: "row" }, formatMonth(`${note.period}-01`, true)), h("td", {}, t(`manual.note_${note.kind}`)), h("td", {}, note.note),
    h("td", { class: "number" }, button("accounts.edit", () => askNote(months, note, refresh), { class: "link" }), button("manual.delete", () => change("save_period_note", { period: note.period, kind: note.kind, note: "" }, "manual.deleted", refresh), { class: "link" }))));
  return h("section", { class: "card" }, sectionHead("manual.notes_title", "manual.notes_text", months.length > 0 && button("manual.add_note", () => askNote(months, null, refresh))),
    rows.length ? table([{ label: t("report.month") }, { label: t("manual.about") }, { label: t("manual.note") }, { label: "" }], rows) : h("p", { class: "muted" }, t("manual.notes_empty")));
}

/** Writes or changes a note. */
async function askNote(months, note, refresh) {
  const choices = [...new Set([...(note ? [note.period] : []), ...[...months].reverse()])].map((month) => [month, formatMonth(`${month}-01`, true)]);
  const isDone = await ask({
    title: t("manual.note_title"), text: t("manual.note_text"), submitKey: "app.save",
    fields: [selectField("period", "report.month", choices, note?.period), selectField("kind", "manual.about", ["expense", "income"].map((kind) => [kind, t(`manual.note_${kind}`)]), note?.kind), textField("note", "manual.note", note?.note ?? "", { maxlength: 120, required: true, placeholder: t("manual.note_example") })],
    submit: async (form) => {
      await call("save_period_note", form);
      if (note && (note.period !== form.period || note.kind !== form.kind)) await call("save_period_note", { ...note, note: "" });
    },
  });
  if (isDone) { await refresh(); showToast(t("manual.saved")); }
}

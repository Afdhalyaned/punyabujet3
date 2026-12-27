/** Transactions page: search, filter, correct and export. (FSD 5.1 to 5.3) */

import { ask, button, call, categoryOptions, describe, formatCount, formatDay, formatMoney, formatMonth, h, nameWithOwner, optionField, selectField, showToast, t, table, textField, unpaidNote, withBusy } from "./core.js";
import { pickSavePath } from "./native.js";

const SEARCH_DELAY = 250;
const EXPORT_COLUMNS = ["date", "time", "description", "note", "account", "owner", "kind", "category", "frequency", "period", "amount", "review"];
const FREQUENCIES = ["monthly", "occasional"];
const REASONS = ["unknown_purpose", "rule_requires_review", "no_category", "unmatched_transfer", "missing_card_bill", "unexplained_balance"];

/** What the user is looking at. Kept while moving between pages of one profile. */
const view = { filter: {}, count: 0, isOpen: false, selected: new Map() };

/** Forgets search and filters, because they belong to the profile that was open. */
export function resetTransactions() {
  Object.assign(view, { filter: {}, count: 0, isOpen: false });
  view.selected.clear();
}

/** Shows the page. `options.filter` replaces the filters, as links from other pages do. */
export async function showTransactions(content, goTo, options) {
  if (options?.filter) Object.assign(view, { filter: { ...options.filter }, count: 0, isOpen: Boolean(options.filter.status || options.filter.kind || options.filter.frequency || options.filter.first_period) });
  view.selected.clear();
  // Combinations saved before the range existed name a single month.
  if (view.filter.period) view.filter = { ...view.filter, period: "", first_period: view.filter.period, last_period: view.filter.period };
  let page = await load();
  const isStale = (field, list, id = "id") => view.filter[field] && !list.some((item) => (item[id] ?? item) === view.filter[field]);
  if (["month", "first_period", "last_period"].some((field) => isStale(field, page.months)) || isStale("member_id", page.members) || isStale("account_id", page.accounts) || isStale("category_id", page.categories)) {
    // A choice is gone, for example after accounts were merged.
    view.filter = {};
    page = await load();
  }
  const list = h("div", { style: "display:contents" });
  /** Reloads the list only, so the search field keeps its cursor. */
  const refresh = async () => list.replaceChildren(...listParts(await load(), refresh, redraw, goTo));
  /** Reloads the page with its filters. */
  const redraw = () => showTransactions(content, goTo);
  const change = (values, needsRedraw) => { Object.assign(view.filter, values); view.count = 0; view.selected.clear(); return needsRedraw ? redraw() : refresh(); };
  content.replaceChildren(
    h("header", { class: "row spread" }, h("div", {}, h("h1", {}, t("transaction.title")), h("p", { class: "muted", style: "margin-top:2px" }, t("transaction.subtitle"))),
      h("div", { class: "row" }, savedFilters(page, redraw), button("transaction.save_filter", () => askSaveFilter(redraw)), button("transaction.export", exportList))),
    filterCard(page, change, redraw), list);
  list.replaceChildren(...listParts(page, refresh, redraw, goTo));
}

/** Loads the list with the current filters. */
function load() {
  return call("get_transactions", { filter: view.filter, count: view.count });
}

/** Builds the filters. The less common ones are folded. */
function filterCard(page, change, redraw) {
  const { filter } = view;
  let timer;
  /** Builds a list of choices for one filter. */
  const choose = (field, labelKey, choices, needsRedraw = false) => h("label", { class: "field" }, t(labelKey),
    h("select", { onchange: (event) => change({ [field]: event.target.value, ...(field === "account_id" ? { number_id: "" } : {}) }, needsRedraw) },
      [["", t("transaction.all")], ...choices].map(([value, label]) => h("option", { value, selected: value === (filter[field] ?? "") }, label))));
  /** Builds a field that searches while typing. */
  const type = (field, labelKey, attributes = {}) => h("label", { class: "field" }, t(labelKey),
    h("input", { type: "text", value: filter[field] ?? "", autocomplete: "off", ...attributes, oninput: (event) => { clearTimeout(timer); timer = setTimeout(() => change({ [field]: event.target.value }), SEARCH_DELAY); } }));
  const months = page.months.map((month) => [month, formatMonth(`${month}-01`, true)]).reverse();
  const pockets = page.accounts.find((account) => account.id === filter.account_id)?.pockets ?? [];
  const category = h("label", { class: "field" }, t("transaction.category"), h("select", { onchange: (event) => change({ category_id: event.target.value }) }, categoryOptions(page.categories, filter.category_id, t("transaction.all"))));
  const extra = view.isOpen && h("div", { class: "filters" },
    pockets.length > 1 && choose("number_id", "transaction.pocket", pockets.map((pocket) => [pocket.id, pocket.masked_number ? `${pocket.label} …${pocket.masked_number}` : pocket.label])),
    choose("kind", "transaction.kind", page.kinds.map((kind) => [kind, t(`transaction.kind_${kind}`)])), choose("frequency", "transaction.frequency", FREQUENCIES.map((one) => [one, t(`transaction.frequency_${one}`)])),
    choose("first_period", "transaction.first_period", months), choose("last_period", "transaction.last_period", months), choose("status", "transaction.status", [["needs_review", t("transaction.status_needs_review")]]),
    type("first_date", "transaction.first_date", { type: "date" }), type("last_date", "transaction.last_date", { type: "date" }),
    type("min_amount", "transaction.min_amount", { inputmode: "numeric" }), type("max_amount", "transaction.max_amount", { inputmode: "numeric" }));
  return h("section", { class: "card" },
    h("div", { class: "filters main-filters" }, type("text", "transaction.search", { placeholder: t("transaction.search_hint") }), choose("month", "transaction.month", months),
      page.members.length > 1 && choose("member_id", "transaction.owner", page.members.map((member) => [member.id, member.display_name])),
      choose("account_id", "transaction.account", page.accounts.map((account) => [account.id, nameWithOwner(account)]), true), category,
      button(view.isOpen ? "transaction.fewer_filters" : "transaction.more_filters", () => { view.isOpen = !view.isOpen; redraw(); }, { "aria-expanded": String(view.isOpen) })),
    extra);
}

/** Builds totals, the bar for selected rows, and the table. */
function listParts(page, refresh, redraw, goTo) {
  const totals = h("div", { class: "totals" },
    h("span", {}, h("strong", {}, formatCount(page.count)), " ", t("transaction.count")), h("span", {}, t("transaction.total_in"), " ", h("strong", { class: "in" }, formatMoney(page.total_in))),
    h("span", {}, t("transaction.total_out"), " ", h("strong", {}, formatMoney(page.total_out))), h("span", {}, t("transaction.net"), " ", h("strong", {}, signed(page.net))), h("span", { class: "muted" }, t("transaction.totals_note")),
    Object.values(view.filter).some(Boolean) && button("transaction.reset", () => { view.filter = {}; view.count = 0; redraw(); }, { class: "link" }));
  const notes = [unpaidNote(page.unpaid_investments), page.unreadable_filters.length > 0 && h("p", { class: "error", role: "alert" }, t("transaction.unreadable_amount"))].filter(Boolean);
  if (page.is_empty_profile || (!page.rows.length && !Object.values(view.filter).some(Boolean))) {
    return [...notes, h("section", { class: "card empty" }, h("h2", {}, t("transactions.empty_title")), h("p", { class: "muted", style: "margin:4px 0 14px" }, t("transactions.empty_text")), button("report.go_upload", () => goTo("upload"), { class: "primary" }))];
  }
  if (!page.rows.length) return [totals, ...notes, h("section", { class: "card empty" }, h("h2", {}, t("transaction.none_title")), h("p", { class: "muted", style: "margin-top:4px" }, t("transaction.none_text")))];
  const bar = h("div", { class: "selection", hidden: true });
  /** Shows how many rows are selected and what can be done with them. */
  const updateBar = () => {
    bar.hidden = view.selected.size === 0;
    bar.replaceChildren(h("strong", {}, t("transaction.selected", { count: formatCount(view.selected.size) })), button("transaction.correct_selected", () => askCorrection([...view.selected.values()], page, redraw), { class: "primary" }), button("transaction.unselect", redraw));
  };
  const columns = [
    { label: h("span", { class: "hidden-label" }, t("transaction.column_select")) }, { label: t("transaction.column_date") }, { label: t("transaction.column_description") }, { label: t("transaction.column_account") },
    { label: t("transaction.column_owner") }, { label: t("transaction.column_category") }, { label: t("transaction.column_amount"), class: "number" },
  ];
  const rows = page.rows.map((row) => transactionRow(row, page, redraw, updateBar));
  const footer = h("div", { class: "row spread", style: "margin-top:12px" }, h("span", { class: "muted" }, t("transaction.shown", { shown: formatCount(page.rows.length), count: formatCount(page.count) })),
    page.rows.length < page.count && button("transaction.show_more", () => { view.count = page.rows.length + page.page_size; refresh(); }));
  updateBar();
  return [totals, ...notes, bar, h("section", { class: "card" }, table(columns, rows, { class: "transactions" }), footer)];
}

/** Builds one row. The description opens the details. */
function transactionRow(row, page, redraw, updateBar) {
  const id = `${row.key}|${row.occurrence}`;
  const isMoving = ["transfer", "untracked", "investment"].includes(row.kind);
  const name = isMoving && row.other_account_name ? `${row.account_name} → ${row.other_account_name}` : describe(row.description);
  const select = h("input", { type: "checkbox", checked: view.selected.has(id), "aria-label": `${t("transaction.column_select")} ${name}`, onchange: (event) => { if (event.target.checked) view.selected.set(id, row); else view.selected.delete(id); updateBar(); } });
  const hint = row.review_reason ? t(`transaction.reason_${row.review_reason}`) : row.period !== row.date.slice(0, 7) && row.category_id ? t("transaction.used_in", { month: formatMonth(`${row.period}-01`, true) }) : t(`transaction.source_${row.category_source}`);
  const label = row.review_reason ? h("span", { class: "chip bad" }, t("transaction.status_needs_review")) : row.kind === "untracked" ? h("span", { class: "chip wait" }, t("transaction.kind_untracked")) : row.category_name || t(`transaction.kind_${row.kind}`);
  const amount = isMoving ? formatMoney(row.amount) : signed(row.amount);
  return h("tr", {}, h("td", { class: "select" }, select), h("td", { class: "date" }, h("strong", {}, formatDay(row.date)), h("div", { class: "muted small" }, row.time.replace(":", "."))),
    h("th", { scope: "row" }, h("button", { type: "button", class: "name", "aria-label": t("transaction.open", { name }), onclick: () => askCorrection([row], page, redraw) }, name), row.note && h("div", { class: "muted small", style: "font-weight:400" }, row.note)),
    h("td", {}, isMoving && row.other_account_name ? t("transaction.kind_transfer") : row.account_name), h("td", {}, row.owner_name ?? ""),
    h("td", {}, label, row.review_reason && row.category_name ? ` ${row.category_name}` : null, h("div", { class: "muted small" }, hint)), h("td", { class: `number ${!isMoving && row.amount > 0 ? "in" : ""}` }, amount));
}

/** Writes an amount with its sign. */
function signed(cents) {
  return cents > 0 ? `+${formatMoney(cents)}` : formatMoney(cents);
}

/**
 * Corrects one or many transactions. (FSD 5.2)
 * Choosing a category for a matched transfer takes the pair apart. That is only offered one by one.
 */
export async function askCorrection(rows, page, done) {
  const [row] = rows;
  const isSingle = rows.length === 1;
  const hasCategory = isSingle || rows.every((one) => !one.is_matched);
  const hasFrequency = rows.every((one) => !one.is_matched);
  // Computed entries belong to the month they were computed for.
  const hasPeriod = hasFrequency && rows.every((one) => !one.is_calculated);
  const keys = rows.map((one) => ({ key: one.key, occurrence: one.occurrence }));
  const direction = row.amount > 0 && row.kind !== "untracked" ? "in" : "out";
  const months = page.months.map((month) => [month, formatMonth(`${month}-01`, true)]).reverse();
  // The month after the newest statement is where prepaid bills usually belong.
  const [year, month] = (page.months.at(-1) ?? row.period).split("-").map(Number);
  const nextMonth = `${month === 12 ? year + 1 : year}-${String((month % 12) + 1).padStart(2, "0")}`;
  const category = h("select", { name: "category_id" }, categoryOptions(page.categories, isSingle ? row.category_id : "", isSingle && row.category_id ? null : t("transaction.category_keep")));
  const count = h("p", { class: "muted small", "aria-live": "polite" });
  const keyword = textField("keyword", "transaction.rule_keyword", describe(row.title), { minlength: 3 });
  /** Shows how many transactions the rule would fit. */
  const updateCount = async () => {
    const result = await call("count_rule_matches", { keyword: keyword.querySelector("input").value, direction });
    count.textContent = t("transaction.rule_count", { count: formatCount(result.count) });
  };
  keyword.querySelector("input").addEventListener("input", updateCount);
  const ruleFields = h("div", { class: "rule-fields", hidden: true }, keyword, count);
  const makeRule = optionField("checkbox", "has_rule", "yes", "transaction.make_rule", { onchange: (event) => { ruleFields.hidden = !event.target.checked; if (event.target.checked) updateCount(); } });
  const canMakeRule = isSingle && hasCategory && !row.description.startsWith("calculated.");
  const facts = isSingle && h("dl", { class: "facts" }, [
    [t("transaction.column_date"), `${formatDay(row.date)} ${row.time.replace(":", ".")}`], [t("transaction.column_amount"), formatMoney(row.amount)], [t("transaction.column_account"), row.other_account_name ? `${row.account_name} → ${row.other_account_name}` : row.account_name],
    row.raw_description && [t("transaction.raw_description"), row.raw_description], [t("transaction.current"), row.review_reason ? t(`transaction.reason_${row.review_reason}`) : t(`transaction.source_${row.category_source}`)],
  ].filter(Boolean).flatMap(([name, value]) => [h("dt", {}, name), h("dd", {}, value)]));
  const reset = isSingle && row.is_corrected && button("transaction.reset_one", async (event) => {
    await call("clear_corrections", { keys });
    event.target.closest("dialog").close();
    showToast(t("transaction.reset_done"));
    done();
  }, { class: "link", style: "justify-self:start" });
  // A month chosen elsewhere, as in Excel, has to stay possible.
  const ownPeriod = row.own_period && ![nextMonth, ...page.months].includes(row.own_period) ? [[row.own_period, formatMonth(`${row.own_period}-01`, true)]] : [];
  const periods = [["", t("transaction.period_auto")], ...ownPeriod, [nextMonth, formatMonth(`${nextMonth}-01`, true)], ...months];
  const isDone = await ask({
    title: isSingle ? describe(row.description) : t("transaction.correct_title", { count: formatCount(rows.length) }),
    submitKey: "app.save",
    fields: [facts, hasCategory && h("label", { class: "field" }, t("transaction.category"), category), isSingle && row.is_matched && h("p", { class: "muted small" }, t("transaction.matched_hint")),
      hasFrequency && h("div", { class: "pair" }, selectField("frequency", "transaction.frequency", [["", t("transaction.frequency_auto")], ...FREQUENCIES.map((one) => [one, t(`transaction.frequency_${one}`)])], isSingle ? row.own_frequency : ""),
        hasPeriod && selectField("period", "transaction.period", periods, isSingle ? row.own_period : "")),
      isSingle && textField("note", "transaction.note", row.note, { maxlength: 200 }), canMakeRule && makeRule, canMakeRule && ruleFields, reset].filter(Boolean),
    submit: async (form) => {
      const isRule = form.has_rule === "yes";
      const chosen = form.category_id || "";
      if (isRule && !chosen) throw new Error(t("transaction.rule_needs_category"));
      const changes = { keys };
      if (hasCategory && chosen && (!isSingle || chosen !== row.category_id || isRule || row.review_reason)) changes.category_id = chosen;
      if (hasFrequency && (isSingle || form.frequency)) changes.frequency = form.frequency;
      if (hasPeriod && (isSingle || form.period)) changes.period = form.period;
      if (isSingle && form.note !== row.note) changes.note = form.note;
      if (isRule) changes.rule = { keyword: form.keyword, direction, category_id: chosen };
      await call("save_corrections", changes);
    },
  });
  if (isDone) { showToast(t("transaction.saved")); done(); }
}

/** Offers the saved filter combinations. */
function savedFilters(page, redraw) {
  if (!page.saved_filters.length) return null;
  const current = page.saved_filters.find((item) => JSON.stringify(item.filter) === JSON.stringify(view.filter));
  const choice = h("select", { "aria-label": t("transaction.saved_filters"), onchange: (event) => {
    view.filter = { ...(page.saved_filters.find((item) => item.id === event.target.value)?.filter ?? {}) };
    view.count = 0;
    redraw();
  } }, h("option", { value: "" }, t("transaction.saved_filters")), page.saved_filters.map((item) => h("option", { value: item.id, selected: item === current }, item.name)));
  const remove = current && button("transaction.delete_filter", async () => { await call("delete_filter", { id: current.id }); showToast(t("transaction.filter_deleted")); redraw(); }, { class: "link" });
  return h("div", { class: "row choice" }, choice, remove);
}

/** Asks for a name and saves the current filters. */
async function askSaveFilter(redraw) {
  const isDone = await ask({ title: t("transaction.save_filter_title"), submitKey: "app.save", fields: [textField("name", "transaction.filter_name", "", { required: true, maxlength: 40 })], submit: (form) => call("save_filter", { name: form.name, filter: view.filter }) });
  if (isDone) { showToast(t("transaction.filter_saved")); redraw(); }
}

/** Saves the filtered list as an Excel file, with the words of this page. (FSD 5.3) */
async function exportList() {
  const isTest = document.querySelector(".test-banner") !== null;
  const path = await pickSavePath(t(isTest ? "transaction.export_file_name_test" : "transaction.export_file_name"));
  if (!path) return;
  const words = { sheet: t(isTest ? "transaction.sheet_test" : "transaction.title") };
  for (const column of EXPORT_COLUMNS) words[`column_${column}`] = t(`transaction.column_${column}`);
  for (const kind of ["expense", "income", "investment", "transfer", "untracked", "adjustment"]) words[kind] = t(`transaction.kind_${kind}`);
  for (const frequency of FREQUENCIES) words[frequency] = t(`transaction.frequency_${frequency}`);
  for (const reason of REASONS) words[reason] = t(`transaction.reason_${reason}`);
  for (const name of ["opening_balance", "recurring_income", "coin_discount", "missing_card_bill", "missing_rows", "double_row", "rounding", "value_change", "estimated_spending", "balance_difference"]) words[`calculated.${name}`] = t(`calculated.${name}`);
  if (await withBusy("app.busy_saving", async () => { await call("export_transactions", { path, filter: view.filter, words }); return true; })) showToast(t("transaction.exported"));
}

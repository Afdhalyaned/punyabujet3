/** Categories page: tidy up categories and the rules that fill them in. (FSD 2.5) */

import { ask, button, call, categoryOptions, formatCount, formatDay, formatMoney, formatRounded, h, nameWithOwner, optionField, selectField, showToast, t, table, textField } from "./core.js";

const TYPING_DELAY = 250;
const RULES_SHOWN = 50;
const CENTS_PER_UNIT = 100;

/** What the user is looking at. Kept while moving between pages of one profile. */
const view = { tab: "categories", search: "", shown: RULES_SHOWN };

/** Starts over, because the search belongs to the profile that was open. */
export function resetCategories() {
  Object.assign(view, { tab: "categories", search: "", shown: RULES_SHOWN });
}

/** Shows the page. */
export async function showCategories(content, goTo) {
  const page = await call("get_category_page");
  const refresh = () => showCategories(content, goTo);
  const tab = (name) => h("button", { type: "button", "aria-pressed": String(view.tab === name), onclick: () => { view.tab = name; refresh(); } }, t(`category.tab_${name}`));
  const isRules = view.tab === "rules";
  content.replaceChildren(
    h("header", { class: "row spread" }, h("div", {}, h("h1", {}, t("category.title")), h("p", { class: "muted", style: "margin-top:2px" }, t("category.subtitle"))),
      isRules ? button("rule.add", () => askRule(null, page, refresh), { class: "primary" }) : button("category.add", () => askCategory(null, page, refresh), { class: "primary" })),
    h("div", { class: "tabs" }, tab("categories"), tab("rules")), ...(isRules ? ruleSections(page, refresh) : categorySections(page, goTo, refresh)));
}

/** Runs a change that needs no dialog and tells what it did. */
async function change(command, args, refresh, doneKey) {
  try {
    const result = await call(command, args);
    await refresh();
    tellResult(result, doneKey);
  } catch (failure) {
    showToast(failure.message);
  }
}

/** Says that a change is saved, and how many transactions moved to another category. */
function tellResult(result, doneKey) {
  showToast(result.moved_count ? t("category.moved", { count: formatCount(result.moved_count) }) : t(doneKey));
}

/** Lists spending, income and what was joined. */
function categorySections(page, goTo, refresh) {
  const list = (type) => page.categories.filter((category) => category.type === type);
  return [categoryTable("expense", list("expense"), page, goTo, refresh), categoryTable("income", list("income"), page, goTo, refresh), mergedList(page.merged, refresh)].filter(Boolean);
}

/** Lists the categories of one type. */
function categoryTable(type, categories, page, goTo, refresh) {
  const isExpense = type === "expense";
  const columns = [{ label: t("category.name") }, isExpense && { label: t("category.group") }, isExpense && { label: t("transaction.frequency") }, { label: t("category.used"), class: "number" }, { label: t("category.total"), class: "number" }, { label: "" }].filter(Boolean);
  const rows = categories.map((category) => h("tr", {},
    h("th", { scope: "row" }, category.name, !category.is_active && h("span", { class: "chip", style: "margin-left:8px" }, t("category.hidden"))),
    isExpense && h("td", {}, t(`category.group_${category.spending_group}`)), isExpense && h("td", {}, t(`transaction.frequency_${category.frequency}`)),
    h("td", { class: "number" }, category.transaction_count ? h("button", { type: "button", class: "link", style: "padding:0", "aria-label": t("category.see", { name: category.name }), onclick: () => goTo("transactions", { filter: { category_id: category.id } }) }, formatCount(category.transaction_count)) : "0"),
    h("td", { class: "number" }, formatRounded(category.total)),
    h("td", { class: "number" }, !category.is_needed && button("category.merge", () => askMerge(category, categories, refresh), { class: "link", "aria-label": `${t("category.merge")} ${category.name}` }),
      button("category.edit", () => askCategory(category, page, refresh), { class: "link", "aria-label": `${t("category.edit")} ${category.name}` }))));
  return h("section", { class: "card" }, h("h2", { style: "margin-bottom:6px" }, t(`transaction.kind_${type}`)), table(columns, rows));
}

/** Folds the categories that were joined into others. */
function mergedList(merged, refresh) {
  if (!merged.length) return null;
  return h("section", { class: "card" }, h("details", {}, h("summary", {}, t("category.merged_title", { count: formatCount(merged.length) })), h("p", { class: "muted small", style: "margin:8px 0" }, t("category.merged_text")),
    merged.map((item) => h("div", { class: "row spread" }, h("span", {}, t("category.merged_item", { name: item.name, target: item.target_name })), button("category.use_again", () => change("set_category_active", { id: item.id, is_active: true }, refresh, "category.shown"), { class: "link", "aria-label": `${t("category.use_again")} ${item.name}` })))));
}

/** Adds or changes a category. Its dialog also offers to hide or delete it. */
async function askCategory(category, page, refresh) {
  const isExpense = !category || category.type === "expense";
  const spending = h("div", { class: "pair", hidden: !isExpense }, selectField("spending_group", "category.group", page.spending_groups.map((group) => [group, t(`category.group_${group}`)]), category?.spending_group ?? "need"),
    selectField("frequency", "transaction.frequency", page.frequencies.map((one) => [one, t(`transaction.frequency_${one}`)]), category?.frequency ?? "monthly"));
  const type = !category && selectField("type", "category.type", ["expense", "income"].map((one) => [one, t(`transaction.kind_${one}`)]));
  if (type) type.querySelector("select").addEventListener("change", (event) => { spending.hidden = event.target.value !== "expense"; });
  /** Closes the dialog and runs one of the extra actions. */
  const run = (command, args, doneKey) => (event) => { event.target.closest("dialog").close(); change(command, { id: category.id, ...args }, refresh, doneKey); };
  const extra = category && h("div", { class: "extra" }, category.is_active && !category.is_needed && [button("category.hide", run("set_category_active", { is_active: false }, "category.hidden_done"), { class: "link" }), h("span", { class: "muted small" }, t("category.hide_hint"))],
    !category.is_active && button("category.show", run("set_category_active", { is_active: true }, "category.shown"), { class: "link" }), category.can_delete && button("category.delete", run("delete_category", {}, "category.deleted"), { class: "link" }),
    category.is_needed && h("span", { class: "muted small" }, t("category.needed_hint")));
  let result;
  const isDone = await ask({
    title: t(category ? "category.edit_title" : "category.add_title"), submitKey: "app.save",
    fields: [textField("name", "category.name", category?.name ?? "", { required: true, maxlength: 60 }), type, spending, extra].filter(Boolean),
    submit: async (form) => { result = await call("save_category", { id: category?.id ?? "", ...form }); },
  });
  if (isDone) { await refresh(); tellResult(result, "category.saved"); }
}

/** Joins a category into another one. */
async function askMerge(category, categories, refresh) {
  let result;
  const targets = categories.filter((other) => other.id !== category.id && other.is_active).map((other) => [other.id, other.name]);
  const isDone = await ask({
    title: t("category.merge_title", { name: category.name }), text: t("category.merge_text", { name: category.name, count: formatCount(category.transaction_count) }), submitKey: "category.merge_submit",
    fields: [selectField("target_id", "category.merge_target", targets)], submit: async (form) => { result = await call("merge_categories", { id: category.id, target_id: form.target_id }); },
  });
  if (isDone) { await refresh(); tellResult(result, "category.merged"); }
}

/** Builds the search and both lists of rules. Typing only redraws the lists, so the field keeps its cursor. */
function ruleSections(page, refresh) {
  const lists = h("div", { style: "display:contents" });
  const redraw = () => lists.replaceChildren(userRules(page, refresh), defaultRules(page, refresh, redraw));
  let timer;
  const search = h("label", { class: "field" }, t("rule.search"), h("input", { type: "text", value: view.search, autocomplete: "off", placeholder: t("rule.search_hint"), oninput: (event) => {
    clearTimeout(timer);
    timer = setTimeout(() => { Object.assign(view, { search: event.target.value, shown: RULES_SHOWN }); redraw(); }, TYPING_DELAY);
  } }));
  redraw();
  return [h("section", { class: "card" }, search), lists];
}

/** Keeps the rules that hold the searched text in a condition or in their category. */
function findRules(rules) {
  const text = view.search.trim().toLowerCase();
  return rules.filter((rule) => [rule.keyword, rule.note_keyword, rule.line_type, rule.category_name, rule.bank_name].some((value) => value?.toLowerCase().includes(text)));
}

/** Lists the rules of the user with their order. */
function userRules(page, refresh) {
  const rules = findRules(page.user_rules);
  const move = (rule, isUp) => button(isUp ? "rule.up" : "rule.down", () => change("move_rule", { id: rule.id, is_up: isUp }, refresh, "rule.moved"),
    { class: "link", "aria-label": t(isUp ? "rule.up_label" : "rule.down_label", { name: ruleTitle(rule) }), disabled: page.user_rules.at(isUp ? 0 : -1).id === rule.id });
  // Neighbours may be hidden by a search, so the order only changes in the full list.
  const rows = rules.map((rule) => ruleRow(rule, page, refresh, view.search ? null : [move(rule, true), move(rule, false)]));
  return h("section", { class: "card" }, h("h2", {}, t("rule.user_title")), h("p", { class: "muted", style: "margin:2px 0 6px" }, t(page.user_rules.length ? "rule.user_text" : "rule.user_empty")),
    rows.length ? table(ruleColumns(), rows) : page.user_rules.length > 0 && h("p", { class: "muted" }, t("rule.none")));
}

/** Lists the built-in rules, a part at a time. */
function defaultRules(page, refresh, redraw) {
  // Rules that only move money offer the least to change, so they stand at the end.
  const rules = findRules(page.default_rules).sort((a, b) => a.is_fixed - b.is_fixed);
  const reset = page.default_rules.some((rule) => rule.is_changed) && button("rule.reset", () => askReset(refresh));
  return h("section", { class: "card" }, h("div", { class: "row spread" }, h("div", {}, h("h2", {}, t("rule.default_title")), h("p", { class: "muted", style: "margin:2px 0 6px" }, t("rule.default_text"))), reset),
    rules.length ? table(ruleColumns(), rules.slice(0, view.shown).map((rule) => ruleRow(rule, page, refresh, null))) : h("p", { class: "muted" }, t("rule.none")),
    rules.length > 0 && h("div", { class: "row spread", style: "margin-top:12px" }, h("span", { class: "muted" }, t("rule.shown", { shown: formatCount(Math.min(view.shown, rules.length)), count: formatCount(rules.length) })), rules.length > view.shown && button("rule.show_more", () => { view.shown += RULES_SHOWN; redraw(); })));
}

/** Names the columns of both lists. */
function ruleColumns() {
  return [{ label: t("rule.column_condition") }, { label: t("transaction.category") }, { label: t("rule.column_used"), class: "number" }, { label: "" }];
}

/** Builds one rule. */
function ruleRow(rule, page, refresh, order) {
  const name = ruleTitle(rule);
  const toggle = button(rule.is_active ? "rule.switch_off" : "rule.switch_on", () => change("set_rule_active", { id: rule.id, is_active: !rule.is_active }, refresh, rule.is_active ? "rule.switched_off" : "rule.switched_on"), { class: "link", "aria-label": `${t(rule.is_active ? "rule.switch_off" : "rule.switch_on")} ${name}` });
  return h("tr", {}, h("th", { scope: "row" }, name, !rule.is_active && h("span", { class: "chip", style: "margin-left:8px" }, t("rule.off")), rule.is_changed && rule.is_active && h("span", { class: "chip good", style: "margin-left:8px" }, t("rule.changed")),
    h("div", { class: "muted small", style: "font-weight:400" }, describeConditions(rule, page).join(" · "))),
  h("td", {}, rule.is_fixed ? t("rule.fixed") : rule.category_name), h("td", { class: "number" }, formatCount(rule.hit_count)),
  h("td", { class: "number" }, order, toggle, !rule.is_fixed && button("rule.edit", () => askRule(rule, page, refresh), { class: "link", "aria-label": `${t("rule.edit")} ${name}` })));
}

/** The text a rule looks for, or its amount when it has no text. */
function ruleTitle(rule) {
  return rule.keyword || rule.note_keyword || rule.line_type || formatMoney(rule.amount);
}

/** Writes the conditions besides the title. */
function describeConditions(rule, page) {
  const pocket = page.pockets.find((one) => one.id === rule.number_id);
  return [
    t(`rule.direction_${rule.direction || "both"}`), rule.match_type !== "prefix" && (rule.keyword || rule.note_keyword) && t(`rule.match_${rule.match_type}`), rule.keyword && rule.note_keyword && t("rule.says_note", { text: rule.note_keyword }),
    rule.line_type && rule.keyword && t("rule.says_line_type", { text: rule.line_type }), rule.amount !== null && ruleTitle(rule) !== formatMoney(rule.amount) && t("rule.says_amount", { amount: formatMoney(rule.amount) }),
    rule.bank_name && t("rule.says_bank", { bank: rule.bank_name }), pocket && t("rule.says_bank", { bank: pocketName(pocket) }), rule.is_review_required && t("rule.says_review"),
  ].filter(Boolean);
}

/** Writes a pocket with its account. */
function pocketName(pocket) {
  return [nameWithOwner(pocket), pocket.label !== pocket.account_name && pocket.label, pocket.masked_number && `…${pocket.masked_number}`].filter(Boolean).join(" ");
}

/** Adds or changes a rule and shows live which stored transactions it fits. */
async function askRule(rule, page, refresh) {
  const examples = h("div", { class: "examples", "aria-live": "polite" });
  const direction = selectField("direction", "rule.direction", ["out", "in", ""].map((one) => [one, t(`rule.direction_${one || "both"}`)]), rule ? rule.direction : "out");
  const category = h("label", { class: "field" }, t("transaction.category"), h("select", { name: "category_id", required: true }, categoryOptions(page.categories, rule?.category_id, rule ? null : t("review.choose"))));
  const hasMore = rule && (rule.note_keyword || rule.amount !== null || rule.bank_id || rule.number_id || rule.line_type || rule.frequency || rule.is_review_required || rule.match_type !== "prefix");
  const any = ["", t("rule.any")];
  const more = h("details", { open: Boolean(hasMore) }, h("summary", {}, t("rule.more")), h("div", { class: "more" },
    selectField("match_type", "rule.match", page.match_types.map((one) => [one, t(`rule.match_${one}`)]), rule?.match_type ?? "prefix"), textField("note_keyword", "rule.note_keyword", rule?.note_keyword ?? ""),
    textField("amount", "rule.amount", rule && rule.amount !== null ? (rule.amount / CENTS_PER_UNIT).toLocaleString("id-ID") : "", { inputmode: "numeric" }),
    selectField("bank_id", "rule.bank", [any, ...page.banks.map((bank) => [bank.id, `${bank.name}, ${bank.statement_type}`])], rule?.bank_id ?? ""), selectField("number_id", "rule.pocket", [any, ...page.pockets.map((pocket) => [pocket.id, pocketName(pocket)])], rule?.number_id ?? ""),
    textField("line_type", "rule.line_type", rule?.line_type ?? ""), selectField("frequency", "transaction.frequency", [["", t("transaction.frequency_auto")], ...page.frequencies.map((one) => [one, t(`transaction.frequency_${one}`)])], rule?.frequency ?? ""),
    optionField("checkbox", "is_review_required", "yes", "rule.review", { checked: Boolean(rule?.is_review_required) })));
  const read = (form) => ({ ...form, is_review_required: form.is_review_required === "yes" });
  let timer;
  /** Looks up what the rule would fit. Half-typed amounts are no reason to complain yet. */
  const updateExamples = async () => {
    const form = examples.closest("form");
    if (!form) return;
    const result = await call("test_rule", read(Object.fromEntries(new FormData(form)))).catch(() => null);
    examples.replaceChildren(...(result ? [h("p", { class: "muted small" }, t("transaction.rule_count", { count: formatCount(result.count) })), ...result.samples.map((line) => h("p", { class: "small" }, `${formatDay(line.date)} · ${line.description} · ${formatMoney(line.amount)}`))] : []));
  };
  const watch = () => { clearTimeout(timer); timer = setTimeout(updateExamples, TYPING_DELAY); };
  const fields = h("div", { class: "rule-form", oninput: watch }, textField("keyword", "transaction.rule_keyword", rule?.keyword ?? ""), h("div", { class: "pair" }, direction, category), more, examples);
  const remove = rule?.is_user && h("div", { class: "extra" }, button("rule.delete", (event) => { event.target.closest("dialog").close(); change("delete_rule", { id: rule.id }, refresh, "rule.deleted"); }, { class: "link" }));
  let result;
  watch();
  const isDone = await ask({ title: t(rule ? "rule.edit_title" : "rule.add_title"), submitKey: "app.save", fields: [fields, remove].filter(Boolean), submit: async (form) => { result = await call("save_rule", { id: rule?.id ?? "", ...read(form) }); } });
  if (isDone) { await refresh(); tellResult(result, "rule.saved"); }
}

/** Brings the built-in rules back. */
async function askReset(refresh) {
  let result;
  const isDone = await ask({ title: t("rule.reset_title"), text: t("rule.reset_text"), submitKey: "rule.reset_submit", submit: async () => { result = await call("reset_default_rules"); } });
  if (isDone) { await refresh(); tellResult(result, "rule.reset_done"); }
}

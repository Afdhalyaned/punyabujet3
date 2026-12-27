/** Reports page: assets, their growth, income and expenses, cash flow. (FSD 7.1 to 7.5) */

import { button, call, formatCount, formatDay, formatDecimal, formatMillions, formatMonth, formatRounded, h, t, table, unpaidNote } from "./core.js";

const TABS = ["assets", "change", "income_expense", "cash_flow"];
const GROUP_COLORS = { bank_and_wallet: "#1ed960", investment: "#7cc6d6", valuables: "#a5a3c4", untracked_transfer: "#ffd25e", prepaid: "#ff8a5c" };
const VISIBLE_CATEGORIES = 12;

/** What the user is looking at. Kept while moving between pages. */
const view = { tab: "assets", to: "", isMonth: false, memberId: "" };

/** Forgets the choices, because they belong to the profile that was open. */
export function resetReports() {
  Object.assign(view, { tab: "assets", to: "", isMonth: false, memberId: "" });
}

/** Shows the page for the chosen month, range and member. */
export async function showReports(content, goTo) {
  const refresh = () => showReports(content, goTo);
  const page = await loadPage();
  if (!page) {
    content.replaceChildren(h("header", {}, h("h1", {}, t("report.assets_title"))),
      h("section", { class: "card empty" }, h("h2", {}, t("report.empty_title")), h("p", { class: "muted", style: "margin:4px 0 14px" }, t("report.empty_text")), button("report.go_upload", () => goTo("upload"), { class: "primary" })));
    return;
  }
  const tabs = h("div", { class: "tabs", role: "group" }, TABS.map((tab) => button(`report.tab_${tab}`, () => { view.tab = tab; refresh(); }, { "aria-pressed": String(tab === view.tab) })));
  const build = { assets: assetsTab, change: changeTab, income_expense: incomeExpenseTab, cash_flow: cashFlowTab }[view.tab];
  content.replaceChildren(header(page, refresh), tabs, ...[checksCard(page.checks), view.tab === "assets" && unpaidNote(page.unpaid_investments), ...build(page), page.review_count > 0 && h("p", { class: "muted" }, t("report.review_note", { count: formatCount(page.review_count) }), " ", button("report.review_link", () => goTo("review"), { class: "link" }))].filter(Boolean));
}

/** Loads the reports. A choice that no longer exists, as after switching profiles, is dropped. */
async function loadPage() {
  const args = () => ({ to: view.to, from: view.isMonth && view.tab !== "assets" ? view.to : "", member_id: view.memberId });
  try {
    const page = await call("get_reports", args());
    if (page && view.to && !page.months.includes(view.to)) throw new Error();
    return page;
  } catch {
    Object.assign(view, { to: "", isMonth: false, memberId: "" });
    return call("get_reports", args());
  }
}

/** Builds title, report name and the choices of month, range and member. */
function header(page, refresh) {
  const isLong = page.from.slice(0, 7) !== page.to.slice(0, 7);
  const period = isLong ? `${formatMonth(page.from, true)} – ${formatMonth(page.to, true)}` : formatMonth(page.to, true);
  const title = view.tab === "income_expense" && isLong ? "report.income_expense_title_long" : `report.${view.tab}_title`;
  /** Builds one small list of choices. */
  const choose = (labelKey, choices, selected, onchange) => h("label", { class: "choice" }, h("span", {}, t(labelKey)),
    h("select", { onchange: (event) => { onchange(event.target.value); refresh(); } }, choices.map(([value, label]) => h("option", { value, selected: value === selected }, label))));
  const months = page.months.map((month) => [month, formatMonth(`${month}-01`, true)]).reverse();
  return h("header", { class: "row spread" },
    h("div", {}, h("h1", {}, t(title)), h("p", { class: "muted", style: "margin-top:2px" }, t(`report.${view.tab}_name`, { to: formatDay(page.to), period }))),
    h("div", { class: "row" },
      page.members.length > 1 && choose("report.member", [["", t("report.member_all")], ...page.members.map((member) => [member.id, member.display_name])], page.member_id, (value) => (view.memberId = value)),
      choose("report.until", months, page.to.slice(0, 7), (value) => (view.to = value)),
      view.tab !== "assets" && choose("report.range", [["year", t("report.range_year")], ["month", t("report.range_month")]], view.isMonth ? "month" : "year", (value) => {
        view.isMonth = value === "month";
        view.to = page.to.slice(0, 7);
      })));
}

/** Warns when two reports or a report and a statement disagree. (FSD 7.5) */
function checksCard(checks) {
  if (!checks.length) return null;
  return h("section", { class: "ask", role: "alert" }, h("h3", {}, t("report.checks_title")), checks.map((check) => h("p", {}, t(`report.check_${check.code}`, { label: check.label, difference: formatRounded(Math.abs(check.difference)) }))));
}

/** Builds report 7.1. */
function assetsTab(page) {
  const { assets } = page;
  const member = page.members.find((one) => one.id === page.member_id);
  const change = assets.net_worth_change;
  const changeText = change === 0 ? t("report.flat") : t(change > 0 ? "report.up" : "report.down", { amount: formatRounded(Math.abs(change)) });
  const hero = h("section", { class: "hero" },
    h("div", {}, h("p", { class: "label" }, member ? t("report.net_worth_member", { name: member.display_name }) : t("report.net_worth_family")),
      h("p", { class: "figure" }, formatRounded(assets.net_worth)), h("p", {}, h("strong", {}, changeText), " ", t("report.from_last_month")),
      assets.untracked_balance !== 0 && h("p", { class: "small", style: "margin-top:4px" }, t("report.without_untracked", { amount: formatRounded(assets.net_worth - assets.untracked_balance) }))),
    trendChart(page.net_worth_change.months));
  const emergency = page.emergency_fund_months && assets.monthly_need > 0 ? emergencyCard(page) : null;
  const members = assets.balance_by_member.length > 1 ? memberCard(assets.balance_by_member) : null;
  return [hero, h("div", { class: "columns" }, ownedCard(assets), h("div", { class: "stack" }, owedCard(assets), emergency, members))];
}

/** Draws net worth at the end of each month as small bars. */
function trendChart(months) {
  if (months.length < 2) return null;
  const highest = Math.max(...months.map((month) => month.net_worth), 1);
  return h("div", { class: "trend" }, months.map((month, index) => {
    const isLast = index === months.length - 1;
    return h("div", { title: `${formatMonth(`${month.period}-01`, true)}: ${formatRounded(month.net_worth)}` },
      (isLast || index === 0) && h("b", {}, formatMillions(month.net_worth)), h("i", { class: isLast ? "is-last" : null, style: `height:${Math.max(2, (month.net_worth / highest) * 110)}px` }), h("span", {}, formatMonth(`${month.period}-01`)));
  }));
}

/** Lists the kinds of assets with their share. */
function ownedCard(assets) {
  const groups = assets.asset_groups.filter((group) => group.amount !== 0);
  const positive = groups.filter((group) => group.amount > 0);
  const sum = positive.reduce((total, group) => total + group.amount, 0) || 1;
  const rows = groups.map((group) => h("tr", {},
    h("th", { scope: "row" }, h("div", { class: "kind" }, h("i", { style: `background:${GROUP_COLORS[group.key]}` }), h("div", {}, t(`report.group_${group.key}`), itemList(group)))),
    h("td", { class: "number" }, group.amount > 0 ? `${Math.round((group.amount / sum) * 100)}%` : ""), h("td", { class: "number strong" }, formatRounded(group.amount))));
  return h("section", { class: "card" }, h("div", { class: "row spread" }, h("h2", {}, t("report.owned")), h("strong", { class: "total" }, formatRounded(assets.total_assets))),
    h("div", { class: "stackbar", "aria-hidden": "true" }, positive.map((group) => h("i", { style: `flex:${group.amount / sum};background:${GROUP_COLORS[group.key]}` }))),
    table([{ label: t("report.kind") }, { label: t("report.share"), class: "number" }, { label: t("report.value"), class: "number" }], rows));
}

/** Lists the accounts behind one kind, folded when there are several. */
function itemList(group) {
  const describe = (item) => {
    const name = item.name || t("report.item_other");
    const owner = item.owner_name && item.name ? `${name}, ${item.owner_name}` : name;
    return item.is_outdated && item.known_until ? `${owner} (${t("report.outdated", { date: formatDay(item.known_until) })})` : owner;
  };
  const hint = group.key === "untracked_transfer" ? h("p", { class: "muted small" }, t(group.amount < 0 ? "report.untracked_negative_hint" : "report.untracked_hint")) : null;
  if (group.items.length === 1 && !hint) return h("p", { class: "muted small" }, describe(group.items[0]));
  return [hint, h("details", { class: "small" }, h("summary", { class: "muted" }, group.items.map((item) => item.name || t("report.item_other")).filter((name, index, all) => all.indexOf(name) === index).join(", ")),
    group.items.map((item) => h("div", { class: "line" }, h("span", {}, describe(item)), h("span", {}, formatRounded(item.amount)))))];
}

/** Lists the debts. */
function owedCard(assets) {
  if (!assets.liability_groups.length) return h("section", { class: "card" }, h("h2", {}, t("report.owed")), h("p", { class: "muted", style: "margin-top:4px" }, t("report.owed_nothing")));
  const lines = assets.liability_groups.flatMap((group) => group.items.map((item) => h("div", { class: "line" }, h("span", {}, item.name ? `${t(`report.group_${group.key}`)} ${item.name}` : t(`report.group_${group.key}`)), h("span", {}, formatRounded(item.amount)))));
  return h("section", { class: "card" }, h("div", { class: "row spread" }, h("h2", {}, t("report.owed")), h("strong", { class: "total" }, formatRounded(assets.total_liabilities))), h("div", { style: "margin-top:8px" }, lines));
}

/** Compares the emergency fund with the target in the settings. */
function emergencyCard({ assets, emergency_fund_months: target }) {
  if (assets.emergency_fund === 0) return h("section", { class: "card" }, h("h2", {}, t("report.emergency_fund")), h("p", { class: "muted", style: "margin-top:4px" }, t("report.emergency_none")));
  const goal = assets.monthly_need * target;
  const months = assets.emergency_fund / assets.monthly_need;
  return h("section", { class: "card" }, h("h2", {}, t("report.emergency_fund")),
    h("p", { style: "margin:4px 0 10px" }, h("strong", { class: "big" }, formatRounded(assets.emergency_fund)), " ", t("report.emergency_target", { target: formatRounded(goal) })),
    h("div", { class: "meter" }, h("i", { style: `width:${Math.min(100, (assets.emergency_fund / goal) * 100)}%` })),
    h("p", { class: "muted small", style: "margin-top:8px" }, t(months >= target ? "report.emergency_reached" : "report.emergency_months", { months: formatDecimal(months), target })));
}

/** Compares net worth per member. */
function memberCard(members) {
  const highest = Math.max(...members.map((member) => Math.abs(member.amount)), 1);
  return h("section", { class: "card" }, h("h2", { style: "margin-bottom:8px" }, t("report.by_member")), members.map((member) => barRow(member.name ?? t("report.no_owner"), member.amount, highest)));
}

/** Builds a name, an amount and a bar as long as the amount's share of the highest one. */
function barRow(name, amount, highest, note = null) {
  return h("div", { class: "bar-row" }, h("div", { class: "line" }, h("span", {}, name), h("strong", {}, formatRounded(amount))),
    h("div", { class: "bar" }, h("i", { style: `width:${Math.max(0, amount / highest) * 100}%` })), note && h("p", { class: "muted small" }, note));
}

/** Builds report 7.2. */
function changeTab({ net_worth_change: report }) {
  const { total, months } = report;
  const change = total.net_worth - report.opening_net_worth;
  const headline = change === 0 ? t("report.change_flat") : t(change > 0 ? "report.change_up" : "report.change_down", { amount: formatRounded(Math.abs(change)) });
  const parts = [
    ["savings", total.net_savings, "#1ed960"], ["gain", total.investment_gain, "#7cc6d6"], ["added", total.added_opening_balance, "#a5a3c4"], ["unexplained", total.unexplained, "#ffd25e"], ["transfers", total.member_transfers, "#ffd25e"],
  ].filter(([key, amount]) => key === "savings" || amount !== 0);
  const sentences = [t("report.change_text", { savings: formatRounded(total.net_savings) }), total.investment_gain !== 0 && t("report.change_text_gain", { amount: formatRounded(total.investment_gain) }), total.added_opening_balance !== 0 && t("report.change_text_added", { amount: formatRounded(total.added_opening_balance) })];
  /** Shows a column only when it holds something. */
  const hasAny = (field) => months.some((month) => month[field] !== 0);
  const columns = [
    ["income", "income", false], ["expense", "expense", false], ["savings", "net_savings", true], ["gain", "investment_gain", true], ["added", "added_opening_balance", true], ["step_unexplained", "unexplained", true], ["step_transfers", "member_transfers", true], ["net_worth", "net_worth", false],
  ].filter(([, field]) => ["income", "expense", "net_savings", "net_worth"].includes(field) || hasAny(field));
  const cell = (row, field, hasSign) => {
    const amount = row[field];
    if (field === "net_savings" && amount < 0) return h("span", { class: "chip bad" }, t("report.short", { amount: formatMillions(-amount) }));
    return hasSign && amount === 0 ? "" : formatMillions(amount, hasSign);
  };
  const row = (label, data) => h("tr", {}, h("th", { scope: "row" }, label), columns.map(([, field, hasSign]) => h("td", { class: field === "net_worth" ? "number strong" : "number" }, cell(data, field, hasSign))));
  const rows = [...months.map((month) => row(formatMonth(`${month.period}-01`), month)), months.length > 1 && row(t("report.total"), total)].filter(Boolean);
  return [
    h("section", { class: "card" }, h("p", { class: "headline" }, headline), h("p", { style: "margin:4px 0 22px" }, sentences.filter(Boolean).join(" ")), waterfall(report.opening_net_worth, parts, total.net_worth)),
    h("section", { class: "card" }, h("h2", { style: "margin-bottom:6px" }, t("report.by_month")), table([{ label: t("report.month") }, ...columns.map(([key]) => ({ label: t(`report.${key}`), class: "number" }))], rows, { class: "months-table" })),
  ];
}

/** Draws how the opening value becomes the closing value, one step per reason. */
function waterfall(opening, parts, closing) {
  const HEIGHT = 230;
  const levels = [opening];
  for (const [, amount] of parts) levels.push(levels[levels.length - 1] + amount);
  const [low, high] = [Math.min(0, ...levels), Math.max(1, ...levels)];
  const scale = HEIGHT / (high - low);
  /** Builds a column that spans two values. */
  const column = (label, hint, text, from, to, color) => {
    const [bottom, top] = [Math.min(from, to), Math.max(from, to)];
    return h("div", { class: "step" }, h("div", { class: "plot", style: `height:${HEIGHT + 30}px` }, h("b", { style: `bottom:${(top - low) * scale + 6}px` }, text), h("i", { style: `bottom:${(bottom - low) * scale}px;height:${Math.max(3, (top - bottom) * scale)}px;background:${color}` })),
      h("strong", {}, label), h("span", { class: "muted small" }, hint));
  };
  return h("div", { class: "waterfall" },
    column(t("report.step_opening"), "", formatMillions(opening), 0, opening, "#0d0d0d"),
    parts.map(([key, amount, color], index) => column(t(`report.step_${key}`), key === "savings" ? t("report.step_savings_hint") : "", formatMillions(amount, true), levels[index], levels[index + 1], amount < 0 ? "#ff9e9e" : color)),
    column(t("report.step_closing"), "", formatMillions(closing), 0, closing, "#0d0d0d"));
}

/** Builds report 7.3. */
function incomeExpenseTab({ income_expense: report }) {
  const saved = report.total_income - report.total_expense;
  const headline = saved === 0 ? t("report.even") : t(saved > 0 ? "report.saved" : "report.overspent", { amount: formatRounded(Math.abs(saved)) });
  const occasional = report.total_expense - report.monthly_expense;
  /** Lists categories with bars. The shortest ones are folded. */
  const list = (rows, hasSplit) => {
    const highest = Math.max(...rows.map((row) => row.amount), 1);
    const build = (row) => barRow(row.name, row.amount, highest, hasSplit && row.monthly !== 0 && row.monthly !== row.amount ? t("report.expense_split", { monthly: formatRounded(row.monthly), occasional: formatRounded(row.amount - row.monthly) }) : null);
    const rest = rows.slice(VISIBLE_CATEGORIES);
    return [rows.slice(0, VISIBLE_CATEGORIES).map(build), rest.length ? h("details", {}, h("summary", { class: "muted" }, t("upload.show_more")), rest.map(build)) : null];
  };
  const card = (key, total, rows, hasSplit, note) => h("section", { class: "card" }, h("div", { class: "row spread" }, h("h2", {}, t(`report.${key}`)), h("strong", { class: "total" }, formatRounded(total))), note && h("p", { class: "muted small" }, note), h("div", { style: "margin-top:10px" }, list(rows, hasSplit)));
  return [
    h("section", { class: `card verdict ${saved < 0 ? "is-short" : ""}` }, h("p", { class: "headline" }, headline), h("p", {}, t("report.saved_text", { income: formatRounded(report.total_income), expense: formatRounded(report.total_expense) })),
      report.untracked_total > 0 && h("p", { class: "small", style: "margin-top:4px" }, t("report.untracked_note", { amount: formatRounded(report.untracked_total) }))),
    h("div", { class: "columns even" }, card("expense", report.total_expense, report.expense, true, t("report.expense_split", { monthly: formatRounded(report.monthly_expense), occasional: formatRounded(occasional) })), card("income", report.total_income, report.income, false)),
  ];
}

/** Builds report 7.4. */
function cashFlowTab({ cash_flow: flow }) {
  const line = (label, amount, attributes = {}) => h("tr", attributes, h("th", { scope: "row" }, label), h("td", { class: "number" }, amount));
  const sum = (items) => items.reduce((total, item) => total + item.amount, 0);
  const signed = (amount) => (amount > 0 ? `+${formatRounded(amount)}` : formatRounded(amount));
  /** Names a row. Built-in accounts have their own sentence, categories their own name. */
  const nameOf = (item) => (item.key === "untracked_transfer" ? t("report.group_untracked_transfer") : item.name);
  const part = (key) => (flow[key].length ? [line(t(`report.${key}`), signed(sum(flow[key])), { class: "part" }), ...flow[key].map((item) => line(nameOf(item), signed(item.amount), { class: "detail" }))] : []);
  const rows = [
    line(t("report.opening_cash"), formatRounded(flow.opening_cash), { class: "part" }), ...part("operating"), ...part("investing"), ...part("financing"),
    flow.added_opening_balance !== 0 && line(t("report.added_cash"), signed(flow.added_opening_balance), { class: "part" }), flow.member_transfers !== 0 && line(t("report.member_transfers"), signed(flow.member_transfers), { class: "part" }),
    line(t("report.closing_cash"), formatRounded(flow.closing_cash), { class: "part closing" }),
  ].filter(Boolean);
  return [h("section", { class: "card" }, h("p", { class: "muted", style: "margin-bottom:6px" }, t("report.cash_note")), h("table", { class: "flow" }, h("tbody", {}, rows)))];
}

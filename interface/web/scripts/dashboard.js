/** Dashboard page: the family's habits in a few numbers, and what could change. (FSD 8.1 and 8.2) */

import { ask, button, call, formatMillions, formatMoney, formatMonth, formatRounded, formatShort, h, showToast, t, table, textField } from "./core.js";
import { CHART_HEIGHT, barRow, groupLinks, groupName, healthCard, monthRange } from "./dashboard_parts.js";
import { assetsTab, flowTab, insightsTab, lifestyleTab, projectionTab, watchTab } from "./dashboard_outlook.js";
import { printReport } from "./native.js";

const TABS = ["summary", "assets", "flow", "needs", "savings", "trends", "watch", "lifestyle", "insights", "projection"];
/** Builder of each page. */
const BUILDERS = { summary: summaryTab, assets: assetsTab, flow: flowTab, needs: needsTab, savings: savingsTab, trends: trendsTab, watch: watchTab, lifestyle: lifestyleTab, insights: insightsTab, projection: projectionTab };
const VISIBLE_GROUPS = 8;
const VISIBLE_CHARTS = 2;
const CENTS_PER_UNIT = 100;
/** Parts of each month's two bars: field, color and the filter that lists the transactions behind it. */
const INCOME_PARTS = [["regular_income", "#0b7a35", { kind: "income" }], ["extra_income", "#7fd39f", { kind: "income" }]];
const EXPENSE_PARTS = [["monthly_expense", "#7f7bb5", { kind: "expense", frequency: "monthly" }], ["occasional_expense", "#c4c1e0", { kind: "expense", frequency: "occasional" }], ["untracked", "#ffd25e", { kind: "untracked" }]];

/** What the user is looking at. Kept while moving between pages of one profile. */
const view = { tab: "summary", to: "", memberId: "" };

/** Forgets the choices, because they belong to the profile that was open. */
export function resetDashboard() {
  Object.assign(view, { tab: "summary", to: "", memberId: "" });
}

/** Shows the page for the chosen month and member. */
export async function showDashboard(content, goTo) {
  const refresh = () => showDashboard(content, goTo);
  const page = await loadPage();
  if (!page) {
    content.replaceChildren(h("header", {}, h("h1", {}, t("dashboard.title"))),
      h("section", { class: "card empty" }, h("h2", {}, t("report.empty_title")), h("p", { class: "muted", style: "margin:4px 0 14px" }, t("dashboard.empty_text")), button("report.go_upload", () => goTo("upload"), { class: "primary" })));
    return;
  }
  /** Opens the transactions behind a number, for the same member and months. */
  const open = (filter, first, last = first) => goTo("transactions", { filter: { ...filter, ...(page.member_id ? { member_id: page.member_id } : {}), ...(filter.kind === "untracked" ? { month: first } : { first_period: first, last_period: last }) } });
  const tabs = h("div", { class: "tabs", role: "group" }, TABS.map((tab) => button(`dashboard.tab_${tab}`, () => { view.tab = tab; refresh(); }, { "aria-pressed": String(tab === view.tab) })));
  content.replaceChildren(header(page, refresh, () => exportPdf(page, open)), tabs, ...BUILDERS[view.tab](page, open, refresh).filter(Boolean));
}

/** Puts all pages behind each other and hands them to the printer, where they can be saved as PDF. (FSD 8.3) */
async function exportPdf(page, open) {
  const isTest = Boolean(document.querySelector(".test-banner"));
  const sheets = TABS.map((tab) => h("section", { class: "sheet" }, isTest && h("p", { class: "test-banner" }, t("app.test_banner")),
    h("p", { class: "muted small" }, `${t("dashboard.subtitle", { period: periodName(page) })}${page.member_id ? `, ${page.members.find((member) => member.id === page.member_id)?.display_name}` : ""}`), h("h1", {}, t(`dashboard.tab_${tab}`)), ...BUILDERS[tab](page, open, () => {}).filter(Boolean)));
  await printReport(h("div", { class: "print-only" }, sheets), `Punya Bujet ${page.to.slice(0, 7)}${isTest ? " testing" : ""}`);
}

/** Writes the period of the page. */
function periodName(page) {
  return page.from.slice(0, 7) === page.to.slice(0, 7) ? formatMonth(page.to, true) : `${formatMonth(page.from, true)} – ${formatMonth(page.to, true)}`;
}

/** Loads the numbers. A choice that no longer exists, as after merging members, is dropped. */
async function loadPage() {
  const args = () => ({ to: view.to, member_id: view.memberId });
  try {
    const page = await call("get_dashboard", args());
    if (page && view.to && !page.all_months.includes(view.to)) throw new Error();
    return page;
  } catch {
    Object.assign(view, { to: "", memberId: "" });
    return call("get_dashboard", args());
  }
}

/** Builds title, period and the choices of month and member. */
function header(page, refresh, onExport) {
  const choose = (labelKey, choices, selected, onchange) => h("label", { class: "choice" }, h("span", {}, t(labelKey)),
    h("select", { onchange: (event) => { onchange(event.target.value); refresh(); } }, choices.map(([value, label]) => h("option", { value, selected: value === selected }, label))));
  const months = page.all_months.map((month) => [month, formatMonth(`${month}-01`, true)]).reverse();
  return h("header", { class: "row spread" },
    h("div", {}, h("h1", {}, t("dashboard.title")), h("p", { class: "muted", style: "margin-top:2px" }, t("dashboard.subtitle", { period: periodName(page) }))),
    h("div", { class: "row" }, page.members.length > 1 && choose("report.member", [["", t("report.member_all")], ...page.members.map((member) => [member.id, member.display_name])], page.member_id, (value) => (view.memberId = value)),
      choose("report.until", months, page.to.slice(0, 7), (value) => (view.to = value)), button("dashboard.export", onExport)));
}

/** Builds the overview. */
function summaryTab(page, open) {
  const count = page.months.length;
  const saved = page.total_income - page.total_expense;
  const change = page.net_worth_change;
  const months = t("dashboard.average_months", { count });
  const tile = (key, amount, note, color) => h("div", { class: "tile", style: `background:${color}` }, h("span", {}, t(`dashboard.${key}`)), h("strong", {}, formatShort(amount)), h("span", { class: "small" }, note));
  const tiles = h("div", { class: "tiles" },
    tile("net_worth", page.net_worth, change === 0 ? t("dashboard.net_worth_flat") : t(change > 0 ? "dashboard.net_worth_up" : "dashboard.net_worth_down", { amount: formatShort(Math.abs(change)) }), "#1ed960"),
    tile("income_per_month", page.total_income / count, months, "#c9f5d8"), tile("expense_per_month", page.total_expense / count, months, "#dedeea"),
    tile(saved < 0 ? "overspent" : "saved", Math.abs(saved), page.total_untracked > 0 ? t("dashboard.saved_untracked", { amount: formatShort(page.total_untracked) }) : t("dashboard.saved_note"), "#ffe3d8"));
  return [tiles, monthsCard(page, open), eventsCard(page, open), h("div", { class: "columns even" }, usualCard(page, open), healthCard(page.metrics.filter((metric) => metric.unit !== "money"))), memberCard(page, open)];
}

/** Draws income next to spending for every month. Each part opens its transactions. */
function monthsCard(page, open) {
  const sum = (month, parts) => parts.reduce((total, [field]) => total + Math.max(0, month[field]), 0);
  const highest = Math.max(...page.months.flatMap((month) => [sum(month, INCOME_PARTS), sum(month, EXPENSE_PARTS)]), 1);
  const used = (parts) => parts.filter(([field]) => page.months.some((month) => month[field] > 0));
  const [income, expense] = [used(INCOME_PARTS), used(EXPENSE_PARTS)];
  /** Builds one bar with its total on top. The first part stands at the bottom. */
  const bar = (month, parts) => h("div", { class: "pile" }, h("b", {}, formatMillions(sum(month, parts))),
    [...parts].reverse().filter(([field]) => month[field] > 0).map(([field, color, filter]) => {
      const label = `${t(`dashboard.${field}`)} ${formatMonth(`${month.period}-01`, true)}: ${formatRounded(month[field])}`;
      return h("button", { type: "button", title: label, "aria-label": label, style: `height:${Math.max(3, (month[field] / highest) * CHART_HEIGHT)}px;background:${color}`, onclick: () => open(filter, month.period) });
    }));
  const events = (month) => page.events.filter((event) => event.period === month.period).map((event) => eventName(event)).join(", ");
  const chart = h("div", { class: "scroll" }, h("div", { class: `months-chart ${page.months.every((month) => month.is_complete) ? "" : "has-gaps"}`, style: `grid-template-columns:repeat(${page.months.length}, minmax(64px, 1fr))` }, page.months.map((month) => h("div", {},
    h("span", { class: "note muted" }, events(month)), h("div", { class: "pair-bars" }, bar(month, income.length ? income : INCOME_PARTS), bar(month, expense.length ? expense : EXPENSE_PARTS)),
    h("span", { class: "axis" }, formatMonth(`${month.period}-01`), !month.is_complete && h("span", { class: "chip wait" }, t("dashboard.incomplete")))))));
  const legend = h("div", { class: "legend" }, [...income, ...expense].map(([field, color]) => h("span", {}, h("i", { style: `background:${color}` }), t(`dashboard.${field}`))));
  const fields = [...income, ...expense].map(([field]) => field);
  const numbers = table([{ label: t("report.month") }, ...fields.map((field) => ({ label: t(`dashboard.${field}`), class: "number" }))],
    page.months.map((month) => h("tr", {}, h("th", { scope: "row" }, formatMonth(`${month.period}-01`)), fields.map((field) => h("td", { class: "number" }, formatRounded(month[field]))))), { class: "months-table plain" });
  return h("section", { class: "card" }, h("h2", {}, t("dashboard.months_title")), h("p", { class: "muted", style: "margin:4px 0 12px" }, t("dashboard.months_text")), legend, chart, h("details", { style: "margin-top:14px" }, h("summary", {}, t("dashboard.show_numbers")), numbers));
}

/** Names a large event by the words of the user, or by its largest category. */
function eventName(event) {
  return event.note ?? event.category_name ?? t("dashboard.extra_salary");
}

/** Lists large one-off events. */
function eventsCard(page, open) {
  if (!page.events.length) return null;
  return h("section", { class: "card" }, h("h2", {}, t("dashboard.events_title")), h("p", { class: "muted", style: "margin:4px 0 8px" }, t("dashboard.events_text")), page.events.map((event) => h("div", { class: "line event" },
    h("span", {}, h("strong", {}, formatMonth(`${event.period}-01`)), " ", h("button", { type: "button", class: "name plain", onclick: () => open(event.is_income ? { kind: "income" } : { kind: "expense", frequency: "occasional" }, event.period) }, eventName(event)), " ", h("span", { class: "muted small" }, t(event.is_income ? "dashboard.extra_income" : "dashboard.occasional_expense"))),
    h("strong", { class: event.is_income ? "in" : null }, formatRounded(event.amount)))));
}

/** Lists the largest groups that come back every month. */
function usualCard({ need }, open) {
  const groups = need.monthly_groups.filter((cost) => cost.amount > 0);
  const highest = Math.max(...groups.map((cost) => cost.amount), 1);
  return h("section", { class: "card" }, h("div", { class: "row spread" }, h("h2", {}, t("dashboard.usual_title")), h("strong", { class: "total" }, formatShort(need.monthly))),
    h("p", { class: "muted", style: "margin:4px 0 8px" }, t("dashboard.average_text", { months: monthRange(need.recent_months) })),
    groups.slice(0, VISIBLE_GROUPS).map((cost) => barRow(groupLinks(cost.group, (id) => open({ category_id: id, frequency: "monthly" }, need.recent_months[0], need.recent_months.at(-1))), cost.amount, highest, overLimit(cost), cost.over_limit ? "#ff8a5c" : undefined)),
    !groups.length && h("p", { class: "muted" }, t("dashboard.nothing")));
}

/** Warns about a group that went over its limit. */
function overLimit(cost) {
  return cost.over_limit ? h("p", { class: "small warning" }, t("dashboard.over_limit", { name: groupName(cost.group), amount: formatShort(cost.over_limit) })) : null;
}

/** Compares the income of the members. */
function memberCard(page, open) {
  if (page.income_by_member.length < 2) return null;
  const highest = Math.max(...page.income_by_member.map((row) => row.regular + row.extra), 1);
  return h("section", { class: "card" }, h("h2", {}, t("dashboard.members_title")), h("p", { class: "muted", style: "margin:4px 0 8px" }, t("dashboard.in_millions")), page.income_by_member.map((row) => barRow(
    row.name ? h("button", { type: "button", class: "name plain", onclick: () => open({ kind: "income", member_id: row.member_id }, page.from.slice(0, 7), page.to.slice(0, 7)) }, row.name) : t(row.is_rest ? "dashboard.other_members" : "report.no_owner"), row.regular + row.extra, highest,
    h("p", { class: "muted small" }, t("dashboard.member_split", { regular: formatShort(row.regular), extra: formatShort(row.extra) })), "#0b7a35")));
}

/** Builds what one normal month costs. */
function needsTab(page, open, refresh) {
  const { need } = page;
  const highest = Math.max(...[...need.monthly_groups, ...need.occasional_groups].map((cost) => cost.amount), 1);
  const canPlan = !page.member_id;
  /** Shows the last month next to the limit. */
  const lastMonth = (cost) => h("div", { class: "row spread small" }, h("span", { class: cost.over_limit ? "warning" : "muted" }, t(cost.limit === null ? "dashboard.last_month" : "dashboard.last_month_limit", { month: formatMonth(`${need.recent_months.at(-1)}-01`), amount: formatShort(cost.last_month), limit: formatShort(cost.limit ?? 0) }), cost.over_limit && `. ${t("dashboard.is_over")}`),
    canPlan && h("button", { type: "button", class: "link", "aria-label": `${t(cost.limit === null ? "dashboard.set_limit" : "dashboard.change_limit")} ${groupName(cost.group)}`, onclick: () => askBudget("limit", cost.group, cost.limit, refresh) }, t(cost.limit === null ? "dashboard.set_limit" : "dashboard.change_limit")));
  const card = (key, total, months, costs, frequency, extra) => h("section", { class: "card" }, h("div", { class: "row spread" }, h("h2", {}, t(`dashboard.${key}_title`)), h("strong", { class: "total" }, formatShort(total))),
    h("p", { class: "muted", style: "margin:4px 0 8px" }, t(`dashboard.${key}_text`, { months: monthRange(months), count: months.length })),
    costs.map((cost) => barRow(groupLinks(cost.group, (id) => open({ category_id: id, frequency }, months[0], months.at(-1))), cost.amount, highest, extra(cost), cost.over_limit ? "#ff8a5c" : undefined)), !costs.length && h("p", { class: "muted" }, t("dashboard.nothing")));
  return [
    h("section", { class: "card verdict" }, h("p", { class: "headline" }, t("dashboard.need_title", { amount: formatShort(need.total) })), h("p", { style: "margin-top:4px" }, t(need.untracked > 0 ? "dashboard.need_text_untracked" : "dashboard.need_text", { monthly: formatShort(need.monthly), occasional: formatShort(need.occasional), untracked: formatShort(need.untracked) }))),
    h("div", { class: "columns even" }, card("usual", need.monthly, need.recent_months, need.monthly_groups, "monthly", lastMonth),
      card("occasional", need.occasional, need.year_months, need.occasional_groups, "occasional", (cost) => h("p", { class: "muted small" }, t("dashboard.month_count", { count: cost.month_count })))),
  ];
}

/** Builds where money could be saved. */
function savingsTab(page, open, refresh) {
  const { ideas, need } = page;
  const total = ideas.reduce((sum, idea) => sum + idea.potential, 0);
  const canPlan = !page.member_id;
  const recent = need.year_months.slice(-5);
  const rows = ideas.map((idea) => h("tr", {}, h("th", { scope: "row" }, groupLinks(idea.group, (id) => open({ category_id: id, frequency: "monthly" }, recent[0], recent.at(-1)))), h("td", { class: "number" }, formatMoney(toRupiah(idea.average))),
    h("td", { class: "number" }, idea.target === null ? t("dashboard.no_target") : formatMoney(toRupiah(idea.target)), idea.target !== null && h("div", { class: "muted small" }, t(idea.is_own_target ? "dashboard.own_target" : "dashboard.auto_target"))),
    h("td", { class: "number strong" }, idea.target === null ? "" : idea.potential ? formatMoney(toRupiah(idea.potential)) : t("dashboard.on_target")),
    h("td", { class: "number" }, canPlan && h("button", { type: "button", class: "link", "aria-label": `${t("dashboard.set_target")} ${groupName(idea.group)}`, onclick: () => askBudget("saving_target", idea.group, idea.is_own_target ? idea.target : null, refresh) }, t("dashboard.set_target")))));
  const all = page.total_expense || 1;
  const part = (key, costs, color) => {
    const sum = costs.reduce((amount, cost) => amount + cost.amount, 0);
    const highest = Math.max(...["reducible", "fixed", "unclear"].flatMap((name) => page[name].map((cost) => cost.amount)), 1);
    return costs.length > 0 && h("section", { class: "card" }, h("div", { class: "row spread" }, h("h2", {}, t(`dashboard.${key}_title`)), h("strong", { class: "total" }, `${formatShort(sum)}, ${Math.round((sum / all) * 100)}%`)), h("p", { class: "muted", style: "margin:4px 0 8px" }, t(`dashboard.${key}_text`)),
      costs.map((cost) => barRow(groupLinks(cost.group, (id) => open({ category_id: id }, page.from.slice(0, 7), page.to.slice(0, 7))), cost.amount, highest, null, color)));
  };
  return [
    h("section", { class: "card verdict" }, h("p", { class: "headline" }, total ? t("dashboard.savings_title", { amount: formatShort(total) }) : t("dashboard.savings_none")), h("p", { style: "margin-top:4px" }, t("dashboard.savings_text"))),
    ideas.length > 0 && h("section", { class: "card" }, h("h2", { style: "margin-bottom:6px" }, t("dashboard.ideas_title")), table([{ label: t("dashboard.group") }, { label: t("dashboard.lately", { months: monthRange(recent) }), class: "number" }, { label: t("dashboard.target"), class: "number" }, { label: t("dashboard.potential"), class: "number" }, { label: "" }], rows)),
    ideas.some((idea) => idea.potential) && h("div", { class: "columns even" }, ideas.filter((idea) => idea.potential).slice(0, VISIBLE_CHARTS).map((idea) => ideaChart(idea, need.year_months))),
    h("div", { class: "columns even" }, part("reducible", page.reducible, "#a5a3c4"), h("div", { class: "stack" }, part("fixed", page.fixed, "#7fd39f"), part("unclear", page.unclear, "#ffd25e"))),
  ];
}

/** Rounds cents to whole rupiah, so averages carry no cents. */
function toRupiah(cents) {
  return Math.round(cents / CENTS_PER_UNIT) * CENTS_PER_UNIT;
}

/** Draws the months of a group with its target as a line. */
function ideaChart(idea, months) {
  const highest = Math.max(...idea.months, idea.target, 1);
  const name = groupName(idea.group);
  return h("section", { class: "card" }, h("h2", {}, name), h("p", { class: "muted", style: "margin:4px 0 12px" }, t("dashboard.idea_text", { target: formatShort(idea.target) })),
    h("div", { class: "scroll" }, h("div", { class: "idea-chart", style: `grid-template-columns:repeat(${months.length}, minmax(34px, 1fr))` }, h("u", { style: `bottom:${(idea.target / highest) * CHART_HEIGHT + 24}px` }),
      months.map((month, index) => h("div", { title: `${name} ${formatMonth(`${month}-01`, true)}: ${formatRounded(idea.months[index])}` }, h("b", {}, formatMillions(idea.months[index])), h("i", { style: `height:${(Math.max(0, idea.months[index]) / highest) * CHART_HEIGHT}px` }), h("span", {}, formatMonth(`${month}-01`)))))));
}

/** Builds how spending changed lately. */
function trendsTab({ changes, earlier_months: earlier, need }, open) {
  if (!changes.length) return [h("section", { class: "card empty" }, h("h2", {}, t("dashboard.trends_empty")), h("p", { class: "muted", style: "margin-top:4px" }, t("dashboard.trends_empty_text")))];
  const change = changes.reduce((sum, one) => sum + one.after - one.before, 0);
  const highest = Math.max(...changes.map((one) => Math.abs(one.after - one.before)), 1);
  const rows = changes.map((one) => {
    const difference = one.after - one.before;
    const width = `${(Math.abs(difference) / highest) * 50}%`;
    return h("tr", {}, h("th", { scope: "row" }, groupLinks(one.group, (id) => open({ category_id: id, frequency: "monthly" }, earlier[0], need.recent_months.at(-1)))), h("td", { class: "number" }, formatMillions(one.before)), h("td", { class: "number" }, formatMillions(one.after)),
      h("td", { class: "swing" }, h("div", { "aria-hidden": "true" }, h("i", { style: `width:${width};${difference < 0 ? "right:50%;background:#1ed960" : "left:50%;background:#ff8a5c"}` }))), h("td", { class: "number strong" }, formatMillions(difference, true)));
  });
  const biggest = changes[0];
  return [
    h("section", { class: `card verdict ${change > 0 ? "is-short" : ""}` }, h("p", { class: "headline" }, change === 0 ? t("dashboard.trend_flat") : t(change > 0 ? "dashboard.trend_up" : "dashboard.trend_down", { amount: formatShort(Math.abs(change)) })),
      h("p", { style: "margin-top:4px" }, t("dashboard.trend_text", { earlier: monthRange(earlier), recent: monthRange(need.recent_months) }), biggest.after > biggest.before && ` ${t("dashboard.trend_biggest", { name: groupName(biggest.group), amount: formatShort(biggest.after - biggest.before) })}`)),
    h("section", { class: "card" }, h("h2", {}, t("dashboard.changes_title")), h("p", { class: "muted", style: "margin:4px 0 6px" }, t("dashboard.changes_text")),
      table([{ label: t("dashboard.group") }, { label: monthRange(earlier), class: "number" }, { label: monthRange(need.recent_months), class: "number" }, { label: h("span", { class: "hidden-label" }, t("dashboard.difference")) }, { label: t("dashboard.difference"), class: "number" }], rows)),
  ];
}

/** Sets, changes or removes a limit or target. */
async function askBudget(kind, group, amount, refresh) {
  const isDone = await ask({
    title: t(`dashboard.${kind}_title`, { name: groupName(group) }), text: t(`dashboard.${kind}_text`), submitKey: "app.save",
    fields: [textField("amount", "dashboard.amount", amount === null ? "" : (amount / CENTS_PER_UNIT).toLocaleString("id-ID"), { inputmode: "numeric", placeholder: "1.500.000" })],
    submit: (form) => call("save_budget", { group: group.key, kind, amount: form.amount }),
  });
  if (isDone) { await refresh(); showToast(t("dashboard.budget_saved")); }
}

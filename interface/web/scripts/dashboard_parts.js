/** Pieces that several pages of the dashboard share. (FSD 8.1 and 8.2) */

import { formatDecimal, formatMillions, formatMonths, formatShort, h, hasText, t, table } from "./core.js";

/** Height of the charts in pixels. */
export const CHART_HEIGHT = 200;
/** Ratios arrive in tenths. */
export const TENTHS = 10;
/** Measures that should be at least their target. All others should stay below it. */
const MINIMUMS = ["saving_ratio", "emergency_months"];

/** Names a group: by its only category, by its own sentence, or by all its categories. */
export function groupName(group) {
  if (group.categories.length === 1) return group.categories[0].name;
  return hasText(`group.${group.key}`) ? t(`group.${group.key}`) : group.categories.map((category) => category.name).join(", ");
}

/** Names a group and links each of its categories to the transactions. */
export function groupLinks(group, openCategory) {
  const link = (category) => h("button", { type: "button", class: "name plain", onclick: () => openCategory(category.id) }, category.name);
  if (group.categories.length === 1) return link(group.categories[0]);
  return h("span", {}, groupName(group), h("span", { class: "small muted" }, " (", group.categories.flatMap((category, index) => [index > 0 && ", ", link(category)]), ")"));
}

/** Writes some months, for example Sep–Des 2026. */
export function monthRange(months) {
  return formatMonths(`${months[0]}-01`, `${months[months.length - 1]}-01`);
}

/** Builds a name, an amount and a bar as long as the amount's share of the highest one. */
export function barRow(name, amount, highest, extra, color = "#a5a3c4") {
  return h("div", { class: "bar-row" }, h("div", { class: "line" }, h("span", {}, name), h("strong", {}, formatMillions(amount))),
    h("div", { class: "bar" }, h("i", { style: `width:${Math.max(0, amount / highest) * 100}%;background:${color}` })), extra);
}

/** Writes the value of a measure in its own unit. */
export function metricValue(metric, value) {
  if (value === null) return "–";
  if (metric.unit === "money") return formatShort(value);
  return t(metric.unit === "months" ? "dashboard.in_months" : "dashboard.in_percent", { value: value % TENTHS === 0 ? String(value / TENTHS) : formatDecimal(value / TENTHS) });
}

/** Compares measures with their targets. */
export function healthCard(metrics) {
  const judged = metrics.filter((metric) => metric.is_good !== null);
  const good = judged.filter((metric) => metric.is_good).length;
  const verdict = (metric) => (metric.target === null ? null : metric.is_good === null ? ["", "dashboard.not_judged"] : metric.is_good ? ["good", "dashboard.good"] : ["wait", "dashboard.not_yet"]);
  const rows = metrics.map((metric) => {
    const chip = verdict(metric);
    return h("tr", {}, h("th", { scope: "row" }, t(`dashboard.metric_${metric.code}`), h("p", { class: "muted small", style: "font-weight:400" }, t(`dashboard.metric_${metric.code}_hint`))), h("td", { class: "strong" }, metricValue(metric, metric.value)),
      h("td", {}, metric.target === null ? h("span", { class: "muted" }, t("dashboard.no_target")) : t(MINIMUMS.includes(metric.code) ? "dashboard.at_least" : "dashboard.at_most", { value: metricValue(metric, metric.target) }), chip && h("div", { style: "margin-top:4px" }, h("span", { class: `chip ${chip[0]}` }, t(chip[1])))));
  });
  return h("section", { class: "card" }, h("h2", {}, t("dashboard.health_title")), h("p", { class: "muted", style: "margin:4px 0 6px" }, judged.length ? t(good === judged.length ? "dashboard.health_all" : "dashboard.health_some", { good, count: judged.length }) : t("dashboard.health_none")),
    table([{ label: t("dashboard.metric") }, { label: t("dashboard.now") }, { label: t("dashboard.target") }], rows));
}

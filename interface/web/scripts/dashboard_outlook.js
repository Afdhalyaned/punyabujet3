/** Dashboard pages about assets, money flow, health, lifestyle, lessons and the future. (FSD 8.2) */

import { formatDay, formatMillions, formatMonth, formatRounded, formatShort, h, t, table } from "./core.js";
import { CHART_HEIGHT, TENTHS, barRow, groupName, healthCard } from "./dashboard_parts.js";

const SVG = "http://www.w3.org/2000/svg";
const GROUP_COLORS = { bank_and_wallet: "#1ed960", investment: "#7cc6d6", valuables: "#a5a3c4", untracked_transfer: "#ffd25e", prepaid: "#ff8a5c" };
/** Size and spacing of the flow picture, in its own units. */
const FLOW = { width: 1000, barWidth: 14, gap: 12, height: 460, minBar: 3, labelGap: 8, lineHeight: 15 };
/** Left edge of the bars for income, accounts and destinations. */
const FLOW_COLUMNS = [210, 500, 776];
const FLOW_COLORS = { income: "#0b7a35", account: "#0d0d0d", expense: "#7f7bb5", investment: "#3f9db3", untracked: "#e0a800" };
/** Destinations drawn one by one. The rest shares one bar. */
const VISIBLE_DESTINATIONS = 10;
const SHARE_COLORS = { need: "#7f7bb5", want: "#ff8a5c", saving: "#1ed960", social: "#7cc6d6", unclear: "#ffd25e" };
const TONES = { good: ["good", "dashboard.tone_good"], warn: ["wait", "dashboard.tone_warn"], info: ["same", "dashboard.tone_info"] };

/** Builds an SVG element. */
function svg(tag, attributes, ...children) {
  const element = document.createElementNS(SVG, tag);
  for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
  element.append(...children);
  return element;
}

/** Writes tenths of a percent. */
function percent(tenths) {
  return t("dashboard.in_percent", { value: String(Math.round(tenths / TENTHS)) });
}

/** Shows who owns what, and how the assets grew. */
export function assetsTab({ assets, net_worth: netWorth, net_worth_change: change }) {
  const owners = assets.by_member.length ? assets.by_member : [{ member_id: null, name: null, amount: netWorth }];
  const cards = owners.map((owner) => {
    const items = assets.items.filter((item) => (item.member_id ?? null) === (owner.member_id ?? null) && item.amount !== 0);
    const highest = Math.max(...items.map((item) => Math.abs(item.amount)), 1);
    return h("section", { class: "card" }, h("div", { class: "row spread" }, h("h2", {}, owner.name ?? t("report.no_owner")), h("strong", { class: "total" }, formatShort(owner.amount))),
      h("p", { class: "muted", style: "margin:4px 0 8px" }, t("dashboard.balance_text")), items.map((item) => barRow(item.name || t(`report.group_${item.group}`), item.amount, highest,
        h("p", { class: item.is_outdated ? "small warning" : "muted small" }, [t(`report.group_${item.group}`), item.known_until && t("dashboard.known_until", { date: formatDay(item.known_until) })].filter(Boolean).join(", ")), GROUP_COLORS[item.group] ?? "#d9d9e6")));
  });
  return [h("section", { class: "card verdict" }, h("p", { class: "headline" }, t("dashboard.assets_title", { amount: formatShort(netWorth) })), h("p", { style: "margin-top:4px" }, t(assets.total_liabilities > 0 ? "dashboard.assets_text_debt" : "dashboard.assets_text", { assets: formatShort(assets.total_assets), debts: formatShort(assets.total_liabilities) }), " ", t(change < 0 ? "dashboard.net_worth_down" : change > 0 ? "dashboard.net_worth_up" : "dashboard.net_worth_flat", { amount: formatShort(Math.abs(change)) }).replace(/^./, (letter) => letter.toUpperCase()), ".")),
    monthBars("dashboard.growth_title", "dashboard.growth_text", assets.months.map((month) => [formatMonth(`${month.period}-01`), month.net_worth])), h("div", { class: "columns even" }, cards)];
}

/** Draws one bar per month. Amounts below zero hang down from the line. */
function monthBars(titleKey, textKey, months, color = "#1ed960") {
  const highest = Math.max(...months.map(([, amount]) => amount), 0);
  const lowest = Math.min(...months.map(([, amount]) => amount), 0);
  const scale = CHART_HEIGHT / Math.max(highest - lowest, 1);
  return h("section", { class: "card" }, h("h2", {}, t(titleKey)), h("p", { class: "muted", style: "margin:4px 0 12px" }, t(textKey)), h("div", { class: "scroll" }, h("div", { class: "month-bars", style: `grid-template-columns:repeat(${months.length}, minmax(28px, 1fr))` },
    months.map(([label, amount]) => h("div", {}, h("div", { class: "plot-area", style: `height:${CHART_HEIGHT + 20}px` }, h("b", { style: `bottom:${(Math.max(amount, 0) - lowest) * scale + 2}px` }, formatMillions(amount)),
      h("i", { style: `bottom:${(Math.min(amount, 0) - lowest) * scale}px;height:${Math.max(Math.abs(amount) * scale, 1)}px;background:${amount < 0 ? "#ff8a5c" : color}` })), h("span", {}, label))))));
}

/** Names a place of the money flow. */
function placeName(place) {
  if (place.kind === "untracked") return t("report.group_untracked_transfer");
  if (place.kind === "rest") return t("dashboard.flow_rest");
  if (place.kind === "expense") return place.group ? groupName(place.group) : t("report.no_owner");
  const firstName = place.owner_name?.split(" ")[0];
  return firstName && !place.name.includes(firstName) ? `${place.name} ${firstName}` : place.name;
}

/** Shows where money came from and where it went. */
export function flowTab({ flow }) {
  if (!flow.links.length) return [h("section", { class: "card empty" }, h("p", { class: "muted" }, t("dashboard.nothing")))];
  const numbers = (links) => table([{ label: t("dashboard.flow_from") }, { label: t("dashboard.flow_to") }, { label: t("report.value"), class: "number" }],
    links.map((link) => h("tr", {}, h("th", { scope: "row" }, placeName(link.from)), h("td", {}, placeName(link.to)), h("td", { class: "number" }, formatRounded(link.amount)))));
  return [
    h("section", { class: "card" }, h("h2", {}, t("dashboard.flow_title")), h("p", { class: "muted", style: "margin:4px 0 12px" }, t("dashboard.flow_text")), h("div", { class: "scroll" }, flowPicture(flow.links)),
      h("details", { class: "no-print", style: "margin-top:14px" }, h("summary", {}, t("dashboard.show_numbers")), numbers(flow.links))),
    flow.moves.length > 0 && h("section", { class: "card" }, h("h2", {}, t("dashboard.moves_title")), h("p", { class: "muted", style: "margin:4px 0 8px" }, t("dashboard.moves_text")), numbers(flow.moves)),
  ];
}

/** Joins the smallest destinations, so the picture stays readable. */
function joinSmallDestinations(links) {
  const totals = new Map();
  for (const { from, to, amount } of links) if (to.kind !== "account") totals.set(to.id, (totals.get(to.id) ?? 0) + amount);
  const shown = new Set([...totals].sort((a, b) => b[1] - a[1]).slice(0, VISIBLE_DESTINATIONS).map(([id]) => id));
  if (totals.size <= VISIBLE_DESTINATIONS + 1) return links;
  const joined = new Map();
  for (const link of links) {
    const to = link.to.kind === "account" || shown.has(link.to.id) ? link.to : { kind: "rest", id: "rest" };
    const key = `${link.from.id}|${to.id}`;
    joined.set(key, { from: link.from, to, amount: (joined.get(key)?.amount ?? 0) + link.amount });
  }
  return [...joined.values()];
}

/** Draws bands from income over accounts to spending. A band is as thick as its amount. */
function flowPicture(allLinks) {
  // Income, sold investments and money that came back stand on the left. What never touched an account is only in the table.
  const links = joinSmallDestinations(allLinks.filter((link) => link.to.kind === "account" || link.from.kind === "account" || link.from.kind === "income"));
  const places = new Map();
  /** Remembers a place with the money that went in and out. */
  const visit = (place, column) => {
    const key = `${column}|${place.id}`;
    if (!places.has(key)) places.set(key, { place, column, in: 0, out: 0 });
    return places.get(key);
  };
  // An income that went straight into an investment has no account in between.
  const ends = links.map((link) => ({ ...link, source: visit(link.from, link.from.kind === "account" ? 1 : 0), target: visit(link.to, link.to.kind === "account" ? 1 : 2) }));
  for (const { source, target, amount } of ends) { source.out += amount; target.in += amount; }
  const columns = [0, 1, 2].map((column) => [...places.values()].filter((node) => node.column === column).sort((a, b) => (a.place.kind === "rest") - (b.place.kind === "rest") || Math.max(b.in, b.out) - Math.max(a.in, a.out)));
  const size = (node) => Math.max(node.in, node.out);
  const most = Math.max(...columns.map((nodes) => nodes.length));
  const gap = Math.max(FLOW.gap, 2 * FLOW.lineHeight);
  const scale = FLOW.height / Math.max(...columns.map((nodes) => nodes.reduce((sum, node) => sum + size(node), 0)), 1);
  for (const nodes of columns) {
    let y = 10;
    for (const node of nodes) {
      Object.assign(node, { y, height: Math.max(size(node) * scale, FLOW.minBar), used: { in: 0, out: 0 } });
      y += node.height + gap;
    }
  }
  const height = Math.max(...columns.flat().map((node) => node.y + node.height)) + gap;
  const bands = ends.sort((a, b) => a.target.y - b.target.y).map(({ source, target, amount }) => {
    const width = Math.max(amount * scale, 1);
    const [x1, x2] = [FLOW_COLUMNS[source.column] + FLOW.barWidth, FLOW_COLUMNS[target.column]];
    const [y1, y2] = [source.y + source.used.out + width / 2, target.y + target.used.in + width / 2];
    source.used.out += width;
    target.used.in += width;
    const middle = (x1 + x2) / 2;
    const color = FLOW_COLORS[target.place.kind === "account" ? source.place.kind : target.place.kind] ?? FLOW_COLORS.expense;
    return svg("path", { d: `M${x1} ${y1}C${middle} ${y1} ${middle} ${y2} ${x2} ${y2}`, fill: "none", stroke: color, "stroke-width": width, "stroke-opacity": 0.3 }, svg("title", {}, `${placeName(source.place)} → ${placeName(target.place)}: ${formatRounded(amount)}`));
  });
  const bars = columns.flat().map((node) => {
    const isLeft = node.column === 0;
    const x = FLOW_COLUMNS[node.column] + (isLeft ? -FLOW.labelGap : FLOW.barWidth + FLOW.labelGap);
    const label = svg("text", { x, y: node.y + Math.min(node.height / 2, FLOW.lineHeight) + 4, "text-anchor": isLeft ? "end" : "start", class: node.column === 1 ? "halo" : "" },
      svg("tspan", { class: "strong" }, shorten(placeName(node.place))), svg("tspan", { x, dy: FLOW.lineHeight }, formatShort(size(node))));
    return svg("g", {}, svg("rect", { x: FLOW_COLUMNS[node.column], y: node.y, width: FLOW.barWidth, height: node.height, rx: 3, fill: FLOW_COLORS[node.place.kind] ?? FLOW_COLORS.expense }), label);
  });
  return svg("svg", { viewBox: `0 0 ${FLOW.width} ${Math.ceil(height)}`, class: "flow-picture", role: "img", "aria-label": t("dashboard.flow_title"), "data-rows": most }, ...bands, ...bars);
}

/** Cuts a name that would run out of the picture. */
function shorten(name) {
  return name.length > 28 ? `${name.slice(0, 27)}…` : name;
}

/** Lists all measures of health. */
export function watchTab({ metrics }) {
  return [healthCard(metrics), h("p", { class: "muted" }, t("dashboard.watch_note"))];
}

/** Compares the use of the income with 50/30/20 and judges the four pillars. */
export function lifestyleTab({ shares, pillars, total_income: income }) {
  const highest = Math.max(...shares.map((share) => Math.abs(share.share ?? 0)), 500);
  const rows = shares.filter((share) => share.target !== null || share.amount !== 0).map((share) => h("div", { class: "share-row" },
    h("div", { class: "line" }, h("span", { class: "strong" }, t(`dashboard.share_${share.code}`)), h("strong", {}, share.share === null ? formatShort(share.amount) : `${percent(share.share)}, ${formatShort(share.amount)}`)),
    h("div", { class: "bar tall" }, h("i", { style: `width:${(Math.max(share.share ?? 0, 0) / highest) * 100}%;background:${SHARE_COLORS[share.code]}` }), share.target !== null && h("u", { style: `left:${(share.target / highest) * 100}%` })),
    h("p", { class: "muted small" }, t(`dashboard.share_${share.code}_hint`), " ", share.target !== null && h("span", { class: share.is_good === false ? "warning" : "" }, t(share.code === "saving" ? "dashboard.share_min" : "dashboard.share_max", { value: percent(share.target) })))));
  const cards = pillars.map((pillar) => {
    const [style, key] = pillar.is_good === null ? ["", "dashboard.not_judged"] : pillar.is_good ? ["good", "dashboard.good"] : ["wait", "dashboard.not_yet"];
    const sentence = pillar.is_good === null ? `dashboard.pillar_${pillar.code}_none` : `dashboard.pillar_${pillar.code}_${pillar.is_good ? "good" : "bad"}`;
    return h("div", { class: "pillar" }, h("div", { class: "row spread" }, h("h3", {}, t(`dashboard.pillar_${pillar.code}`)), h("span", { class: `chip ${style}` }, t(key))), h("p", {}, t(sentence, { amount: formatShort(Math.abs(pillar.amount)) })));
  });
  return [
    h("section", { class: "card" }, h("h2", {}, t("dashboard.shares_title")), h("p", { class: "muted", style: "margin:4px 0 12px" }, t(income > 0 ? "dashboard.shares_text" : "dashboard.shares_no_income")), rows),
    h("section", { class: "card" }, h("h2", {}, t("dashboard.pillars_title")), h("p", { class: "muted", style: "margin:4px 0 12px" }, t("dashboard.pillars_text")), h("div", { class: "pillars" }, cards)),
  ];
}

/** Lists what the numbers teach. */
export function insightsTab({ insights }) {
  if (!insights.length) return [h("section", { class: "card empty" }, h("p", { class: "muted" }, t("dashboard.insights_empty")))];
  return [h("section", { class: "card" }, h("h2", {}, t("dashboard.insights_title")), h("p", { class: "muted", style: "margin:4px 0 8px" }, t("dashboard.insights_text")), insights.map((insight) => {
    const [style, key] = TONES[insight.tone];
    const values = { amount: formatShort(insight.amount), other: formatShort(insight.other_amount), share: percent(insight.share), count: String(insight.share), group: insight.group ? groupName(insight.group) : "", month: insight.period ? formatMonth(`${insight.period}-01`, true) : "" };
    return h("div", { class: "insight" }, h("span", { class: `chip ${style}` }, t(key)), h("div", {}, h("h3", {}, t(`insight.${insight.code}`, values)), h("p", { class: "muted" }, t(`insight.${insight.code}_text`, values))));
  }))];
}

/** Shows what is left every month and how fast the emergency fund fills up. */
export function projectionTab({ projection, to }) {
  const { salary, need, room, room_with_savings: better } = projection;
  if (!salary) return [h("section", { class: "card empty" }, h("h2", {}, t("dashboard.projection_empty")), h("p", { class: "muted", style: "margin-top:4px" }, t("dashboard.projection_empty_text")))];
  const line = (key, amount, isTotal) => h("div", { class: `line event ${isTotal ? "strong" : ""}` }, h("span", {}, t(key)), h("span", {}, formatRounded(amount)));
  const wait = (months) => (months === 0 ? t("dashboard.fund_full") : months === null ? t("dashboard.fund_never") : t("dashboard.fund_months", { count: String(months), month: formatMonth(addMonths(to, months), true) }));
  const scenario = (key, monthly, months, color) => h("section", { class: "card" }, h("div", { class: "row spread" }, h("h2", {}, t(`dashboard.${key}_title`)), h("strong", { class: "total" }, t("dashboard.per_month", { amount: formatShort(monthly) }))), h("p", { class: "muted", style: "margin:4px 0 12px" }, t(`dashboard.${key}_text`)),
    h("p", {}, h("strong", {}, t("dashboard.fund_label")), " ", wait(months)), monthBars("dashboard.year_title", "dashboard.year_text", Array.from({ length: projection.month_count }, (_, index) => [formatMonth(addMonths(to, index + 1)), monthly * (index + 1)]), color));
  return [
    h("section", { class: `card verdict ${room < 0 ? "is-short" : ""}` }, h("p", { class: "headline" }, t(room < 0 ? "dashboard.room_short" : "dashboard.room_left", { amount: formatShort(Math.abs(room)) })), h("p", { style: "margin-top:4px" }, t("dashboard.room_text"))),
    h("section", { class: "card" }, h("h2", {}, t("dashboard.room_title")), line("dashboard.salary_now", salary), line("dashboard.need_now", -need), line("dashboard.room_now", room, true),
      h("p", { class: "muted small", style: "margin-top:8px" }, t("dashboard.fund_target", { amount: formatShort(projection.emergency_target), now: formatShort(projection.emergency_fund) }))),
    h("div", { class: "columns even" }, scenario("as_is", room, projection.months_to_fund, "#7cc6d6"), better > room && scenario("with_savings", better, projection.months_to_fund_with_savings, "#1ed960")),
  ];
}

/** Returns the first day of a later month. */
function addMonths(day, count) {
  const [year, month] = day.split("-").map(Number);
  const index = year * 12 + month - 1 + count;
  return `${Math.floor(index / 12)}-${String((index % 12) + 1).padStart(2, "0")}-01`;
}

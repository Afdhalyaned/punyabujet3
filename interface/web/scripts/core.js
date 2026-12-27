/**
 * Shared helpers: calling the app, screen text, formatting, and building elements.
 * No page logic and no sentences live here. Every sentence comes from copy/id.json.
 */

const LOCALE = "id-ID";
const CENTS_PER_UNIT = 100;
const TOAST_MILLISECONDS = 5000;

let copy = {};

/** Loads the screen text once at start. */
export async function loadCopy() {
  copy = await (await fetch("copy/id.json")).json();
}

/** Returns a sentence and fills in its {placeholders}. An unknown key shows itself, so tests can spot it. */
export function t(key, values = {}) {
  return (copy[key] ?? key).replace(/\{(\w+)\}/g, (whole, name) => values[name] ?? whole);
}

/** Tells whether a sentence exists. */
export function hasText(key) {
  return key in copy;
}

/**
 * Runs a command of the app.
 * Rejects with an Error whose message is ready to be shown.
 */
export async function call(command, args = {}) {
  try {
    if (window.__TAURI__) return await window.__TAURI__.core.invoke("run_command", { command, arguments: args });
    return await window.runCommandForTests(command, args);
  } catch (failure) {
    const code = failure?.code ?? "unexpected";
    console.error(command, code, failure?.hint ?? "");
    const key = [`error.${code}`, `upload.rejected_${code}`].find(hasText) ?? "error.unexpected";
    throw Object.assign(new Error(t(key)), { code });
  }
}

/** Runs an action behind a waiting screen, and shows its failure as a message. */
export async function withBusy(textKey, action) {
  const cover = h("div", { class: "busy", role: "alert" }, t(textKey));
  document.body.append(cover);
  try {
    return await action();
  } catch (failure) {
    showToast(failure.message);
    return undefined;
  } finally {
    cover.remove();
  }
}

let toastTimer;

/** Shows a short message at the bottom of the window. */
export function showToast(message) {
  const toast = document.getElementById("toast");
  toast.textContent = message;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (toast.textContent = ""), TOAST_MILLISECONDS);
}

/**
 * Builds an element. Text is always added as text, never as HTML, because names and
 * descriptions come from files the app does not control.
 */
export function h(tag, attributes = {}, ...children) {
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) {
    if (name.startsWith("on")) element.addEventListener(name.slice(2), value);
    else if (value === true) element.setAttribute(name, "");
    else if (value !== false && value != null) element.setAttribute(name, value);
  }
  element.append(...children.flat(Infinity).filter((child) => child !== null && child !== undefined && child !== false));
  return element;
}

/** Builds a button. */
export function button(textKey, onclick, attributes = {}) {
  return h("button", { type: "button", onclick, ...attributes }, t(textKey));
}

/** Builds a table from column definitions and ready-made rows. */
export function table(columns, rows, attributes = {}) {
  const head = columns.map((column) => h("th", { scope: "col", class: column.class }, column.label));
  return h("div", { class: "scroll" }, h("table", attributes, h("thead", {}, h("tr", {}, head)), h("tbody", {}, rows)));
}

/** Writes cents as rupiah. Cents only show when they are not zero. */
export function formatMoney(cents) {
  const digits = cents % CENTS_PER_UNIT === 0 ? 0 : 2;
  const amount = Math.abs(cents / CENTS_PER_UNIT).toLocaleString(LOCALE, { minimumFractionDigits: digits, maximumFractionDigits: digits });
  return `${cents < 0 ? "−" : ""}Rp${amount}`;
}

/** Writes cents in millions with one decimal, for tables and charts. */
export function formatMillions(cents, hasSign = false) {
  const millions = Math.round(cents / CENTS_PER_UNIT / 100000) / 10;
  const text = Math.abs(millions).toLocaleString(LOCALE, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
  return `${millions < 0 ? "−" : hasSign && millions > 0 ? "+" : ""}${text}`;
}

/** Writes a number with one decimal. */
export function formatDecimal(number) {
  return number.toLocaleString(LOCALE, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
}

/** Writes whole rupiah without cents, for headlines. */
export function formatRounded(cents) {
  return formatMoney(Math.round(cents / CENTS_PER_UNIT) * CENTS_PER_UNIT);
}

/** Writes an amount in words short enough for a tile, for example Rp18,1 jt or Rp186 rb. */
export function formatShort(cents) {
  const units = Math.abs(cents) / CENTS_PER_UNIT;
  const [number, digits, unit] = units >= 999500000 ? [units / 1e9, 1, " M"] : units >= 999500 ? [units / 1e6, 1, " jt"] : units >= 1000 ? [units / 1e3, 0, " rb"] : [units, 0, ""];
  return `${cents < 0 ? "−" : ""}Rp${number.toLocaleString(LOCALE, { minimumFractionDigits: digits, maximumFractionDigits: digits })}${unit}`;
}

/** Writes a count with thousand separators. */
export function formatCount(count) {
  return count.toLocaleString(LOCALE);
}

/** Reads YYYY-MM-DD as a local day. */
function parseDay(day) {
  return new Date(`${day}T00:00:00`);
}

/** Writes a day, for example 25 Des 2026. */
export function formatDay(day) {
  return parseDay(day).toLocaleDateString(LOCALE, { day: "numeric", month: "short", year: "numeric" });
}

/** Writes a period as short as possible, for example 1–25 Des 2026. */
export function formatPeriod(start, end) {
  if (!start) return "";
  if (start.slice(0, 7) === end.slice(0, 7)) return `${parseDay(start).getDate()}–${formatDay(end)}`;
  const options = { day: "numeric", month: "short", year: start.slice(0, 4) === end.slice(0, 4) ? undefined : "numeric" };
  return `${parseDay(start).toLocaleDateString(LOCALE, options)} – ${formatDay(end)}`;
}

/** Writes the months from one day to another, for example Agu–Nov 2026. */
export function formatMonths(first, last) {
  const name = (day, year) => parseDay(day).toLocaleDateString(LOCALE, { month: "short", year });
  if (first.slice(0, 7) === last.slice(0, 7)) return name(last, "numeric");
  return `${name(first, first.slice(0, 4) === last.slice(0, 4) ? undefined : "numeric")}–${name(last, "numeric")}`;
}

/** Writes a month, short for table heads and long for sentences. */
export function formatMonth(day, isLong = false) {
  return parseDay(day).toLocaleDateString(LOCALE, isLong ? { month: "long", year: "numeric" } : { month: "short" });
}

/** Writes a UTC moment in local time. */
export function formatMoment(moment) {
  return new Date(moment).toLocaleString(LOCALE, { day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit" });
}

/**
 * Asks something in a dialog.
 * `submit` receives the form's fields. When it fails, its message appears inside the dialog and
 * the input stays. Resolves to true after success and to false when the user backs out.
 */
export function ask({ title, text, fields = [], submitKey, isDanger = false, submit }) {
  return new Promise((resolve) => {
    const error = h("p", { class: "error", role: "alert", hidden: true });
    const submitButton = h("button", { type: "submit", class: isDanger ? "danger" : "primary" }, t(submitKey));
    let isDone = false;
    const form = h("form", {
      onsubmit: async (event) => {
        event.preventDefault();
        submitButton.disabled = true;
        try {
          await submit(Object.fromEntries(new FormData(form)));
          isDone = true;
          dialog.close();
        } catch (failure) {
          error.textContent = failure.message;
          error.hidden = false;
          submitButton.disabled = false;
        }
      },
    }, h("h2", { id: "dialog-title" }, title), text && h("p", {}, text), fields, error,
    h("div", { class: "row" }, button("app.cancel", () => dialog.close()), submitButton));
    const dialog = h("dialog", { "aria-labelledby": "dialog-title", onclose: () => { dialog.remove(); resolve(isDone); } }, form);
    document.body.append(dialog);
    dialog.showModal();
  });
}

/** Builds a labeled text field. */
export function textField(name, labelKey, value = "", attributes = {}) {
  return h("label", { class: "field" }, t(labelKey), h("input", { type: "text", name, value, autocomplete: "off", ...attributes }));
}

/** Builds a labeled list of choices. */
export function selectField(name, labelKey, choices, selected = "") {
  const options = choices.map(([value, label]) => h("option", { value, selected: value === selected }, label));
  return h("label", { class: "field" }, t(labelKey), h("select", { name }, options));
}

/** Builds the options of a category list, split into spending and income. Hidden ones only show when they are chosen already. */
export function categoryOptions(categories, selected = "", first = null) {
  const group = (type, labelKey) => h("optgroup", { label: t(labelKey) }, categories.filter((category) => category.type === type && (category.is_active || category.id === selected)).map((category) => h("option", { value: category.id, selected: category.id === selected }, category.name)));
  return [first && h("option", { value: "" }, first), group("expense", "transaction.kind_expense"), group("income", "transaction.kind_income")];
}

/** Writes an account with its owner, unless the name of the account already says whose it is. */
export function nameWithOwner(account) {
  const firstName = account.owner_name?.split(" ")[0];
  return !firstName || account.account_name.includes(firstName) ? account.account_name : `${account.account_name} ${account.owner_name}`;
}

/** Turns the name of a computed entry into a sentence. Other descriptions stay as they are. */
export function describe(description) {
  return description.startsWith("calculated.") ? t(description) : description;
}

/** Tells which investments wait for the bank row that paid for them, or nothing. */
export function unpaidNote(investments) {
  if (!investments.length) return null;
  return h("section", { class: "ask" }, investments.map((one) => h("p", {}, t("report.unpaid_investment", { account: one.account_name, count: formatCount(one.line_count) }))));
}

/** Builds a checkbox or radio button with its label. */
export function optionField(type, name, value, labelKey, attributes = {}) {
  return h("label", { class: "option" }, h("input", { type, name, value, ...attributes }), h("span", {}, t(labelKey)));
}

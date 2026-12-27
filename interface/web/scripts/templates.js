/** Teaches the app the statements of another bank. (FSD 2.4) */

import { ask, button, call, formatDay, formatMoney, formatPeriod, h, optionField, selectField, showToast, t, table, textField, withBusy } from "./core.js";
import { pickSample } from "./native.js";

const COLUMNS = ["date", "time", "description", "amount", "direction", "money_in", "money_out", "balance"];
const LABELS = ["owner_label", "number_label", "period_label", "opening_label", "closing_label", "bank_marker", "stop_marker"];

/** Lists the descriptions in use. */
export async function templatesSection(refresh) {
  const { templates } = await call("get_templates");
  const rows = templates.map((template) => h("tr", {}, h("th", { scope: "row" }, template.bank_name), h("td", {}, template.file_type.toUpperCase()), h("td", { class: "number" }, t("template.file_count", { count: template.file_count })),
    h("td", { class: "number" }, button("manual.delete", () => askRemove(template, refresh), { class: "link", "aria-label": `${t("manual.delete")} ${template.bank_name}` }))));
  return h("section", { class: "card" }, h("div", { class: "row spread" }, h("div", {}, h("h2", {}, t("template.title")), h("p", { class: "muted", style: "margin-top:4px" }, t("template.text"))), button("template.add", () => startTemplate(refresh))),
    rows.length > 0 && h("div", { style: "margin-top:8px" }, table([{ label: t("template.bank") }, { label: t("template.file_type") }, { label: t("template.used"), class: "number" }, { label: "" }], rows)));
}

/** Asks before a description is dropped. */
async function askRemove(template, refresh) {
  const isDone = await ask({ title: t("template.remove_title", { bank: template.bank_name }), text: t("template.remove_text"), submitKey: "manual.delete", isDanger: true, submit: () => call("remove_statement_template", { id: template.id }) });
  if (isDone) { await refresh(); showToast(t("template.removed")); }
}

/** Reads a sample, unlocks it when needed, and opens the form with the best guess. */
async function startTemplate(refresh) {
  const path = await pickSample();
  if (!path) return;
  let [password, sample] = ["", null];
  try {
    sample = await call("analyze_sample", { path, password });
  } catch (failure) {
    if (failure.code !== "locked") { showToast(failure.message); return; }
    const isDone = await ask({ title: t("upload.locked"), text: t("template.password_text"), submitKey: "upload.unlock", fields: [textField("password", "upload.password", "", { type: "password", required: true })],
      submit: async (form) => { sample = await call("analyze_sample", { path, password: form.password }); password = form.password; } });
    if (!isDone) return;
  }
  if (sample.titles.length < 2) { showToast(t("template.no_table")); return; }
  openForm({ path, password, ...sample }, refresh);
}

/** Lets the user match columns, shows what was read, and stores the description. */
function openForm(sample, refresh) {
  const { config } = sample;
  const titles = [["", t("template.none")], ...sample.titles.map((title) => [title, title])];
  const result = h("div", { class: "stack", role: "status" });
  const save = h("button", { type: "submit", class: "primary", disabled: true }, t("template.save"));
  const read = () => {
    const form = Object.fromEntries(new FormData(element));
    const fields = Object.fromEntries([...COLUMNS, ...LABELS].map((name) => [name, form[name] ?? ""]));
    return { path: sample.path, password: sample.password, file_type: sample.file_type, bank_name: form.bank_name, kind: form.kind, config: { ...fields, date_order: form.date_order, has_decimal_comma: form.decimal === "comma" } };
  };
  /** Tries the description and shows the rows it gives. */
  const test = async () => {
    save.disabled = true;
    try {
      const found = await call("test_template", read());
      save.disabled = found.verdict === "broken";
      result.replaceChildren(resultCard(found));
    } catch (failure) {
      result.replaceChildren(h("p", { class: "error" }, failure.message));
    }
  };
  const more = h("details", {}, h("summary", {}, t("template.more")), h("p", { class: "muted small", style: "margin:8px 0" }, t("template.more_text")), h("div", { class: "pair" }, LABELS.map((name) => textField(name, `template.${name}`, config[name]))));
  const element = h("form", {
    // Name and kind do not change what is read. Testing again would swallow a click on save.
    onchange: (event) => { if (!["bank_name", "kind"].includes(event.target.name)) test(); },
    onsubmit: async (event) => {
      event.preventDefault();
      try {
        await call("save_statement_template", read());
        dialog.close();
        await refresh();
        showToast(t("template.saved"));
      } catch (failure) {
        result.replaceChildren(h("p", { class: "error", role: "alert" }, failure.message));
      }
    },
  }, h("h2", { id: "template-title" }, t("template.form_title")), h("p", {}, t("template.form_text")),
  h("div", { class: "pair" }, textField("bank_name", "template.bank", "", { required: true, maxlength: 60, placeholder: "BCA" }), selectField("kind", "accounts.column_kind", ["bank", "e_wallet"].map((kind) => [kind, t(`accounts.kind_${kind}`)]))),
  h("div", { class: "pair" }, COLUMNS.map((name) => selectField(name, `template.${name}`, titles, config[name]))),
  h("div", { class: "pair" }, selectField("date_order", "template.date_order", ["day_first", "month_first", "year_first"].map((order) => [order, t(`template.${order}`)]), config.date_order),
    h("fieldset", {}, h("legend", {}, t("template.decimal")), optionField("radio", "decimal", "comma", "template.comma", { checked: config.has_decimal_comma }), optionField("radio", "decimal", "point", "template.point", { checked: !config.has_decimal_comma }))),
  more, h("details", {}, h("summary", {}, t("template.original")), h("div", { class: "scroll original" }, sample.lines.map((line) => h("div", {}, line.join("  |  "))))), result,
  h("div", { class: "row" }, button("app.cancel", () => dialog.close()), save));
  const dialog = h("dialog", { class: "wide", "aria-labelledby": "template-title", onclose: () => dialog.remove() }, element);
  document.body.append(dialog);
  dialog.showModal();
  test();
}

/** Shows the rows a description gives, and whether they add up. */
function resultCard(found) {
  const facts = [t("template.line_count", { count: found.line_count }), formatPeriod(found.period_start, found.period_end), found.owner_name, found.number && `…${found.number}`].filter(Boolean).join(", ");
  const rows = found.rows.map((row) => h("tr", {}, h("td", { class: "date" }, formatDay(row.date)), h("td", {}, row.description), h("td", { class: `number ${row.amount > 0 ? "in" : ""}` }, formatMoney(row.amount)), h("td", { class: "number" }, row.balance === null ? "" : formatMoney(row.balance))));
  return h("div", { class: `ask ${found.verdict === "proven" ? "info" : ""}` }, h("h3", {}, t(`template.${found.verdict}`)), h("p", {}, facts),
    table([{ label: t("template.date") }, { label: t("template.description") }, { label: t("template.amount"), class: "number" }, { label: t("template.balance"), class: "number" }], rows));
}

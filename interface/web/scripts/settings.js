/** Settings page: limits, backups and the change history. (FSD module 10) */

import { ask, button, call, formatCount, formatMoment, formatMoney, formatMonth, h, hasText, showToast, t, table, textField, withBusy } from "./core.js";
import { pickFolder } from "./native.js";

const VISIBLE_BACKUPS = 5;
const BYTES_PER_KB = 1024;
const CENTS_PER_UNIT = 100;

/** Shows the page. */
export async function showSettings(content) {
  const page = await call("get_settings_page");
  const refresh = () => showSettings(content);
  content.replaceChildren(h("header", {}, h("h1", {}, t("settings.title")), h("p", { class: "muted", style: "margin-top:2px" }, t("settings.subtitle", { version: page.version }))),
    backupSection(page, refresh), valuesSection(page, refresh), historySection(page));
}

/** Writes the value of a setting as people read it. */
function describeValue(setting, value) {
  if (setting.kind === "money") return formatMoney(Number(value));
  return setting.kind === "text" ? value : t(`settings.unit_${setting.key}`, { value });
}

/** Lists the backups and the ways to take the data elsewhere. (FSD 10.2) */
function backupSection({ backups }, refresh, isLong = false) {
  const rows = backups.slice(0, isLong ? undefined : VISIBLE_BACKUPS).map((backup) => h("tr", {}, h("th", { scope: "row" }, formatMoment(backup.created_at)), h("td", { class: "number" }, `${formatCount(Math.ceil(backup.size / BYTES_PER_KB))} KB`),
    h("td", { class: "number" }, button("settings.restore", () => askRestore(backup, refresh), { class: "link", "aria-label": `${t("settings.restore")} ${formatMoment(backup.created_at)}` }))));
  const section = h("section", { class: "card" }, h("h2", {}, t("settings.backup_title")), h("p", { class: "muted", style: "margin:4px 0 12px" }, t("settings.backup_text")),
    h("div", { class: "row", style: "margin-bottom:10px" }, button("settings.backup_now", async () => { if (await withBusy("app.busy_saving", async () => { await call("create_backup"); return true; })) { await refresh(); showToast(t("settings.backup_done")); } }),
      button("settings.export", exportProfile), button("settings.code", showCode)),
    rows.length ? table([{ label: t("settings.backup_time") }, { label: t("settings.backup_size"), class: "number" }, { label: "" }], rows) : h("p", { class: "muted" }, t("settings.backup_empty")));
  if (!isLong && backups.length > VISIBLE_BACKUPS) section.append(button("settings.show_all", () => section.replaceWith(backupSection({ backups }, refresh, true)), { class: "link" }));
  return section;
}

/** Asks before going back to an older copy. */
async function askRestore(backup, refresh) {
  const isDone = await ask({ title: t("settings.restore_title", { time: formatMoment(backup.created_at) }), text: t("settings.restore_text"), submitKey: "settings.restore", isDanger: true, submit: () => call("restore_backup", { name: backup.name }) });
  if (isDone) { await refresh(); showToast(t("settings.restored")); }
}

/** Writes the whole profile into one file. */
async function exportProfile() {
  const folder = await pickFolder();
  if (folder && (await withBusy("app.busy_saving", async () => { await call("export_profile", { folder }); return true; }))) showToast(t("settings.exported"));
}

/** Shows the code that opens the profile on another computer. It is only on screen while the dialog is open. */
async function showCode() {
  const agreed = await ask({ title: t("settings.code_title"), text: t("settings.code_warning"), submitKey: "settings.code_show", submit: async () => {} });
  if (!agreed) return;
  try {
    const { code } = await call("get_recovery_code");
    const dialog = h("dialog", { "aria-labelledby": "code-title", onclose: () => dialog.remove() }, h("div", { class: "stack" }, h("h2", { id: "code-title" }, t("settings.code_title")), h("p", {}, t("settings.code_text")), h("p", { class: "code" }, code), h("div", { class: "row" }, button("app.close", () => dialog.close(), { class: "primary" }))));
    document.body.append(dialog);
    dialog.showModal();
  } catch (failure) {
    showToast(failure.message);
  }
}

/** Lists the limits and targets. */
function valuesSection({ settings }, refresh) {
  const rows = settings.map((setting) => h("tr", {}, h("th", { scope: "row" }, t(`settings.${setting.key}`), h("p", { class: "muted small", style: "font-weight:400" }, t(`settings.${setting.key}_hint`))), h("td", { class: setting.kind === "text" ? "" : "number" }, describeValue(setting, setting.value)),
    h("td", { class: "number" }, setting.value !== setting.default_value && button("settings.reset", async () => { await call("reset_setting", { key: setting.key }); await refresh(); showToast(t("settings.saved")); }, { class: "link", title: describeValue(setting, setting.default_value), "aria-label": `${t("settings.reset")} ${t(`settings.${setting.key}`)}` }),
      button("accounts.edit", () => askValue(setting, refresh), { class: "link", "aria-label": `${t("accounts.edit")} ${t(`settings.${setting.key}`)}` }))));
  return h("section", { class: "card" }, h("h2", { style: "margin-bottom:6px" }, t("settings.values_title")), table([{ label: t("settings.name") }, { label: t("settings.value"), class: "number" }, { label: "" }], rows));
}

/** Changes one value. */
async function askValue(setting, refresh) {
  const current = setting.kind === "money" ? (Number(setting.value) / CENTS_PER_UNIT).toLocaleString("id-ID") : setting.value;
  const isDone = await ask({
    title: t(`settings.${setting.key}`), text: t(`settings.${setting.key}_hint`), submitKey: "app.save", fields: [textField("value", "settings.value", current, { required: true, inputmode: setting.kind === "text" ? "text" : "numeric" })],
    submit: (form) => call("save_setting", { key: setting.key, value: form.value }),
  });
  if (isDone) { await refresh(); showToast(t("settings.saved")); }
}

/** Lists what was changed, newest first. (FSD 10.1) */
function historySection({ logs, log_count: count }) {
  const rows = logs.map((log) => h("tr", {}, h("td", { class: "date" }, formatMoment(log.created_at)), h("td", {}, t(hasText(`log.${log.action}`) ? `log.${log.action}` : "log.other"), log.detail && h("div", { class: "muted small", style: "overflow-wrap:anywhere" }, describeDetail(log)))));
  return h("section", { class: "card" }, h("h2", {}, t("settings.log_title")), h("p", { class: "muted", style: "margin:4px 0 8px" }, t("settings.log_text", { count: formatCount(count) })),
    rows.length ? h("details", {}, h("summary", {}, t("settings.log_show")), table([{ label: t("settings.backup_time") }, { label: t("settings.log_action") }], rows)) : null);
}

/** Writes the facts of a change: names as they are, counts and keys in words. */
function describeDetail({ action, detail }) {
  if (action === "statements_saved") { const [files, lines] = detail.split("|"); return t("log.statements_saved_detail", { files, lines }); }
  if (action === "statement_voided") { const [file, lines] = detail.split("|"); return t("log.statement_voided_detail", { file, lines }); }
  if (action === "setting_saved" || action === "setting_reset") return hasText(`settings.${detail}`) ? t(`settings.${detail}`) : detail;
  if (action === "transactions_corrected" || action === "corrections_cleared") return t("log.transaction_count", { count: detail });
  if (action === "note_saved" || action === "note_deleted") return formatMonth(`${detail}-01`, true);
  if (action === "budget_saved" || action === "master_data_imported") return "";
  return detail.replaceAll("|", ", ");
}

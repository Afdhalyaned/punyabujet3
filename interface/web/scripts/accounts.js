/** Accounts page: tidy up the members and accounts that uploads created. (FSD 2.1 to 2.4) */

import { ask, button, call, formatCount, h, optionField, selectField, showToast, t, table, textField, withBusy } from "./core.js";
import { pickExcel, pickSavePath } from "./native.js";
import { templatesSection } from "./templates.js";

/** Shows the page. */
export async function showAccounts(content) {
  const page = await call("get_master_page");
  const refresh = () => showAccounts(content);
  content.replaceChildren(
    h("header", { class: "row spread" }, h("div", {}, h("h1", {}, t("accounts.title")), h("p", { class: "muted", style: "margin-top:2px" }, t("accounts.subtitle"))),
      h("div", { class: "row" }, button("accounts.import", () => askImport(refresh)), button("accounts.export", exportMasters))),
    membersSection(page, refresh), accountsSection(page, refresh), await templatesSection(refresh));
}

/** Marks what the app created and nobody has checked yet. */
function newMark(item) {
  return item.is_confirmed ? null : h("span", { class: "chip good", style: "margin-left:8px" }, t("accounts.new"));
}

/** Lists the family members. (FSD 2.2) */
function membersSection({ members, accounts }, refresh) {
  const rows = members.map((member) => h("tr", {},
    h("th", { scope: "row" }, h("span", { class: "dot", style: `display:inline-block;margin-right:9px;background:${member.color}` }), member.display_name, newMark(member),
      h("div", { class: "muted small", style: "font-weight:400" }, t("accounts.printed_names", { names: member.printed_names.join(", ") }))),
    h("td", { class: "number" }, member.printed_names.length > 1 ? button("accounts.split", () => askSplitMember(member, accounts, refresh), { class: "link" }) : null, members.length > 1 ? button("accounts.merge", () => askMergeMember(member, members, refresh), { class: "link" }) : null,
      button("accounts.edit", () => askMember(member, refresh), { class: "link" }))));
  return h("section", { class: "card" }, h("h2", {}, t("accounts.members_title")),
    rows.length ? h("div", { class: "scroll" }, h("table", {}, h("tbody", {}, rows))) : h("p", { class: "muted", style: "margin-top:6px" }, t("accounts.members_empty")));
}

/** Lists the accounts. (FSD 2.3) */
function accountsSection({ members, accounts }, refresh) {
  const columns = [
    { label: t("accounts.name") }, { label: t("accounts.owner") }, { label: t("accounts.column_kind") }, { label: t("accounts.column_pockets") },
    { label: t("accounts.column_lines"), class: "number" }, { label: "" },
  ];
  const rows = accounts.map((account) => {
    const targets = accounts.filter((other) => other.id !== account.id && other.kind === account.kind);
    return h("tr", {},
      h("th", { scope: "row" }, account.account_name, newMark(account)), h("td", {}, account.owner_name ?? t("accounts.owner_none")),
      h("td", {}, t(`accounts.kind_${account.kind}`)), h("td", {}, pocketList(account.pockets)), h("td", { class: "number" }, formatCount(account.line_count)),
      h("td", { class: "number" }, targets.length ? button("accounts.merge", () => askMergeAccount(account, targets, refresh), { class: "link" }) : null,
        button("accounts.edit", () => askAccount(account, members, refresh), { class: "link" })));
  });
  return h("section", { class: "card" }, h("h2", { style: "margin-bottom:6px" }, t("accounts.list_title")),
    rows.length ? table(columns, rows) : h("p", { class: "muted" }, t("accounts.list_empty")));
}

/** Shows a single number directly and folds longer lists. */
function pocketList(pockets) {
  const describe = (pocket) => [pocket.label, pocket.masked_number && `…${pocket.masked_number}`].filter(Boolean).join(" ");
  if (pockets.length <= 1) return pockets.map((pocket) => (pocket.masked_number ? `…${pocket.masked_number}` : "")).join("");
  return h("details", {}, h("summary", {}, t("accounts.pocket_count", { count: pockets.length })), pockets.map((pocket) => h("div", { class: "small" }, describe(pocket))));
}

/** Changes a member's name. */
async function askMember(member, refresh) {
  const isDone = await ask({
    title: t("accounts.member_edit_title"), submitKey: "app.save", fields: [textField("name", "accounts.member_name", member.display_name, { required: true, maxlength: 60 })],
    submit: (form) => call("save_member", { id: member.id, name: form.name }),
  });
  if (isDone) { showToast(t("accounts.member_saved")); refresh(); }
}

/** Joins two members who are the same person. */
async function askMergeMember(member, members, refresh) {
  const others = members.filter((other) => other.id !== member.id).map((other) => [other.id, other.display_name]);
  const isDone = await ask({
    title: t("accounts.member_merge_title", { name: member.display_name }), text: t("accounts.member_merge_text", { name: member.display_name }),
    submitKey: "accounts.member_merge_submit", fields: [selectField("target_id", "accounts.merge_target", others)],
    submit: (form) => call("merge_members", { id: member.id, target_id: form.target_id }),
  });
  if (isDone) { showToast(t("accounts.member_merged")); refresh(); }
}

/** Gives one printed name its own member, when two people were taken for one. */
async function askSplitMember(member, accounts, refresh) {
  const own = accounts.filter((account) => account.member_id === member.id);
  const isDone = await ask({
    title: t("accounts.split_title", { name: member.display_name }), text: t("accounts.split_text"), submitKey: "accounts.split_submit",
    fields: [selectField("printed_name", "accounts.split_name", member.printed_names.map((name) => [name, name])),
      own.length ? h("fieldset", {}, h("legend", {}, t("accounts.split_accounts")), own.map((account) => h("label", { class: "option" }, h("input", { type: "checkbox", name: `account:${account.id}`, value: "yes" }), h("span", {}, account.account_name)))) : null].filter(Boolean),
    submit: (form) => call("split_member", { id: member.id, printed_name: form.printed_name, account_ids: own.map((account) => account.id).filter((id) => form[`account:${id}`]) }),
  });
  if (isDone) { showToast(t("accounts.split_done")); refresh(); }
}

/** Changes name, owner and importance of an account. */
async function askAccount(account, members, refresh) {
  const owners = [["", t("accounts.owner_none")], ...members.map((member) => [member.id, member.display_name])];
  const isDone = await ask({
    title: t("accounts.edit_title"), submitKey: "app.save",
    fields: [
      textField("name", "accounts.name", account.account_name, { required: true, maxlength: 60 }), selectField("member_id", "accounts.owner", owners, account.member_id ?? ""),
      textField("file_keywords", "accounts.file_keywords", account.file_keywords.join(", "), { maxlength: 200 }), h("p", { class: "muted small" }, t("accounts.file_keywords_hint")),
      optionField("checkbox", "is_required", "yes", "accounts.required", { checked: account.is_required }),
    ],
    submit: (form) => call("save_bank_account", { id: account.id, name: form.name, member_id: form.member_id, is_required: form.is_required === "yes", file_keywords: form.file_keywords }),
  });
  if (isDone) { showToast(t("accounts.saved")); refresh(); }
}

/** Joins an account that was recorded twice into another one. */
async function askMergeAccount(account, targets, refresh) {
  const choices = targets.map((other) => [other.id, other.owner_name ? `${other.account_name}, ${other.owner_name}` : other.account_name]);
  const isDone = await ask({
    title: t("accounts.merge_title", { name: account.account_name }), text: t("accounts.merge_text", { name: account.account_name }),
    submitKey: "accounts.merge_submit", fields: [selectField("target_id", "accounts.merge_target", choices)],
    submit: (form) => call("merge_bank_accounts", { id: account.id, target_id: form.target_id }),
  });
  if (isDone) { showToast(t("accounts.merged")); refresh(); }
}

/** Saves all master data as an Excel file. (FSD 2.6) */
async function exportMasters() {
  const path = await pickSavePath(t(document.querySelector(".test-banner") ? "accounts.export_file_name_test" : "accounts.export_file_name"));
  if (path && (await withBusy("app.busy_saving", async () => { await call("export_master_data", { path }); return true; }))) showToast(t("accounts.exported"));
}

/** Shows what an Excel file would add and change, then imports it. (FSD 2.6) */
async function askImport(refresh) {
  const path = await pickExcel();
  if (!path) return;
  const report = await withBusy("app.busy_reading", () => call("preview_master_import", { path }));
  if (!report) return;
  const sheetName = (sheet) => t(`accounts.sheet_${sheet}`);
  const changed = report.counts.filter((count) => count.added + count.updated);
  const list = (items) => h("ul", { style: "margin:0;padding-left:20px" }, items.map((item) => h("li", {}, item)));
  const isDone = await ask({
    title: t("accounts.import_title"), text: t("accounts.import_text"), submitKey: "accounts.import_submit",
    fields: [
      changed.length ? list(changed.map((count) => t("accounts.import_count", { ...count, sheet: sheetName(count.sheet) }))) : h("p", {}, t("accounts.import_nothing")),
      report.problems.length ? h("div", {}, h("p", { class: "error" }, t("accounts.import_skipped")),
        list(groupProblems(report.problems).map((group) => t(group.rows.length > 1 ? "accounts.import_problems" : "accounts.import_problem", { row: group.rows[0], count: group.rows.length, sheet: sheetName(group.sheet), problem: t(`accounts.problem_${group.code}`) })))) : null,
    ].filter(Boolean),
    submit: () => call("import_master_data", { path }),
  });
  if (isDone) { showToast(t("accounts.imported")); refresh(); }
}

/** Joins rows of one sheet that were skipped for the same reason, so the list stays short. */
function groupProblems(problems) {
  const groups = new Map();
  for (const { sheet, code, row } of problems) {
    const id = `${sheet}|${code}`;
    if (!groups.has(id)) groups.set(id, { sheet, code, rows: [] });
    groups.get(id).rows.push(row);
  }
  return [...groups.values()];
}

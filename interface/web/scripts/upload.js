/** Upload page: pick files, preview, decide, save, coverage and history. (FSD 3.1 to 3.10) */

import { ask, button, call, formatCount, formatDay, formatMoment, formatMoney, formatMonth, formatPeriod, h, nameWithOwner, selectField, showToast, t, table, textField, withBusy } from "./core.js";
import { onFilesDropped, pickFiles, pickFolder, pickSavePath } from "./native.js";

const VISIBLE_QUESTIONS = 3;
const VISIBLE_HISTORY = 15;
const STATUS_STYLE = { ready: "good", duplicate: "same", locked: "wait", needs_account: "wait", unverified: "wait", held: "bad", rejected: "bad" };

/** Shows the page. An open preview is kept when the user comes back from another page. */
export async function showUpload(content) {
  const refresh = () => showUpload(content);
  const [page, preview] = [await call("get_upload_page"), await call("get_preview")];
  /** Reads files and shows the result. */
  const read = async (command, args) => {
    showToast("");
    await withBusy("app.busy_reading", () => call(command, args));
    await refresh();
  };
  const dropArea = h("section", { class: "drop row spread" },
    h("div", {}, h("h2", {}, t("upload.drop_area")), h("p", { style: "margin-top:6px" }, t("upload.drop_hint"))),
    h("div", { class: "row" },
      button("upload.pick_files", async () => { const paths = await pickFiles(); if (paths.length) read("preview_files", { paths }); }, { class: "primary" }),
      button("upload.pick_folder", async () => { const folder = await pickFolder(); if (folder) read("preview_folder", { folder }); })));
  onFilesDropped({
    over: (isOver) => dropArea.classList.toggle("is-over", isOver),
    drop: (paths) => { if (dropArea.isConnected && !document.querySelector("dialog[open]")) read("preview_files", { paths }); },
  });
  content.replaceChildren(
    h("header", { class: "row spread" }, h("div", {}, h("h1", {}, t("upload.title")), h("p", { class: "muted", style: "margin-top:2px" }, t("upload.subtitle"))), button("upload.template", saveTemplate)),
    dropArea,
    ...(preview ? [previewSection(preview, refresh)] : []),
    ...(page.history.length ? [coverageSection(page), historySection(page, refresh)] : preview ? [] : [emptySection()]));
}

/** Saves an empty Excel template where the user wants it. */
async function saveTemplate() {
  const path = await pickSavePath(t("upload.template_file_name"));
  if (path && (await withBusy("app.busy_saving", async () => { await call("save_template", { path }); return true; }))) showToast(t("upload.template_saved"));
}

/** Greets a profile without any statement. */
function emptySection() {
  return h("section", { class: "card empty" }, h("h2", {}, t("upload.empty_title")), h("p", { class: "muted", style: "margin-top:4px" }, t("upload.empty_text")));
}

/** Lists the checked files, the open questions and the save button. (FSD 3.5) */
function previewSection({ files }, refresh) {
  /** Runs a decision and redraws the page. */
  const decide = async (command, args) => {
    await withBusy("app.busy_reading", () => call(command, args));
    await refresh();
  };
  const sum = (field) => files.filter((file) => file.status === "ready").reduce((total, file) => total + file[field], 0);
  const ready = files.filter((file) => file.status === "ready").length;
  const withQuestions = files.filter((file) => file.possible_duplicates.length);
  const locked = files.filter((file) => file.status === "locked");
  const undecided = files.filter((file) => file.status === "needs_account");
  const unproven = files.filter((file) => file.status === "unverified");
  const waiting = withQuestions.length + undecided.length + unproven.length + Math.min(locked.length, 1);
  const created = [...new Map(files.filter((file) => file.status === "ready" && file.detected_by === "new_account").map((file) => [file.account_id, file])).values()];
  const cards = [
    created.length && newAccountsCard(created),
    locked.length && lockedCard(locked, decide),
    ...undecided.map((file) => chooseAccountCard(file, decide)),
    ...unproven.map((file) => unprovenCard(file, decide)),
    ...withQuestions.map((file) => duplicateCard(file, decide)),
  ].filter(Boolean);
  const columns = [
    { label: t("upload.column_file") }, { label: t("upload.column_account") }, { label: t("upload.column_owner") }, { label: t("upload.column_period") },
    { label: t("upload.column_new"), class: "number" }, { label: t("upload.column_existing"), class: "number" }, { label: t("upload.column_status") },
  ];
  const blockedKey = withQuestions.length ? "upload.save_blocked" : ready ? null : "upload.save_nothing";
  const summary = [t("upload.preview_summary", { new: formatCount(sum("new_line_count")), existing: formatCount(sum("existing_line_count")) }), waiting ? t("upload.preview_waiting", { count: waiting }) : ""];
  return h("section", { class: "card" },
    h("h2", {}, t("upload.preview_title", { count: files.length })), h("p", { class: "muted", style: "margin:4px 0 8px" }, summary.join(" ")),
    table(columns, files.map(previewRow)),
    cards.length ? h("div", { class: "cards" }, cards) : null,
    h("div", { class: "row", style: "margin-top:20px" },
      h("button", { type: "button", class: "primary", disabled: Boolean(blockedKey), onclick: () => commit(refresh) }, t("upload.save", { count: ready })),
      button("upload.discard", () => decide("close_preview", {})),
      blockedKey && h("span", { class: "muted" }, t(blockedKey))));
}

/** Builds the table row of one checked file. */
function previewRow(file) {
  const isReady = file.status === "ready";
  const owner = file.owner_name ? t(`upload.detected_${file.detected_by}`, { owner: file.owner_name }) : t("upload.owner_unknown");
  return h("tr", {},
    h("th", { scope: "row" }, file.file_name),
    h("td", {}, isReady ? file.account_name : ""), h("td", {}, isReady ? owner : ""),
    h("td", { class: "date" }, formatPeriod(file.period_start, file.period_end)),
    h("td", { class: "number" }, isReady ? formatCount(file.new_line_count) : ""), h("td", { class: "number" }, isReady ? formatCount(file.existing_line_count) : ""),
    h("td", {}, h("span", { class: `chip ${STATUS_STYLE[file.status]}` }, t(`upload.status_${file.status}`)), statusNotes(file).map((note) => h("div", { class: "muted small" }, note))));
}

/** Explains a status in one short sentence each. */
function statusNotes(file) {
  const { status, reason } = file;
  if (status === "ready") {
    return [file.detected_by === "new_account" && t("upload.new_account"), file.possible_duplicates.length && t("upload.questions", { count: file.possible_duplicates.length }), file.is_investment && t("upload.investment_note")].filter(Boolean);
  }
  if (status === "duplicate") return [t(`upload.duplicate_${reason.code}`)];
  if (status === "rejected") return [t(`upload.rejected_${reason.code}`)];
  if (status === "held" && reason.code === "missing_date") return [t("upload.held_missing_date", { rows: new Intl.ListFormat("id").format(reason.rows.map(String)) })];
  if (status === "held") return [t(`upload.held_${reason.code}`, { ...reason, difference: formatMoney(reason.difference ?? 0) })];
  return [];
}

/** Tells which accounts the upload will create. */
function newAccountsCard(files) {
  const names = files.map((file) => (file.owner_name ? t("upload.new_account_name", { account: file.account_name, owner: file.owner_name }) : file.account_name));
  const list = new Intl.ListFormat("id", { type: "conjunction" }).format(names);
  return h("div", { class: "ask info" }, h("h3", {}, t("upload.new_accounts_title")), h("p", {}, t("upload.new_accounts_text", { names: list })));
}

/** Asks once for the password of all locked files. (FSD 3.2) */
function lockedCard(files, decide) {
  const wrong = files.find((file) => file.reason.is_wrong_password);
  return h("form", {
    class: "ask",
    onsubmit: (event) => { event.preventDefault(); decide("unlock_files", { file_index: files[0].index, password: new FormData(event.target).get("password") }); },
  }, h("h3", {}, t("upload.locked")), h("p", {}, files.map((file) => file.file_name).join(", ")),
  textField("password", "upload.password", "", { type: "password", required: true }),
  wrong && h("p", { class: "error", role: "alert" }, t("upload.locked_wrong")),
  h("p", { class: "muted small" }, t("upload.locked_hint")), h("div", {}, h("button", { type: "submit" }, t("upload.unlock"))));
}

/** Asks the user to compare a file that prints nothing to check it with. (FSD 2.4) */
function unprovenCard(file, decide) {
  return h("div", { class: "ask" }, h("h3", {}, t("upload.unverified_title")), h("p", {}, file.file_name), h("p", {}, t("upload.unverified_text", { count: formatCount(file.read_line_count), period: formatPeriod(file.period_start, file.period_end) })), h("div", {}, button("upload.unverified_submit", () => decide("confirm_file", { file_index: file.index }))));
}

/** Asks which account a file belongs to. (FSD 3.3) */
function chooseAccountCard(file, decide) {
  const choices = file.reason.accounts.map(accountOption);
  return h("form", {
    class: "ask",
    onsubmit: (event) => { event.preventDefault(); decide("choose_account", { file_index: file.index, account_id: new FormData(event.target).get("account_id") }); },
  }, h("h3", {}, t("upload.needs_account")), h("p", {}, file.file_name), selectField("account_id", "upload.choose_account", choices),
  h("div", {}, h("button", { type: "submit" }, t("upload.choose_submit"))));
}

/** Asks whether look-alike rows are the same. A few at a time, plus one answer for all. (FSD 3.4) */
function duplicateCard(file, decide) {
  const questions = file.possible_duplicates;
  const answer = (isSame, lineIndex) => () => decide("answer_possible_duplicate", { file_index: file.index, line_index: lineIndex, is_same: isSame });
  const describe = (line) => h("strong", {}, `${line.time} ${line.description}`.trim());
  const rows = questions.slice(0, VISIBLE_QUESTIONS).flatMap((question, position) => [
    position > 0 && h("hr", {}),
    h("p", {}, `${file.account_name}, ${formatDay(question.date)}, ${formatMoney(Math.abs(question.amount))}`),
    h("p", {}, t("upload.new_line"), " ", describe(question.new_line), h("br", {}), t("upload.existing_line"), " ", describe(question.existing_line)),
    h("div", { class: "row" }, button("upload.is_different", answer(false, question.line_index)), button("upload.is_same", answer(true, question.line_index))),
  ]);
  const hidden = questions.length - VISIBLE_QUESTIONS;
  return h("div", { class: "ask" }, h("h3", {}, t("upload.possible_duplicate")), rows,
    hidden > 0 && h("p", { class: "muted" }, t("upload.more_questions", { count: hidden })),
    questions.length > 1 && h("div", { class: "row" }, button("upload.all_different", answer(false)), button("upload.all_same", answer(true))));
}

/** Saves the ready files and tells how many transactions came in. (FSD 3.6) */
async function commit(refresh) {
  const result = await withBusy("app.busy_saving", () => call("commit_preview"));
  if (!result) return;
  const rest = await call("get_preview");
  showToast(t(rest ? "upload.success_rest" : "upload.success", { new: formatCount(result.new_line_count) }));
  await refresh();
}

/** Shows which months are covered. (FSD 3.7) */
function coverageSection(page) {
  const cell = (state) => h("td", {}, h("span", { class: `cell ${state.state}`, title: state.covered_until && formatDay(state.covered_until) },
    t(`upload.month_${state.state}`, { day: state.covered_until && Number(state.covered_until.slice(8)) })));
  const rows = page.accounts.map((account) => h("tr", {}, h("th", { scope: "row" }, account.account_name, h("div", { class: "muted small", style: "font-weight:400" }, account.owner_name ?? "")), account.states.map(cell)));
  const columns = [{ label: t("upload.column_account") }, ...page.months.map((month) => ({ label: formatMonth(month) }))];
  const note = page.last_complete_month ? t(page.gaps.length ? "upload.coverage_last" : "upload.coverage_until", { month: formatMonth(page.last_complete_month, true) }) : t("upload.coverage_none");
  const list = new Intl.ListFormat("id", { type: "conjunction" });
  const gaps = page.gaps.map((gap) => h("p", {}, t("upload.coverage_gap", { account: nameWithOwner(gap), months: list.format(gap.months.map((month) => formatMonth(month, true))) })));
  return h("section", { class: "card" }, h("h2", {}, t("upload.coverage_title")), h("p", { class: "muted", style: "margin:4px 0 8px" }, note), gaps.length ? h("div", { class: "ask", role: "alert", style: "margin-bottom:8px" }, gaps) : null, table(columns, rows, { class: "months" }));
}

/** Lists earlier uploads, newest first. (FSD 3.8) */
function historySection(page, refresh, isLong = false) {
  const columns = [
    { label: t("upload.column_file") }, { label: t("upload.column_uploaded_at") }, { label: t("upload.column_type") }, { label: t("upload.column_account") }, { label: t("upload.column_period") },
    { label: t("upload.column_new"), class: "number" }, { label: t("upload.column_existing"), class: "number" }, { label: "" },
  ];
  const rows = page.history.slice(0, isLong ? undefined : VISIBLE_HISTORY).map((file) => h("tr", {},
    h("th", { scope: "row" }, file.file_name), h("td", {}, formatMoment(file.uploaded_at)), h("td", {}, t(`upload.type_${file.statement_type}`)),
    h("td", {}, file.account_name, h("div", { class: "muted small" }, file.owner_name ?? "")), h("td", { class: "date" }, formatPeriod(file.period_start, file.period_end)),
    h("td", { class: "number" }, formatCount(file.new_line_count)), h("td", { class: "number" }, formatCount(file.existing_line_count)),
    h("td", { class: "number" }, file.other_accounts.length ? button("upload.move", () => askMove(file, refresh), { class: "link" }) : null, button("upload.void", () => askVoid(file, refresh), { class: "link" }))));
  const section = h("section", { class: "card" }, h("h2", {}, t("upload.history_title")),
    h("p", { class: "muted", style: "margin:4px 0 8px" }, t("upload.history_subtitle", { files: formatCount(page.history.length), lines: formatCount(page.line_count) })), table(columns, rows));
  if (!isLong && page.history.length > VISIBLE_HISTORY) section.append(button("upload.show_more", () => section.replaceWith(historySection(page, refresh, true)), { class: "link" }));
  return section;
}

/** Asks before removing an upload and says how many transactions disappear. (FSD 3.9) */
async function askVoid(file, refresh) {
  const { line_count: count } = await call("preview_void", { file_id: file.id });
  const isDone = await ask({
    title: t("upload.void_title"), text: t(count ? "upload.void_text" : "upload.void_text_shared", { count: formatCount(count), file: file.file_name }),
    submitKey: "upload.void_submit", isDanger: true, submit: () => call("void_statement", { file_id: file.id }),
  });
  if (isDone) { showToast(t("upload.voided", { count: formatCount(count) })); refresh(); }
}

/** Asks for another account and moves the upload there. (FSD 3.10) */
async function askMove(file, refresh) {
  const isDone = await ask({
    title: t("upload.move_title"), text: t("upload.move_text", { file: file.file_name }), submitKey: "upload.move_submit",
    fields: [selectField("account_id", "upload.choose_account", file.other_accounts.map(accountOption))],
    submit: (form) => call("reassign_statement", { file_id: file.id, account_id: form.account_id }),
  });
  if (isDone) { showToast(t("upload.moved")); refresh(); }
}

/** Turns an account into a list option that names its owner. */
function accountOption(account) {
  return [account.id, account.owner_name ? `${account.account_name}, ${account.owner_name}` : account.account_name];
}

/** Review box: transactions that need an answer, similar ones together. (FSD 6.1 and 6.2) */

import { ask, button, call, categoryOptions, describe, formatCount, formatMonths, formatRounded, h, nameWithOwner, selectField, showToast, t, textField } from "./core.js";

/** Shows the page. */
export async function showReview(content, goTo) {
  const page = await call("get_review_page");
  /** Reloads the whole frame, so the number in the menu follows. */
  const refresh = () => goTo("review");
  const isEmpty = !page.groups.length && !page.untracked.length;
  content.replaceChildren(
    h("header", {}, h("h1", {}, page.groups.length ? t("review.title", { count: formatCount(page.review_count) }) : t("review.empty")), h("p", { class: "muted", style: "margin-top:2px" }, t(isEmpty ? "review.empty_text" : "review.subtitle"))),
    ...page.untracked.map((account) => untrackedCard(account, page, goTo, refresh)), ...page.groups.map((group) => groupCard(group, page, goTo, refresh)));
}

/** Explains money that went to an own account without a statement. */
function untrackedCard(account, page, goTo, refresh) {
  const isOutgoing = account.untracked_amount > 0;
  const name = nameWithOwner(account);
  const values = { account: name, count: formatCount(account.entry_count), period: formatMonths(account.first_date, account.last_date), amount: formatRounded(Math.abs(account.untracked_amount)) };
  const prefix = isOutgoing ? "review.untracked" : "review.untracked_in";
  return h("section", { class: "card review untracked" }, h("div", { class: "body" }, h("h2", {}, t(`${prefix}_title`, values)), h("p", { style: "margin-top:4px" }, t(`${prefix}_text`, values))),
    h("div", { class: "row" }, button("review.upload", () => goTo("upload")), isOutgoing && button("review.no_statement", () => askNoStatement(account, name, page, refresh)),
      button("review.see_transfers", () => goTo("transactions", { filter: { account_id: account.account_id, kind: "untracked" } }), { class: "link" })));
}

/** Turns all transfers to an account into spending. */
async function askNoStatement(account, name, page, refresh) {
  const isDone = await ask({
    title: t("review.no_statement_title", { account: name }), text: t("review.no_statement_text", { count: formatCount(account.entry_count) }), submitKey: "review.no_statement_submit",
    fields: [h("label", { class: "field" }, t("transaction.category"), h("select", { name: "category_id", required: true }, categoryOptions(page.categories.filter((category) => category.type === "expense"), "", t("review.choose"))))],
    submit: (form) => call("classify_untracked", { account_id: account.account_id, category_id: form.category_id }),
  });
  if (isDone) { await refresh(); showToast(t("review.saved", { count: formatCount(account.entry_count) })); }
}

/** Builds one group of similar transactions with the possible answers. */
function groupCard(group, page, goTo, refresh) {
  const title = describe(group.group_title);
  const isTransfer = group.review_reason === "unmatched_transfer" && !group.category_id;
  const isComputed = group.group_title.startsWith("calculated.");
  // "Unspecified" and "other" are what the app chose because it did not know. They are no suggestion.
  const isGuess = ["unknown_purpose", "no_category", "missing_card_bill"].includes(group.review_reason);
  const select = h("select", { "aria-label": `${t("review.question")} ${title}` }, categoryOptions(page.categories, isGuess ? "" : group.category_id, t(isTransfer ? "review.keep_transfer" : "review.choose")));
  /** Stores an answer for the whole group. */
  const save = async (changes) => {
    try {
      await call("save_corrections", { keys: group.keys, ...changes });
      await refresh();
      showToast(t("review.saved", { count: formatCount(group.entry_count) }));
    } catch (failure) {
      showToast(failure.message);
    }
  };
  /** Runs an action only when a category is chosen. */
  const withCategory = (action) => () => (select.value ? action(select.value) : isTransfer ? save({}) : showToast(t("review.need_category")));
  const makeRule = (categoryId) => askRule(group, categoryId, page, refresh);
  return h("section", { class: "card review" },
    h("div", { class: "row spread" }, h("div", { class: "body" }, h("h2", {}, title), h("p", { class: "muted" }, t(`transaction.reason_${group.review_reason}`))),
      h("div", { style: "text-align:right" }, h("strong", { class: "total" }, formatRounded(group.total_amount)), h("p", { class: "muted small" }, t("review.count", { count: formatCount(group.entry_count), period: formatMonths(group.first_date, group.last_date) })))),
    h("div", { class: "answers" }, h("label", { class: "field" }, t("review.question"), select), button("review.save", withCategory((categoryId) => save({ category_id: categoryId })), { class: "primary" }),
      group.review_reason === "missing_card_bill" ? button("review.upload_bill", () => goTo("upload")) : !isComputed && !isTransfer && button("review.save_rule", withCategory(makeRule)),
      !isTransfer && button("review.accept", () => save({}), { class: "link" }), group.number && group.direction === "out" && button("review.own_account", () => askOwnAccount(group, page, refresh), { class: "link" }),
      !isComputed && button("review.see", () => goTo("transactions", { filter: { text: group.group_title, status: "needs_review" } }), { class: "link" })));
}

/** Saves the group and makes a rule for later transactions. */
async function askRule(group, categoryId, page, refresh) {
  const category = page.categories.find((one) => one.id === categoryId).name;
  const keyword = textField("keyword", "transaction.rule_keyword", group.group_title, { required: true, minlength: 3 });
  const count = h("p", { class: "muted small", "aria-live": "polite" });
  /** Shows how many transactions the rule would fit. */
  const updateCount = async () => {
    const result = await call("count_rule_matches", { keyword: keyword.querySelector("input").value, direction: group.direction });
    count.textContent = t("transaction.rule_count", { count: formatCount(result.count) });
  };
  keyword.querySelector("input").addEventListener("input", updateCount);
  updateCount();
  const isDone = await ask({
    title: t("review.rule_title"), text: t("review.rule_text", { count: formatCount(group.entry_count), category }), submitKey: "review.rule_submit",
    fields: [keyword, count],
    submit: (form) => call("save_corrections", { keys: group.keys, category_id: categoryId, rule: { keyword: form.keyword, direction: group.direction, category_id: categoryId } }),
  });
  if (isDone) { await refresh(); showToast(t("review.saved", { count: formatCount(group.entry_count) })); }
}

/** Registers the number of a group as an own account. */
async function askOwnAccount(group, page, refresh) {
  const accounts = [["", t("review.own_new")], ...page.accounts.map((account) => [account.id, nameWithOwner(account)])];
  const isDone = await ask({
    title: t("review.own_title"), text: t("review.own_text"), submitKey: "review.own_submit",
    fields: [textField("number", "review.own_number", group.number, { required: true, inputmode: "numeric" }), selectField("account_id", "review.own_account_choice", accounts),
      selectField("member_id", "review.own_owner", page.members.map((member) => [member.id, member.display_name])), textField("bank_name", "review.own_bank"), h("p", { class: "muted small" }, t("review.own_hint"))],
    submit: (form) => call("register_own_account", form),
  });
  if (isDone) { await refresh(); showToast(t("review.own_saved")); }
}

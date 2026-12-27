/** Start screen: list, create, copy, clear and delete profiles. (FSD 1.1 to 1.3) */

import { ask, button, call, formatMoment, h, optionField, showToast, t, textField, withBusy } from "./core.js";
import { pickBackup, pickFolder } from "./native.js";
import { brand } from "./shell.js";

/** Shows the start screen. `onOpen` receives the opened profile. */
export async function showProfiles(root, onOpen) {
  const profiles = await call("list_profiles");
  const refresh = () => showProfiles(root, onOpen);
  const isFirstTime = profiles.length === 0;
  root.replaceChildren(h("main", { class: "start" },
    brand(44),
    h("div", {}, h("h1", {}, t(isFirstTime ? "profile.welcome_title" : "profile.title")),
      h("p", { class: "muted", style: "text-align:center;margin-top:8px;font-size:16px" }, t(isFirstTime ? "profile.welcome_subtitle" : "profile.subtitle"))),
    h("div", { class: "profiles" }, profiles.map((profile) => profileCard(profile, refresh, onOpen))),
    h("div", { class: "row", style: "justify-content:center" }, button("profile.create", () => askNewProfile(onOpen), { class: "primary" }), button("profile.restore", () => restore(refresh), { class: "link" }))));
}

/** Builds the card of one profile with its actions. */
function profileCard(profile, refresh, onOpen) {
  const open = () => withBusy("app.busy_opening", async () => onOpen(await call("open_profile", { id: profile.id })));
  return h("section", { class: "profile", style: `border-color:${profile.color}` },
    h("button", { type: "button", class: "open", onclick: open },
      h("span", { class: `chip ${profile.is_test ? "test" : "good"}` }, t(profile.is_test ? "profile.test" : "profile.real")),
      h("strong", {}, profile.name),
      h("span", { class: "muted small" }, profile.last_opened_at ? t("profile.last_opened", { date: formatMoment(profile.last_opened_at) }) : t("profile.never_opened"))),
    h("div", { class: "row" },
      button("profile.copy", () => askCopy(profile, refresh), { class: "link" }),
      profile.is_test && button("profile.clear", () => askClear(profile), { class: "link" }),
      button("profile.delete", () => askDelete(profile, refresh), { class: "link" })));
}

/** Asks for name and type, then creates and opens the profile. Sample data is offered for tests only. */
async function askNewProfile(onOpen) {
  let created;
  const sample = optionField("checkbox", "has_sample_data", "yes", "profile.sample", { checked: true });
  sample.hidden = true;
  sample.style.display = "none";
  const onType = (event) => (sample.style.display = event.target.value === "test" ? "" : "none");
  const isDone = await ask({
    title: t("profile.create_title"),
    submitKey: "profile.create_submit",
    fields: [
      textField("name", "profile.name", "", { required: true, maxlength: 40 }),
      h("fieldset", {}, h("legend", {}, t("profile.type")),
        optionField("radio", "type", "real", "profile.type_real", { checked: true, onchange: onType }),
        optionField("radio", "type", "test", "profile.type_test", { onchange: onType }),
        h("p", { class: "muted small" }, t("profile.type_hint"))),
      sample,
    ],
    submit: async (form) => {
      created = await call("create_profile", { name: form.name, type: form.type, has_sample_data: form.has_sample_data === "yes" });
    },
  });
  if (isDone) onOpen(created);
}

/** Asks what to copy, then creates a test profile from it. */
async function askCopy(profile, refresh) {
  const isDone = await ask({
    title: t("profile.copy_title", { name: profile.name }),
    submitKey: "profile.copy_submit",
    fields: [
      textField("name", "profile.name", "", { required: true, maxlength: 40 }),
      optionField("checkbox", "has_transactions", "yes", "profile.copy_transactions", { checked: true }),
      h("p", { class: "muted small" }, t("profile.copy_hint")),
    ],
    submit: (form) => call("copy_profile", { id: profile.id, name: form.name, has_transactions: form.has_transactions === "yes" }),
  });
  if (isDone) { showToast(t("profile.copied")); refresh(); }
}

/** Asks before emptying a test profile. */
async function askClear(profile) {
  const isDone = await ask({
    title: t("profile.clear_title", { name: profile.name }), text: t("profile.clear_text"), submitKey: "profile.clear_submit", isDanger: true,
    submit: () => call("clear_profile", { id: profile.id }),
  });
  if (isDone) showToast(t("profile.cleared"));
}

/** Brings a deleted profile back from its backup file. */
async function restore(refresh) {
  const path = await pickBackup();
  if (!path) return;
  try {
    await call("restore_profile", { path });
  } catch (failure) {
    if (failure.code !== "key_unavailable") { showToast(failure.message); return; }
    // Written on another computer or Windows account.
    const isDone = await ask({ title: t("profile.code_title"), text: t("profile.code_text"), submitKey: "profile.code_submit", fields: [textField("recovery_code", "profile.code", "", { required: true, spellcheck: "false" })], submit: (form) => call("restore_profile", { path, recovery_code: form.recovery_code }) });
    if (!isDone) return;
  }
  await refresh();
  showToast(t("profile.restored"));
}

/** Asks before deleting. Real records need the profile's name typed in and a folder for the backup. */
async function askDelete(profile, refresh) {
  const isDone = await ask({
    title: t("profile.delete_title", { name: profile.name }), text: t(profile.is_test ? "profile.delete_text" : "profile.delete_text_real"), submitKey: "profile.delete_submit", isDanger: true,
    fields: profile.is_test ? [] : [textField("typed_name", "profile.delete_type_name", "", { required: true })],
    submit: async (form) => {
      if (profile.is_test) return call("delete_profile", { id: profile.id });
      if (form.typed_name.trim() !== profile.name) throw new Error(t("error.profile_name_mismatch"));
      const folder = await pickFolder();
      if (!folder) throw new Error(t("error.backup_folder_missing"));
      return call("delete_profile", { id: profile.id, typed_name: form.typed_name, backup_folder: folder });
    },
  });
  if (isDone) { showToast(t(profile.is_test ? "profile.deleted" : "profile.deleted_real")); refresh(); }
}

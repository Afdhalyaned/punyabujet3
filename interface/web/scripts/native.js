/** File dialogs and drag and drop of the desktop window. Automated tests replace them. */

import { t } from "./core.js";

let dropHandlers = null;

/** Lets the user pick statements. Returns full paths, or an empty list. */
export async function pickFiles() {
  if (!window.__TAURI__) return window.pickFilesForTests();
  const filters = [{ name: t("upload.file_filter"), extensions: ["pdf", "xlsx", "csv"] }];
  return (await window.__TAURI__.dialog.open({ multiple: true, filters })) ?? [];
}

/** Lets the user pick one sample of an unknown layout. Returns its path, or null. */
export async function pickSample() {
  if (!window.__TAURI__) return (await window.pickFilesForTests())[0] ?? null;
  return window.__TAURI__.dialog.open({ filters: [{ name: t("upload.file_filter"), extensions: ["pdf", "csv", "xlsx"] }] });
}

/**
 * Prints an element instead of the page. The print window of the system can save it as PDF.
 * The window's title becomes the proposed file name.
 */
export async function printReport(report, title) {
  const oldTitle = document.title;
  document.body.append(report);
  document.body.classList.add("is-printing");
  document.title = title;
  await document.fonts.ready;
  try {
    await (window.printForTests ?? (() => window.print()))();
  } finally {
    document.title = oldTitle;
    document.body.classList.remove("is-printing");
    report.remove();
  }
}

/** Lets the user pick one Excel file. Returns its path, or null. */
export async function pickExcel() {
  if (!window.__TAURI__) return (await window.pickFilesForTests())[0] ?? null;
  return window.__TAURI__.dialog.open({ filters: [{ name: "Excel", extensions: ["xlsx"] }] });
}

/** Lets the user pick a backup of a profile. Returns its path, or null. */
export async function pickBackup() {
  if (!window.__TAURI__) return (await window.pickFilesForTests())[0] ?? null;
  return window.__TAURI__.dialog.open({ filters: [{ name: "Backup", extensions: ["pb3backup"] }] });
}

/** Lets the user pick a folder. Returns its path, or null. */
export async function pickFolder() {
  if (!window.__TAURI__) return window.pickFolderForTests();
  return window.__TAURI__.dialog.open({ directory: true });
}

/** Lets the user choose where to save a file. Returns the path, or null. */
export async function pickSavePath(fileName) {
  if (!window.__TAURI__) return window.pickSavePathForTests(fileName);
  return window.__TAURI__.dialog.save({ defaultPath: fileName, filters: [{ name: "Excel", extensions: ["xlsx"] }] });
}

/** Sets who reacts to dropped files. The window itself is listened to only once. */
export function onFilesDropped(handlers) {
  const isFirst = dropHandlers === null;
  dropHandlers = handlers;
  if (!isFirst || !window.__TAURI__) return;
  window.__TAURI__.webview.getCurrentWebview().onDragDropEvent(({ payload }) => {
    dropHandlers.over(payload.type === "enter" || payload.type === "over");
    if (payload.type === "drop") dropHandlers.drop(payload.paths);
  });
}

/** Starts the app and switches between pages. */

import { call, loadCopy, showToast } from "./core.js";
import { showAccounts } from "./accounts.js";
import { resetCategories, showCategories } from "./categories.js";
import { resetDashboard, showDashboard } from "./dashboard.js";
import { showManual } from "./manual.js";
import { resetReports, showReports } from "./reports.js";
import { showProfiles } from "./profiles.js";
import { showReview } from "./review.js";
import { showSettings } from "./settings.js";
import { showShell } from "./shell.js";
import { resetTransactions, showTransactions } from "./transactions.js";
import { showUpload } from "./upload.js";

const PAGES = { reports: showReports, dashboard: showDashboard, transactions: showTransactions, review: showReview, upload: showUpload, accounts: showAccounts, categories: showCategories, manual: showManual, settings: showSettings };
const root = document.getElementById("app");
let openProfile = null;

/** Shows a page. "profiles" closes the open profile first. `options` is handed to the page. */
async function goTo(page, options) {
  showToast("");
  try {
    if (page === "profiles") {
      await call("close_profile");
      openProfile = null;
      await showProfiles(root, enter);
      return;
    }
    const { review_count: reviewCount } = await call("get_review_count");
    await PAGES[page](showShell(root, openProfile, page, goTo, reviewCount), goTo, options);
    window.scrollTo(0, 0);
  } catch (failure) {
    showToast(failure.message);
  }
}

/** Enters a profile that was just opened. */
async function enter(profile) {
  openProfile = profile;
  resetReports();
  resetDashboard();
  resetTransactions();
  resetCategories();
  const hasReports = (await call("get_reports")) !== null;
  await goTo(hasReports ? "reports" : "upload");
}

await loadCopy();
await goTo("profiles");

/** Frame around every page of an open profile: brand, menu and test banner. */

import { formatCount, h, t } from "./core.js";

const SVG = "http://www.w3.org/2000/svg";
const BRAND_PATH = "M18 18.6L27.90 28.50A14 14 0 1 1 18.00 4.60ZM20 17L20.00 3.00A14 14 0 0 1 34.00 17.00ZM22 19.4L36.00 19.40A14 14 0 0 1 31.90 29.30Z";
const ICONS = {
  reports: "M3 21h18M5 21V10l7-5 7 5v11M9 21v-6h6v6",
  dashboard: "M4 4h7v9H4zM13 4h7v5h-7zM13 11h7v9h-7zM4 15h7v5H4z",
  transactions: "M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01",
  review: "M22 12h-6l-2 3h-4l-2-3H2M5 5h14l3 7v6a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2v-6z",
  upload: "M12 16V4M7 9l5-5 5 5M4 16v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3",
  categories: "M3 12V4h8l10 10-8 8zM7.5 8.5h.01",
  manual: "M12 20h9M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z",
  settings: "M4 6h10M18 6h2M4 12h2M10 12h10M4 18h10M18 18h2M16 4v4M8 10v4M16 16v4",
  accounts: "M3 7a2 2 0 0 1 2-2h13v4M3 7v10a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V9H5a2 2 0 0 1-2-2zM16.5 14h.01",
};

/** Builds a decorative picture from one path. */
function picture(viewBox, width, path, attributes) {
  const svg = document.createElementNS(SVG, "svg");
  const shape = document.createElementNS(SVG, "path");
  shape.setAttribute("d", path);
  for (const [name, value] of Object.entries({ viewBox, width, "aria-hidden": "true", ...attributes })) svg.setAttribute(name, value);
  svg.append(shape);
  return svg;
}

/** Builds logo and name. */
export function brand(size = 30) {
  return h("div", { class: "brand" }, picture("3.6 2.6 33 30.4", size, BRAND_PATH, { fill: "#1ed960" }), h("span", {}, t("app.brand")));
}

/** Builds the frame and returns the element pages draw into. */
export function showShell(root, profile, current, goTo, reviewCount) {
  const badge = reviewCount > 0 && h("span", { class: "badge" }, formatCount(reviewCount));
  const item = (page, extra) => h("button", { type: "button", "aria-current": current === page ? "page" : null, onclick: () => goTo(page) },
    picture("0 0 24 24", 18, ICONS[page], { fill: "none", stroke: "currentColor", "stroke-width": 2, "stroke-linecap": "round", "stroke-linejoin": "round" }), t(`menu.${page}`), extra);
  const main = h("main", {});
  const content = h("div", { style: "display:contents" });
  main.append(...(profile.is_test ? [h("p", { class: "test-banner" }, t("app.test_banner"))] : []), content);
  root.replaceChildren(h("div", { class: "shell" },
    h("nav", { class: "sidebar", "aria-label": t("menu.label") }, brand(),
      h("button", { type: "button", class: "switch", onclick: () => goTo("profiles") },
        h("span", { class: "dot", style: `background:${profile.color}` }), h("span", {}, h("span", { class: "name" }, profile.name), h("small", {}, t("menu.switch_profile")))),
      item("reports"), item("dashboard"), item("transactions"), item("review", badge), item("upload"), item("accounts"), item("categories"), item("manual"), item("settings"), h("p", { class: "note" }, t("app.privacy"))),
    main));
  return content;
}

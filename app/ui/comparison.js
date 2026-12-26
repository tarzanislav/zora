"use strict";

// Pred a po: čo sa na počítači posledným behom naozaj zmenilo (zora-core/src/comparison.rs). Čísla,
// rozdiely aj vysvetlenia pripraví program, stránka ich iba nakreslí. Spoločné funkcie sú v main.js.

/** Či sa má výsledok v okienku návrhu hneď rozbaliť; vypýtal si ho človek z oznámenia. */
let unfold = false;

function comparisonTable(rows) {
  const heads = ["Čo", "Pred", "Po", "Rozdiel a čo to znamená"].map((name) => {
    const head = element("th", "", name);
    head.scope = "col";
    return head;
  });
  const lines = rows.map(({ name, before, after, difference, meaning }) => {
    const what = element("th", "", name);
    what.scope = "row";
    const change = element("td", "", element("strong", "", difference), element("small", "", meaning));
    return element("tr", "", what, element("td", "", before), element("td", "", after), change);
  });
  return element("table", "", element("thead", "", element("tr", "", ...heads)), element("tbody", "", ...lines));
}

/** Krátka časť súhrnu; bez zmeny na počítači v ňom nie je. */
function drawSummaryComparison(view) {
  const parts = view
    ? [
        element("h3", "", "Pred a po"),
        ...(view.rows.length ? [comparisonTable(view.rows)] : []),
        ...view.notes.map((note) => element("p", "", note)),
      ]
    : [];
  byId("sheet-comparison").replaceChildren(...parts);
}

/** Posledný výsledok v okienku návrhu. Po reštarte ho program pritom doplní. */
async function loadComparison() {
  let view;
  try {
    view = await invoke("comparison");
  } catch {
    // Bez porovnania je návrh celý aj tak.
  }
  const place = byId("comparison");
  place.replaceChildren();
  if (view) {
    const text = (line) => element("p", "", line);
    const table = (rows) => (rows.length ? [comparisonTable(rows)] : []);
    const summary = element("summary", "", "Pred a po poslednom nastavení");
    const result = element("details", "", summary, text(view.when), ...table(view.rows), ...view.notes.map(text));
    if (view.earlier?.[1].length) {
      const [when, rows] = view.earlier;
      result.append(element("h3", "", "Spolu so skorším nastavením"), text(when), ...table(rows));
    }
    place.append(result);
    if (unfold) {
      result.open = true;
      summary.focus();
      result.scrollIntoView({ block: "start" });
    }
  }
  unfold = false;
}

/** Po otvorení okna: keď výsledok pribudol, pokojne to oznámi. */
async function announceComparison() {
  let view;
  try {
    view = await invoke("comparison");
  } catch {
    return;
  }
  if (!view?.news) return;
  byId("compared").hidden = false;
  byId("compared-text").textContent = view.news;
}

document.addEventListener("DOMContentLoaded", () => {
  byId("compared-show").addEventListener("click", () => {
    byId("compared").hidden = true;
    unfold = true;
    byId("audit").showPopover();
  });
  byId("compared-hide").addEventListener("click", () => {
    byId("compared").hidden = true;
    byId("show").focus();
  });
});

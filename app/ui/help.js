"use strict";

// Nastavenia ZORY: podrobný denník a správa pre vývojára (app/src/diary.rs a report.rs). Načíta sa
// prvý, aby zachytil aj chyby ostatných súborov. Do denníka posiela iba to, na čo človek klikol, a
// označenia volieb, nikdy text z poľa. Spoločné funkcie sú v main.js.

/** Povie programu, čo sa v okne stalo. Neúspech neprekáža a chybou stránky nie je. */
function noteActivity(what, id = "", text = "") {
  if (!document.getElementById("diary").checked) return;
  window.__TAURI__.core.invoke("note_activity", { activity: { what, id, text } }).catch(() => {});
}

{
  /** Koľko chýb stránky sa ešte pošle. */
  let left = 20;
  function noteProblem(text) {
    if (left-- <= 0) return;
    for (const { value } of document.querySelectorAll("input:not([type=checkbox]), textarea")) {
      for (const part of [value, ...value.split(/[\\@]/)]) {
        if (part.length > 1) text = text.replaceAll(part, "…");
      }
    }
    noteActivity("problem", "", text.slice(0, 2000));
  }
  window.addEventListener("error", ({ message, filename, lineno, colno, error }) =>
    noteProblem(`${message} (${filename}:${lineno}:${colno}) ${error?.stack ?? ""}`),
  );
  window.addEventListener("unhandledrejection", ({ reason }) =>
    noteProblem(`${reason?.stack ?? reason}`),
  );
}

/** Tlačidlo opíše jeho označením. Text iba tam, kde je to vždy text programu. */
function notePress(button) {
  const group = button.closest(".group")?.querySelector("h2");
  let text = "";
  if (button.closest("#groups")) text = button.firstChild.textContent;
  else if (group) text = `${button.textContent} – ${group.textContent}`;
  else if (button.id && button.id !== "profile") text = button.ariaLabel ?? button.textContent;
  noteActivity("press", button.id || button.classList[0] || "button", text);
}

document.addEventListener(
  "click",
  ({ target }) => {
    const button = target.closest("button, summary");
    if (button) return notePress(button);
    const setting = settingAt(target);
    if (setting && target.localName !== "input") noteActivity("open", setting.view.id);
  },
  true,
);

document.addEventListener(
  "change",
  ({ target }) => {
    const setting = settingAt(target);
    const id = setting?.view.id ?? target.id;
    if (target.type === "checkbox" && (!setting || target === setting.box)) {
      noteActivity(target.checked ? "check" : "uncheck", id);
    } else if (target.localName === "select" && !setting) {
      // Názov profilu napísal človek.
      const text = target.id === "profile-list" ? "" : target.selectedOptions[0]?.text;
      noteActivity("choose", id, text);
    } else {
      noteActivity("typed", id);
    }
  },
  true,
);

document.addEventListener("keydown", ({ key, repeat }) => {
  if (key === "Escape" && !repeat) noteActivity("press", key, key);
});

// Obrazovka a vzhľad sa menia na viacerých miestach, zmenu preto prezradí až stránka.
new MutationObserver((records) => {
  const names = new Set(records.map(({ attributeName }) => attributeName));
  const { mode } = document.body.dataset;
  const { look, theme } = document.documentElement.dataset;
  if (names.delete("data-mode")) {
    noteActivity("screen", mode);
    offerReport(mode);
  }
  if (names.size) noteActivity("look", `${look}.${theme ?? "windows"}`);
}).observe(document.documentElement, {
  attributes: true,
  subtree: true,
  attributeFilter: ["data-mode", "data-look", "data-theme"],
});

// ---- ponuka Nastavenia ----

/** Či človek vidí presne to, čo by sa uložilo. */
let seen = false;
let preparing = false;

function tellOptions(text) {
  byId("options-text").textContent = text;
}

function hideReport() {
  seen = false;
  byId("report-shown").hidden = true;
  byId("report-shown").textContent = "";
}

function openReport() {
  byId("options").showPopover();
  byId("report-note").focus();
}

/** Po behu, v ktorom sa niečo nepodarilo, je správa poruke. */
function offerReport(mode) {
  const failed = mode === "summary" && (!summary.rows.length || summary.rows.some(({ kind }) => kind === "failed"));
  byId("sheet-help").hidden = !failed;
}

/** Vypýta si od programu správu. Naraz iba jednu. */
async function askReport(command, more, done) {
  if (preparing) return;
  preparing = true;
  tellOptions("Pripravuje sa…");
  try {
    done(await invoke(command, { note: byId("report-note").value, ...more }));
  } catch (error) {
    tellOptions(`${error}`);
  }
  preparing = false;
}

/** Po otvorení okna: stav vypínača, či beží Dohľad, a ponuka správy, keď sa minulé spustenie neskončilo normálne. */
function startHelp({ diary, unfinished, watch }) {
  byId("diary").checked = diary;
  for (const id of ["watched", "watch-about", "watch-stays"]) byId(id).hidden = !watch;
  if (!unfinished) return;
  const create = element("button", "quiet", "Pripraviť správu");
  create.type = "button";
  create.id = "warning-report";
  create.addEventListener("click", openReport);
  byId("warning-text").append(element("p", "", unfinished, " ", create));
  byId("warning").hidden = false;
}

document.addEventListener("DOMContentLoaded", () => {
  byId("sheet-report").addEventListener("click", openReport);

  byId("options").addEventListener("beforetoggle", ({ newState }) => {
    if (newState !== "open") return;
    hideReport();
    tellOptions("");
    byId("diary-ask").hidden = byId("report-show").hidden = true;
  });

  byId("diary").addEventListener("change", async ({ target }) => {
    try {
      await invoke("keep_diary", { on: target.checked });
      tellOptions(target.checked ? "Podrobný denník je zapnutý." : "Podrobný denník je vypnutý.");
    } catch (error) {
      tellOptions(`${error}`);
    }
  });

  byId("diary-clear").addEventListener("click", () => {
    byId("diary-ask").hidden = false;
    byId("diary-no").focus();
  });
  byId("diary-no").addEventListener("click", () => {
    byId("diary-ask").hidden = true;
    byId("diary-clear").focus();
  });
  byId("diary-yes").addEventListener("click", async () => {
    byId("diary-ask").hidden = true;
    byId("diary-clear").focus();
    try {
      await invoke("clear_diaries");
      tellOptions("Denníky sú zmazané.");
    } catch (error) {
      tellOptions(`${error}`);
    }
  });

  byId("report-note").addEventListener("input", hideReport);
  byId("report-view").addEventListener("click", () =>
    askReport("preview_report", {}, (text) => {
      byId("report-shown").textContent = text;
      byId("report-shown").hidden = false;
      byId("report-shown").scrollTop = 0;
      seen = true;
      tellOptions("Toto sa uloží.");
    }),
  );
  byId("report-save").addEventListener("click", () =>
    askReport("save_report", { shown: seen }, (path) => {
      byId("report-show").hidden = false;
      tellOptions(`Správa je uložená: ${path}`);
    }),
  );
  for (const id of ["logs-show", "report-show"]) {
    byId(id).addEventListener("click", async () => {
      try {
        await invoke("show_log");
      } catch (error) {
        tellOptions(`Priečinok sa nepodarilo otvoriť. ${error}`);
      }
    });
  }
});

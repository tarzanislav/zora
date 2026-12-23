"use strict";

// Nová verzia ZORY: riadok nad voľbami a časť v Nastaveniach (app/src/updates.rs). Stránka iba ukáže, čo
// program zistil a overil; ktorá verzia to je, odkiaľ sa sťahuje a kam sa uloží, nevie zmeniť. Spoločné
// funkcie sú v main.js.

/** Riadok s oznámením. `ready` hovorí, či sa verzia dá stiahnuť. */
function showNews(text, ready) {
  byId("news").hidden = false;
  byId("news-text").textContent = text;
  byId("news-fetch").hidden = !ready;
}

function showChecked(day) {
  if (!day) return;
  const date = new Date(day * 86400000).toLocaleDateString("sk", { timeZone: "UTC" });
  byId("updates-checked").textContent = `Naposledy overené ${date}.`;
}

/** Zistí novú verziu. Bez `asked` najviac raz za deň a potichu. */
async function checkVersion(asked) {
  if (byId("updates").disabled) return;
  const tell = (text) => {
    if (asked) byId("updates-text").textContent = text;
  };
  disable(byId("updates-now"), true);
  tell("Zisťuje sa…");
  try {
    const { news, ready, text, checked } = await invoke("check_version", { asked });
    tell(text);
    showChecked(checked);
    if (news) showNews(news, ready);
  } catch (error) {
    tell(`${error}`);
  }
  disable(byId("updates-now"), false);
}

/** Po otvorení okna: stav vypínača. Keď sa zisťovať nedá, povie prečo. */
function startUpdates({ problem, on, checked }) {
  byId("updates").checked = on && !problem;
  byId("updates").disabled = !!problem;
  disable(byId("updates-now"), problem);
  byId("updates-text").textContent = problem ?? "";
  showChecked(checked);
}

document.addEventListener("DOMContentLoaded", () => {
  byId("updates").addEventListener("change", async ({ target }) => {
    let text = target.checked ? "ZORA bude novú verziu zisťovať." : "ZORA novú verziu zisťovať nebude.";
    try {
      await invoke("keep_checking", { on: target.checked });
    } catch (error) {
      text = `${error}`;
    }
    byId("updates-text").textContent = text;
  });

  byId("updates-now").addEventListener("click", ({ target }) => {
    if (!target.ariaDisabled) checkVersion(true);
  });

  byId("news-about").addEventListener("click", async () => {
    try {
      await invoke("show_release");
    } catch (error) {
      byId("news-text").textContent = `Stránka sa neotvorila. ${error}`;
    }
  });

  byId("news-fetch").addEventListener("click", async ({ target }) => {
    if (target.ariaDisabled) return;
    const buttons = [target, byId("news-skip")];
    for (const button of buttons) disable(button, true);
    byId("news-text").textContent = "Nová verzia sa sťahuje a overuje…";
    try {
      showNews(await invoke("fetch_version"), false);
      byId("news-skip").textContent = "Skryť";
    } catch (error) {
      byId("news-text").textContent = `${error}`;
    }
    for (const button of buttons) disable(button, false);
  });

  byId("news-skip").addEventListener("click", async ({ target }) => {
    if (target.ariaDisabled) return;
    byId("news").hidden = true;
    // Po stiahnutí sa riadok iba skryje.
    if (target.textContent === "Skryť") return;
    try {
      await invoke("skip_version");
    } catch (error) {
      showNews(`${error}`, false);
    }
  });
});

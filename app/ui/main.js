"use strict";

// Okno iba kreslí. Voľby, ich stav aj texty pripraví program (app/src/view.rs) a okno si ich pýta
// dvoma príkazmi: overview (zoznam volieb) a inspect (skutočný stav). Iný príkaz mu nie je povolený.

const invoke = window.__TAURI__.core.invoke;
const byId = (id) => document.getElementById(id);

/** Označenie voľby → jej údaje, riadok v zozname, zistený stav a či je zaškrtnutá. */
const settings = new Map();
const groups = [];
let group;
let picked;
/** Označenia volieb v náhľade; prázdny zoznam znamená, že vidno výber. */
let previewed = [];
let busy = false;
let problem = "";

/** Údaje sa do stránky vkladajú iba ako text, nikdy ako kód. */
function element(tag, className, ...content) {
  const made = document.createElement(tag);
  if (className) made.className = className;
  made.append(...content);
  return made;
}

/** Prvok ostane dostupný klávesnici aj čítačke, iba nič neurobí. */
function disable(control, off) {
  if (off) control.setAttribute("aria-disabled", "true");
  else control.removeAttribute("aria-disabled");
}

const plural = new Intl.PluralRules("sk");
const count = (n, one, few, many) => `${n} ${{ one, few }[plural.select(n)] ?? many}`;

const applies = (setting) => setting.finding?.kind !== "not-applicable";
const isChosen = (setting) => setting.chosen && applies(setting);
const chosen = () => [...settings.values()].filter(isChosen);

// ---- zoznam volieb ----

function addGroup({ name, settings: views }) {
  const amount = element("span", "chosen");
  const button = element("button", "", element("span", "", name), amount);
  button.type = "button";
  const added = { name, button, amount, settings: views.map(addSetting) };
  button.addEventListener("click", () => openGroup(added));
  byId("groups").append(button);
  groups.push(added);
}

function addSetting(view) {
  const box = element("input");
  box.type = "checkbox";
  box.setAttribute("aria-label", view.name);
  const state = element("span", "state");
  state.id = `state-${view.id}`;
  box.setAttribute("aria-describedby", state.id);
  const row = element("li", "", box, element("span", "name", view.name), state);
  const setting = { view, row, box, state, chosen: view.recommended };

  // Popis sleduje aj klávesnicu, preto sa netýkajúca voľba nevypne úplne, iba sa nedá zaškrtnúť.
  box.addEventListener("focus", () => pick(setting));
  box.addEventListener("click", (event) => {
    if (!applies(setting)) event.preventDefault();
  });
  box.addEventListener("change", () => {
    setting.chosen = box.checked;
    refresh();
  });
  row.addEventListener("click", () => pick(setting));
  settings.set(view.id, setting);
  return setting;
}

function openGroup(opened) {
  group = opened;
  for (const { button } of groups) button.removeAttribute("aria-current");
  group.button.setAttribute("aria-current", "true");
  byId("group-name").textContent = group.name;
  byId("settings").replaceChildren(...group.settings.map(({ row }) => row));
  byId("settings").scrollTop = 0;
  pick(group.settings[0]);
  refresh();
}

function pick(setting) {
  if (picked === setting) return;
  picked?.row.classList.remove("picked");
  picked = setting;
  picked.row.classList.add("picked");
  drawAbout();
  byId("about").scrollTop = 0;
}

// ---- popis ----

function drawAbout() {
  const { view, finding } = picked;
  const name = element("h2", "", view.name);
  name.id = "about-name";
  const section = (title, ...content) => element("div", "", element("h3", "", title), ...content);

  const now = element("div", "now", element("h3", "", "Stav"));
  now.append(element("p", `state ${finding?.kind ?? ""}`, finding ? sentence(finding) : waiting()));
  if (finding?.changes.length) {
    const head = element("tr", "", element("th", "", "Teraz"), element("th", "", "Po zmene"));
    const rows = together(finding.changes).flatMap(({ names, from, to }) => {
      const what = element("th", "", names.join(", "));
      what.colSpan = 2;
      const values = [element("td", "", from), element("td", "", to)];
      return [element("tr", "", what), element("tr", "", ...values)];
    });
    now.append(element("table", "", element("thead", "", head), element("tbody", "", ...rows)));
  }
  now.append(...leftOut(finding).map((text) => element("p", "", text)));

  const lines = view.technical.map((line) => element("p", "", line));
  const technical = lines.length
    ? [element("details", "", element("summary", "", "Technické podrobnosti"), ...lines)]
    : [];
  const facts = view.facts.flatMap(([title, value]) => [
    element("dt", "", title),
    element("dd", "", value),
  ]);
  // Najprv to najdôležitejšie, aby ho bolo vidno bez posúvania aj v malom okne.
  byId("about").replaceChildren(
    name,
    now,
    section("Čo urobí a prečo", element("p", "", view.description)),
    section(
      "Na čo si dať pozor",
      element("p", "", view.side_effect),
      ...view.notes.map((note) => element("p", "note", note)),
    ),
    element("dl", "", ...facts),
    ...technical,
  );
}

/** Susedné časti s rovnakou zmenou, napríklad desať vypnutých animácií, stačí ukázať spolu. */
function together(changes) {
  const merged = [];
  for (const { name, from, to } of changes) {
    const last = merged.at(-1);
    if (last?.from === from && last.to === to) last.names.push(name);
    else merged.push({ names: [name], from, to });
  }
  return merged;
}

const waiting = () => (busy ? "Zisťuje sa…" : "Nezistené");
const sentence = ({ label, reason }) => (reason ? `${label}: ${reason}.` : `${label}.`);
const leftOut = (finding) => (finding?.left_out ?? []).map((why) => `Časť sa vynechá: ${why}.`);

// ---- Iba ukáž ----

function drawPreview() {
  const shown = previewed.map((id) => settings.get(id));
  const changed = shown.filter(({ finding }) => finding.kind === "change");
  const same = shown.filter((setting) => !changed.includes(setting));
  const computer = changed.filter(({ view }) => view.computer).length;
  const total = count(changed.length, "voľbu", "voľby", "volieb");
  byId("preview-summary").textContent = changed.length
    ? `Zmeniť treba ${total}: ${computer} v počítači, ${changed.length - computer} v konte. ` +
      "Toto je iba náhľad, nič sa nemení."
    : "Pri tomto výbere netreba nič zmeniť.";
  const table = document.querySelector("#preview table");
  table.replaceChildren(table.tHead, ...[...changed, ...same].map(previewRows));
}

/** Každá zmenená časť má vlastný riadok, názov a stav voľby sú pri nich iba raz. */
function previewRows({ view, finding }) {
  const across = (text) => {
    const cell = element("td", "from", text);
    cell.colSpan = 3;
    return [cell];
  };
  const cells = finding.changes.map(({ name, from, to }) => [
    element("td", "", name),
    element("td", "from", from),
    element("td", "", to),
  ]);
  if (!cells.length) cells.push(across(finding.reason ?? "netreba nič meniť"));
  cells.push(...leftOut(finding).map(across));

  const name = element("th", "", view.name);
  name.scope = "rowgroup";
  const state = element("td", "", element("span", `state ${finding.kind}`, finding.label));
  state.append(element("small", "", view.computer ? "v počítači" : "v konte"));
  if (finding.kind === "change" && view.takes_effect) {
    state.append(element("small", "", `prejaví sa ${view.takes_effect}`));
  }
  name.rowSpan = state.rowSpan = cells.length;
  cells[0].unshift(name);
  cells[0].push(state);
  return element("tbody", "", ...cells.map((row) => element("tr", "", ...row)));
}

function openPreview(ids) {
  previewed = ids;
  const open = ids.length > 0;
  if (open) drawPreview();
  byId("choice").hidden = open;
  byId("preview").hidden = !open;
  byId("show").hidden = open;
  byId("again").hidden = open;
  byId("back").hidden = !open;
  byId(open ? "preview-name" : "show").focus();
}

// ---- stav ----

/** Zistí stav volieb. Okno medzitým normálne reaguje. */
async function inspect(ids) {
  busy = true;
  problem = "";
  refresh();
  try {
    for (const finding of await invoke("inspect", { ids })) {
      settings.get(finding.id).finding = finding;
    }
  } catch (error) {
    problem = `Stav sa nepodarilo zistiť. ${error}`;
  }
  busy = false;
  refresh();
  drawAbout();
}

/** Prekreslí iba to, čo závisí od výberu a zisteného stavu. */
function refresh() {
  for (const setting of settings.values()) {
    const { box, state, finding } = setting;
    box.checked = isChosen(setting);
    disable(box, !applies(setting));
    state.textContent = finding?.label ?? waiting();
    state.className = `state ${finding?.kind ?? ""}`;
  }
  for (const { amount, settings: members } of groups) {
    const spoken = element("span", "spoken", "vybrané ");
    amount.replaceChildren(spoken, `${members.filter(isChosen).length} z ${members.length}`);
  }
  const free = group.settings.filter(applies);
  byId("whole-group").textContent = free.every(isChosen)
    ? "Zrušiť celú skupinu"
    : "Označiť celú skupinu";
  byId("whole-group").hidden = !free.length;

  const selected = chosen();
  byId("count").textContent = count(
    selected.length,
    "vybraná voľba",
    "vybrané voľby",
    "vybraných volieb",
  );
  const amount = (kind) => selected.filter(({ finding }) => finding?.kind === kind).length;
  const parts = [
    ["treba zmeniť", amount("change")],
    ["už nastavené", amount("already-set")],
    ["nedá sa zistiť", amount("unknown")],
  ];
  const known = parts.filter(([, n]) => n).map(([text, n]) => `${text} ${n}`);
  byId("note").textContent = busy ? "Zisťuje sa stav počítača…" : problem || known.join(", ");
  disable(byId("again"), busy);
  disable(byId("show"), busy || !selected.length);
}

// ---- ovládanie ----

const night = window.matchMedia("(prefers-color-scheme: dark)");
const isNight = () => (document.documentElement.dataset.theme ?? (night.matches && "dark")) === "dark";
function nameTheme() {
  byId("theme").textContent = isNight() ? "Denný režim" : "Nočný režim";
}

nameTheme();
night.addEventListener("change", nameTheme);
byId("theme").addEventListener("click", () => {
  document.documentElement.dataset.theme = isNight() ? "light" : "dark";
  nameTheme();
});

byId("warning-close").addEventListener("click", () => {
  byId("warning").hidden = true;
});

byId("whole-group").addEventListener("click", () => {
  const free = group.settings.filter(applies);
  const choose = !free.every(isChosen);
  for (const setting of free) setting.chosen = choose;
  refresh();
});

byId("settings").addEventListener("keydown", (event) => {
  const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
  if (!step) return;
  event.preventDefault();
  group.settings[group.settings.indexOf(picked) + step]?.box.focus();
});

byId("again").addEventListener("click", () => {
  if (!busy) inspect([...settings.keys()]);
});

byId("show").addEventListener("click", async () => {
  const ids = chosen().map(({ view }) => view.id);
  if (busy || !ids.length) return;
  await inspect(ids);
  if (!problem) openPreview(ids);
});

byId("back").addEventListener("click", () => openPreview([]));
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && previewed.length) openPreview([]);
});

// Ponuka prehliadača (Späť, Obnoviť, Tlačiť) do programu nepatrí.
document.addEventListener("contextmenu", (event) => event.preventDefault());

invoke("overview")
  .then((overview) => {
    byId("version").textContent = `· verzia ${overview.version}`;
    byId("warning-text").textContent = overview.warning ?? "";
    byId("warning").hidden = !overview.warning;
    overview.groups.forEach(addGroup);
    openGroup(groups[0]);
    return inspect([...settings.keys()]);
  })
  .catch((error) => {
    byId("note").textContent = `Zoznam volieb sa nepodarilo načítať. ${error}`;
  });

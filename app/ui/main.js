"use strict";

// Okno iba kreslí a pýta sa človeka. Voľby, ich stav, výsledky aj texty pripraví program
// (app/src/view.rs a run.rs). Volať vie iba príkazy z app/capabilities/main.json a programu posiela
// jedine označenia volieb z katalógu a to, čo človek napísal. Či je to dobré, posúdi program. Heslo
// odíde iba raz, keď sa pripája disk, a z poľa sa hneď vymaže.

const { invoke, Channel } = window.__TAURI__.core;
const byId = (id) => document.getElementById(id);

/** Označenie voľby → jej údaje, riadok v zozname, zistený stav a či je zaškrtnutá. */
const settings = new Map();
const groups = [];
let picked;
/** Čo okno ukazuje: choice, preview, work, summary alebo potvrdenie: confirm, confirm-undo, -close, -uninstall, -restore, -restart. */
let mode = "choice";
/** Voľby v náhľade alebo v potvrdení tak, ako sa pošlú programu. */
let previewed = [];
/** Voľby, ktoré má zmysel skúsiť po skončení znova. */
let retry = [];
/** Ako dopadla posledná práca. */
let summary;
/** Čo povedať pred uzavretím behu a čo sa z neho vrátiť nepodarilo. */
let unreturned = { lines: [], rows: [] };
/** Kedy sa potvrdenie ukázalo. */
let asked = 0;
let accountProblem;
let busy = false;
let problem = "";
/** Čo sa práve stalo s výberom, kým ho človek nezmení ďalej. */
let remark = "";
/** Poradie zisťovania; staršia odpoveď neprepíše posudok novšieho textu. */
let looks = 0;
/** Koľko posudkov ešte neprišlo. */
let judging = 0;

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

const rounded = new Intl.NumberFormat("sk", { maximumFractionDigits: 0 });
const megabytes = (bytes) => `${rounded.format(Math.max(1, bytes / 1e6))} MB`;
/** Koľko sa z týchto volieb stiahne: programy, ktoré v počítači ešte nie sú. */
const downloadOf = (list) =>
  list.reduce((sum, { view, finding }) => sum + (finding?.kind === "change" ? view.program?.size ?? 0 : 0), 0);

const applies = (setting) => setting.finding?.kind !== "not-applicable";
/** Voľba, do ktorej sa píše: jedno pole alebo údaje o sieťovom disku. */
const hasFields = ({ field, drive }) => !!(field ?? drive);
const isWritten = ({ field, drive }) =>
  drive
    ? !!(drive.path.value.trim() || drive.user.value.trim() || drive.password.value || drive.empty.checked)
    : !!field?.value;
/** Pole je vyplnené, ale text v ňom zlý alebo ešte neposúdený. */
const isWrong = (setting) =>
  isWritten(setting) && (!setting.finding || setting.finding.kind === "invalid");
const wrongNames = () => [...settings.values()].filter(isWrong).map(({ view }) => view.name);
const canChoose = (setting) =>
  applies(setting) && (!hasFields(setting) || (isWritten(setting) && !isWrong(setting)));
const isChosen = (setting) => setting.chosen && canChoose(setting);
/** Slovo pre stav. Pri programoch po štarte je to rada, čo s nimi. */
const labelOf = ({ view, finding }) =>
  view.labels.find(([kind]) => kind === finding.kind)?.[1] ?? finding.label;
/** Pri celej skupine: voľba je zaškrtnutá, alebo je namiesto nej zaškrtnutá tá, ktorá ju vylučuje. */
const isSettled = (setting) => isChosen(setting) || setting.rivals.some(isChosen);
/** Zaškrtne alebo odškrtne voľbu. S tou, ktorá sa s ňou vylučuje, zaškrtnutá ostať nemôže. */
function choose(setting, on) {
  const dropped = on ? setting.rivals.filter(isChosen) : [];
  setting.chosen = on;
  if (on) for (const rival of setting.rivals) rival.chosen = false;
  remark = dropped.map(({ view }) => `„${view.name}“ sa odškrtla, obe naraz neplatia.`).join(" ");
}

/** Čo prepína tlačidlo celej skupiny; z programov po štarte iba tie, ktoré ZORA navrhuje vypnúť. */
const isWhole = (setting) => canChoose(setting) && setting.view.suggested !== false;

const choiceOf = ({ view, field }) => ({ id: view.id, text: field?.value || null });
const chosen = () => [...settings.values()].filter(isChosen);

// ---- zoznam volieb ----

/**
 * Skupina má tlačidlo v zozname skupín a vlastný zoznam volieb. Vidno iba zoznam otvorenej skupiny,
 * v Dlaždiciach všetky naraz.
 */
function addGroup({ name, settings: views, programs, cleanup }) {
  const amounts = [element("span", "chosen"), element("span", "chosen")];
  const button = element("button", "", element("span", "", name), amounts[0]);
  button.type = "button";
  const title = element("h2", "", name);
  title.id = `group-${groups.length}`;
  const whole = element("button", "whole quiet");
  whole.type = "button";
  whole.setAttribute("aria-describedby", title.id);
  const list = element("ul");
  const heading = element("div", "heading", title, amounts[1], whole);
  const section = element("section", "group", heading, list);
  section.setAttribute("aria-labelledby", title.id);
  const added = { button, amounts, whole, section, programs, cleanup, order: groups.length, settings: [] };
  paint(section, added, 0);
  added.settings = views.map((view, order) => addSetting(view, added, order / views.length));
  let part;
  for (const { view, row } of added.settings) {
    // Programy sú rozdelené podľa toho, na čo sú.
    if (view.program && view.program.section !== part) {
      part = view.program.section;
      list.append(element("li", "part", part));
    }
    list.append(row);
  }
  if (views.some((view) => view.field?.what === "homepage")) list.append(defaultBrowser());
  if (programs) {
    const remove = element("button", "remove quiet", "Odinštalovať programy, ktoré pridala ZORA");
    remove.type = "button";
    remove.addEventListener("click", askUninstall);
    added.download = element("p", "download");
    section.append(element("div", "under", remove, added.download));
  }
  if (cleanup) addCleanup(added, cleanup);
  button.addEventListener("click", () => {
    pick(added.settings[0]);
    list.scrollTop = 0;
  });
  whole.addEventListener("click", () => {
    const free = added.settings.filter(isWhole);
    const on = !free.every(isSettled);
    for (const setting of free) if (!on || !isSettled(setting)) choose(setting, on);
    refresh();
  });
  byId("groups").append(button);
  byId("settings").append(section);
  groups.push(added);
}

/**
 * Poradie skupiny a miesto voľby v nej (od 0 do 1). Z nich si vzhľady vypočítajú odtieň, programy majú
 * pokojnejší.
 */
function paint(part, { order, programs }, place) {
  part.style.setProperty("--group", order);
  part.style.setProperty("--place", place);
  part.style.setProperty("--calm", programs ? 1 : 0);
}

function addSetting(view, group, place) {
  const box = element("input");
  box.type = "checkbox";
  box.setAttribute("aria-label", view.name);
  const state = element("span", "state");
  state.id = `state-${view.id}`;
  box.setAttribute("aria-describedby", state.id);
  const name = element("span", "name", view.name);
  if (view.program) name.append(element("small", "", megabytes(view.program.size)));
  const row = element("li", "", box, name, state);
  const part = element("i");
  for (const painted of [row, part]) paint(painted, group, place);
  byId("parts").append(part);
  const setting = { view, group, place, row, box, state, part, chosen: view.recommended, rivals: [] };
  if (view.field) addField(setting);
  if (view.drive) addDrive(setting);

  // Popis sleduje aj klávesnicu, preto sa netýkajúca voľba nevypne úplne, iba sa nedá zaškrtnúť.
  box.addEventListener("focus", () => pick(setting));
  box.addEventListener("click", (event) => {
    if (canChoose(setting)) return;
    event.preventDefault();
    if (applies(setting)) (setting.field ?? setting.drive.path).focus();
  });
  box.addEventListener("change", () => {
    pick(setting);
    choose(setting, box.checked);
    refresh();
  });
  row.addEventListener("click", () => pick(setting));
  settings.set(view.id, setting);
  return setting;
}

/** Pole pod voľbou. Dobrý text voľbu sám zaškrtne, pri zlom je hneď vidno prečo. */
function addField(setting) {
  const { id, field: about } = setting.view;
  const today = element("span", "today");
  today.id = `today-${id}`;
  const help = element("p", "help", about.hint);
  help.id = `help-${id}`;
  help.setAttribute("aria-live", "polite");
  const changed = () => {
    setting.finding = undefined;
    setting.chosen = true;
    remark = "";
    judge();
  };
  let field;
  if (about.what === "links") field = linksField(about, changed, help);
  else {
    field = textInput(about.label, `napríklad ${about.example}`);
    field.setAttribute("aria-describedby", `${today.id} ${help.id}`);
    field.addEventListener("input", changed);
  }
  if (about.what === "homepage") {
    field.addEventListener("change", () => {
      const whole = complete(field.value.trim(), about.scheme);
      if (whole === field.value) return;
      field.value = whole;
      changed();
    });
  }
  const entry = element("div", "entry", field.editor ?? field, today, help);
  entry.addEventListener("focusin", () => pick(setting));
  setting.row.append(entry);
  Object.assign(setting, { field, today, help });
}

/** Polia sieťového disku. O tom, čo je v nich zle a ktoré písmená sú voľné, rozhoduje program. */
function addDrive(setting) {
  const { id, drive: example } = setting.view;
  const input = (type) => {
    const made = element("input");
    made.type = type;
    made.autocomplete = "off";
    // Kontrola pravopisu by odkryté heslo mohla poslať mimo počítača.
    made.spellcheck = false;
    return made;
  };
  const help = element("p", "help");
  help.id = `help-${id}`;
  help.setAttribute("aria-live", "polite");
  const part = (name, control) => {
    control.setAttribute("aria-describedby", help.id);
    return element("label", "", element("span", "", name), control);
  };
  const [letter, path, user] = [element("select"), input("text"), input("text")];
  const [password, empty] = [input("password"), input("checkbox")];
  const show = element("button", "quiet");
  show.type = "button";
  const entry = element(
    "div",
    "entry drive",
    part("Písmeno", letter),
    part("Adresár v sieti", path),
    part("Meno konta na serveri", user),
    part("Heslo", password),
    show,
    element("label", "tick", empty, element("span", "", "Konto nemá heslo")),
    help,
  );
  path.placeholder = `napríklad ${example}`;
  setting.row.append(entry);
  setting.drive = { letter, path, user, password, empty, show, help };
  reveal(setting.drive, false);

  entry.addEventListener("focusin", ({ target }) => {
    pick(setting);
    if ([path, user, password].includes(target)) showWhole(setting);
  });
  // Odkryté heslo sa skryje samo, keď človek odíde inam.
  entry.addEventListener("focusout", ({ relatedTarget }) => {
    if (!entry.contains(relatedTarget)) reveal(setting.drive, false);
  });
  show.addEventListener("click", () => reveal(setting.drive, password.type === "password"));
  const changed = () => {
    setting.finding = undefined;
    setting.chosen = true;
    judge();
  };
  for (const control of [letter, path, user]) control.addEventListener("input", changed);
  password.addEventListener("input", () => {
    // Záleží iba na tom, či heslo je; každé písmeno sa neposudzuje.
    if (passwordState(setting.drive) !== setting.drive.judged) changed();
  });
  empty.addEventListener("input", () => {
    password.value = "";
    changed();
  });
}

/** Nech pri písaní vidno celú voľbu aj s radou pod poľami, ak sa do zoznamu zmestí. */
function showWhole({ row }) {
  // Podľa vzhľadu sa posúva zoznam skupiny alebo všetky skupiny spolu.
  const heights = [row.parentElement, byId("settings")].map(({ clientHeight }) => clientHeight);
  const fits = row.offsetHeight <= Math.min(...heights);
  if (fits) row.scrollIntoView({ block: "nearest" });
}

function reveal({ password, show }, visible) {
  password.type = visible ? "text" : "password";
  show.textContent = visible ? "Skryť heslo" : "Ukázať heslo";
}

const passwordState = ({ password, empty }) =>
  empty.checked ? "empty" : password.value ? "typed" : "missing";
const driveOf = (choices) => choices.map(({ id }) => settings.get(id).drive).find(Boolean);

/** Údaje o sieťovom disku, ak je jeho voľba medzi vybranými. Heslo nie, iba či je napísané. */
function driveForm(choices) {
  const drive = driveOf(choices);
  if (!drive) return null;
  const { letter, path, user } = drive;
  drive.judged = passwordState(drive);
  return { letter: letter.value, path: path.value, user: user.value, password: drive.judged };
}

/** Vymaže heslo zo všetkých polí a vráti to, ktoré patrí vybraným voľbám. */
function takePassword(choices = []) {
  const chosenDrive = driveOf(choices);
  const value = chosenDrive?.password.value ?? "";
  for (const { drive } of settings.values()) {
    if (!drive) continue;
    reveal(drive, false);
    drive.password.value = "";
    drive.empty.checked = false;
  }
  return value;
}

/** Dá programu posúdiť všetky napísané texty naraz, lebo závisia aj od seba. */
async function judge() {
  const typed = [...settings.values()].filter(hasFields);
  problem = "";
  judging++;
  refresh();
  try {
    await look(typed.map(choiceOf));
  } catch (error) {
    problem = `Napísané sa nepodarilo posúdiť. ${error}`;
  }
  judging--;
  refresh();
  drawAbout();
}

/** Vyberie voľbu a otvorí jej skupinu. */
function pick(setting) {
  if (picked === setting) return;
  picked?.row.classList.remove("picked");
  picked?.group.section.classList.remove("open");
  picked?.group.button.removeAttribute("aria-current");
  picked = setting;
  picked.row.classList.add("picked");
  picked.group.section.classList.add("open");
  picked.group.button.setAttribute("aria-current", "true");
  // V nízkom okne sa zoznam skupín posúva a otvoriť ju mohol aj odkaz z návrhu.
  picked.group.button.scrollIntoView({ block: "nearest" });
  drawAbout();
  byId("about").scrollTop = 0;
}

// ---- popis ----

function drawAbout() {
  const { view, finding, rivals } = picked;
  const name = element("h2", "", view.name);
  name.id = "about-name";
  const section = (title, ...content) => element("div", "", element("h3", "", title), ...content);

  const now = element("div", "now", element("h3", "", "Stav"));
  const state = finding && sentence({ label: labelOf(picked), reason: finding.reason });
  now.append(element("p", `state ${finding?.kind ?? ""}`, state ?? waiting(picked)));
  if (finding?.values.length) {
    const values = finding.values.map(([name, value]) => ({ name, from: value, to: value }));
    const rows = together(values).map(({ names, from }) =>
      element("tr", "", element("th", "", names.join(", ")), element("td", "", from)),
    );
    now.append(element("table", "", element("tbody", "", ...rows)));
  }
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
  const notes = [...leftOut(finding), ...(finding?.notes ?? []).map(ended)];
  now.append(...notes.map((text) => element("p", "", text)));

  const lines = view.technical.map((line) => element("p", "", line));
  const technical = lines.length
    ? [element("details", "", element("summary", "", "Technické podrobnosti"), ...lines)]
    : [];
  const facts = view.facts.flatMap(([title, value]) => [
    element("dt", "", title),
    element("dd", "", value),
  ]);
  if (isStartup(picked)) facts.push(element("dt", "", "Podpis súboru"), signatureOf(picked));
  // Najprv to najdôležitejšie, aby ho bolo vidno bez posúvania aj v malom okne.
  byId("about").replaceChildren(
    name,
    now,
    section("Čo urobí a prečo", element("p", "", view.description)),
    section(
      "Na čo si dať pozor",
      element("p", "", view.side_effect),
      ...view.notes.map((note) => element("p", "note", note)),
      ...rivals.map((rival) => element("p", "", `Platiť môže iba jedna: táto, alebo „${rival.view.name}“.`)),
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

const waiting = ({ waits }) => (busy || waits ? "Zisťuje sa…" : "Nezistené");
const ended = (text) => (text.endsWith(".") ? text : `${text}.`);
const sentence = ({ label, reason }) => ended(reason ? `${label}: ${reason}` : label);
const leftOut = (finding) => (finding?.left_out ?? []).map((why) => ended(`Časť sa vynechá: ${why}`));

// ---- hárok: náhľad, potvrdenie, priebeh a súhrn ----

/** V ktorom stave okna vidno ktoré tlačidlo. */
const buttons = {
  "about-computer": ["choice"],
  again: ["choice"],
  undo: ["choice", "summary"],
  "show-log": ["summary"],
  show: ["choice"],
  close: ["summary"],
  back: ["preview", "confirm", "confirm-undo", "confirm-close", "confirm-uninstall", "confirm-restore", "confirm-restart", "summary"],
  retry: ["summary"],
  restart: ["summary"],
  run: ["choice", "preview"],
  confirm: ["confirm", "confirm-undo", "confirm-close", "confirm-uninstall", "confirm-restore", "confirm-restart"],
  // Ukáže sa, iba kým sa niečo sťahuje.
  stop: [],
};

function setMode(next) {
  const before = mode;
  mode = document.body.dataset.mode = next;
  const choice = mode === "choice";
  byId("choice").hidden = !choice;
  byId("sheet").hidden = choice;
  for (const [id, modes] of Object.entries(buttons)) byId(id).hidden = !modes.includes(mode);
  byId("back").textContent = mode === "confirm-restart" ? "Späť na súhrn" : "Späť na výber";
  byId("progress").hidden = mode !== "work";
  byId("sheet-alert").textContent = "";
  refresh();
  if (!choice) byId("sheet-name").focus();
  else if (before !== mode) byId("show").focus();
}

function drawSheet(title, lines, [from, to], rows) {
  byId("sheet-name").textContent = title;
  byId("sheet-lines").replaceChildren(...lines.map((line) => element("p", "", line)));
  byId("column-from").textContent = from;
  byId("column-to").textContent = to;
  drawSummaryComparison(null);
  const table = document.querySelector("#sheet .table > table");
  table.replaceChildren(table.tHead, ...rows.map(sheetRow));
  table.hidden = !rows.length;
  table.parentElement.scrollTop = 0;
}

/** Voľba zo záznamu staršej ZORY ani odinštalovaný program v zozname byť nemusia. */
const viewOf = (id) => settings.get(id)?.view ?? { id, name: id.slice(id.indexOf(":") + 1) };

/** Každá zmenená časť má vlastný riadok, názov a stav voľby sú pri nich iba raz. */
function sheetRow(finding) {
  const view = viewOf(finding.id);
  const { group, place } = settings.get(view.id) ?? {};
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
  if (finding.reason) cells.push(across(ended(finding.reason)));
  cells.push(...[...leftOut(finding), ...finding.notes.map(ended)].map(across));
  if (!cells.length) cells.push(across(finding.kind === "already-set" ? "netreba nič meniť" : ""));

  const name = element("th", "", view.name);
  name.scope = "rowgroup";
  const state = element("td", "", element("span", `state ${finding.kind}`, finding.label));
  // Program je vždy v počítači, aplikácia v konte a hovorí to už ich stav.
  if (group && !group.programs && !group.cleanup) {
    state.append(element("small", "", view.computer ? "v počítači" : "v konte"));
  }
  if (["change", "changed"].includes(finding.kind) && view.takes_effect) {
    state.append(element("small", "", `prejaví sa ${view.takes_effect}`));
  }
  name.rowSpan = state.rowSpan = cells.length;
  cells[0].unshift(name);
  cells[0].push(state);
  const row = element("tbody", "", ...cells.map((line) => element("tr", "", ...line)));
  row.dataset.id = view.id;
  if (group) paint(row, group, place);
  return row;
}

const NOW = ["Teraz", "Po zmene"];
const BEFORE = ["Predtým", "Teraz"];

/** Čerstvo zistí stav a ukáže, čo by sa zmenilo. S `confirm` ponúkne aj tlačidlo, ktoré to urobí. */
async function preview(ids, confirm) {
  if (busy || !ids.length || wrongNames().length) return;
  const choices = ids.map((id) => choiceOf(settings.get(id)));
  await inspect(ids);
  const shown = withoutPointless(ids.map((id) => settings.get(id)));
  if (problem || shown.some((setting) => !setting.finding || isWrong(setting))) return;
  previewed = choices;
  const kind = (setting) => setting.finding.kind;
  const order = { change: 0, unknown: 1 };
  const rank = (setting) => order[kind(setting)] ?? 2;
  const rows = shown.toSorted((a, b) => rank(a) - rank(b)).map(rowOf);

  const changed = shown.filter((setting) => kind(setting) === "change");
  const inComputer = changed.filter(({ view }) => view.computer).length;
  const inAccount = changed.length - inComputer;
  const unclear = shown.filter((s) => kind(s) === "unknown" && s.view.computer).length;
  const where = (account) => `${inComputer} v počítači, ${account} v konte.`;
  if (!confirm) {
    const total = count(changed.length, "voľbu", "voľby", "volieb");
    const line = changed.length
      ? `Zmeniť treba ${total}: ${where(inAccount)} Toto je iba náhľad, nič sa nemení.`
      : "Pri tomto výbere netreba nič zmeniť.";
    drawSheet("Čo by sa zmenilo", [line], NOW, rows);
    return setMode("preview");
  }

  const account = accountProblem ? 0 : inAccount;
  const total = inComputer + account;
  const lines = [];
  // Samé aplikácie: o nich hovorí upozornenie.
  const removing = total > 0 && changed.every(isApp);
  if (total && !removing) {
    const verb = plural.select(total) === "few" ? "Zmenia" : "Zmení";
    lines.push(`${verb} sa ${count(total, "voľba", "voľby", "volieb")}: ${where(account)}`);
  }
  if (account !== inAccount) lines.push(`Voľby konta sa vynechajú: ${accountProblem}`);
  if (unclear) {
    const what = count(unclear, "voľby", "volieb", "volieb");
    lines.push(`Stav ${what} sa dá zistiť iba s právami správcu.`);
  }
  const download = downloadOf(changed);
  if (download) {
    const size = megabytes(download);
    lines.push(`Programy sa najprv stiahnu a overia, spolu ${size}. Po povolení sa na ne ešte raz opýta malé okienko ZORY.`);
  }
  if (inComputer + unclear) lines.push("Windows sa pri tom opýta na povolenie.");
  if (!(total + unclear)) lines.push("Netreba zmeniť nič, všetko potrebné už je nastavené.");
  const question = removing ? "Naozaj odobrať aplikácie?" : "Naozaj to nastaviť?";
  drawSheet(total + unclear ? question : "Netreba zmeniť nič", lines, NOW, rows);
  byId("confirm").textContent = removing
    ? `Odobrať ${count(total, "aplikáciu", "aplikácie", "aplikácií")}`
    : total
      ? `Nastaviť ${count(total, "voľbu", "voľby", "volieb")}`
      : "Skúsiť nastaviť";
  setMode(total + unclear ? "confirm" : "preview");
  if (mode === "preview") byId("run").hidden = true;
  const open = shown.find(({ drive }) => drive?.empty.checked);
  const alerts = [open ? `Pozor! ${open.finding.notes.join(" ")}` : "", cleanupWarning(changed)];
  byId("sheet-alert").textContent = alerts.filter(Boolean).join(" ");
  asked = performance.now();
}

/** Ukáže, čo by príkaz `command` urobil, a spýta sa. Keď niet čo, iba to povie. */
async function askPlan(command, title, columns, next) {
  if (busy) return;
  let plan;
  busy = true;
  refresh();
  try {
    plan = await invoke(command);
    problem = plan.confirm ? "" : plan.lines.join(" ");
  } catch (error) {
    problem = `Záznam o zmenách sa nepodarilo prečítať. ${error}`;
  }
  busy = false;
  refresh();
  if (!plan?.confirm) return;
  drawSheet(title, plan.lines, columns, plan.rows);
  previewed = plan.rows.map(({ id }) => ({ id }));
  byId("confirm").textContent = plan.confirm;
  setMode(next);
  asked = performance.now();
}

const askUndo = () =>
  askPlan("last", "Naozaj vrátiť posledné zmeny?", ["Teraz", "Po vrátení"], "confirm-undo");
const askUninstall = () =>
  askPlan("added", "Naozaj odinštalovať programy?", ["Teraz", "Potom"], "confirm-uninstall");

/** Beh, z ktorého sa niečo vrátiť nedá, by navždy zakrýval skoršie. Zabudnúť naň smie iba človek. */
function askClose() {
  const { lines, rows } = unreturned;
  drawSheet("Naozaj uzavrieť beh?", lines, BEFORE, rows);
  previewed = rows.map(({ id }) => ({ id }));
  byId("confirm").textContent = "Uzavrieť beh";
  setMode("confirm-close");
  asked = performance.now();
}

function askRestart() {
  const lines = [
    "Najprv si ulož rozrobenú prácu a zavri programy.",
    "Nič sa nezatvorí násilím. Keď niektorý program čaká na uloženie, Windows to ukáže a reštart sa dá zrušiť.",
  ];
  drawSheet("Naozaj reštartovať počítač?", lines, BEFORE, []);
  byId("confirm").textContent = "Reštartovať počítač";
  setMode("confirm-restart");
  asked = performance.now();
}

async function restart() {
  busy = true;
  let answer = "Windows dostal žiadosť o reštart. Ak čaká na niektorý program, ulož v ňom prácu.";
  try {
    await invoke("restart");
  } catch (error) {
    answer = `Počítač sa nereštartuje. ${error}`;
  }
  busy = false;
  showSummary();
  byId("sheet-alert").textContent = answer;
}

// ---- práca ----

/** Vykoná potvrdenú prácu. Kým beží, program okno nezavrie a druhú nezačne. */
async function work() {
  const undoing = mode !== "confirm";
  const close = mode === "confirm-close";
  const removing = mode === "confirm-uninstall";
  const restoring = mode === "confirm-restore";
  busy = true;
  problem = "";
  const rows = previewed.map(({ id }) => ({ id, kind: "waiting", label: "Čaká", changes: [], notes: [] }));
  const title = removing ? "Odinštalujem" : restoring ? "Vraciam aplikácie" : undoing ? "Vraciam zmeny" : "Nastavujem";
  drawSheet(title, [], BEFORE, rows);
  const bar = byId("progress");
  bar.value = 0;
  byId("step").textContent = "Pripravuje sa…";
  const drive = undoing ? null : driveForm(previewed);
  const password = takePassword(undoing ? [] : previewed);
  setMode("work");
  for (const { part } of settings.values()) part.className = "";
  for (const { id } of rows) mark(id, "waiting");
  const channel = new Channel();
  // Hlásenie môže dobehnúť aj po konci práce, vtedy už súhrn neprekreslí.
  channel.onmessage = (message) => mode === "work" && progress(message);
  try {
    summary = removing || restoring
      ? await invoke(removing ? "uninstall" : "restore", { progress: channel })
      : undoing
        ? await invoke("undo", { close, progress: channel })
        : await invoke("apply", { choices: previewed, drive, password, progress: channel });
  } catch (error) {
    summary = { title: "Práca sa nezačala", lines: [`${error}`], rows: [], log: [], retry: [], close: [] };
  }
  busy = false;
  byId("step").textContent = "";
  showSummary();
}

function showSummary() {
  retry = summary.retry;
  unreturned = { lines: summary.close, rows: summary.rows.filter(({ kind }) => kind === "failed") };
  drawSheet(summary.title, [...summary.lines, ...summary.log], BEFORE, summary.rows);
  drawSummaryComparison(summary.comparison);
  problem = summary.restart ? "Časť zmien sa prejaví až po ňom." : "";
  raiseSun(1);
  setMode("summary");
  for (const row of summary.rows) markDone(row);
  byId("retry").hidden = !retry.length;
  byId("close").hidden = !summary.close.length;
  byId("restart").hidden = !summary.restart;
  byId("show-log").hidden = !summary.log.length;
  byId("count").textContent = summary.restart ?? summary.title;
}

function progress(message) {
  const step = byId("step");
  const find = (id) => document.querySelector(`#sheet tbody[data-id="${CSS.escape(id)}"]`);
  const show = (id, text) => {
    const state = find(id)?.querySelector(".state");
    if (state) state.textContent = text;
    state?.classList.replace("waiting", "change");
  };
  if (message.type !== "stay") byId("stop").hidden = message.type !== "downloading";
  if (message.type === "stay") {
    byId("sheet-alert").textContent =
      "Okno sa teraz nedá zavrieť, práve sa menia nastavenia. Počkaj, kým práca skončí.";
  } else if (message.type === "asking") {
    step.textContent = "Windows sa pýta na povolenie. Potvrď ho v jeho okne.";
  } else if (message.type === "confirming") {
    step.textContent = "Skontroluj programy v okienku ZORY a potvrď ich.";
  } else if (message.type === "downloading") {
    step.textContent = `${viewOf(message.id).name} – sťahuje sa, ${message.percent} %`;
    show(message.id, message.percent < 100 ? `Sťahuje sa ${message.percent} %` : "Stiahnuté");
    if (!message.percent) find(message.id)?.scrollIntoView({ block: "nearest" });
  } else if (message.type === "started") {
    const view = viewOf(message.id);
    const wait = view.drive
      ? " – čaká sa na server, môže to trvať aj minútu"
      : view.slow
        ? " – robí to Windows, môže to trvať aj niekoľko minút"
        : view.program
          ? " – môže to trvať aj niekoľko minút"
          : "";
    step.textContent = view.name + wait;
    show(message.id, "Pracuje sa…");
    find(message.id)?.scrollIntoView({ block: "nearest" });
    mark(message.id, "now");
  } else if (message.type === "done") {
    find(message.row.id)?.replaceWith(sheetRow(message.row));
    const part = message.done / message.total;
    byId("progress").value = part;
    byId("count").textContent = `${Math.round(part * 100)} %`;
    raiseSun(part);
    markDone(message.row);
  }
}

/** Okno domu a dieliky Dlaždíc: pred prácou ukazujú výber, potom, čo je hotové. */
function mark(id, state) {
  const part = settings.get(id)?.part;
  if (part) part.className = state;
}

const markDone = ({ id, kind }) =>
  mark(id, ["failed", "skipped", "unknown"].includes(kind) ? "failed" : "on");

/** Slnko na obzore vychádza s prácou. */
function raiseSun(part) {
  byId("sun").style.transform = `translateY(${-Math.round(part * 68)}px)`;
}

// ---- stav ----

/** Zistí stav volieb. Okno medzitým normálne reaguje. */
async function inspect(ids) {
  busy = true;
  problem = "";
  refresh();
  const choices = ids.map((id) => choiceOf(settings.get(id)));
  // Pri celom zozname stav, ktorý Windows zisťuje dlho, nezdrží ostatné. Výber sa posudzuje spolu.
  const isLate = ({ id }) => ids.length === settings.size && settings.get(id).view.late;
  try {
    await look(choices.filter((choice) => !isLate(choice)));
  } catch (error) {
    problem = `Stav sa nepodarilo zistiť. ${error}`;
  }
  busy = false;
  if (!problem) choices.filter(isLate).forEach(lookLater);
  refresh();
  drawAbout();
}

/** Zistí stav jednej voľby, kým človek už pracuje s ostatnými. */
async function lookLater(choice) {
  const setting = settings.get(choice.id);
  setting.finding = undefined;
  setting.waits = true;
  try {
    [setting.finding] = await invoke("inspect", { choices: [choice], drive: null });
  } catch {
    // Ostane „Nezistené“, pred spustením sa stav zisťuje znova.
  }
  setting.waits = false;
  if (mode !== "choice") return;
  refresh();
  if (picked === setting) drawAbout();
}

async function look(choices) {
  const turn = ++looks;
  for (const finding of await invoke("inspect", { choices, drive: driveForm(choices) })) {
    const setting = settings.get(finding.id);
    if (!hasFields(setting) || turn === looks) setting.finding = finding;
  }
}

/** Prekreslí iba to, čo závisí od výberu a zisteného stavu. */
function refresh() {
  for (const setting of settings.values()) {
    const { box, state, finding } = setting;
    // Kým sa text posudzuje, ostáva predošlý posudok, aby riadok pri písaní neblikal.
    if (!finding && hasFields(setting) && judging) continue;
    box.checked = isChosen(setting);
    disable(box, !canChoose(setting));
    if (!["work", "summary"].includes(mode)) setting.part.className = box.checked ? "on" : "";
    state.textContent = finding ? labelOf(setting) : waiting(setting);
    state.className = `state ${finding?.kind ?? ""}`;
    if (setting.field && finding) refreshField(setting);
    if (setting.drive && finding) refreshDrive(setting);
  }
  for (const { amounts, whole, download, settings: members } of groups) {
    for (const amount of amounts) {
      const spoken = element("span", "spoken", "vybrané ");
      amount.replaceChildren(spoken, `${members.filter(isChosen).length} z ${members.length}`);
    }
    const free = members.filter(isWhole);
    const what = members.some(isStartup) ? "navrhované" : "celú skupinu";
    whole.textContent = free.every(isSettled) ? `Zrušiť ${what}` : `Označiť ${what}`;
    whole.hidden = !free.length;
    if (download) {
      const size = downloadOf(members.filter(isChosen));
      download.textContent = size ? `Stiahne sa spolu ${megabytes(size)}` : "";
    }
  }

  disable(byId("undo"), busy);
  if (mode === "work") {
    byId("count").textContent = "0 %";
    byId("note").textContent = "Kým práca beží, okno nezatváraj a počítač nevypínaj.";
    return;
  }
  if (mode === "summary") {
    byId("note").textContent = problem;
    return;
  }
  if (mode.startsWith("confirm")) {
    byId("count").textContent = byId("note").textContent = "";
    return;
  }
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
  const wrong = wrongNames();
  const repair = wrong.length && !judging ? `Oprav alebo vymaž pole: ${wrong.join(", ")}.` : "";
  byId("note").textContent = busy
    ? "Zisťuje sa stav počítača…"
    : problem || repair || remark || known.join(", ");
  disable(byId("again"), busy);
  for (const id of ["show", "run"]) disable(byId(id), busy || wrong.length || !selected.length);
}

function refreshField({ view, field, today, help, finding }) {
  const wrong = finding.kind === "invalid";
  const about = [finding.reason, ...finding.left_out].filter(Boolean).map(ended).join(" ");
  const text = wrong || (field.show && field.value && about) ? about : view.field.hint;
  // Čítačka číta zmenu, rovnaký text preto nesmie vyzerať ako nový.
  if (help.textContent !== text) help.textContent = text;
  help.classList.toggle("wrong", wrong);
  today.textContent = finding.today ? `Dnes: ${finding.today}` : "";
  if (field.show) return field.show(finding);
  field.setAttribute("aria-invalid", wrong);
  // Napísaný text sa musí dať zmeniť, aj keď sa ukázalo, že sa počítača netýka.
  field.readOnly = !applies({ finding }) && !field.value;
  disable(field, field.readOnly);
}

function refreshDrive(setting) {
  const { drive, finding } = setting;
  const { letter, password, empty, help } = drive;
  // Písmeno, ktoré už ZORA obsadila, ostáva vybraté.
  const letters = letter.value ? new Set([letter.value, ...finding.letters]) : finding.letters;
  const sorted = [...letters].sort().reverse();
  if (sorted.join("") !== [...letter.options].map(({ value }) => value).join("")) {
    const before = letter.value;
    letter.replaceChildren(...sorted.map((name) => new Option(`${name}:`, name)));
    letter.value = before || sorted[0] || "";
  }
  const wrong = finding.kind === "invalid";
  const hint = "Prázdne meno znamená pripojiť sa údajmi, ktoré Windows už má.";
  const text = accountProblem
    ? `Disk sa teraz pripojiť nedá: ${accountProblem}`
    : wrong
      ? finding.reason
      : finding.notes[0] ?? hint;
  if (help.textContent !== text) {
    help.textContent = text;
    if (setting.row.contains(document.activeElement)) showWhole(setting);
  }
  help.classList.toggle("wrong", wrong || empty.checked);
  for (const [name, control] of Object.entries(drive)) {
    if (name === "help" || name === "judged") continue;
    control.setAttribute("aria-invalid", finding.wrong === name);
    control.disabled = !!accountProblem || !applies({ finding });
  }
  password.disabled ||= empty.checked;
  drive.show.disabled = password.disabled;
}

// ---- ovládanie ----

const night = window.matchMedia("(prefers-color-scheme: dark)");
const isNight = () => (document.documentElement.dataset.theme ?? (night.matches && "dark")) === "dark";
function nameTheme() {
  byId("theme").textContent = isNight() ? "Denný režim" : "Nočný režim";
}

/** „light“, „dark“ alebo nič, potom rozhoduje Windows. */
function showTheme(theme) {
  if (theme) document.documentElement.dataset.theme = theme;
  else delete document.documentElement.dataset.theme;
  nameTheme();
}

nameTheme();
night.addEventListener("change", nameTheme);
byId("theme").addEventListener("click", () => showTheme(isNight() ? "light" : "dark"));

byId("warning-close").addEventListener("click", () => {
  byId("warning").hidden = true;
});

// Vzhľad je iba iné CSS, výber, rozpísaný text aj obrazovka preto ostávajú.
function showLook(look) {
  byId("look").value = document.documentElement.dataset.look = look;
  picked?.row.scrollIntoView({ block: "nearest" });
}

byId("look").addEventListener("change", (event) => showLook(event.target.value));

const settingAt = (target) =>
  [...settings.values()].find(({ row }) => row.contains(target));

byId("settings").addEventListener("keydown", (event) => {
  const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[event.key];
  const from = settingAt(event.target);
  // V poli patria šípky textu.
  if (!step || !from || event.target !== from.box) return;
  event.preventDefault();
  const near = from.group.settings;
  near[near.indexOf(from) + step]?.box.focus();
});

// Kliknutie na dlaždicu ju prepne, popis preto ukáže už myš, ktorá na nej zastane. Cestou k popisu
// sa tak nezmení. Klávesnici ho ukáže zameranie, to tiež nič neprepína. Chvíľu meria prázdna
// animácia, časovače stránka nepoužíva, lebo vedia spustiť text ako kód.
let resting;
byId("settings").addEventListener("pointermove", ({ target }) => {
  resting?.cancel();
  const setting = settingAt(target);
  if (!setting || document.documentElement.dataset.look !== "tiles") return;
  resting = setting.row.animate([], 150);
  resting.onfinish = () => pick(setting);
});
byId("settings").addEventListener("pointerleave", () => resting?.cancel());

byId("again").addEventListener("click", () => {
  if (!busy) inspect([...settings.keys()]);
});

const selection = () => chosen().map(({ view }) => view.id);
byId("show").addEventListener("click", () => preview(selection(), false));
byId("run").addEventListener("click", () => preview(selection(), true));
byId("retry").addEventListener("click", () => {
  const again = retry.map((id) => settings.get(id)).find(({ drive }) => drive?.user.value.trim());
  if (!again) return preview(retry, true);
  // Heslo sa po behu vymazalo, treba ho napísať znova.
  goBack();
  pick(again);
  again.drive.password.focus();
});
// Heslo nemá prežiť okno, ani keby stránka ostala v pamäti.
window.addEventListener("pagehide", () => takePassword());
byId("undo").addEventListener("click", askUndo);
byId("stop").addEventListener("click", () => invoke("stop"));
byId("close").addEventListener("click", askClose);
byId("restart").addEventListener("click", askRestart);

// Druhé kliknutie dvojkliku na predošlé tlačidlo potvrdením nie je. Kto číta, klikne neskôr.
byId("confirm").addEventListener("click", (event) => {
  if (busy || event.detail > 1 || performance.now() - asked < 700) return;
  if (mode === "confirm-restart") restart();
  else work();
});

byId("show-log").addEventListener("click", async () => {
  try {
    await invoke("show_log");
  } catch (error) {
    byId("sheet-alert").textContent = `Priečinok sa nepodarilo otvoriť. ${error}`;
  }
});

function goBack() {
  if (mode === "choice" || busy) return;
  // Súhrn s ponukou reštartu sa nemá stratiť.
  if (mode === "confirm-restart") return showSummary();
  const worked = ["summary", "confirm-close"].includes(mode);
  problem = "";
  raiseSun(0);
  setMode("choice");
  if (worked) inspect([...settings.keys()]);
}

byId("back").addEventListener("click", goBack);
document.addEventListener("keydown", (event) => {
  // Otvorenú ponuku Escape iba zavrie.
  if (event.key === "Escape" && !document.querySelector(":popover-open")) goBack();
  // Podržaný Enter nesmie prejsť cez viac tlačidiel za sebou a stránka sa nesmie načítať znova.
  const held = event.repeat && event.key === "Enter";
  const reload = event.key === "F5" || (event.ctrlKey && event.key.toLowerCase() === "r");
  if (held || reload) event.preventDefault();
});

// Ponuka prehliadača (Späť, Obnoviť, Tlačiť) do programu nepatrí.
document.addEventListener("contextmenu", (event) => event.preventDefault());

// Odpoveď môže prísť skôr, než sa spustí profile.js; vtedy už bežať musí.
new Promise((ready) => document.addEventListener("DOMContentLoaded", ready))
  .then(() => invoke("overview"))
  .then(async (overview) => {
    byId("version").textContent = `· verzia ${overview.version}`;
    const warnings = overview.warnings.map((text) => element("p", "", text));
    byId("warning-text").replaceChildren(...warnings);
    byId("warning").hidden = !warnings.length;
    accountProblem = overview.account_problem;
    startHelp(overview);
    startUpdates(overview.updates);
    // Programy na inštaláciu a upratovanie nie sú nastavenia, idú až za programy po štarte.
    const isLast = ({ programs, cleanup }) => programs || cleanup;
    overview.groups.filter((group) => !isLast(group)).forEach(addGroup);
    for (const [one, other] of overview.rivals.map((pair) => pair.map((id) => settings.get(id)))) {
      one.rivals.push(other);
      other.rivals.push(one);
    }
    pick(groups[0].settings[0]);
    busy = true;
    setMode("choice");
    await loadStartup();
    overview.groups.filter(isLast).forEach(addGroup);
    busy = false;
    // Zora.json vedľa programu zmení predvolený výber ešte pred zistením stavu (profile.js).
    await startProfile();
    await announceComparison();
    checkVersion(false);
  })
  .catch((error) => {
    byId("note").textContent = `Zoznam volieb sa nepodarilo načítať. ${error}`;
  });

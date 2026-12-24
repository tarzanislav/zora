"use strict";

// Ponuka Profil: výber sa dá uložiť do súboru a znova načítať. Súbory číta, píše a overuje program
// (app/src/profiles.rs), stránka pozná iba názov profilu a na ktorom z dvoch miest je. Načítanie
// zmení iba výber v okne. Spoločné funkcie a zoznam volieb sú v main.js.

/** Profily, ktoré program našiel. */
let known = [];
/** Kam uloží tlačidlo Uložiť. */
let current = { shelf: "program", name: "Zora" };
/** Výber pri spustení, poslednom načítaní alebo uložení. */
let kept = "";
/** Čo sa stane po odpovedi áno. */
let agreed;

/** Uloží sa aj voľba, ktorá sa netýka tohto počítača; iného sa týkať môže. */
const wanted = () =>
  [...settings.values()].filter((setting) => setting.chosen && (!hasFields(setting) || isWritten(setting)));
/** Sieťový disk pre program. Heslo sa sem nedostane, ani to, či je napísané. */
function addressOf(choices) {
  const drive = driveOf(choices);
  if (!drive) return null;
  return { letter: drive.letter.value, path: drive.path.value, user: drive.user.value };
}
const picture = () => {
  const choices = wanted().map(choiceOf);
  const texts = [...settings.values()].map(({ field }) => field?.value);
  return JSON.stringify([choices, texts, addressOf(choices)]);
};

/** Povie, ako to dopadlo. S `open` otvorí aj ponuku, keby ju človek nemal otvorenú. */
function tell(text, open) {
  byId("profile-ask").hidden = true;
  byId("profile-text").textContent = text;
  if (open && !byId("profiles").matches(":popover-open")) byId("profiles").showPopover();
}

function ask(question, yes, act, naming = false) {
  tell("");
  agreed = act;
  byId("profile-question").textContent = question;
  byId("profile-name").hidden = !naming;
  byId("profile-yes").textContent = yes;
  byId("profile-ask").hidden = false;
  byId(naming ? "profile-name" : "profile-no").focus();
}

function use(profile) {
  current = profile;
  kept = picture();
  byId("profile").textContent = `Profil: ${profile.name}`;
}

async function listProfiles() {
  try {
    known = await invoke("profiles");
  } catch {
    known = [];
  }
  const names = known.map(({ shelf, name }) => (shelf === "account" ? `${name} (v konte)` : name));
  const options = (names.length ? names : ["Zatiaľ žiadny"]).map((name) => element("option", "", name));
  byId("profile-list").replaceChildren(...options);
  const same = ({ shelf, name }) => shelf === current.shelf && name === current.name;
  byId("profile-list").selectedIndex = Math.max(0, known.findIndex(same));
  disable(byId("profile-load"), !known.length);
}

function offerName() {
  byId("profile-unique").hidden = !wanted().some(({ view }) => view.field?.unique);
}

function fillDrive({ letter, path, user }, saved) {
  path.value = saved?.path ?? "";
  user.value = saved?.user ?? "";
  if (!saved) return;
  // Zoznam písmen sa inak naplní až po zistení stavu; obsadené ohlási program.
  letter.add(new Option(`${saved.letter}:`, saved.letter));
  letter.value = saved.letter;
}

/** Načíta profil do výberu. Vráti, či sa to podarilo. */
async function loadProfile(profile) {
  if (busy) return false;
  busy = true;
  refresh();
  let opened;
  try {
    opened = await invoke("load_profile", profile);
  } catch (error) {
    tell(`Profil „${profile.name}“ sa nenačítal, výber ostal. ${error}`, true);
  }
  busy = false;
  refresh();
  if (!opened) return false;

  const texts = new Map(opened.choices.map(({ id, text }) => [id, text]));
  // Heslo, ktoré človek písal k inému výberu, sem nepatrí.
  takePassword();
  for (const setting of settings.values()) {
    setting.chosen = texts.has(setting.view.id);
    if (!hasFields(setting)) continue;
    setting.finding = undefined;
    if (setting.drive) fillDrive(setting.drive, opened.drive);
    else setting.field.value = texts.get(setting.view.id) ?? "";
  }
  remark = "";
  const notes = opened.notes;
  const looks = [...byId("look").options].map(({ value }) => value);
  if (looks.includes(opened.look)) showLook(opened.look);
  else if (opened.look) notes.push("Vzhľad okna z profilu táto verzia nemá.");
  showTheme({ den: "light", noc: "dark" }[opened.theme]);
  if (opened.diary !== null) byId("diary").checked = opened.diary;
  if (opened.updates === false) byId("updates").checked = false;
  use(profile);
  // Názov počítača ostane v profile iba vtedy, keď ho tam človek už raz chcel.
  byId("profile-with-name").checked = wanted().some(({ view }) => view.field?.unique);
  offerName();
  const amount = count(texts.size, "voľba", "voľby", "volieb");
  tell([`Načítaný profil „${profile.name}“: ${amount}.`, ...notes].join(" "), notes.length);
  await inspect([...settings.keys()]);
  return true;
}

async function saveProfile(target, replace) {
  if (busy) return;
  // Sieťový disk posúdi program sám: do profilu patrí aj bez hesla.
  const wrong = [...settings.values()].filter((setting) => setting.field && isWrong(setting));
  if (wrong.length) return tell(`Najprv oprav alebo vymaž pole: ${wrong.map(({ view }) => view.name).join(", ")}.`);
  const theme = { light: "den", dark: "noc" }[document.documentElement.dataset.theme] ?? null;
  const choices = wanted().map(choiceOf);
  const draft = {
    ...target,
    look: byId("look").value,
    theme,
    choices,
    drive: addressOf(choices),
    unique: byId("profile-with-name").checked,
    replace,
  };
  let reply;
  try {
    reply = await invoke("save_profile", { draft });
  } catch (error) {
    return tell(`${error}`);
  }
  if (reply.type === "exists") {
    const question = `Profil „${target.name}“ už je. Prepísať ho?`;
    return ask(question, "Prepísať", () => saveProfile(target, true));
  }
  if (reply.type === "elsewhere") {
    const question = `Vedľa programu sa zapisovať nedá (${reply.reason}). Uložiť profil do tvojho konta?`;
    return ask(question, "Uložiť do konta", () => saveProfile({ ...target, shelf: "account" }, false));
  }
  use(target);
  await listProfiles();
  tell([`Profil „${target.name}“ je uložený.`, ...reply.notes].join(" "));
}

/** Po otvorení okna: načíta Zora.json vedľa programu, ak tam je, a zistí stav volieb. */
async function startProfile() {
  kept = picture();
  await listProfiles();
  const own = ({ shelf, name }) => shelf === "program" && name.toLowerCase() === "zora";
  const first = known.find(own);
  if (!first || !(await loadProfile(first))) await inspect([...settings.keys()]);
}

byId("profiles").addEventListener("beforetoggle", ({ newState }) => {
  if (newState !== "open") return tell("");
  offerName();
  listProfiles();
});

byId("profile-load").addEventListener("click", () => {
  const profile = known[byId("profile-list").selectedIndex];
  if (busy || !profile) return;
  if (picture() === kept) return loadProfile(profile);
  ask("Výber sa zmenil a nie je uložený. Načítaním profilu ho stratíš.", "Načítať aj tak", () =>
    loadProfile(profile),
  );
});

byId("profile-save").addEventListener("click", () => saveProfile(current, false));

byId("profile-save-as").addEventListener("click", () => {
  byId("profile-name").value = current.name;
  const act = () => saveProfile({ shelf: "program", name: byId("profile-name").value.trim() }, false);
  ask("Pod akým názvom?", "Uložiť profil", act, true);
});

byId("profile-yes").addEventListener("click", () => agreed());
byId("profile-no").addEventListener("click", () => tell(""));
byId("profile-name").addEventListener("keydown", (event) => {
  if (event.key === "Enter" && !event.repeat) agreed();
});

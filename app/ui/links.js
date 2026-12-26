"use strict";

// Zoznam odkazov pod voľbou a tlačidlá na predvolený prehliadač. Či sú adresy dobré a čo o prehliadačoch
// vie Windows, posúdi program (crates/zora-core/src/browsers.rs). Spoločné funkcie sú v main.js.

const FOLDER = "Moje odkazy";

/** Adresa bez začiatku ho dostane od programu: ľudia ju píšu tak, ako ju vidia v prehliadači. */
const complete = (text, scheme) => (!text || /^[a-z]+:/i.test(text) ? text : scheme + text);
/** Server z adresy, náhradný názov odkazu. */
const serverOf = (address) => address.replace(/^[a-z]+:\/\/(www\.)?/i, "").split(/[/?#]/)[0];

/** Odkazy z textu: na riadku je adresa a pred ňou alebo za ňou môže byť názov. */
function linksFrom(text, scheme) {
  const pattern = /(?:[a-z]+:\/\/|www\.)[^\s"<>]+/gi;
  const edges = /^[\s"<>()–|:;,-]+|[\s"<>()–|:;,-]+$/g;
  return text.split(/[\r\n]+/).flatMap((line) => {
    const whole = line.trim();
    const found = whole.match(pattern) ?? (/^[^\s.]+(\.[^\s.]+)+$/.test(whole) ? [whole] : []);
    const name = found.reduce((rest, one) => rest.replace(one, " "), whole).replace(edges, "");
    return found.map((one) => {
      const address = complete(one.replace(/[.,;)]+$/, ""), scheme);
      const own = found.length === 1 && name ? name : serverOf(address);
      return { nazov: [...own].slice(0, 80).join(""), adresa: address };
    });
  });
}

function textInput(label, placeholder) {
  const made = element("input");
  made.type = "text";
  made.autocomplete = "off";
  made.spellcheck = false;
  made.placeholder = placeholder;
  made.setAttribute("aria-label", label);
  return made;
}

function quietButton(text, act) {
  const made = element("button", "quiet", text);
  made.type = "button";
  made.addEventListener("click", act);
  return made;
}

/**
 * Polia so zoznamom odkazov. Pre zvyšok stránky je to jedno pole, ktorého `value` je celý zoznam v tej
 * istej podobe ako v profile; bez odkazov je prázdny.
 */
function linksField({ scheme }, changed, help) {
  const folder = textInput("Názov priečinka", FOLDER);
  const list = element("div", "rows");
  const replace = element("input");
  replace.type = "checkbox";
  const foreign = element("label", "tick", replace, "Nahradiť aj to, čo tam dal niekto iný");
  const many = element("textarea");
  many.rows = 4;
  many.setAttribute("aria-label", "Odkazy, každý na vlastnom riadku");
  many.placeholder = "Počasie www.example.com/pocasie\nwww.example.org";
  const adding = element("div", "many", many, quietButton("Pridať do zoznamu", () => {
    const text = many.value;
    many.value = "";
    adding.hidden = true;
    insert(text);
  }));
  const more = quietButton("Vložiť viac naraz", () => {
    adding.hidden = !adding.hidden;
    more.setAttribute("aria-expanded", !adding.hidden);
    if (!adding.hidden) many.focus();
  });
  more.setAttribute("aria-expanded", "false");
  const add = quietButton("Pridať odkaz", () => addRow().name.focus());
  const label = element("label", "folder", element("span", "", "Názov priečinka"), folder);
  const editor = element("div", "links", label, list, element("div", "line", add, more), adding, foreign);
  let rows = [];

  const isFilled = ({ name, address }) => !!(name.value.trim() || address.value.trim());

  function addRow(link) {
    const name = textInput("", "Názov");
    const address = textInput("", scheme);
    address.inputMode = "url";
    name.value = link?.nazov ?? "";
    address.value = link?.adresa ?? "";
    const remove = quietButton("×", () => {
      const index = rows.indexOf(row);
      rows.splice(index, 1);
      row.line.remove();
      if (!rows.length) addRow();
      number();
      (rows[index] ?? rows.at(-1)).name.focus();
      changed();
    });
    const row = { name, address, remove, line: element("div", "link", name, address, remove) };
    row.line.setAttribute("role", "group");
    address.addEventListener("change", () => {
      address.value = complete(address.value.trim(), scheme);
    });
    // Do jedného riadka sa viac adries nezmestí, rozdelia sa do vlastných.
    row.line.addEventListener("paste", (event) => {
      const text = event.clipboardData.getData("text/plain").trim();
      if (!/[\r\n]/.test(text)) return;
      event.preventDefault();
      insert(text);
    });
    rows.push(row);
    list.append(row.line);
    number();
    return row;
  }

  function number() {
    rows.forEach(({ name, address, remove, line }, index) => {
      line.setAttribute("aria-label", `Odkaz ${index + 1}`);
      name.setAttribute("aria-label", `Názov odkazu ${index + 1}`);
      address.setAttribute("aria-label", `Adresa odkazu ${index + 1}`);
      remove.setAttribute("aria-label", `Odstrániť odkaz ${index + 1}`);
    });
  }

  /** Pridá odkazy z textu za tie, ktoré už v zozname sú. */
  function insert(text) {
    const found = linksFrom(text, scheme);
    keep(rows.filter(isFilled));
    found.forEach(addRow);
    if (!rows.length) addRow();
    changed();
    remark = found.length
      ? `Pridané: ${count(found.length, "odkaz", "odkazy", "odkazov")}.`
      : "V texte nie je žiadna adresa.";
    refresh();
    rows.at(-1).name.focus();
  }

  function keep(kept) {
    rows = kept;
    list.replaceChildren(...rows.map(({ line }) => line));
  }

  keep([]);
  addRow();
  adding.hidden = foreign.hidden = true;
  editor.addEventListener("input", ({ target }) => target !== many && changed());

  return {
    editor,
    focus: () => rows[0].name.focus(),
    get value() {
      const zoznam = rows.filter(isFilled).map(({ name, address }) => ({
        nazov: name.value.trim(),
        adresa: complete(address.value.trim(), scheme),
      }));
      if (!zoznam.length) return "";
      const priecinok = folder.value.trim() || FOLDER;
      return JSON.stringify({ priecinok, zoznam, ...(replace.checked && { nahradit: true }) });
    },
    set value(text) {
      const { priecinok, zoznam = [], nahradit = false } = text ? JSON.parse(text) : {};
      folder.value = priecinok ?? "";
      replace.checked = nahradit;
      keep([]);
      zoznam.forEach(addRow);
      if (!rows.length) addRow();
    },
    /** Ukáže posudok programu: ktorý odkaz je zlý a či niečo ostáva tak, ako to určil niekto iný. */
    show({ wrong_link: wrong, left_out: left, kind }) {
      rows.filter(isFilled).forEach(({ line }, index) => {
        for (const input of line.querySelectorAll("input")) input.setAttribute("aria-invalid", index === wrong);
      });
      for (const input of editor.querySelectorAll("input")) input.setAttribute("aria-describedby", help.id);
      foreign.hidden = !replace.checked && !left.length && kind !== "not-applicable";
    },
  };
}

/** Predvolený prehliadač nesmie zmeniť žiadny program, ZORA iba otvorí správne miesto. */
function defaultBrowser() {
  const say = (text) => {
    problem = text;
    refresh();
  };
  const buttons = ["Chrome", "Edge", "Firefox"].map((name) => {
    const open = quietButton(name, () => openPlace(`default-${name.toLowerCase()}`, say));
    open.setAttribute("aria-label", `${name} ako predvolený prehliadač, otvorí Nastavenia`);
    return open;
  });
  const [chrome, edge, firefox] = buttons;
  const text = "Predvolený prehliadač smieš zmeniť iba ty. Otvor Nastavenia pre ";
  const then = " a klikni v nich na prvé tlačidlo hore.";
  // Čiarka nesmie ostať sama na začiatku riadka.
  const sentence = element("p", "browsers", text, element("span", "", chrome, ","), " ", edge, " alebo ", firefox, then);
  return element("li", "part", sentence);
}

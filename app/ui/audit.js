"use strict";

// Návrh pre tento počítač: program ho preskúma a povie, čo nastaviť, čo urobiť mimo ZORY a čo nie, vždy
// aj s dôvodom (zora-core/src/audit.rs). „Použiť návrh“ zmení iba zaškrtnutie. Spoločné funkcie sú
// v main.js, porovnanie neuloženého výberu v profile.js.

/** Posledný návrh; pri každom otvorení je čerstvý. */
let audit;

const PLACES = {
  "optional-updates": "Otvoriť voliteľné aktualizácie",
  storage: "Otvoriť úložisko",
  "startup-apps": "Ukázať programy po štarte",
};

const proposal = () => audit.proposals[byId("audit-template").value];

function tellAudit(text) {
  byId("audit-text").textContent = text;
}

/** Jedna časť návrhu. Každá rada je veta: čo, „lebo“ a prečo. */
function adviceList(title, list) {
  if (!list.length) return [];
  const items = list.map(({ what, why, page }) => {
    const item = element("li", "", element("strong", "", what), `, lebo ${ended(why)}`);
    if (!page) return item;
    const open = element("button", "link", PLACES[page]);
    open.type = "button";
    // Programy po štarte vie ZORA vypnúť sama; Nastavenia sú, iba keď ich zistiť nevie.
    open.addEventListener("click", () => (page === "startup-apps" && showStartup()) || openPlace(page));
    item.append(" ", open);
    return item;
  });
  return [element("h3", "", title), element("ul", "", ...items)];
}

async function openPlace(page, say = tellAudit) {
  try {
    await invoke("open_settings", { page });
  } catch (error) {
    say(`Nastavenia sa neotvorili. ${ended(`${error}`)} Otvor ich cez ponuku Štart.`);
  }
}

function drawProposal() {
  const chosen = proposal();
  byId("audit-ask").hidden = true;
  byId("audit-use").hidden = !chosen;
  byId("audit-about").textContent = chosen?.description ?? "";
  const done = chosen?.done ? [element("p", "", `Zo šablóny už platí: ${chosen.done}.`)] : [];
  byId("audit-advice").replaceChildren(
    ...adviceList("Urob sám", audit.advice),
    ...adviceList("Navrhujem nastaviť", chosen?.set ?? []),
    ...done,
    ...adviceList("Nenavrhujem", chosen?.leave ?? []),
  );
  byId("audit-list").scrollTop = 0;
}

function drawAudit() {
  tellAudit(audit.summary);
  const best = audit.proposals.findIndex(({ recommended }) => recommended);
  const options = audit.proposals.map(
    ({ name }, index) => new Option(index === best ? `${name} – odporúčaná` : name, index),
  );
  // Bez odporúčania si šablónu musí vybrať človek.
  if (best < 0) options.unshift(new Option("Vyber šablónu…", ""));
  byId("audit-template").replaceChildren(...options);
  byId("audit-template").value = best < 0 ? "" : best;
  const rows = audit.rows.flatMap(([name, value]) => [element("dt", "", name), element("dd", "", value)]);
  byId("audit-rows").replaceChildren(...rows);
  drawProposal();
}

/** Zaškrtne presne to, čo návrh. Programy nechá tak a voľby s poľami tiež, aj s tým, čo je v nich napísané. */
function useProposal() {
  const { name, picks } = proposal();
  for (const [id, take] of picks) settings.get(id).chosen = take;
  kept = picture();
  remark = `Výber je podľa šablóny „${name}“.`;
  byId("audit").hidePopover();
  refresh();
}

byId("audit").addEventListener("beforetoggle", async ({ newState }) => {
  if (newState !== "open") return;
  tellAudit("Zisťuje sa, čo je to za počítač…");
  byId("audit-body").hidden = true;
  try {
    audit = await invoke("audit");
    drawAudit();
    byId("audit-body").hidden = false;
    await loadComparison();
  } catch (error) {
    tellAudit(`Počítač sa nepodarilo preskúmať. ${error}`);
  }
});

byId("audit-template").addEventListener("change", drawProposal);

byId("audit-use").addEventListener("click", () => {
  if (busy) return;
  if (picture() === kept) return useProposal();
  byId("audit-ask").hidden = false;
  byId("audit-no").focus();
});

byId("audit-yes").addEventListener("click", useProposal);
byId("audit-no").addEventListener("click", () => {
  byId("audit-ask").hidden = true;
  byId("audit-use").focus();
});

"use strict";

// Upratovanie Windows: predinštalované aplikácie, ktoré vie ZORA odobrať prihlásenému kontu a zase
// vrátiť. V zozname volieb sú samostatnou skupinou a vopred nie sú zaškrtnuté nikdy. O tom, čo sa vráti,
// rozhoduje záznam konta, nie stránka. Texty pripraví program (app/src/apps.rs), spoločné funkcie sú
// v main.js.

/** Úvod skupiny a tlačidlo, ktoré vráti, čo ZORA odobrala. */
function addCleanup({ section }, intro) {
  const text = element("p", "intro", intro);
  section.querySelector(".heading").after(text);
  const restore = element("button", "remove quiet", "Vrátiť aplikácie");
  restore.type = "button";
  restore.addEventListener("click", () =>
    askPlan("removed", "Naozaj vrátiť aplikácie?", ["Teraz", "Po vrátení"], "confirm-restore"),
  );
  section.append(restore);
}

const isApp = ({ group }) => !!group.cleanup;

/** Riadok náhľadu a potvrdenia; pri aplikácii povie aj to, čo človek stratí. */
const rowOf = (setting) => {
  const { finding, view } = setting;
  if (!isApp(setting) || finding.kind !== "change") return finding;
  return { ...finding, notes: [view.side_effect, ...finding.notes] };
};

/** Údaje aplikácií sa vrátiť nedajú, preto to pri potvrdení nesmie zapadnúť medzi ostatné vety. */
function cleanupWarning(changed) {
  const names = changed.filter(isApp).map(({ view }) => view.name);
  if (!names.length || accountProblem) return "";
  const verb = plural.select(names.length) === "few" ? "Odoberú" : "Odoberie";
  const amount = count(names.length, "aplikácia", "aplikácie", "aplikácií");
  const have = names.length > 1 ? "majú" : "má";
  return `Pozor! ${verb} sa ${amount} aj s údajmi, ktoré ${have} v tvojom konte: ${names.join(", ")}. Údaje sa už vrátiť nedajú.`;
}

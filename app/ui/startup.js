"use strict";

// Programy po štarte: skupiny s položkami, ktoré program našiel v tomto počítači (app/src/startup.rs).
// Zaškrtnutá položka sa vypne, ďalej je to voľba ako každá iná. Spoločné funkcie sú v main.js.

const isStartup = ({ view }) => view.suggested !== null;

/** Pridá skupiny za ostatné. Keď sa programy zistiť nedajú, okno je bez nich. */
async function loadStartup() {
  let found;
  try {
    found = await invoke("startup_programs");
  } catch {
    return;
  }
  if (!found.groups.length) return;
  for (const group of found.groups) {
    addGroup(group);
    // Inde zaškrtnutie niečo zapne, tu program vypne; treba to povedať skôr než zoznam.
    groups.at(-1).section.children[0].after(element("p", "hint", found.hint));
  }
  const open = element("button", "quiet", "Otvoriť Nastavenia");
  open.type = "button";
  open.addEventListener("click", () =>
    openPlace("startup-apps", (text) => {
      problem = text;
      refresh();
    }),
  );
  const notes = found.notes.map((text) => element("p", "", text));
  groups.at(-1).section.append(element("div", "more", ...notes, open));
}

/** Otvorí v zozname prvý program po štarte. Vráti, či nejaký je. */
function showStartup() {
  const first = [...settings.values()].find(isStartup);
  if (!first) return false;
  byId("audit").hidePopover();
  pick(first);
  first.box.focus();
  return true;
}

/**
 * Čo Windows hovorí o podpise. Overenie prečíta celý súbor, preto až pri vybranom programe a iba raz.
 */
function signatureOf(setting) {
  const value = element("dd", "", "overuje sa…");
  setting.signature ??= invoke("signature", { item: setting.view.id }).catch(() => "nedá sa overiť");
  setting.signature.then((text) => {
    value.textContent = text;
  });
  return value;
}

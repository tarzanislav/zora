"use strict";

// Okno sa programu pýta iba na verziu; iný príkaz mu nie je povolený.
window.__TAURI__.core
  .invoke("app_info")
  .then((info) => {
    document.getElementById("version").textContent = info.version;
  })
  .catch(() => {
    document.getElementById("version").textContent = "sa nedá zistiť";
  });

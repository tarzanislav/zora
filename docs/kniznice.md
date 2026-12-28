# Knižnice

Čo sa dá rozumne napísať vlastnými silami, píšeme sami. Hotovú knižnicu použijeme iba tam, kde by vlastný kód bol horší alebo nebezpečnejší. Každá má voľnú licenciu a presnú verziu v `Cargo.lock`; stráži to `cargo-deny` podľa `deny.toml`.

## Priame knižnice

| Knižnica | Kde | Načo je | Licencia | Prečo nie vlastný kód |
|---|---|---|---|---|
| `tauri` | `app` | okno programu cez WebView2, ktorý je súčasťou Windows 11 | MIT alebo Apache-2.0 | Okno, spojenie so stránkou a jej uzavretie do prísnych pravidiel je rozsiahly kód citlivý na bezpečnosť. |
| `tauri-build` | `app`, iba pri zostavení | oprávnenia okna, ikona a údaje o súbore `Zora.exe` | MIT alebo Apache-2.0 | Patrí k `tauri`, bez nej sa okno nezostaví. |
| `serde` | `zora-core`, `zora-helper`, `zora-update`, `zora-watch`, `app` | prevod údajov na typy; neznáme pole je chyba | MIT alebo Apache-2.0 | Bežný základ v Ruste, `tauri` ju používa tiež, takže nič nepribudne. |
| `serde_json` | `zora-core`, `zora-helper`, `zora-update`, `zora-watch`, `app` iba v skúškach | čítanie katalógu, záznamu vrátenia, podpísaného zoznamu verzií, pamäte o nových verziách, snímky Dohľadu a správ medzi oknom a skrytou časťou vo formáte JSON | MIT alebo Apache-2.0 | Vlastné čítanie JSON by bolo ďalšie miesto na chyby; aj túto používa `tauri`. |
| `windows-sys` | `zora-win`, iba vo Windows | opis funkcií a konštánt Windows od Microsoftu | MIT alebo Apache-2.0 | Ručne prepísané podpisy funkcií a štruktúry sú častý zdroj nebezpečných chýb. Knižnica nemá vlastnú logiku a v rovnakej verzii ju používa aj `tauri`. |
| `windows` | `zora-win`, iba vo Windows a iba moduly `packages.rs`, `wmi.rs`, `package.rs` a `watch/tasks.rs` | odobratie a vrátenie predinštalovaných aplikácií (`PackageManager`), stav ochrany systému a súčastí Windows (WMI), podpis balíka MSI (Structured Storage), zoznam naplánovaných úloh (Plánovač úloh) | MIT alebo Apache-2.0 | Windows na to má iba rozhrania Windows Runtime a COM, ktoré `windows-sys` nemá. Vlastný opis ich tabuliek volaní by bol zdrojom nebezpečných chýb a druhou možnosťou je spúšťať PowerShell. Od Microsoftu, v rovnakej verzii ju používa aj `tauri`, takže nič nepribudne; zapnuté sú iba časti, ktoré tieto moduly potrebujú. |

Ostatné knižnice v `Cargo.lock` si priniesli tieto.

## Čo je vlastné

- kontrola súkromia vrátane hľadania adries, ciest a hesiel (bez knižnice na regulárne výrazy);
- čítanie formátu PE pri kontrole `Zora.exe`;
- overenie katalógu a zoznamu programov;
- formát podpísaného zoznamu a rozhodovanie, či sa prijme; samotný odtlačok SHA-256 a podpis ECDSA počíta Windows (CNG), vlastná kryptografia v programe nie je. Druhý, vlastný výpočet podpisu má iba skript `nastroje/over-vydanie.ps1`, aby overenie nezáviselo od jediného kódu;
- sťahovanie, odtlačky a inštalácia programov nad funkciami Windows (WinHTTP, CNG, úlohy a plochy);
- rozhodovanie o podpísanom balíku Chrome; samotný podpis a databázu balíka číta Windows (WinTrust, Windows Installer);
- spojenie okna so skrytou časťou, ich reč a posudzovanie práv priečinkov;
- Dohľad: čo znamenajú udalosti Windows, snímky, ich porovnanie a pôvod zmien;
- všetko okolo volaní Windows: práva, čakanie, preklad chýb a zatváranie toho, čo sa otvorilo;
- ikona a skript, ktorý ju kreslí.

## Nová knižnica

Pridaj ju do `Cargo.toml` v koreni a do tabuľky vyššie. Ak má licenciu mimo zoznamu v `deny.toml`, najprv treba rozhodnutie; výnimka bez dôvodu sa neprijíma.

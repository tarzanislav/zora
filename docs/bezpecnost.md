# Model hrozieb

Čo ZORA chráni, pred kým, ako a čo ochrániť nevie. Chybu nahlás podľa [SECURITY.md](../SECURITY.md).

## Ako je program rozdelený

`Zora.exe` je jeden súbor, ktorý sa vie spustiť dvakrát:

- **Okno** beží s právami prihláseného konta. Zisťuje stav, ukazuje a mení iba nastavenia konta.
- **Skrytá časť** je ten istý súbor spustený cez UAC so skrytým parametrom. Nemá okno, vykoná jednu žiadosť, zmení iba nastavenia počítača a skončí. Spúšťa sa iba vtedy, keď naozaj je čo meniť.

Záznamy na vrátenie sú tiež dva: konto má svoj v `%LOCALAPPDATA%\Zora`, počítač v registri v `HKLM\SOFTWARE\Zora`, kam zapisujú iba správcovia a čítať môže každý.

Spája ich pomenovaný kanál. Okno pošle označenia volieb, skrytá časť vracia priebeh a výsledky.

## Čo chránime

1. **Práva správcu:** ZORA nesmie byť cestou, ako ich získa program alebo konto, ktoré ich nemá.
2. **Nastavenia počítača:** zmeniť sa smie iba to, čo je v zabudovanom katalógu, a iba na hodnotu z katalógu alebo späť na pôvodnú.
3. **Záznam na vrátenie:** nikto bez práv správcu nesmie určiť, čo skrytá časť vráti.
4. **Nastavenia konta:** patria tomu, kto pri počítači sedí, nie správcovi, ktorý iba potvrdil UAC.

## Pred kým a ako

| Kto a čo skúsi | Čo tomu bráni |
|---|---|
| Podstrčí knižnicu vedľa `Zora.exe` na USB kľúči alebo v zdieľanom priečinku | Knižnice sa hľadajú iba v `System32`: pri štarte to určuje hlavička súboru, potom prvý riadok programu. Hlavička však neplatí pre knižnice, ktoré si pýtajú až systémové knižnice. Pri štarte sa preto načítajú iba tie, ktoré Windows vždy berie zo systému (KnownDLLs), ostatné až pri prvom použití; stráži to `cargo xtask verify-exe`. Pracovný priečinok je tiež systémový. |
| Položí vedľa programu priečinok `Zora.exe.local` s podvrhnutou zostavou Windows (`comctl32`) | Skrytá časť zo zostáv Windows nič nenačíta. Na skúšaných Windows 11 (zostavy 26100 a 26200) sa takto podvrhnúť nedala, staršie overené nie sú, preto program pri takom priečinku pre istotu odmietne štart. |
| Vymení `Zora.exe`, kým človek číta otázku UAC | Okno drží súbor od svojho štartu až do konca otvorený, takže sa nedá prepísať, zmazať ani premenovať. |
| Vydáva sa za skrytú časť | Kanál má náhodný názov (256 bitov), jedinú inštanciu, prístup iba pre konto okna, Administrators a SYSTEM a nepripustí nikoho z iného počítača. Okno prijme iba proces, ktorý samo spustilo; iného odpojí. |
| Vydáva sa za okno | Skrytá časť hovorí iba s procesom, ktorý ju spustil, a pripája sa tak, že druhá strana nemôže konať v jej mene. Z akého súboru okno beží, sa neoveruje: program pod tým istým kontom môže ovládnuť aj pravé okno, takže by to nič nedokázalo. Bráni sa riadok nižšie. |
| Ovládne okno alebo hovorí jeho rečou | Skrytá časť prijme iba „nastav tieto označenia“ a „vráť posledné zmeny počítača“, a to raz za jedno potvrdenie UAC. Označenia hľadá vo vlastnom katalógu medzi voľbami počítača. Cestu, príkaz, hodnotu ani záznam prijať nevie. Neznáma, poškodená alebo pridlhá správa spojenie ukončí. |
| Podvrhne, zmení alebo vopred zablokuje záznam počítača | Do `HKLM\SOFTWARE` bežné konto nezapíše a nič v ňom nevytvorí. Záznam iného druhu, poškodený alebo pridlhý sa odmietne s dôvodom. Bez uloženého záznamu sa nič nezmení. Dve ZORY naraz nikdy nedostanú ten istý záznam. |
| Zmení premenné prostredia konta | Skrytá časť ich nepoužíva: register, systémový priečinok ani knižnice od nich nezávisia. |
| Dostane do záznamu cudziu hodnotu | Miesto zápisu sa berie z katalógu, zo záznamu iba pôvodná hodnota prípustného typu a tvaru. |
| Počká, kým niekto zvolí „Spustiť ako správca“ | `Zora.exe` vtedy okno neotvorí a systémovým okienkom vysvetlí, že stačí dvojklik. WebView2 by si totiž dal nastavením konta určiť, odkiaľ načíta prehliadač. Voľby konta sa so zvýšenými právami nemenia nikdy, konto si v registri a priečinkoch môže nastražiť odkaz. |
| Nechá druhú stranu čakať | Každé čakanie má časový limit. Keď okno zmizne, skrytá časť nezačne ďalšiu voľbu a skončí. |

Okno má iba dva príkazy: vypýtať si zoznam volieb a zistiť ich stav. Oba len čítajú; označenia volieb z okna sa hľadajú v katalógu a neznáme alebo opakované sa odmietnu. Stránka okna je celá v programe, nemá prístup na sieť a údaje vkladá iba ako text.

Volania Windows sú iba v `crates/zora-win`, všade inde je `unsafe` zakázané.

## Čo ZORA ochrániť nevie

- **Program, ktorý už beží pod kontom používateľa.** Môže zmeniť, čo okno ukazuje, alebo spustiť pravú ZORU a poslať skrytej časti vlastnú žiadosť. Človek uvidí bežnú otázku UAC pre ZORU. Ak ju potvrdí, takýto program dosiahne nanajvýš to, že sa vykonajú voľby počítača z katalógu alebo sa vrátia posledné zmeny. Preto do katalógu nepatrí nič, čo by sa takto dalo zneužiť na získanie práv.
- **Vymenený súbor ešte pred spustením.** Kto môže zapisovať do priečinka s programom, môže doň dať iný `Zora.exe`. ZORA na taký priečinok upozorní, podvrhnutý program však neupozorní na nič. Kým nie je vydanie podpísané, UAC ukazuje neznámeho vydavateľa a pomôže iba porovnať SHA-256.
- **Správcu počítača** a kohokoľvek, kto jeho práva už má. Patrí sem aj konto, ktoré ich má stále (vypnuté UAC, vstavaný správca): okno sa mu otvorí s nimi a program pod tým istým kontom ho môže ovládnuť.
- **Iné konto s právami počas toho istého času.** „Posledné zmeny počítača“ sú spoločné: ak medzitým nastavil počítač niekto iný, vráti sa jeho beh. Pred vrátením to vidno.

## Ako sa to skúša

- Na každom systéme: reč medzi časťami (hranice dĺžky, skrátené, cudzie a náhodné správy), odmietnuté označenia, rozdelenie a spojenie výsledkov, odmietnuté UAC, pád skrytej časti uprostred, súbežné behy, posudzovanie práv priečinka.
- Na jednorazovom Windows: kanál, držanie súboru a záznamy v registri (`crates/zora-win/src/tests.rs` a `tests/`) a celá cesta aj s útokmi z tabuľky (`crates/zora-cli/tests/skryta-cast.ps1`). Že okno počítač nemení, kontroluje `app/tests/okno.ps1`.

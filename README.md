# ZORA

Program na jednorazové nastavenie počítača s Windows 11: vyberieš, čo chceš zmeniť, ZORA to nastaví a overí.

> **Vo vývoji, iba na skúšanie.** ZORA už voľby naozaj nastaví, overí a vie ich vrátiť. Skúšaj ju zatiaľ len na testovacom počítači. Žiadna verzia ešte nevyšla.

## Ako sa používa

1. Skopíruj `Zora.exe` do vlastného priečinka a spusti ho dvojklikom, nie ako správca.
2. Vyber voľby. „Návrh pre tento počítač“ ho preskúma a povie, čo na ňom nastaviť, čo urobiť mimo ZORY a čo nie, vždy aj prečo; výber podľa šablóny pre slabý, kancelársky alebo výkonný počítač použije na jedno kliknutie a nič pritom nenastaví. Pracovnú skupinu, názov počítača a disku aj údaje k sieťovému disku napíš do polí pri nich; prázdne pole nič nemení. Programy, ktoré sa po prihlásení spúšťajú samy, sú na konci zoznamu, každý s radou; zaškrtnutý sa už sám nespustí. Pri voľbe, ktorú Microsoft neopisuje, je v popise „Nezdokumentované“. „Iba ukáž“ vypíše, čo by sa zmenilo, a nič nemení.
3. „Spustiť vybrané“ ukáže zmeny a opýta sa. Ak treba meniť počítač, na povolenie sa opýta aj Windows.
4. V skupine Programy vyber, čo sa má nainštalovať; na čo si pri programe dať pozor, je v jeho popise. ZORA súbory najprv stiahne a overí; po povolení Windows ukáže malé okienko so zoznamom, ten potvrď tiež. Programy, ktoré pridala, odinštaluje tlačidlo pod ich zoznamom.
5. Skupina Upratovanie Windows odoberie z tvojho konta predinštalované hry a aplikácie aj s ich údajmi; samotné aplikácie vráti tlačidlo pod nimi, bez internetu.
6. V súhrne je, ako každá voľba dopadla a kde je záznam. Ak treba reštart, ponúkne ho. „Pred a po“ ukáže v číslach, čo sa na počítači naozaj zmenilo; posledné porovnanie ostáva v „Návrhu pre tento počítač“ a po reštarte sa doplní. „Vrátiť zmeny“ vráti posledný beh.
7. „Profil“ uloží výber do súboru vedľa programu. `Zora.json` sa pri ďalšom spustení načíta sám, ostatné profily sú v zozname. Načítanie zmení iba výber. Heslo k sieťovému disku v profile nikdy nie je, po načítaní ho dopíš.

## Viac počítačov

1. Na jednom počítači vyber voľby a ulož profil, napríklad `Zora`. Názov počítača doň nedávaj, každý počítač musí mať iný. Bez otázok sa nastaví iba z profilu, ktorý sa volá rovnako, napríklad `PC-01.json`. Ako profil vyzerá, ukazuje [`Zora.priklad.json`](Zora.priklad.json).
2. `Zora.exe` a `Zora.json` daj spolu na USB kľúč alebo do zdieľaného priečinka, kam bežné kontá nemôžu zapisovať.
3. Na každom počítači spusti:

```
start /wait "" Zora.exe --iba-ukaz Zora
start /wait "" Zora.exe --bez-otazok Zora
echo %ERRORLEVEL%
```

Prvý príkaz iba napíše do záznamu, čo by sa zmenilo. Druhý to nastaví bez okna. V PowerShelli použi `(Start-Process .\Zora.exe '--bez-otazok Zora' -Wait -PassThru).ExitCode`; názov s medzerou patrí do úvodzoviek.

| Ako je spustená | Čo nastaví |
|---|---|
| bežne pod prihláseným kontom | konto aj počítač; na počítač sa raz opýta Windows |
| s právami správcu alebo pod kontom SYSTEM, napríklad hromadnou správou alebo zo `SetupComplete.cmd` pri inštalácii Windows | iba počítač, bez otázky; voľby konta vynechá, aj vstavanému správcovi a pri vypnutom UAC |

| Kód | Význam |
|---|---|
| 0 | platí všetko z profilu |
| 1 | práca sa nezačala alebo nedobehla, napríklad práve pracuje iné okno ZORY |
| 2 | platí iba časť; pri `--iba-ukaz` je čo meniť |
| 3 | nepodarilo sa nič |
| 4 | zlý profil alebo zlé zadanie, nič sa nezmenilo |
| 5 | voľby počítača sa vynechali, chýbali práva správcu |
| 6 | počítač je hotový, voľby konta sa vynechali, lebo ZORA bežala s právami správcu |

Pod prihláseným kontom je záznam v priečinku `logy` vedľa programu, ak sa tam dá zapisovať, a v `%LOCALAPPDATA%\Zora`. S právami správcu ZORA do týchto priečinkov nezapisuje, výsledok posledného behu ukáže `reg query HKLM\SOFTWARE\Zora /v PoslednyBeh`.

Beh vrátiš na danom počítači v okne cez „Vrátiť zmeny“, aj ten s právami správcu. Sieťový disk sa bez otázok nepripája a počítač sa bez otázok nereštartuje nikdy, záznam iba povie, že to treba.

## Keď niečo nefunguje

1. V okne otvor „Nastavenia“ (koliesko hore), napíš, čo sa stalo, a stlač „Vytvoriť správu“. Vznikne jeden súbor `sprava-<počítač>-<dátum>.txt` v priečinku `logy` vedľa programu, alebo v `%LOCALAPPDATA%\Zora`, keď sa vedľa programu zapisovať nedá. Obsah si vieš najprv prezrieť. ZORA ho nikam neposiela, pošli ho vývojárovi sám.
2. Keď sa okno neotvorí alebo ostane prázdne, stlač Win + R a napíš cestu k programu, medzeru a `--sprava`, teda `<cesta>\Zora.exe --sprava`. Správa vznikne bez okna a okienko povie, kde je.
3. Keď nejde ani to, pošli celý priečinok `logy`.

Vývojová verzia má navyše Dohľad: kým ZORA beží, zapisuje do súboru `dohlad-…` v tom istom priečinku, čo sa deje vo Windows a čo z toho je od ZORY. Iba číta, beží bez práv správcu a vo vydanej verzii nie je.

ZORA si píše podrobný denník: čo si v okne stlačil, čo robila ona, ako dlho a čo zlyhalo. Heslo, texty z polí, meno konta, názov počítača ani cesty v sieti v ňom nie sú. Uchová posledných 10 denníkov. V „Nastaveniach“ sa dá vypnúť aj zmazať; vypnutie sa uloží aj do profilu. Záznam o tom, čo ZORA na počítači zmenila, vzniká vždy.

## Čo má vedieť

- Jeden súbor `Zora.exe`, nič sa neinštaluje a po skončení nič nebeží na pozadí. Iba vo vývojovej verzii po zatvorení ešte niekoľko sekúnd dopisuje Dohľad.
- Každé nastavenie prejde štyrmi krokmi: **zisti → ukáž → nastav → over**. Pôvodný stav sa uloží, aby sa dal vrátiť.
- Okno beží bez práv správcu. Tie dostane iba skrytá časť, ktorá mení nastavenia počítača a prijíma len voľby zo zabudovaného katalógu, k niektorým z nich overený názov, odkazy alebo adresu, a programy po štarte, ktoré si v počítači sama nájde. Ako je to chránené, opisuje [model hrozieb](docs/bezpecnost.md).
- Voľby na jednom mieste: názvy, časové pásmo, napájanie, nepotrebné služby, súkromie a reklamy, Štart a panel úloh, plocha a Prieskumník, zvuky a klávesnica, prehliadače, aplikácie na pozadí a programy po štarte. Čo Microsoft sľubuje iba pre niektoré edície, to má napísané v popise alebo sa na ostatných ukáže ako „Netýka sa“.
- Každé nastavenie v katalógu uvádza vedľajší účinok a zdroj v dokumentácii výrobcu.
- Okno má tri vzhľady – Obzor, Svetlá v oknách a Dlaždice – na deň aj na noc. Celé sa dá ovládať klávesnicou.

Programy sa bez otázok neinštalujú. Aby ich každý počítač nesťahoval znova, daj ich súbory do priečinka `Zora-programy` vedľa `Zora.exe`; názov súboru je v popise programu v technických podrobnostiach. Zmenený súbor ZORA odmietne. Google Chrome nemá v zozname pevnú verziu: súbor od Google pomenuj `chrome-x64.msi` alebo `chrome-arm64.msi` a ZORA overí jeho podpis.

## Súkromie

ZORA nemá zbierať ani odosielať žiadne údaje. Heslo k sieťovému disku odovzdá iba Windowsu, ktorý sa ním prihlási k serveru a zapamätá si ho v Správcovi poverení. Do profilov, záznamov ani iných súborov ho neukladá; čo sa pritom zaručiť nedá, opisuje [model hrozieb](docs/bezpecnost.md). Na internet ide iba po program, ktorý si vyberieš, a to priamo k jeho vydavateľovi (pri Chrome sa Windows ešte opýta certifikačnej autority, či podpis platí), a najviac raz za deň zistiť, či na stránke projektu nie je nová podpísaná verzia ZORY; tú oznámi, na požiadanie stiahne a overí a v „Nastaveniach“ sa to dá vypnúť.

Do repozitára nepatria mená, adresy, názvy počítačov, heslá ani snímky obrazovky. Stráži to vlastná kontrola pri každej zmene.

## Nový program v zozname

1. Doplň ho do `catalog/programy.json`: časť zoznamu, presná verzia, adresa od vydavateľa, dĺžka, miesto na disku, SHA-256, tiché parametre s cieľom `{target}` a ako ho spoznať medzi nainštalovanými. Pri balíku MSI je to jeho kód (`ProductCode`) a kód spoločný pre všetky verzie (`UpgradeCode`), oba sú v balíku. Do „Na čo si dať pozor“ napíš službu, výnimku v bráne, príkaz po prihlásení aj to, keď súbor rozdávajú zrkadlá. Odtlačok porovnaj aj s iným zdrojom, napríklad so zoznamom wingetu. Zvýš číslo zoznamu (`number`): s nižším, než aké už v počítači bolo, ZORA nič nenainštaluje.
2. `cargo xtask catalog` overí tvar. Kontrola „Programy zo zoznamu“ na GitHube súbor stiahne, porovná odtlačok a podpis, nainštaluje ho, vypíše, čo v počítači zmenil, a odinštaluje. Na vetve `skuska/…` skúsi iba zmenené programy, celý zoznam raz týždenne alebo po ručnom spustení. `cargo xtask catalog` tiež upozorní, keď dátum overenia (`verified`) starne.
3. Bez pevného odtlačku smie byť iba Google Chrome, stráži to kód. Jeho pole `version` je najnižšia prijatá verzia: raz za čas ju zvýš, aby neprešla stará. Kontrola na GitHube povie, keď sa zmení podpisovateľ; stiahnutý balík overíš aj sám, `cargo xtask package <súbor>` (iba Windows).
4. Do zoznamu nepatrí program, ktorý pridáva ovládač, ponúka niečo navyše alebo sa nevie potichu nainštalovať pre všetky kontá do zvoleného priečinka.

## Licencia

ZORA je pod licenciou [Apache 2.0](LICENSE). Zrozumiteľne (platí text licencie, nie toto zhrnutie):

- Program môžeš zadarmo používať, kopírovať, meniť a šíriť, aj v práci a v podnikaní.
- Pri šírení prilož licenciu, zachovaj súbor `NOTICE` a označ súbory, ktoré si zmenil.
- **Bez záruky.** Program je poskytnutý taký, aký je. Autori nezodpovedajú za škody, ktoré jeho použitím vzniknú.
- Meno **ZORA** smú niesť iba nezmenené oficiálne verzie z tohto repozitára. Upravenú verziu vydaj pod iným menom; môžeš uviesť, že vychádza zo ZORY.

Použité knižnice sú v [docs/kniznice.md](docs/kniznice.md).

## Pre vývojárov

Treba Rust (verziu určuje `rust-toolchain.toml`) a vo Windows nástroje Visual Studio Build Tools pre C++. Node.js ani Tauri CLI netreba.

```
cargo build --release     zostaví target/release/Zora.exe
cargo test --workspace    skúšky
cargo xtask all           súkromie a katalóg
```

| Priečinok | Obsah |
|---|---|
| `catalog/` | katalóg nastavení, šablóny a zoznamy programov a aplikácií |
| `crates/zora-core` | jadro nezávislé od systému: katalóg, šablóny a návrh, porovnanie pred a po, plán zmien, vykonanie, záznam a vrátenie |
| `crates/zora-win` | jediné miesto s volaniami Windows |
| `crates/zora-sign` | dva podpisy vydania; moduly sú bez zmeny prevzaté z vlastného projektu |
| `crates/zora-signer` | `Zora-podpis.exe`, samostatný nástroj vlastníka na podpis vydania; `Zora.exe` ho nemá |
| `crates/zora-helper` | rozdelenie práce medzi okno a skrytú časť s právami správcu, ich reč, záznamy a inštalácia programov |
| `crates/zora-update` | zistenie a stiahnutie novej verzie (zatiaľ prázdne) |
| `crates/zora-watch` | Dohľad vývojovej verzie a spoločný zápis do priečinka `logy` |
| `crates/zora-cli` | textový režim, zatiaľ iba ako vývojový program |
| `app/` | okno (Tauri, čisté HTML, CSS a JavaScript); v `app/ui` je spoločný základ `style.css`, jeden súbor CSS pre každý vzhľad, ponuka Profil, návrh pre počítač, programy po štarte, Upratovanie a Nastavenia |
| `nastroje/` | verejné kľúče a skripty, ktorými vlastník podpíše vydanie, pozri [docs/vydanie.md](docs/vydanie.md) |
| `xtask/` | vlastné kontroly |

Bezpečnostnú chybu nahlás podľa [SECURITY.md](SECURITY.md). Zmeny sú v [docs/zmeny.md](docs/zmeny.md).

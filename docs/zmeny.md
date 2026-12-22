# Zmeny

## Nevydané

- Kostra projektu: okno s názvom a verziou, ktoré zatiaľ nič nemení.
- Formát katalógu nastavení s prísnym overením a prvou voľbou, časovým pásmom.
- Jadro na napodobnenom systéme: plán („Iba ukáž“), vykonanie s overením, záznam a vrátenie. Vo Windows ešte nič nemení.
- Katalóg pozná vizuálne efekty, voľby Prieskumníka, zastavenie služby a viac zdrojov. Pribudli voľby: prípony súborov, bez animácií, obrazovka a spánok, veko a tlačidlo napájania, Edge na pozadí.
- Prvé skutočné zmeny vo Windows: register a politiky, služby, napájanie, časové pásmo, vizuálne efekty a voľby Prieskumníka. Volajú sa iba funkcie Windows, žiadny iný program.
- Záznam na vrátenie sa ukladá na disk tak, aby ho výpadok nenechal polovičný. Zmeny sa ukazujú zrozumiteľne, napríklad „po 5 min → po 15 min“.
- Vývojový program `zora-cli` s príkazmi `ukaz`, `nastav` a `vrat`. Bez `--naozaj` nič nemení a používateľom sa nevydáva.
- Nové voľby: vypnúť automatické prehrávanie, Pomoc na diaľku a Vzdialený register.
- Skúšky, ktoré na jednorazovom stroji celý katalóg naozaj nastavia, overia nástrojmi Windows a vrátia.
- Skrytá časť s právami správcu: ten istý súbor spustený cez UAC, bez okna. Prijíma iba označenia volieb počítača zo zabudovaného katalógu, po jednej žiadosti skončí.
- Voľby sa rozdelia: konto zmení okno, počítač skrytá časť. Potvrdenie UAC je najviac jedno na beh, a keď niet čo meniť, žiadne. Spustenie ako správca voľby konta vynechá a vysvetlí prečo.
- Záznamy počítača sú v registri v `HKLM\SOFTWARE\Zora`, kam zapisujú iba správcovia, záznamy konta v jeho vlastnom priečinku. Príkaz `vrat` vráti posledný beh, súbor sa už neuvádza.
- `Zora.exe` spustený ako správca okno neotvorí a systémovým okienkom vysvetlí prečo. Rovnako ukáže aj chybu pri štarte.
- `Zora.exe` pri štarte načíta iba knižnice, ktoré Windows vždy berie zo systému, a stráži to `verify-exe`. Doterajšia ochrana prepustila podstrčenú knižnicu, ktorú si pýtala až systémová knižnica.
- Ochrana pred výmenou súboru počas behu, upozornenie na priečinok, do ktorého môžu zapisovať iné kontá. Model hrozieb je v `docs/bezpecnost.md`.
- Prvé skutočné okno: voľby v skupinách, ich stav na tomto počítači, popis vybratej voľby a „Iba ukáž“ s presným zoznamom toho, čo by sa zmenilo. Nič nemení. Deň a noc sa riadia Windowsom a dajú sa prepnúť, celé okno sa dá ovládať klávesnicou.
- Skupiny a predvolený výber sú údaje katalógu. Každá hodnota registra a služba v ňom má povinný názov pre človeka a význam známych údajov, takže namiesto „fAllowToGetHelp: nenastavené → 0“ vidno „Pomoc na diaľku: rozhoduje Windows → zakázaná“. Presný technický názov je v popise v zbalených podrobnostiach.
- Časové pásmo sa ukazuje pod názvom, aký má v Nastaveniach.
- Okno upozorní, keď súbor programu môžu zmeniť aj iné kontá.
- Skúška hotového okna cez UI Automation na oboch strojoch, aj s časom otvorenia a pamäťou.
- Vlastné kontroly: súkromie, katalóg a ochrany hotového `Zora.exe`.
- Okno nastavuje: „Spustiť vybrané“ najprv čerstvo zistí stav a ukáže, čo sa zmení, a až potom sa opýta. Priebeh ukazuje po jednej voľbe, v súhrne je, čo sa zmenilo, čo už bolo, čo sa vynechalo alebo nepodarilo a prečo, a čo sa prejaví neskôr. Ak netreba zmeniť nič, na povolenie sa nepýta.
- „Vrátiť zmeny“ ukáže posledný beh a po potvrdení ho vráti. Čo medzitým zmenil niekto iný, to ostane a povie sa to.
- Odmietnuté povolenie je bežný výsledok: konto sa nastaví, počítač sa vynechá a dá sa to skúsiť znova.
- Kým práca beží, okno sa nezavrie a vysvetlí prečo. Dve okná ZORY si neprekážajú.
- Záznam každého behu ako obyčajný text v profile konta aj vedľa programu, bez mena konta a počítača v obsahu.
- Upozornenie, keď sa voľby konta nezmenia. Pri voľbe, ktorá už je nastavená, vidno jej dnešnú hodnotu.
- Súbory WebView2 sú v priečinku ZORY v profile konta.
- Prázdny záznam po násilne ukončenom programe už nezakryje skoršie zmeny.
- Prvé voľby, do ktorých človek píše: pracovná skupina a názov počítača. Pole je priamo pri voľbe, vedľa je dnešný názov a zlý text hneď povie, čo je zle. Prázdne pole nemení nič. Nový názov počítača platí až po reštarte a ZORA povie, keď naň čaká.
- V doméne a v organizácii ZORA názvy nemení a vysvetlí prečo.
- Skrytá časť prijme názov iba pri týchto dvoch voľbách a overí ho znova sama. Reč medzi časťami má verziu 2.
- V zázname pre človeka nie je názov počítača ani pracovnej skupiny, pôvodný ani nový.
- `zora-cli` pozná text za rovnítkom, napríklad `nastav pocitac.skupina=SKUPINA`.

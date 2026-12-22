# Model hrozieb

Čo ZORA chráni, pred kým, ako a čo ochrániť nevie. Chybu nahlás podľa [SECURITY.md](../SECURITY.md).

## Ako je program rozdelený

`Zora.exe` je jeden súbor, ktorý sa vie spustiť dvakrát:

- **Okno** beží s právami prihláseného konta. Zisťuje stav, pýta sa človeka, mení iba nastavenia konta a píše záznam pre človeka.
- **Skrytá časť** je ten istý súbor spustený cez UAC so skrytým parametrom. Nemá okno, vykoná jednu žiadosť, zmení iba nastavenia počítača a skončí. Spúšťa sa iba vtedy, keď naozaj je čo meniť.

Záznamy na vrátenie sú tiež dva: konto má svoj v `%LOCALAPPDATA%\Zora`, počítač v registri v `HKLM\SOFTWARE\Zora`, kam zapisujú iba správcovia a čítať môže každý.

Spája ich pomenovaný kanál. Okno pošle označenia volieb a pri troch z nich aj názov, ktorý napísal človek; skrytá časť vracia priebeh a výsledky.

## Čo chránime

1. **Práva správcu:** ZORA nesmie byť cestou, ako ich získa program alebo konto, ktoré ich nemá.
2. **Nastavenia počítača:** zmeniť sa smie iba to, čo je v zabudovanom katalógu, a iba na hodnotu z katalógu alebo späť na pôvodnú. Jedinou výnimkou je názov počítača, pracovnej skupiny a disku s Windows, ten píše človek.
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
| Ovládne okno alebo hovorí jeho rečou | Skrytá časť prijme iba „nastav tieto označenia“ a „vráť posledné zmeny počítača“, a to raz za jedno potvrdenie UAC. Označenia hľadá vo vlastnom katalógu medzi voľbami počítača. Cestu, príkaz ani záznam prijať nevie a text iba pri názve počítača, pracovnej skupiny a disku, pozri nižšie. Neznáma, poškodená alebo pridlhá správa spojenie ukončí. |
| Podvrhne, zmení alebo vopred zablokuje záznam počítača | Do `HKLM\SOFTWARE` bežné konto nezapíše a nič v ňom nevytvorí. Záznam iného druhu, poškodený alebo pridlhý sa odmietne s dôvodom. Bez uloženého záznamu sa nič nezmení. Dve ZORY naraz nikdy nedostanú ten istý záznam. |
| Zmení premenné prostredia konta | Skrytá časť ich nepoužíva: register, systémový priečinok ani knižnice od nich nezávisia. |
| Dostane do záznamu cudziu hodnotu | Miesto zápisu sa berie z katalógu, zo záznamu iba pôvodná hodnota prípustného typu a tvaru. |
| Počká, kým niekto zvolí „Spustiť ako správca“ | `Zora.exe` vtedy okno neotvorí a systémovým okienkom vysvetlí, že stačí dvojklik. WebView2 by si totiž dal nastavením konta určiť, odkiaľ načíta prehliadač. Voľby konta sa so zvýšenými právami nemenia nikdy, konto si v registri a priečinkoch môže nastražiť odkaz. |
| Nechá druhú stranu čakať | Každé čakanie má časový limit. Keď okno zmizne, skrytá časť nezačne ďalšiu voľbu a skončí. |

## Text od človeka

Názov počítača, pracovnej skupiny a disku sú jediné texty, ktoré prejdú z okna do skrytej časti.

- **Pravidlá sú na jednom mieste**, v `crates/zora-core/src/names.rs`: najviac 15 znakov, písmená bez diakritiky, číslice a pomlčka, v skupine aj podčiarkovník; nie vyhradené slovo, pri počítači nie samé číslice. Skupina a počítač sa nesmú volať rovnako, ani pred reštartom, keď platí ešte starý názov. Okno podľa nich povie, čo je zle, stránka o tom nerozhoduje.
- **Názov disku** má vlastné pravidlá: najviac 32 znakov (hranica NTFS), bez neviditeľných znakov, bez znakov, ktoré nesmú byť v názve súboru, a bez medzery na kraji. Diakritika neprekáža. Meniť sa dá iba disk, na ktorom je Windows; ktorý to je, zistí skrytá časť od Windows, okno ani žiadosť písmeno disku neposiela.
- **Skrytá časť text overí znova sama** a porovná ho aj s dnešnými názvami. Text pri inej voľbe, chýbajúci, neplatný alebo pridlhý znamená odmietnutie celej žiadosti.
- **Text ide iba do troch volaní Windows**, `NetJoinDomain`, `SetComputerNameExW` a `SetVolumeLabelW`. Do cesty ani príkazu ho ZORA nedáva a do registra ho zapíše iba ako údaj v zázname na vrátenie.
- **Pri vracaní** musí názov, ktorý ZORA nastavila, spĺňať tie isté pravidlá. Pôvodný ich spĺňať nemusí, Windows pustí napríklad skupinu s medzerou. Prijme sa preto všetko okrem toho, čo zakazuje sám Windows: riadiace a zakázané znaky, medzera na kraji a priveľká dĺžka. Názov, ktorý by tým neprešiel, ZORA ani nezmení. Pôvodný názov disku môže byť aj prázdny.
- **V doméne a v organizácii** (Microsoft Entra) názvy určuje správca, ZORA ich tam nečíta ani nemení. Zisťuje to bez práv správcu cez `NetGetJoinInformation` a `NetGetAadJoinInformation`. Pracovné konto pridané na vlastnom počítači neprekáža. Správu počítača bez takého zaradenia ZORA nezisťuje.

## Zvuky konta

Voľba „Bez zvukov Windows“ je jediná, pri ktorej názvy kľúčov registra neurčuje katalóg: programy a udalosti má každé konto iné. Pravidlá sú v `crates/zora-core/src/sounds.rs` a platia pre prečítaný stav aj pre záznam na vrátenie.

- **Zapisuje sa iba do `HKCU\AppEvents\Schemes`** prihláseného konta: vybraná schéma a `Apps\<program>\<udalosť>\.Current`. Kľúč musí existovať, ZORA tu žiadny nevytvorí.
- **Názov programu a udalosti** nesmie byť prázdny, dlhší než 255 znakov ani obsahovať opačnú lomku alebo riadiaci znak, takže nemôže ukázať na iný kľúč. Programov aj udalostí v jednom programe je najviac 1024.
- **Zvuk** je iba text do 1024 bajtov. ZORA ho vráti do registra, súbor neotvára ani nehľadá. Prehrá ho až Windows, rovnako ako ktorýkoľvek zvuk, ktorý si konto nastaví samo.
- **Skrytá časť** zvuky ani ikony konta nemení, ani keď ich dostane v zázname alebo v žiadosti.

## Politiky a chránené nastavenia

- **Politiky konta** (`HKCU\Software\Policies` a `…\CurrentVersion\Policies`) Windows bežnému kontu zapísať nedovolí a skrytá časť do konta nezapisuje. Katalóg ich preto odmietne už pri overení a používa iba politiky počítača.
- **Miniaplikácie:** politiku `AllowNewsAndInterests` a hodnotu `TaskbarDa` chráni Windows (ovládač UCPD) aj pred programom s právami správcu. ZORA túto ochranu neobchádza, preto takú voľbu nemá.
- **Lepkavé klávesy:** ich skratku ZORA nemení, keď je funkcia zapnutá, ani pri vracaní. Kto ju potrebuje, nesmie prísť o ovládanie klávesnice.

## Čo smie stránka okna

Stránka okna je celá v programe, nemá prístup na sieť a údaje vkladá iba ako text. Volať vie iba týchto deväť príkazov, iné povolenie nemá:

| Príkaz | Čo prijme | Čo urobí |
|---|---|---|
| `overview` | nič | vráti zoznam volieb |
| `inspect` | označenia volieb, prípadne napísané názvy | zistí ich stav a názvy posúdi, iba číta |
| `apply` | označenia volieb, prípadne napísané názvy | nastaví ich |
| `last` | nič | ukáže, čo by sa vrátilo, iba číta |
| `undo` | nič | vráti posledný beh; ktorý to je, určuje záznam na počítači |
| `show_log` | nič | požiada Prieskumníka, aby ukázal posledný záznam; súbor sa neotvorí |
| `profiles` | nič | vypíše názvy profilov na dvoch miestach |
| `load_profile` | názov profilu a ktoré z dvoch miest | prečíta a overí ho, výber zmení až stránka |
| `save_profile` | názov, miesto, vzhľad a výber | uloží ho; existujúci prepíše iba po potvrdení |

- Označenia sa hľadajú v katalógu, neznáme alebo opakované sa odmietnu. Názov smie byť iba pri voľbe, ktorá si ho pýta. Cestu, adresu, príkaz ani inú hodnotu stránka poslať nevie.
- `apply` a `undo` posielajú priebeh kanálom, ktorý si stránka vytvorí pri volaní. Všeobecné udalosti Tauri povolené nie sú.
- Naraz beží jedna práca a okno sa počas nej nezavrie. Druhé okno toho istého konta zastaví zámok `praca.lock`; zanikne aj s programom, ktorý spadol.
- Potvrdenie: zameranie na tlačidle, ktoré mení, nikdy nie je. Prvých 0,7 sekundy a pri dvojkliku neplatí a podržaný Enter sa nepočíta.
- Otázka UAC patrí oknu ZORY, takže neostane schovaná za ním.

## Profil

Profil (`*.json`) je uložený výber. Môže prísť od kohokoľvek, preto je to nedôveryhodný údaj.

- Vie iba to, čo človek v okne: označenia volieb z katalógu, texty overené tými istými pravidlami, vzhľad a deň alebo noc. Cestu, príkaz ani hodnotu registra v ňom ZORA nepozná a neznáme pole odmietne.
- Najviac 64 KB, UTF-8, žiadne pole ani voľba dvakrát. Pri jedinej chybe sa odmietne celý. ZORA povie, čo je zle a kde (riadok alebo poradie voľby), z obsahu súboru neukáže nič.
- **Heslo:** formát preň nemá miesto. Súbor s poľom, ktorého názov hovorí o hesle, sa odmietne celý, aj keby bol inak v poriadku. Heslo zapísané pod iným názvom alebo ako názov skupiny ZORA rozpoznať nevie.
- Voľba, ktorú táto verzia nepozná, sa vynechá a povie sa to.
- Stránka posiela iba názov: písmená latinky, číslice, medzera, pomlčka a podčiarkovník, najviac 40 znakov, nie vyhradené meno Windows. Cestu z neho zloží program, a to iba vedľa seba alebo do `%LOCALAPPDATA%\Zora\profily`.
- Odkaz namiesto súboru sa neprečíta a cez odkaz sa nezapíše. Ukladá sa cez dočasný súbor a premenovanie.
- Načítanie nič nenastaví. Zmeny treba potvrdiť tak ako vždy, preto aj cudzí `Zora.json` vedľa programu iba ponúkne iný výber.
- Názov počítača a skupiny je v profile čitateľný. Názov počítača sa uloží, iba keď to človek výslovne chce.

## Beh bez otázok

`Zora.exe --bez-otazok <názov>` a `--iba-ukaz <názov>` pracujú podľa profilu vedľa programu. O tomto režime sa rozhodne pred načítaním okna. Neznámy, chýbajúci alebo nadbytočný parameter je chyba s kódom 4; okno ani okienko sa neotvorí nikdy.

- **Pod prihláseným kontom** platí všetko ako pri okne: konto mení program sám, počítač skrytá časť po jednom potvrdení UAC. Kde nikto nie je pri obrazovke (relácia 0), sa nepýta a voľby počítača vynechá.
- **S právami správcu alebo pod kontom SYSTEM** vykoná žiadosť ten istý kód ako v skrytej časti (`serve`): voľby hľadá vo vlastnom katalógu, texty overí znova a pôvodný stav uloží do `HKLM`. Skrytá časť profil nečíta a jej reč sa nezmenila.
- S týmito právami ZORA nezapíše do profilu konta ani vedľa programu nič, ani záznam: bežné konto by tam mohlo nastražiť odkaz. Z priečinka programu číta jedine zvolený profil. Krátky výsledok posledného behu (najviac 4000 znakov, bez mien) je v `HKLM\SOFTWARE\Zora`, hodnota `PoslednyBeh`; prečíta ho každý, zapíše iba správca.
- **Voľby konta** sa s právami správcu vynechajú vždy, aj vstavanému správcovi a pri vypnutom UAC. Povie to kód 6 (pri inej chybe 2 alebo 3) aj výsledok.
- **Názov počítača** sa nastaví iba z profilu, ktorý sa volá rovnako, napríklad `PC-01.json`. Zo spoločného profilu sa vynechá, inak by ho dostalo viac počítačov.
- **Sieťový disk** sa vynechá, lebo heslo v profile nikdy nie je.
- **Opakované spúšťanie** nič nehromadí: keď niet čo meniť, nevznikne záznam na vrátenie a textový záznam nahradí predošlý taký (`log-<počítač>-bez-zmeny.txt`).
- **Vrátenie:** beh s právami správcu nemá záznam konta. „Vrátiť zmeny“ v okne ho ponúkne podľa záznamu v `HKLM`. Ak je pred ním ešte nevrátený beh konta, vrátia sa jeho voľby konta spolu s ním; čo sa vráti, vidno vopred.
- Otázku UAC, na ktorú nikto neodpovie, zavrie Windows. Celý beh má navyše strop 30 minút.

**Nedáva to programu pod kontom používateľa viac než skrytá časť?** Taký program môže cez UAC spustiť `Zora.exe --bez-otazok` s vlastným profilom. Človek uvidí tú istú otázku pre ten istý súbor a po potvrdení sa vykoná to isté, čo vie žiadosť skrytej časti: voľby počítača z katalógu a tri overené názvy, raz. Vrátiť zmeny takto nejde. Navyše sa s právami prečíta jeden súbor, ktorý musí ležať vedľa programu, nesmie byť odkazom a jeho obsah sa nikde neukáže, a prepíše sa krátky text v `HKLM`.

**Kto spúšťa ZORU hromadne, ručí za priečinok.** Kto môže meniť `Zora.exe` alebo profil vedľa neho, rozhodne, čo sa s právami správcu spustí. Priečinok má byť pre bežné kontá iba na čítanie.

## Čo po ZORE ostane

- `%LOCALAPPDATA%\Zora`: záznam na vrátenie (`<číslo>.json`, zmizne po vrátení), priečinky `logy` a `profily`, zámok a priečinok `WebView2` so súbormi prehliadača, ktorý kreslí okno.
- `HKLM\SOFTWARE\Zora`: záznam na vrátenie zmien počítača. Po vrátení ostane iba prázdny kľúč, po behu bez otázok s právami správcu aj hodnota `PoslednyBeh`.
- Prázdne kľúče politík v `HKLM\SOFTWARE\Policies`, ak pred nastavením neboli. Hodnoty sa pri vrátení zmažú, prázdny kľúč nič nemení.
- Priečinok `logy` vedľa programu, ak sa tam dá zapisovať, a profily, ktoré si tam človek uložil. Nič iné tam ZORA nedáva.

V záznamoch na vrátenie je pôvodný aj nový názov počítača, pracovnej skupiny a disku, inak by sa vrátiť nedali. Záznam konta obsahuje aj cesty k jeho vlastným zvukom; v `logy` je iba druh schémy. Tieto záznamy ostávajú iba v počítači a z neho ich ZORA nikam neposiela. V `HKLM` ich prečíta každé konto, rovnako ako dnešný názov.

Záznam v `logy` je obyčajný text. Meno počítača je iba v názve súboru; v obsahu sa mená konta, počítača a pracovnej skupiny, cesta k profilu a cesty v sieti nahradia značkou, aj keď prídu v texte chyby od Windows. Pri zmene názvu, aj názvu disku, je v ňom iba „názov počítača: <pôvodný> → <nový>“. Vždy vzniká nový súbor, existujúci sa neprepíše. Priečinok, ktorý je v skutočnosti odkazom inam, sa odmietne a počas zakladania súboru ho nikto nevymení. Kto môže zapisovať do priečinka programu, môže tam záznam zmeniť alebo zmazať; ZORA z neho nikdy nič nečíta.

Volania Windows sú iba v `crates/zora-win`, všade inde je `unsafe` zakázané.

## Čo ZORA ochrániť nevie

- **Program, ktorý už beží pod kontom používateľa.** Môže zmeniť, čo okno ukazuje, alebo spustiť pravú ZORU a poslať skrytej časti vlastnú žiadosť. Človek uvidí bežnú otázku UAC pre ZORU. Ak ju potvrdí, takýto program dosiahne nanajvýš to, že sa vykonajú voľby počítača z katalógu, počítač alebo skupina dostanú iný povolený názov alebo sa vrátia posledné zmeny. Preto do katalógu nepatrí nič, čo by sa takto dalo zneužiť na získanie práv.
- **Vymenený súbor ešte pred spustením.** Kto môže zapisovať do priečinka s programom, môže doň dať iný `Zora.exe`. ZORA na taký priečinok upozorní, podvrhnutý program však neupozorní na nič. Kým nie je vydanie podpísané, UAC ukazuje neznámeho vydavateľa a pomôže iba porovnať SHA-256.
- **Správcu počítača** a kohokoľvek, kto jeho práva už má. Patrí sem aj konto, ktoré ich má stále (vypnuté UAC, vstavaný správca): okno sa mu otvorí s nimi a program pod tým istým kontom ho môže ovládnuť.
- **Iné konto s právami počas toho istého času.** „Posledné zmeny počítača“ sú spoločné: ak medzitým nastavil počítač niekto iný, vráti sa jeho beh. Pred vrátením to vidno.

## Ako sa to skúša

- Na každom systéme: reč medzi časťami (hranice dĺžky, skrátené, cudzie a náhodné správy), odmietnuté označenia a názvy, podvrhnutý názov a zvuky v zázname, rozdelenie a spojenie výsledkov, odmietnuté UAC, pád skrytej časti uprostred, súbežné behy, posudzovanie práv priečinka, zlé, poškodené a náhodné profily, návratové kódy behu bez otázok.
- V okne: prehliadač so zástupným programom a údajmi zo skutočného kódu okna.
- Na jednorazovom Windows: kanál, držanie súboru a záznamy v registri (`crates/zora-win/src/tests.rs` a `tests/`) a celá cesta aj s útokmi z tabuľky (`crates/zora-cli/tests/skryta-cast.ps1`). Že okno bez potvrdenia počítač nemení, kontroluje `app/tests/okno.ps1`; celé nastavenie, vrátenie, odmietnuté povolenie, dve okná a násilné ukončenie `app/tests/nastavenie.ps1`. Pri ikonách a zvukoch sa výsledok porovná aj s tým, čo ukazujú a zapisujú vlastné okná Windows (`app/tests/okna-windows.ps1`). Profil a beh bez otázok pod kontom, s právami správcu, pod kontom SYSTEM aj bez človeka pri obrazovke skúša `app/tests/profil.ps1`.

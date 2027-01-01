# Model hrozieb

Čo ZORA chráni, pred kým, ako a čo ochrániť nevie. Chybu nahlás podľa [SECURITY.md](../SECURITY.md).

## Ako je program rozdelený

`Zora.exe` je jeden súbor, ktorý sa vie spustiť dvakrát:

- **Okno** beží s právami prihláseného konta. Zisťuje stav, pýta sa človeka, mení iba nastavenia konta vrátane sieťového disku a jeho aplikácií, sťahuje programy, zisťuje novú verziu ZORY a píše záznam pre človeka.
- **Skrytá časť** je ten istý súbor spustený cez UAC so skrytým parametrom. Nemá okno, vykoná jednu žiadosť, zmení iba nastavenia počítača a programy a skončí. Pred programami ukáže malé okienko s otázkou. Na sieť nechodí. Spúšťa sa iba vtedy, keď naozaj je čo meniť.

**Vývojová zostava má ešte Dohľad:** ten istý súbor spustený tretíkrát, bez okna a bez práv správcu, ktorý iba číta a zapisuje, čo sa v počítači deje. Vydaná verzia ho nemá, pozri [Dohľad](#dohľad).

Záznamy na vrátenie sú tiež dva: konto má svoj v `%LOCALAPPDATA%\Zora`, počítač v registri v `HKLM\SOFTWARE\Zora`, kam zapisujú iba správcovia a čítať môže každý. Záznam konta si pamätá číslo posledného záznamu počítača a či patrí k tomu istému behu. Poradie behov sa pri vrátení pozná podľa toho, hodiny o ňom nerozhodujú. Záznam počítača bez záznamu konta sa vráti ako samostatný beh.

Spája ich pomenovaný kanál. Okno pošle označenia volieb a programov, pri troch voľbách aj názov a pri dvoch zoznam odkazov alebo adresu, ktoré napísal človek; pri programe po štarte je označením jedno z troch miest a názov položky. Na výzvu pošle aj obsah programu. Skrytá časť vracia priebeh a výsledky.

## Čo chránime

1. **Práva správcu:** ZORA nesmie byť cestou, ako ich získa program alebo konto, ktoré ich nemá.
2. **Nastavenia počítača:** zmeniť sa smie iba to, čo je v zabudovanom katalógu, a iba na hodnotu z katalógu alebo späť na pôvodnú. Výnimky sú tri: názov počítača, pracovnej skupiny a disku s Windows píše človek, rovnako odkazy a domovskú stránku prehliadačov, a program po štarte, ktorý v počítači je, sa dá vypnúť a vrátiť.
3. **Záznam na vrátenie:** nikto bez práv správcu nesmie určiť, čo skrytá časť vráti.
4. **Nastavenia konta:** patria tomu, kto pri počítači sedí, nie správcovi, ktorý iba potvrdil UAC.
5. **Heslo k sieťovému disku:** z poľa v okne smie prejsť iba do Windows. Nesmie ostať v súbore, v zázname ani v chybe a nesmie odísť inak než cez SMB.
6. **Čo konto k serverom už má:** cudzie zapamätané údaje a disky ZORA nemení ani nemaže.
7. **Čo sa s právami správcu spustí:** iba inštalátor s presným odtlačkom zo zabudovaného zoznamu, keď ho človek potvrdil, a odinštalátor programu, ktorý ZORA pridala. Jediná výnimka je Chrome, pozri [Chrome: podpis namiesto odtlačku](#chrome-podpis-namiesto-odtlačku).
8. **Pôvod novej verzie:** ZORA smie prijať iba vydanie, ktoré podpísal vlastník projektu, nie to, čo mu niekto podstrčí na GitHub alebo do siete.

## Pred kým a ako

| Kto a čo skúsi | Čo tomu bráni |
|---|---|
| Podstrčí knižnicu vedľa `Zora.exe` na USB kľúči alebo v zdieľanom priečinku | Knižnice sa hľadajú iba v `System32`: pri štarte to určuje hlavička súboru, potom prvý riadok programu. Hlavička však neplatí pre knižnice, ktoré si pýtajú až systémové knižnice. Pri štarte sa preto načítajú iba tie, ktoré Windows vždy berie zo systému (KnownDLLs), ostatné až pri prvom použití; stráži to `cargo xtask verify-exe`. Pracovný priečinok je tiež systémový. |
| Položí vedľa programu priečinok `Zora.exe.local` s podvrhnutou zostavou Windows (`comctl32`) | Skrytá časť zo zostáv Windows načíta iba `comctl32`, a to až pre okienko so zoznamom programov. Na skúšaných Windows 11 (zostavy 26100 a 26200) sa takto podvrhnúť nedala, staršie overené nie sú, preto program pri takom priečinku pre istotu odmietne štart. |
| Vymení `Zora.exe`, kým človek číta otázku UAC | Okno drží súbor od svojho štartu až do konca otvorený, takže sa nedá prepísať, zmazať ani premenovať. |
| Vydáva sa za skrytú časť | Kanál má náhodný názov (256 bitov), jedinú inštanciu, prístup iba pre konto okna, Administrators a SYSTEM a nepripustí nikoho z iného počítača. Okno prijme iba proces, ktorý samo spustilo; iného odpojí. |
| Vydáva sa za okno | Skrytá časť hovorí iba s procesom, ktorý ju spustil, a pripája sa tak, že druhá strana nemôže konať v jej mene. Z akého súboru okno beží, sa neoveruje: program pod tým istým kontom môže ovládnuť aj pravé okno, takže by to nič nedokázalo. Bráni sa riadok nižšie. |
| Ovládne okno alebo hovorí jeho rečou | Skrytá časť prijme iba „nastav tieto označenia“, „vráť posledné zmeny počítača“ a „odinštaluj tieto programy, ktoré pridala ZORA“, a to raz za jedno potvrdenie UAC. O programoch viac v časti [Inštalácia programov](#inštalácia-programov). S druhou žiadosťou príde aj číslo záznamu, ktorý chce okno vrátiť. Skrytá časť mu neverí: ktorý záznam je posledný, zistí sama a pri inom čísle nevráti nič. Záznam zmaže, až keď je vrátený, alebo na žiadosť človeka, pozri [Keď sa beh vrátiť nedá](#keď-sa-beh-vrátiť-nedá). Označenia hľadá vo vlastnom katalógu medzi voľbami počítača, medzi programami po štarte, ktoré v `HKLM` sama našla, a vo vlastnom zozname programov na inštaláciu. Cestu, príkaz ani záznam prijať nevie a text iba pri názve počítača, pracovnej skupiny a disku, pri odkazoch a domovskej stránke, pozri nižšie. Neznáma, poškodená alebo pridlhá správa spojenie ukončí. |
| Podvrhne, zmení alebo vopred zablokuje záznam počítača | Do `HKLM\SOFTWARE` bežné konto nezapíše a nič v ňom nevytvorí. Záznam iného druhu, poškodený alebo pridlhý sa odmietne s dôvodom. Bez uloženého záznamu sa nič nezmení. Dve ZORY naraz nikdy nedostanú ten istý záznam. |
| Zmení premenné prostredia konta | Skrytá časť ich nepoužíva: register, systémový priečinok ani knižnice od nich nezávisia. |
| Podvrhne záznam konta, aby ZORA zmazala cudzie heslo alebo odpojila cudzí disk | Zmaže iba údaje, pri ktorých je v Správcovi poverení značka ZORY a čas zápisu, aký tam zapísal Windows. Odpojí iba sieťový disk s presne tou cestou, akú uvádza záznam; písmeno, server aj cesta musia spĺňať pravidlá. |
| Dostane do záznamu cudziu hodnotu | Miesto zápisu sa berie z katalógu, zo záznamu iba pôvodná hodnota prípustného typu a tvaru. |
| Počká, kým niekto zvolí „Spustiť ako správca“ | `Zora.exe` vtedy okno neotvorí a systémovým okienkom vysvetlí, že stačí dvojklik. WebView2 by si totiž dal nastavením konta určiť, odkiaľ načíta prehliadač. Voľby konta sa so zvýšenými právami nemenia nikdy, konto si v registri a priečinkoch môže nastražiť odkaz. |
| Počká, kým správca spustí `Zora.exe` na jeho ploche pod svojím kontom | Keď sa konto programu líši od konta prihláseného pri obrazovke, okno sa neotvorí nikdy, ani keď to konto má práva správcu stále (vstavaný správca, vypnuté UAC). Vysvetlí to rovnaké systémové okienko. Keď sa prihlásené konto zistiť nedá, okno sa neotvorí tiež. |
| Nechá druhú stranu čakať | Každé čakanie má časový limit. Keď okno zmizne, skrytá časť nezačne ďalšiu voľbu a skončí. |

## Text od človeka

Názov počítača, pracovnej skupiny a disku, odkazy a domovská stránka prehliadačov sú jediné texty, ktoré prejdú z okna do skrytej časti. O posledných dvoch je časť [Prehliadače](#prehliadače). Cesta, meno a heslo k sieťovému disku ostávajú v okne, pozri nižšie.

- **Pravidlá sú na jednom mieste**, v `crates/zora-core/src/names.rs`: najviac 15 znakov, písmená bez diakritiky, číslice a pomlčka, v skupine aj podčiarkovník; nie vyhradené slovo, pri počítači nie samé číslice. Skupina a počítač sa nesmú volať rovnako, ani pred reštartom, keď platí ešte starý názov. Okno podľa nich povie, čo je zle, stránka o tom nerozhoduje.
- **Názov disku** má vlastné pravidlá: najviac 32 znakov (hranica NTFS), bez neviditeľných znakov, bez znakov, ktoré nesmú byť v názve súboru, a bez medzery na kraji. Diakritika neprekáža. Meniť sa dá iba disk, na ktorom je Windows; ktorý to je, zistí skrytá časť od Windows, okno ani žiadosť písmeno disku neposiela.
- **Skrytá časť text overí znova sama** a porovná ho aj s dnešnými názvami. Text pri inej voľbe, chýbajúci, neplatný alebo pridlhý znamená odmietnutie celej žiadosti.
- **Text ide iba do troch volaní Windows**, `NetJoinDomain`, `SetComputerNameExW` a `SetVolumeLabelW`. Do cesty ani príkazu ho ZORA nedáva a do registra ho zapíše iba ako údaj v zázname na vrátenie.
- **Pri vracaní** musí názov, ktorý ZORA nastavila, spĺňať tie isté pravidlá. Pôvodný ich spĺňať nemusí, Windows pustí napríklad skupinu s medzerou. Prijme sa preto všetko okrem toho, čo zakazuje sám Windows: riadiace a zakázané znaky, medzera na kraji a priveľká dĺžka. Názov, ktorý by tým neprešiel, ZORA ani nezmení. Pôvodný názov disku môže byť aj prázdny.
- **V doméne a v organizácii** (Microsoft Entra) názvy určuje správca, ZORA ich tam nečíta ani nemení. Zisťuje to bez práv správcu cez `NetGetJoinInformation` a `NetGetAadJoinInformation`. Pracovné konto pridané na vlastnom počítači neprekáža. Správu počítača bez takého zaradenia ZORA nezisťuje.

## Sieťový disk a jeho heslo

Voľbu „Sieťový adresár ako disk“ robí iba okno pod prihláseným kontom. Skrytá časť ju odmietne ako každú voľbu konta, jej reč sa nezmenila a heslo by v nej ani nemalo kam ísť.

**Kade ide heslo.** Pole v okne → jediné volanie príkazu `apply` → `Secret` (`crates/zora-core/src/secret.rs`) → `Connector` (`crates/zora-win/src/drive.rs`) → funkcie Windows `WNetAddConnection2W` a `CredWriteW`. Nikam inam.

- `Secret` sa nedá vypísať, skopírovať ani uložiť; kód, ktorý by to skúsil, sa nepreloží. Po zápise do Správcu poverení, po chybe aj vtedy, keď sa disk nepripája, sa prepíše nulami.
- Na otázku UAC pre iné voľby heslo nečaká. Disk sa pripája ešte pred ňou a zadané heslo sa hneď potom prepíše, aj keď sa vôbec nepoužilo.
- Pole okna sa vymaže hneď pri spustení práce a znova pri zavretí. Posudzovanie počas písania heslo nedostane, iba to, či nejaké je. Odkryté heslo sa skryje, keď človek z polí odíde.
- WebView2 beží v súkromnom režime bez dopĺňania polí, stránka nemá formulár ani kontrolu pravopisu, ktorá by odkrytý text mohla poslať preč.
- `zora-cli` heslo ako parameter neprijme, číta ho zo vstupu a v konzole ho neukáže.
- Vo Windows ostane v Správcovi poverení ako doménové heslo tohto konta, rovnako ako keď si ho zapamätá Prieskumník. V organizácii s cestovnými profilmi ide s kontom aj na iné jej počítače. Programom ho Windows späť nedáva, ani ZORE.

**Čo sa zaručiť nedá.** Prepísať vieme iba vlastnú kópiu. Ďalšie, ktoré nikto neprepíše, vzniknú v pamäti WebView2 (text poľa a JavaScript), pri prenose do programu (`tauri` prijme celú správu ako JSON) a vo Windows. Zaniknú, až keď pamäť použije niečo iné, najneskôr s koncom programu. Dovtedy ich prečíta program pod tým istým kontom, správca počítača alebo výpis pamäte po páde; časť pamäte môže Windows odložiť aj na disk. Odkryté heslo vidí aj čítačka obrazovky.

**Pravidlá** sú na jednom mieste, v `crates/zora-core/src/drive.rs`, a rovnako prísne sa číta aj záznam:

- Cesta je iba `\\server\adresar`, prípadne s podpriečinkom, najviac 240 znakov. Server je názov bez diakritiky alebo úplná adresa IPv4. Neprejde `\\.\`, `\\?\`, `..`, WebDAV (`@`, `DavWWWRoot`), adresáre pre správcov ako `C$`, znaky, ktoré nevidno, ani bodka či medzera na kraji.
- Písmeno je voľné, od D po Z.
- Pripája sa výslovne cez poskytovateľa SMB. Keby si ho vyberal Windows, mohol by skúsiť aj HTTP.

**Postup.** ZORA sa k adresáru najprv naozaj pripojí zadanými údajmi a otvorí ho. Zlé heslo Windows odmietne aj vtedy, keď k serveru už vedie spojenie pod tým istým menom; stráži to skúška. Až potom ich uloží, toto pripojenie zruší a disk pripojí natrvalo už iba uloženými údajmi, tak ako Windows po každom prihlásení. Pri chybe v ktoromkoľvek kroku neostane disk ani údaje.

**Ochrany Windows** (podpisovanie SMB, odmietnutie hostí) ZORA nevypína ani neradí vypnúť. Povie, čo zmeniť na serveri.

**Prázdne heslo** treba výslovne označiť a okno pred ním varuje pri poli aj v potvrdení. Súhlas platí na jeden beh.

**Čo už existuje, ostáva.** Obsadené písmeno, ten istý adresár pod iným písmenom a údaje, ktoré už Windows k serveru má, sú chyba s radou; heslo v nich sa prečítať ani vrátiť nedá. Bez mena sa použijú údaje, ktoré Windows už má.

**Vrátenie** odpojí disk, len keď vedie na tú istú cestu, a zmaže iba údaje, ktoré uložila ZORA a nikto ich nezmenil. Pri otvorených súboroch neodpojí nič, ostanú aj údaje a dá sa to skúsiť znova. Čo sa zaručiť nedá: kto ovláda konto, vie do záznamu napísať cestu disku, ktorý si človek pripojil sám, a ZORA ho pri vrátení odpojí. Taký program to však vie urobiť aj bez nej.

**Sieť.** Kto sa v sieti vydáva za server, dostane pri prihlásení odtlačok hesla a krátke heslo z neho môže uhádnuť. To je vlastnosť prihlasovania vo Windows, ZORA ju nemení. Kto ovláda konto Windows, dostane sa po zapamätaní aj k adresáru.

## Zvuky konta

Voľba „Bez zvukov Windows“ je jediná, pri ktorej názvy kľúčov registra neurčuje katalóg: programy a udalosti má každé konto iné. Pravidlá sú v `crates/zora-core/src/sounds.rs` a platia pre prečítaný stav aj pre záznam na vrátenie.

- **Zapisuje sa iba do `HKCU\AppEvents\Schemes`** prihláseného konta: vybraná schéma a `Apps\<program>\<udalosť>\.Current`. Kľúč musí existovať, ZORA tu žiadny nevytvorí.
- **Názov programu a udalosti** nesmie byť prázdny, dlhší než 255 znakov ani obsahovať opačnú lomku alebo riadiaci znak, takže nemôže ukázať na iný kľúč. Programov aj udalostí v jednom programe je najviac 1024.
- **Zvuk** je iba text do 1024 bajtov. ZORA ho vráti do registra, súbor neotvára ani nehľadá. Prehrá ho až Windows, rovnako ako ktorýkoľvek zvuk, ktorý si konto nastaví samo.
- **Skrytá časť** zvuky ani ikony konta nemení, ani keď ich dostane v zázname alebo v žiadosti.

## Programy po štarte

Voľby pre programy, ktoré sa po prihlásení spúšťajú samy, v katalógu nie sú, každý počítač má iné. Pravidlá sú v `crates/zora-core/src/startup.rs`.

- **Miesta** sú pevne vymenované: `Run` konta, `Run` počítača v 64-bitovej aj 32-bitovej vetve a oba priečinky Po spustení. `RunOnce` a naplánované úlohy ZORA neukazuje ani nemení, aplikácie zo Store zatiaľ tiež nie.
- **Zapisuje sa iba poznámka** v `StartupApproved`: dvanásť bajtov pod názvom položky, rovnako ako to robí Správca úloh. Položka, príkaz ani súbor sa nemenia a nemažú. ZORA programy iba vypína; zapne len pri vrátení ten, ktorý sama vypla.
- **Program konta** vypne okno, program počítača skrytá časť. Tá si položky nájde v `HKLM` sama a sama ich posúdi, z okna má iba označenie miesta a názov. Čo nenašla, to nevypne. Názov musí mať najviac 255 znakov a nesmie v ňom byť riadiaci ani neviditeľný znak, ani taký, ktorý mení smer písma; cesta sa z neho nikdy neskladá, takže lomky neprekážajú.
- **Zabezpečenie Windows a známe antivírusy** skrytá časť nevypne, ani keď si to okno pýta. Spozná ich podľa názvu položky, súboru, priečinka alebo odkazu. Okno pozná aj údaje v súbore, skrytá časť súbory programov s právami správcu zámerne neotvára. Antivírus, ktorý prezradí iba vydavateľ v súbore, preto okno ukáže ako „Ostáva“ a vypnúť ho nedá, podvrhnutú žiadosť oň by však skrytá časť vykonala. Zoznam je v `startup/judge.rs`.
- **S právami správcu sa súbory programov neotvárajú.** Skrytá časť číta iba register, názvy v spoločnom priečinku a ciele odkazov v ňom; premenné prostredia konta nepoužíva.
- **Názov, vydavateľ a podpis** ukazuje iba okno. Prvé dva si môže do súboru napísať ktokoľvek, preto je pri nich „tvrdí to súbor“. Podpis overuje Windows bez siete a až pri vybranom programe. O rade nerozhoduje: „ponechať“ podľa výrobcu platí iba pre súbor v priečinku Windows alebo Program Files, neznámy program nechá ZORA na človeka. Súbor na sieťovom ani vymeniteľnom disku neotvára.
- **Čo tým získa program, ktorý ovládne okno.** Po potvrdení UAC vie vypnúť programy počítača, ktoré ZORA nechráni, aj antivírus, ktorý v jej zozname nie je. Vypne tým program po prihlásení, nie jeho službu; je to v zázname, vidno to v Správcovi úloh a dá sa to vrátiť. Zapnúť nič nevie, ani to, čo si človek vypol, a vlastný program takto spustiť nedokáže.
- **Vrátenie** porovnáva iba význam poznámky, lebo Správca úloh ju prepíše už otvorením. Zapíše presne pôvodné bajty, alebo poznámku zmaže, ak nebola. Program, ktorý medzitým zmizol, je vybavený.

**Aplikácie na pozadí** sú obyčajné voľby konta z katalógu, pre vymenované aplikácie zo Store. Zapíše sa päť čísel do `HKCU\…\BackgroundAccessApplications\<rodinné meno>`, rovnako ako po voľbe „Nikdy“ v Nastaveniach. Aplikáciu, ktorú konto nemá, ZORA vynechá. Politiku pre všetky aplikácie nepoužíva, zamkla by voľbu človeku.

## Politiky a chránené nastavenia

- **Politiky konta** (`HKCU\Software\Policies` a `…\CurrentVersion\Policies`) Windows bežnému kontu zapísať nedovolí a skrytá časť do konta nezapisuje. Katalóg ich preto odmietne už pri overení a používa iba politiky počítača.
- **Miniaplikácie:** politiku `AllowNewsAndInterests` a hodnotu `TaskbarDa` chráni Windows (ovládač UCPD) aj pred programom s právami správcu. ZORA túto ochranu neobchádza, preto takú voľbu nemá.
- **Lepkavé klávesy:** ich skratku ZORA nemení, keď je funkcia zapnutá, ani pri vracaní. Kto ju potrebuje, nesmie prísť o ovládanie klávesnice.

## Prehliadače

Odkazy a domovskú stránku píše človek, zapisuje ich skrytá časť s právami správcu pre celý počítač. Pravidlá sú na jednom mieste, v `crates/zora-core/src/browsers.rs`.

- **Skrytá časť prijme iba označenie voľby a text** a ten celý overí znova sama. Adresa smie byť iba `http` a `https`, najviac 2000 bajtov, bez mena a hesla, medzery, opačnej lomky, zvislej čiary (Firefox ňou delí domovské stránky) a znakov, ktoré nevidno. Odkazov je najviac 60, názov má najviac 80 znakov a celý zoznam 16 KB. Neznáme pole, neplatné Unicode aj jediný zlý odkaz znamenajú odmietnutie celej žiadosti.
- **Miesta sú pevné:** jedna hodnota politiky v každom prehliadači a súbor `initial_preferences` vedľa programu Chrome a Edge v `Program Files`. Kľúč, cestu ani JSON okno poslať nevie. JSON skladá skrytá časť, úvodzovky ani zátvorky v názve doň nič nepridajú.
- **Domovská stránka v Chrome a Edge:** politiku mimo organizácie oba ignorujú, preto dostanú súbor, ktorý si prečítajú raz, pri prvom otvorení v konte. V kontách, kde už bežali, sa nezmení nič; podpisy v profile, ktorými si predvoľby chránia, ZORA neobchádza. Súbor od niekoho iného iba doplní a jeho pôvodný obsah vráti presne. Keď v ňom už domovská stránka je alebo sa nedá prečítať, nechá ho tak. Keď program pribudne v tom istom behu, táto voľba sa nastaví až po jeho inštalácii, inak by čerstvý Chrome súbor nemal.
- **Čo určil niekto iný**, napríklad správca počítača, ZORA neprepíše: okno to ukáže a prehliadač nechá tak celý. Že je hodnota jej, spozná podľa vlastného záznamu v `HKLM\SOFTWARE\Zora`. Cudzie odkazy nahradí, iba keď to človek výslovne zaškrtne, a pri vrátení ich obnoví; údaj typu, ktorý by vrátiť nevedela, neprepíše ani vtedy. Uzavretý beh záznam nemá, jeho odkazy preto ZORA pokladá za cudzie.
- **Čo získa útočník, ktorý podvrhne profil s odkazmi** alebo ovládne okno: po potvrdení UAC dá na lištu všetkých kont odkazy a do nových kont domovskú stránku podľa seba, aj na stránku, ktorá napodobňuje cudzie prihlásenie. ZORA overuje tvar adresy, nie to, komu patrí; pri načítaní profilu okno upozorní, že v ňom odkazy alebo stránka sú, a ukazuje ich pri voľbe. V potvrdení je z odkazov iba ich počet. Program ani kód odkazom nespustí, iné nastavenie prehliadača, doplnok ani certifikát nepridá a záložiek človeka sa nedotkne. Vidno to v prehliadači a vracia sa to ako každá iná voľba. V behu bez otázok sa odkazy z profilu použijú bez ďalšej otázky, profilu preto treba dôverovať rovnako ako programu vedľa neho.
- **Adresy v počítači vidí každé konto:** politiky, súbor aj záznam na vrátenie sú čitateľné pre všetkých. Tajný odkaz tam nepatrí.
- **Mimo počítača adresy nejdú.** Sú v profile, ktorý si človek uloží sám. V zázname behu, v denníku ani v správe pre vývojára nie sú, z odkazov je tam iba ich počet.
- **Predvolený prehliadač** smie vo Windows zmeniť iba človek a ZORA túto ochranu neobchádza, iba otvorí stránku prehliadača v Nastaveniach.
- **Podmienky používania** ZORA za človeka neprijíma, Firefox ich pri prvom otvorení ukáže.

## Bod obnovenia

Voľba „Bod obnovenia pred zmenami“ dá človeku cestu späť, ktorá od ZORY nezávisí. Rozhodovanie je v `crates/zora-core/src/restore_point.rs`, volania v `crates/zora-win/src/restore_point.rs` a `wmi.rs`.

- **Vytvára ho iba skrytá časť** ako prvú vec behu, ktorý počítač naozaj mení, nech okno pošle voľby v akomkoľvek poradí. Zmenou je aj inštalácia programu. V behu bez zmien bod nevznikne a kvôli samotnému bodu sa Windows na povolenie nepýta.
- **Úspechu od Windows sa neverí.** Keď je v počítači bod mladší ako 24 hodín, Windows nový nevytvorí, a predsa hlási úspech. Nový sa navyše v zozname objaví až po chvíli. ZORA preto porovná zoznam bodov pred volaním a po ňom, počká naň a rozhoduje poradové číslo. Mladší bod ukáže ako hotový aj s jeho časom. Limit 24 hodín nemení.
- **Ochranu disku s Windows**, ktorá sa ešte nikdy nepoužila, Windows s prvým bodom zapne sám. ZORA prečíta jej stav pred volaním aj po ňom, okno to povie vopred aj v súhrne a „Vrátiť zmeny“ ju zase vypne. Pôvodný stav je v zázname ešte pred volaním, takže to platí aj po páde. Kto ochranu vypol sám, tomu ju ZORA nezapne: bod nevznikne a okno to povie vopred. Či sa už používala, hovorí hodnota `SRInitDone`, ktorú Microsoft neopisuje, preto sa iba číta. Body ZORA nemaže nikdy.
- **Keď sa bod vytvoriť nedá** (politika správcu, vypnutá ochrana, núdzový režim, málo miesta), ZORA povie prečo a pokračuje. Každú zmenu vie vrátiť aj bez neho zo svojho záznamu; zastavenie by nechalo bez nastavenia práve počítače, kde ochranu niekto vypol zámerne.
- **Windows pritom program volá späť.** Kto to smie, určuje zoznam od Microsoftu: systém, jeho služby a správca. `SrClient.dll` sa berie iba zo `System32`.
- **WMI** sa použije iba tam, kde iné rozhranie nie je: zoznam bodov, vypnutie ochrany a stav SMB 1 bez práv správcu. Otázky sú stále texty v programe.

## Protokol SMB 1

Voľbu „Odobrať starý protokol SMB 1“ ZORA vopred nezaškrtne: starému sieťovému úložisku alebo kopírke by zobrala spojenie. Vo Windows 11 býva protokol vypnutý, vtedy je „Už nastavené“.

- **Stopy používania** ukáže okno pri voľbe: udalosť 32002 v denníku `SmbClient/Security`, sieťové disky a pripojenia konta a priečinky, ktoré počítač zdieľa. Podľa nich ho navrhne alebo nenavrhne aj rozbor počítača. Žiadna stopa nie je dôkaz, že ho nepoužíva nič, a ZORA to povie.
- **Odobratie a vrátenie** robí skrytá časť cez DISM API z pevne určenej súčasti `SMB1Protocol`; názov od okna neprijme. „Treba reštart“ nie je chyba. Uprostred sa zrušiť nedá, stav po zrušení by nebol známy, preto také tlačidlo okno nemá.
- **Vrátia sa presne tie časti, ktoré boli zapnuté.** Kto mal iba prístup k iným zariadeniam, tomu sa zdieľanie z tohto počítača nezapne.
- **Čo sa sľúbiť nedá:** keď súbory protokolu v počítači už nie sú, Windows ich nemusí stiahnuť a vrátenie sa nepodarí. ZORA to povie a záznam ostane.
- DISM vie používať dočasný priečinok a spúšťa si pomocný program s právami správcu. ZORA mu preto založí vlastný chránený priečinok v System32 s náhodným názvom, kam zapíše iba správca a systém, a po práci ho uprace; zvyšok po páde zmaže ďalší beh a dotýka sa iba priečinkov presného tvaru. Skúška overuje, odkiaľ pomocný program beží aj že priečinok nezostáva.

## Keď sa beh vrátiť nedá

Behy sa vracajú od posledného, takže jeden nevratný by zakryl všetky skoršie.

- **Čo na počítači už nie je**, napríklad služba, ktorú Windows odstránil, alebo čo teraz určuje niekto iný, napríklad správca domény, sa počíta ako vybavené. ZORA to povie aj s dôvodom.
- **Službe** sa spôsob spúšťania vráti vždy, aj keď sa ju potom nepodarí spustiť. ZORA to povie ako čiastočný výsledok; službu, ktorá sa nespustí, nenechá zakázanú.
- **Neúspech a odmietnutá položka**, napríklad voľba, ktorú novšia ZORA nepozná, v zázname ostávajú a vrátenie sa dá skúsiť znova.
- **Uzavrieť beh** smie iba človek, a to až po neúspechu. Okno predtým ukáže, čo ostane zmenené a aký bol pôvodný stav. Aj uzavretie sa začne pokusom o vrátenie, takže zahodiť záznam bez neho nevie ani ten, kto ovládne okno. Záznam počítača zmaže iba skrytá časť, teda po potvrdení UAC.
- **Poškodený záznam** sa uzavrieť nedá, lebo sa nedá povedať, čo by ostalo zmenené.

## Čo smie stránka okna

Stránka okna je celá v programe, nemá prístup na sieť a údaje vkladá iba ako text. Volať vie iba týchto tridsať príkazov, iné povolenie nemá:

| Príkaz | Čo prijme | Čo urobí |
|---|---|---|
| `overview` | nič | vráti zoznam volieb |
| `inspect` | označenia volieb, programov a aplikácií, prípadne napísané názvy a údaje o sieťovom disku bez hesla | zistí ich stav a napísané posúdi, iba číta |
| `apply` | to isté a heslo k sieťovému disku | nastaví ich, programy stiahne a nainštaluje, aplikácie odoberie kontu |
| `stop` | nič | zruší sťahovanie programov, ktoré práve beží |
| `added` | nič | ukáže programy, ktoré pridala ZORA, iba číta |
| `uninstall` | nič | odinštaluje ich; ktoré to sú, určuje záznam na počítači |
| `removed` | nič | ukáže aplikácie, ktoré ZORA kontu odobrala, iba číta |
| `restore` | nič | vráti ich kontu; ktoré to sú, určuje záznam konta |
| `last` | nič | ukáže, čo by sa vrátilo, iba číta |
| `undo` | či beh po pokuse uzavrieť | vráti posledný beh; ktorý to je, určuje záznam na počítači |
| `show_log` | nič | požiada Prieskumníka, aby ukázal posledný záznam alebo správu, inak denník; súbor sa neotvorí |
| `profiles` | nič | vypíše názvy profilov na dvoch miestach |
| `load_profile` | názov profilu a ktoré z dvoch miest | prečíta a overí ho, výber zmení až stránka |
| `save_profile` | názov, miesto, vzhľad a výber | uloží ho; existujúci prepíše iba po potvrdení |
| `audit` | nič | zistí prehľad počítača a stav volieb a zostaví z nich návrh, iba číta |
| `comparison` | nič | ukáže posledné porovnanie pred a po; po reštarte najprv zmeria stav a zapíše ho do súboru konta |
| `startup_programs` | nič | vypíše programy po štarte s radou, iba číta |
| `signature` | označenie programu po štarte | povie, či má jeho súbor platný podpis; súbor si nájde program |
| `open_settings` | jedno zo šiestich označení | otvorí voliteľné aktualizácie, úložisko, programy po štarte alebo predvolený prehliadač (Chrome, Edge, Firefox) v Nastaveniach Windows |
| `restart` | nič | požiada Windows o bežný reštart, ak ho potrebuje posledný beh a nič nebeží |
| `note_activity` | druh činnosti, označenie a krátky text, pri chybe stránky jej text | zapíše riadok do denníka, iné neurobí nič |
| `keep_diary` | áno alebo nie | zapne alebo vypne denník pre konto |
| `clear_diaries` | nič | zmaže denníky tohto počítača; ktoré to sú, určuje program |
| `preview_report` | poznámku človeka | zloží správu pre vývojára a vráti jej text, neuloží nič |
| `save_report` | poznámku a či ju človek prezeral | uloží ju ako nový súbor do `logy` a vráti, kde je |
| `check_version` | či si to človek vypýtal | zistí novú verziu ZORY, inak najviac raz za deň |
| `fetch_version` | nič | stiahne ju, overí a ukáže v Prieskumníkovi; ktorá to je, určuje podpísaný zoznam |
| `skip_version` | nič | oznámenú verziu už nepripomenie |
| `keep_checking` | áno alebo nie | zapne alebo vypne zisťovanie pre konto |
| `show_release` | nič | otvorí v prehliadači stránku posledného vydania; adresu má program napevno |

- Označenia sa hľadajú v katalógu, neznáme alebo opakované sa odmietnu. Názov smie byť iba pri voľbe, ktorá si ho pýta, a rovnako písmeno, cesta v sieti a meno. Inú cestu, adresu, príkaz ani hodnotu stránka poslať nevie.
- `apply`, `undo`, `uninstall` a `restore` posielajú priebeh kanálom, ktorý si stránka vytvorí pri volaní. Všeobecné udalosti Tauri povolené nie sú.
- Naraz beží jedna práca a okno sa počas nej nezavrie. Druhé okno toho istého konta zastaví zámok `praca.lock`; zanikne aj s programom, ktorý spadol.
- Potvrdenie: zameranie na tlačidle, ktoré mení, nikdy nie je. Prvých 0,7 sekundy a pri dvojkliku neplatí a podržaný Enter sa nepočíta.
- **Protichodné voľby:** dve voľby, ktoré by to isté miesto nastavili rôzne, sa v katalógu musia vylučovať, inak ho ZORA odmietne. Stránka z nich nechá zaškrtnutú jednu, nespolieha sa však na to nikto: odmietne ich program pri `apply`, pri čítaní aj ukladaní profilu, v behu bez otázok a znova aj skrytá časť.
- **Nastavenia Windows:** adresy `ms-settings:` sú iba v programe, stránka pošle označenie. S právami správcu ich ZORA neotvorí nikdy: ktorý program adresu otvorí, si konto v registri vie zmeniť samo a dostal by ich aj ten.
- **Reštart** sa prijme iba po behu tohto okna, ktorého zmeny ho potrebujú; ďalší beh ponuku zruší. ZORA ho nepýta sama, programy násilím nezatvára a človek ho musí potvrdiť. Beh bez otázok reštartovať nevie, iba to oznámi.
- Otázka UAC patrí oknu ZORY, takže neostane schovaná za ním.

## Inštalácia programov

Čo sa dá nainštalovať, určuje zoznam `catalog/programy.json` zabudovaný v programe: presná verzia, adresa, dĺžka, odtlačok SHA-256, pevné parametre a cieľ v `Program Files`. Okno ani stránka ho zmeniť nevedia. Winget ZORA nepoužíva. Chrome pevný odtlačok nemá, čo z toho plynie, je v [samostatnej časti](#chrome-podpis-namiesto-odtlačku).

**Cesta súboru**

1. Okno zistí, čo v počítači už je. Nainštalovaný program sa nechá tak, aj keď je starší; ZORA to iba povie. Spozná ho podľa kľúča a názvu v zozname nainštalovaných, balík MSI aj podľa kódu, ktorý majú spoločný všetky jeho verzie (`UpgradeCode`).
2. Súbor hľadá v priečinku `Zora-programy` vedľa programu, inak ho stiahne od vydavateľa. Overí dĺžku aj odtlačok a drží ho proti zmene. Výpadok siete alebo málo miesta vyradí iba ten jeden program. Až keď sú pripravené všetky, opýta sa Windows na povolenie.
3. Skrytá časť znova overí označenia, vek údajov, číslo zoznamu aj to, čo je nainštalované, a **sama sa opýta človeka** vo vlastnom okienku na názvy, verzie a vydavateľov. Bez „Áno“ si žiadny obsah nevypýta.
4. Založí v `Program Files` nový priečinok s náhodným názvom, kam majú prístup iba SYSTEM a Administrators. Prevezme doň presne toľko bajtov, koľko určuje jej zoznam.
5. Súbor zavrie, otvorí ho tak, že ho už nikto nezmení, a z disku spočíta odtlačok. Keď nesedí, nespustí sa.
6. Zapíše „začaté“, spustí inštalátor a počká. Úspech je návratový kód a zároveň program v zozname nainštalovaných v správnej verzii.
7. Doplní záznam a priečinok zmaže.

| Kto a čo skúsi | Čo tomu bráni |
|---|---|
| Podvrhne server, presmeruje inam alebo vymení súbor v priečinku `Zora-programy` | Rozhoduje dĺžka a odtlačok v programe. Presmerovať sa dá iba na https, spojenie s nedôveryhodným certifikátom sa odmietne. |
| Ovládne okno a pošle iný obsah, kratší, dlhší alebo zmenený až uprostred | Skrytá časť počíta odtlačok z vlastnej kópie. Kratší obsah ukončí spojenie, bajt navyše sa do súboru nedostane. |
| Ovládne okno a vypýta si iné programy, než človek vybral | V okienku skrytej časti vidno, čo sa naozaj ide inštalovať. Patrí programu s právami správcu, preto naň Windows program bez nich nepustí kliknúť ani písať; na okienko, ktoré kreslí systém sám, by ho pustil. Výnimku majú podpísané programy na uľahčenie prístupu (UIAccess) a prekryť sa dá, pozri nižšie. Predvolené je „Nie“ a po štyroch minútach platí tiež. |
| Vymení súbor medzi overením a spustením alebo k nemu pridá knižnicu | Do priečinka sa bežné konto nedostane a súbor je od overenia do konca otvorený tak, že sa zmeniť nedá. |
| Nastraží knižnicu v `TEMP`, zmení premenné prostredia alebo profil konta | Inštalátor dostane krátke prostredie zložené z ciest, ktoré určí Windows. `TEMP`, `TMP` aj priečinky profilu smerujú do chráneného priečinka. Rovnaké prostredie si hneď na začiatku nastaví aj skrytá časť, premenné konta zahodí všetky. |
| Prepíše v konte premenné počítača, napríklad `ProgramData`, aby podľa nich balík MSI zapisoval inam | Skrytá časť pred balíkom MSI, aj pred jeho odinštalovaním, prečíta premenné svojho konta a pri takej ho odmietne; povie, čo s ňou. Prečo to nie je úplné, je nižšie. |
| Podvrhne v konte, že k známemu balíku MSI patrí cudzí | Do záznamu sa zapíše iba balík s presným kódom zo zabudovaného zoznamu, cudzí preto ZORA nikdy neodinštaluje. Podvrh dosiahne nanajvýš to, že sa program nenainštaluje. |
| Zapíše v konte, že balík MSI už ponúkol, a pridá k nemu vlastnú úpravu (transformáciu) | Windows Installer takú úpravu pri inštalácii pre celý počítač naozaj otvorí, skúška to potvrdila. Skrytá časť preto balík neinštaluje ani neodinštaluje, keď má o ňom alebo o inej jeho verzii konto vlastný zápis. Prečo to nie je úplné, je nižšie. |
| Zapíše do registra konta starý cieľ inštalácie | Cieľ v `Program Files` sa zadá vždy; zoznam bez neho neprejde kontrolou. |
| Kliká na okná inštalátora s právami správcu, napríklad aby z nich otvoril prehliadač | Inštalátor beží na oddelenej ploche, ktorú nevidí človek ani programy jeho konta. |
| Nechá po inštalátore bežať program s právami správcu | Inštalátor je v úlohe Windows, z ktorej jeho potomkovia nevedia odísť. Čo po ňom pol minúty beží ďalej, sa ukončí. Službu ani naplánovanú úlohu to nezastaví; čo program pridáva, vypíše skúška zoznamu. |
| Spustí naraz dve inštalácie | Druhá ZORA sa odmietne, zámok v `Program Files` bežné konto nevytvorí. Odmietne sa aj vtedy, keď ešte pracuje inštalátor z minula. |
| Podvrhne odinštalátor | Záznam aj zoznam nainštalovaných sú v `HKLM`. Spustí sa iba `.exe` v priečinku toho programu v `Program Files` s parametrami, ktoré si ZORA zapísala, alebo balík MSI podľa jeho kódu. Rovnaký program v inom priečinku patrí človeku a ZORA sa ho nedotkne. |
| Spustí starú pravú ZORU so starým zoznamom | Program, ktorý niekto naposledy overil pred viac než 180 dňami, sa nenainštaluje; ak sa sám neaktualizuje, stačí 120 dní. Kontroluje to aj skrytá časť. Pri hodinách posunutých pred deň overenia tiež nie. Najvyššie číslo zoznamu, s akým sa inštalovalo, si skrytá časť pamätá v `HKLM\SOFTWARE\Zora` a s nižším už nenainštaluje nič. |

**Nehody.** Keď zmizne okno, rozbehnutá inštalácia sa dokončí a zapíše, ďalšia sa nezačne. Inštalátor, ktorý neskončí do limitu, sa násilím neukončí; ZORA to povie, ďalšie programy vynechá a kým pracuje, nezačne nič ani nabudúce. Po páde skrytej časti ostane záznam „začaté“ a chránený priečinok. Ďalší beh ho uprace, ale najprv zistí, či v ňom niečo nebeží alebo nie je otvorené; ak áno, nezmaže z neho nič. Program z prerušenej inštalácie sa dá nainštalovať znova a potom odinštalovať, záznam o ňom sa dovtedy nestratí.

**Odinštalovanie** je oddelené od „Vrátiť zmeny“. Ponúkne iba programy so záznamom, že ich pridala ZORA, a tiež ho treba potvrdiť v okienku. Program nájde podľa kľúča zo záznamu, podľa názvu iba v priečinku, kam ho dala. Keď tam ostali súbory bez programu v zozname, povie to a záznam nechá. Súbory človeka a nastavenia programov ZORA nemaže.

**Bez otázok** sa programy neinštalujú, okienko by nemal kto potvrdiť.

**Čo sa zaručiť nedá**

- Že je program od vydavateľa bez chýb a že jeho server nenapadli skôr, než sme odtlačok zapísali. Kontrola na GitHube overí, že súbor od vydavateľa je stále ten zo zoznamu, a skúšobne ho nainštaluje. S iným zdrojom, napríklad so zoznamom wingetu, treba odtlačok porovnať ručne, keď sa program pridáva; nestráži to nič.
- Čo inštalátor urobí po spustení. Má práva správcu a číta aj register konta, pod ktorým beží. Preto do zoznamu nepatrí program, ktorý pridáva ovládač, a služba musí byť v popise.
- Balík MSI vykonáva služba Windows Installer. Tá naše prostredie, plochu ani úlohu nemá a premenné si číta z registra konta, ktoré dalo povolenie, trvalé aj dočasné. Skúška to potvrdila: s prepísaným `ProgramData` a `PUBLIC` vytvoril účet systému odkazy na podvrhnutom mieste, cudzí program sa nespustil. Rovnako číta z konta zápisy o balíkoch, a teda aj cudziu úpravu balíka. Skrytá časť preto premenné aj zápisy overí pred otázkou, pred prenosom aj tesne pred spustením. **Medzi posledným overením a tým, ako si ich služba prečíta, ostáva krátka medzera.** Využiť ju vie iba program pod tým istým kontom, a ten môže rovnako počkať na ktorýkoľvek iný balík MSI. Otvorený kľúč registra nikomu nebráni doň zapisovať. Odobrať kontu právo zapisovať do vlastného kľúča by šlo, ale ZORA by menila konto s právami správcu a po páde by mu premenné ostali zamknuté. Úplne by medzeru zavrelo iba spustenie balíka pod účtom systému cez službu alebo naplánovanú úlohu; to ZORA nerobí. Zápisy o balíkoch, nie však premenné, by služba prestala z konta čítať aj s politikou počítača `DisableUserInstalls` s hodnotou 1; ZORA by ju musela na chvíľu zapnúť a po páde by ostala, preto ju zatiaľ nepoužíva. Či balík nečíta z konta ešte niečo iné, treba posúdiť pri jeho pridaní.
- Že okienko niečo neprekryje. Program konta môže nad ním nakresliť vlastné okno a človeka zmiasť, podpísaný program s UIAccess by naň vedel aj kliknúť. Získali by tým iba inštaláciu programu zo zoznamu. Okienko na vlastnej ploche, ako ju má otázka Windows, by tomu zabránilo, ale čítačka obrazovky spustená pod kontom by ho neprečítala a nevidiaci človek by ostal pred tichou obrazovkou. Preto ho ZORA zatiaľ nemá.
- Podpis vydavateľa sa v počítači pri programoch s odtlačkom nekontroluje. Odtlačok je prísnejší; podpis a meno v ňom overuje kontrola zoznamu na GitHube.
- Že súbor príde priamo od vydavateľa. Niektorí ho rozdávajú cez zrkadlá, teda cudzie servery; pri takom programe to stojí v opise. Drží to iba odtlačok v programe.

Defender aj ostatné ochrany ostávajú zapnuté. Keď niektorá inštalátor zastaví, ZORA to povie a nič neobchádza.

### Chrome: podpis namiesto odtlačku

Google dáva balík Chrome iba na adrese bez čísla verzie a pri každom vydaní ho na nej vymení. Pevný odtlačok by o pár dní prestal platiť. Chrome má preto v zozname pravidlá (`latest`) a rozhoduje `crates/zora-core/src/programs/latest.rs`. **Záruka je slabšia:** pri ostatných programoch ide o presne ten súbor, ktorý niekto vyskúšal, tu o ktorýkoľvek dosť nový Chrome od Google. Okno to hovorí pri programe, v potvrdení aj v okienku skrytej časti.

Výnimku má jediný program. Jeho označenie, server, meno v podpise, kľúč certifikačnej autority aj kód balíka sú priamo v kóde, zoznam ju inému dať nemôže; odmietne ho `cargo xtask catalog` aj program pri štarte.

**Skrytá časť overuje vlastnú kópiu** v chránenom priečinku, a to v tomto poradí. Pri prvej chybe skončí a nič ďalšie už nečíta:

1. Dĺžka: 100 až 500 MB. Pošle ju okno pred obsahom; mimo rozsahu sa spojenie ukončí.
2. Podpis Authenticode cez Windows, výslovne ako podpis balíka MSI, a celá reťaz certifikátov bez jedinej výhrady. Výhrady, ktoré si konto vo Windows vie vypnúť, napríklad koniec platnosti, tu platia vždy.
3. Meno aj organizácia v certifikáte sú presne `Google LLC` a reťaz ide cez certifikačnú autoritu s presne tým kľúčom, ktorý je v zozname (DigiCert Trusted Root G4). Cez tú istú musí ísť aj časová pečiatka. Porovnáva sa kľúč, nie certifikát: k tomu istému kľúču ich býva viac a ktorý Windows použije, závisí od počítača.
4. V celom súbore nie sú pridané nastavenia inštalácie. ZORA hľadá značku `Gact2.0Omaha` na troch miestach a rozhoduje najhorší nález: (a) surovo v celom súbore po prvú nulu; (b) presne tam a tak, ako ich podľa zdrojového kódu Chromia číta inštalátor Google — v posledných 80 KiB súboru podľa dvoch bajtov dĺžky za značkou, aj cez nulu, pričom každá značka tam musí mať dĺžku nula; (c) v prúde `\5DigitalSignature`, ktorý podpis nekryje a ktorý Windows poskladá zo sektorov. Pozri nižšie.
5. Až teraz sa balík otvorí cez Windows Installer, iba ako databáza na čítanie. Názov výrobku, výrobca a `UpgradeCode` musia sedieť, balík musí byť pre procesor tohto počítača a verzia aspoň tá zo zoznamu.

Súbor je od prvého kroku až do konca inštalácie otvorený tak, že ho nikto nezmení, a inštaluje sa práve on. Overí sa ešte pred otázkou, aby v okienku bola skutočná verzia prečítaná z neho. Iba pri Chrome si teda skrytá časť vypýta obsah pred „Áno“; bez neho sa nespustí nič a kópia sa zmaže. Okno urobí to isté overenie skôr, než sa Windows opýta na povolenie, a navyše zistí na internete, či certifikát niekto neodvolal.

| Kto a čo skúsi | Čo tomu bráni |
|---|---|
| Ovládne server Google alebo sieť | Bez platného podpisu Google súbor neprejde. Presmerovať sa pri Chrome nedá nikam, ani na iný server https. Kto by ovládol server, vie dať iný pravý Chrome, nie však starší než ten zo zoznamu. |
| Podpíše súbor vlastným certifikátom s menom Google a pridá ho medzi dôveryhodné v konte alebo v počítači | Windows taký podpis označí za platný. ZORA nie, lebo pozná kľúč certifikačnej autority, a jeho odtlačok si počíta sama. |
| Ukradne pravý kľúč Google | Podpis bude pravý. Okno zistí odvolaný certifikát, skrytá časť iba to, čo zakázal sám Windows, lebo na internet nechodí. **Kto má ukradnutý kľúč aj ovládnuté okno, prejde.** |
| Podá iný program podpísaný Google, napríklad Chrome Beta | Nesedí názov výrobku ani `UpgradeCode`. |
| Podá starší Chrome so známou chybou | Verzia je nižšia než v zozname. Medzi verziou zo zoznamu a dnešnou môže byť Chrome s chybou, ktorú už Google opravil; po inštalácii sa aktualizuje sám. Zoznam starne ako pri ostatných programoch, po 180 dňoch ZORA Chrome neinštaluje. |
| Dopíše do pravého balíka nastavenia inštalácie | Google si ich číta za značkou `Gact2.0Omaha` na konci súboru a **podpis ich nechráni**. Skúška potvrdila, že text dopísaný medzi nuly nechá podpis platný a zmení, čo sa nainštaluje; takto sa dá Chrome prihlásiť aj do cudzej správy na diaľku. Podľa zdrojového kódu Chromia inštalátor Google číta posledných 80 KiB súboru: v nich poslednú značku a za ňou presne toľko bajtov, koľko udávajú dva bajty dĺžky, aj cez nulu. ZORA číta ten istý koniec rovnako a prijme iba značku s dĺžkou nula, akú má pravý súbor; navyše prezrie surovo celý súbor aj prúd podpisu. S pridaným nastavením — priamo aj za nulou, v koncovom priestore aj v inom sektore prúdu — balík odmietne; odmietne ho aj pri nenulovej dĺžke bez nastavenia alebo keď značku v prúde vôbec nenájde: čítal by si nastavenia inak, než ZORA pozná. |
| Vymení súbor medzi stiahnutím a kópiou | Rozhoduje kópia, do ktorej bežné konto nezapíše. |
| Pridá k balíku transformáciu, vlastnosť alebo premennú z konta | Parametre balíka určuje iba ZORA a Chrome žiadne nemá. Zápis o balíku ani prepísané premenné v konte neprejdú, pozri vyššie; ostáva tá istá krátka medzera ako pri každom balíku MSI. |

**Bez internetu** overenie funguje, súbor vie prísť z priečinka `Zora-programy`. Odvolanie certifikátu sa vtedy nezistí. Na počítači, ktorý ešte nikdy nebol na internete, môže koreňový certifikát chýbať; ZORA to povie a Chrome nenainštaluje.

**Po inštalácii** Chrome mení a aktualizuje Google, nie ZORA. Pridá služby `GoogleUpdaterService…`, `GoogleUpdaterInternalService…` a `GoogleChromeElevationService`, úlohu `GoogleUpdaterTaskSystem…` a v bráne Windows pravidlo pre mDNS. Aktualizácia nemení kód balíka, preto ho ZORA nájde a odinštaluje aj potom. Aktualizátor sa po odinštalovaní Chrome odoberie sám, do minúty. Ostanú prázdne kľúče v `HKLM\SOFTWARE\WOW6432Node\Google`, prípadne dočasné súbory vo `Windows\SystemTemp` a profily ľudí, tie ZORA nemaže.

**Keď Google zmení meno v podpise, certifikačnú autoritu, kód balíka alebo značku,** Chrome sa prestane inštalovať, kým nevyjde nová ZORA. Týždenná kontrola zoznamu na GitHube to zistí a povie, kto súbor podpísal (`cargo xtask package`).

## Upratovanie Windows

Odoberá predinštalované aplikácie **iba prihlásenému kontu**. Robí to okno bez práv správcu, skrytá časť o tom nevie a aplikáciu v žiadosti odmietne ako neznámu voľbu. Kód je v `crates/zora-core/src/apps` a `crates/zora-win/src/packages.rs`.

- **Čo sa dá odobrať**, určuje zoznam `catalog/aplikacie.json` zabudovaný v programe. Nič z neho nie je vopred zaškrtnuté, šablóna ani návrh to nezmenia. Profil aplikáciu označiť vie, okno na to pri načítaní upozorní.
- **Čo odobrať nesmie nikdy:** Obchod, zabezpečenie, Edge a WebView2, kodeky, rámce, nástroje na bežnú prácu a čokoľvek, čo podpísal samotný Windows. Zoznam s takou aplikáciou sa odmietne celý, pri kontrole (`cargo xtask catalog`) aj pri štarte programu.
- **Potvrdenie** vypíše mená a povie, že sa zmažú aj údaje aplikácie v konte. Tie ZORA nezálohuje a vrátiť ich nevie.
- **Vrátenie nepotrebuje internet:** súbory aplikácie ostávajú v počítači, kým ju má iné konto alebo čaká na nové, a Windows ju kontu iba znova zapíše. S ňou mu pridá aj spoločné knižnice, ktoré aplikácia potrebuje a konto ich ešte nemalo. Či čaká na nové, zistí ZORA vopred v registri (`AppxAllUserStore\Applications`); Microsoft ten kľúč neopisuje, preto sa iba číta. Čo majú iné kontá, z obyčajného konta nevidno, vtedy ZORA povie, že návrat nie je istý. O výsledku rozhodne vždy až nový pohľad do balíkov konta.
- **Bežiacu aplikáciu** ZORA nezatvorí, vynechá ju a povie to.
- **Vlastný záznam** `%LOCALAPPDATA%\Zora\aplikacie.json` má iba rodinné a celé mená odobratých balíkov. Uloží sa skôr, než sa niečo odoberie. Nie je to poradie behov: čo sa vrátiť nedá, nezdrží ostatné aplikácie ani „Vrátiť zmeny“.
- **Záznamu sa neverí:** kto ovláda konto, vie doň zapísať čokoľvek, vráti sa však iba aplikácia zo zabudovaného zoznamu. Taký program môže aplikácie konta odoberať a vracať aj bez ZORY.
- **Voľba „Spustiť ako správca“ a cudzie konto:** aplikácie sa vynechajú rovnako ako ostatné voľby konta. Bez otázok tiež, zmazanie údajov nemá kto potvrdiť.
- Odobratie a vrátenie robí Windows cez `PackageManager`, PowerShell ZORA nespúšťa.

Čo sa zaručiť nedá: že Microsoft aplikáciu nevráti sám pri veľkej aktualizácii. Miesto na disku ani rýchlosť ZORA nesľubuje.

## Profil

Profil (`*.json`) je uložený výber. Môže prísť od kohokoľvek, preto je to nedôveryhodný údaj.

- Vie iba to, čo človek v okne: označenia volieb, programov a aplikácií z katalógu, texty overené tými istými pravidlami, vzhľad a deň alebo noc. Cestu, príkaz ani hodnotu registra v ňom ZORA nepozná a neznáme pole odmietne.
- Najviac 64 KB, UTF-8, žiadne pole ani voľba dvakrát. Pri jedinej chybe sa odmietne celý. ZORA povie, čo je zle a kde (riadok alebo poradie voľby), z obsahu súboru neukáže nič.
- **Heslo:** formát preň nemá miesto. Zo sieťového disku sa uloží iba písmeno, cesta a meno; heslo stránka pri ukladaní ani neposiela a program by také pole odmietol. Súbor s poľom, ktorého názov hovorí o hesle, sa odmietne celý, aj keby bol inak v poriadku. Heslo zapísané pod iným názvom alebo ako názov skupiny ZORA rozpoznať nevie.
- Voľba, ktorú táto verzia nepozná, sa vynechá a povie sa to.
- Pole `dennik` hovorí, či si ZORA má písať podrobný denník. ZORA ho zapíše, iba keď je denník vypnutý; taký profil má verziu formátu 2. Staršie profily platia bez zmeny.
- Pole `nova_verzia` vie zisťovanie novej verzie iba zakázať: čo si konto vyplo, cudzí profil nezapne. ZORA ho zapíše, len keď je zisťovanie vypnuté; taký profil má verziu formátu 3. Zákaz platí pre spustenie s týmto profilom a okno ho povie.
- Program po štarte je v profile iba ako miesto a názov. Použije sa, len keď na počítači taký je, a chránený sa nevypne ani z profilu.
- Stránka posiela iba názov: písmená latinky, číslice, medzera, pomlčka a podčiarkovník, najviac 40 znakov, nie vyhradené meno Windows. Cestu z neho zloží program, a to iba vedľa seba alebo do `%LOCALAPPDATA%\Zora\profily`.
- Odkaz namiesto súboru sa neprečíta a cez odkaz sa nezapíše. Ukladá sa cez dočasný súbor a premenovanie.
- Načítanie nič nenastaví. Zmeny treba potvrdiť tak ako vždy, preto aj cudzí `Zora.json` vedľa programu iba ponúkne iný výber.
- Vlastné odkazy majú v profile pole `odkazy` s názvom priečinka a zoznamom, domovská stránka je obyčajný text. Verzia formátu sa kvôli nim nemení: staršia ZORA tieto voľby nepozná, vynechá ich a povie to.
- Názov počítača a skupiny je v profile čitateľný. Názov počítača sa uloží, iba keď to človek výslovne chce.

## Beh bez otázok

`Zora.exe --bez-otazok <názov>` a `--iba-ukaz <názov>` pracujú podľa profilu vedľa programu. O tomto režime sa rozhodne pred načítaním okna. Neznámy, chýbajúci alebo nadbytočný parameter je chyba s kódom 4; okno ani okienko sa neotvorí nikdy.

- **Pod prihláseným kontom** platí všetko ako pri okne: konto mení program sám, počítač skrytá časť po jednom potvrdení UAC. Kde nikto nie je pri obrazovke (relácia 0), sa nepýta a voľby počítača vynechá.
- **S právami správcu alebo pod kontom SYSTEM** vykoná žiadosť ten istý kód ako v skrytej časti (`serve`): voľby hľadá vo vlastnom katalógu, texty overí znova a pôvodný stav uloží do `HKLM`. Skrytá časť profil nečíta a jej reč sa nezmenila.
- S týmito právami ZORA nezapíše do profilu konta ani vedľa programu nič, ani záznam a denník: bežné konto by tam mohlo nastražiť odkaz. Z priečinka programu číta jedine zvolený profil. Krátky výsledok posledného behu (najviac 4000 znakov, bez mien) je v `HKLM\SOFTWARE\Zora`, hodnota `PoslednyBeh`; prečíta ho každý, zapíše iba správca.
- **Voľby konta** sa s právami správcu vynechajú vždy, aj vstavanému správcovi a pri vypnutom UAC. Povie to kód 6 (pri inej chybe 2 alebo 3) aj výsledok.
- **Názov počítača** sa nastaví iba z profilu, ktorý sa volá rovnako, napríklad `PC-01.json`. Zo spoločného profilu sa vynechá, inak by ho dostalo viac počítačov.
- **Sieťový disk** sa vynechá, aj keď v profile je: heslo k nemu tam nikdy nie je a pýtať sa niet koho. **Programy** a **odobratie aplikácií** tiež, nemá ich kto potvrdiť. **Novú verziu** beh bez otázok nezisťuje.
- **Opakované spúšťanie** nič nehromadí: keď niet čo meniť, nevznikne záznam na vrátenie a textový záznam nahradí predošlý taký (`log-<počítač>-bez-zmeny.txt`).
- **Vrátenie:** beh s právami správcu nemá záznam konta. „Vrátiť zmeny“ v okne ho ponúkne podľa záznamu v `HKLM`. Vráti sa sám, skorší beh konta príde na rad až po ňom.
- Otázku UAC, na ktorú nikto neodpovie, zavrie Windows. Celý beh má navyše strop 30 minút.

**Nedáva to programu pod kontom používateľa viac než skrytá časť?** Taký program môže cez UAC spustiť `Zora.exe --bez-otazok` s vlastným profilom. Človek uvidí tú istú otázku pre ten istý súbor a po potvrdení sa vykoná to isté, čo vie žiadosť skrytej časti: voľby počítača z katalógu a tri overené názvy, raz. Vrátiť zmeny takto nejde. Navyše sa s právami prečíta jeden súbor, ktorý musí ležať vedľa programu, nesmie byť odkazom a jeho obsah sa nikde neukáže, a prepíše sa krátky text v `HKLM`.

**Kto spúšťa ZORU hromadne, ručí za priečinok.** Kto môže meniť `Zora.exe` alebo profil vedľa neho, rozhodne, čo sa s právami správcu spustí. Priečinok má byť pre bežné kontá iba na čítanie.

## Denník a správa pre vývojára

Denník (`dennik-<počítač>-<čas>.txt`) je v `%LOCALAPPDATA%\Zora\logy` a kópia v `logy` vedľa programu. Predvolene je zapnutý. Správa (`sprava-…`) vznikne iba na žiadosť človeka alebo keď sa okno nepodarí otvoriť. Nič z toho ZORA nikam neposiela.

**Čo v denníku je:** verzia a commit, vydanie Windows, práva, druh miesta, odkiaľ program beží, verzia WebView2, čo človek stlačil a zaškrtol (označeniami), každý príkaz stránky s trvaním, výsledkom a textom chyby, čo sa nedalo zistiť, každý zápis (miesto, nie hodnota), začiatok, koniec a kód skrytej časti, odkaz na záznam behu, pády.

**Čo v ňom nie je:** heslo, texty z polí (iba že sa do poľa písalo), hodnoty nastavení, meno konta a počítača, cesty v sieti, priečinky iných kont a názov profilu. Premenlivý text prejde čistením, v texte chyby aj pádu sa nahradí aj to, čo človek práve napísal. Názov počítača je iba v názve súboru, aby sa súbory z viacerých počítačov dali rozlíšiť. Čistenie nahrádza známe texty: meno iného človeka, ktoré by Windows vložil do chyby mimo cesty, nespozná. V správe je navyše poznámka človeka; heslo, ktoré do nej sám napíše, ZORA rozpoznať nevie, preto pred tým pri poli varuje.

| Kto a čo skúsi | Čo tomu bráni |
|---|---|
| Ovládne stránku a zaplaví denník alebo v ňom napodobní riadky | Hlásenie má pevný tvar. Označenie smie mať iba písmená, číslice, bodku, pomlčku a podčiarkovník; názov programu po štarte sa zapíše, iba keď ho ZORA v počítači naozaj našla, inak ostane len jeho miesto. Text sa skráti, chýb stránky je najviac 20 po 2 000 znakov a stránka spolu nezaplní viac než polovicu denníka. Riadiace znaky, iné konce riadka a znaky, ktoré menia smer textu, sa nahradia medzerou. |
| Zaplní disk | Denník má najviac 512 KB a uchová sa posledných 10, správa má najviac 2 MB a uchová sa 20, záznamov behov sa uchová 50. Platí to pre každý počítač a na každom mieste zvlášť; staršie zmaže ZORA sama, a to iba súbory s presným tvarom svojho názvu. |
| Nastraží odkaz v `logy` | Platia rovnaké pravidlá ako pre záznam: priečinok nesmie byť odkaz, vzniká vždy nový súbor a do správy sa cez odkaz nečíta. Pri mazaní sa odkazy vynechajú. |
| Spustí `--sprava` s právami správcu | Správa nevznikne a okienko vysvetlí prečo. Platí to isté pravidlo ako pre otvorenie okna, takže kontu, ktoré má práva správcu stále, na vlastnej ploche vznikne. |
| Podstrčí profil, ktorý denník vypne | Denník sa vypne iba pre spustenie s týmto profilom a okno to povie. Záznam zmien, záznam na vrátenie ani údaj o páde vypnúť nevie. |

**Pád skrytej časti** sa zapíše do `HKLM\SOFTWARE\Zora`, hodnota `PoslednaChyba` (najviac 1 000 znakov, bez mien). Do súborov konta táto časť nezapisuje a cez kanál sa pád neposiela: spojenie môže byť práve uprostred správy a jej reč sa kvôli tomu nezmenila. Okno údaj prečíta, keď skrytá časť skončí s kódom 101.

**Vypnutý denník:** súbor nevznikne, okrem prípadu, keď program spadne alebo sa okno neotvorí. Násilné ukončenie sa vtedy spoznať nedá.

**Minulé spustenie:** keď posledný denník nemá koniec, okno ponúkne správu. Odhlásenie a bežné vypnutie Windows oknu ohlási, to je normálny koniec. Keď sa počítač medzitým reštartoval bez toho, napríklad po výpadku prúdu, ZORA nič neponúkne.

**Pády, ktoré denník nezachytí:** keď program ukončí Windows alebo iný program, ostane denník bez konca. Dôvod potom môže byť v prehliadači udalostí, správa z neho preberie posledných päť pádov `Zora.exe`, iba názov, verziu, kód a cestu bez mena.

**Čo prežije pád a čo výpadok prúdu:** riadok dostane Windows hneď, takže pád programu mu neuškodí. Výpadok prúdu prežije iba to, čo sa vynútilo na disk: pri páde a konci, pri hláseniach o skrytej časti, tesne pred prvou zmenou behu a pred reštartom. Vynucuje to vlastné vlákno, aby okno na pomalý disk nečakalo. Riadky, ktoré prídu práve vtedy, chvíľu čakajú v pamäti; keby program niekto násilne ukončil v tej chvíli, stratia sa. Beh čaká na vynútený zápis najviac sekundu.

## Dohľad

Dohľad je na skúšanie vývojovej verzie: keď sa niečo na počítači pokazí, zo súboru `dohlad-<počítač>-<čas>.txt` sa má dať zistiť, čo sa stalo, aj keď ZORA spadne, zamrzne alebo sa počítač reštartuje. **Vydaná verzia ho nespustí nikdy** a jeho prepínač nepozná; rozhoduje o tom značka vydania v programe, nie nastavenie.

Okno aj beh bez otázok ho spustia ako prvé, ešte pred načítaním okna (`Zora.exe --dohlad <číslo procesu>`). Beží, kým žije ktorýkoľvek proces ZORY, potom sám skončí, spravidla do troch sekúnd. V relácii je najviac jeden. Píše na tie isté miesta a s rovnakými pravidlami ako denník. Rozhoduje `crates/zora-watch`, Windows číta `crates/zora-win/src/watch`.

**Čo v súbore je:** hlavička a vybrané polia udalostí Windows (System, Application, Setup, kontrola aplikácií, antivírus, balíky aplikácií, aktualizácie, Obchod), rozdiely snímok stavu (služby, miesta volieb, politiky, programy, programy po štarte, aplikácie konta, úlohy), nové a skončené procesy (názov, názov rodiča, trvanie, kód), spotreba ZORY a či jej okno odpovedá. Pri každej zmene je odvodené, či pochádza od ZORY, od inštalátora, ktorý spustila, alebo od niekoho iného.

**Čo v ňom nie je:** príkazový riadok, heslo, hodnoty registra mimo katalógu (iba názov, druh a dĺžka), súkromné hodnoty z katalógu, adresy, cesty v sieti, mená kont a počítača, označenia kont (SID), názvy okien a text udalosti od Windows. Z neho sa berú iba pole po poli vymenované údaje; príkaz novej služby medzi nimi nie je.

| Kto a čo skúsi | Čo tomu bráni |
|---|---|
| Spustí `Zora.exe --dohlad` sám, aby cez ňu niečo získal | Dohľad prijme iba číslo svojho rodiča, a ten musí bežať z toho istého súboru a byť starší; proces si hneď otvorí, takže číslo medzitým nedostane iný. Inak skončí a nezapíše nič. Aj tak by nezískal nič: Dohľad má práva toho, kto ho spustil, iba číta a píše jediný súbor v priečinku ZORY. |
| Dostane ho k právam správcu | S nimi, pod kontom SYSTEM a pod iným kontom, než je pri obrazovke, sa Dohľad nespustí a skončí aj vtedy, keď ho tak spustí niekto iný. So skrytou časťou nehovorí, jej kanál nepozná a nič od nej nedostane. |
| Podstrčí knižnicu vedľa programu | Pri štarte platia tie isté ochrany ako pri okne: knižnice iba zo `System32`, odmietnutý priečinok `.local`. Okno ani WebView2 sa v ňom nenačíta, od okna nič nezdedí. |
| Pomenuje proces, službu, program alebo úlohu tak, aby v súbore napodobnil riadok alebo doň dostal niečo cudzie | Texty sa čistia rovnako ako v denníku a navyše sa v nich nahradia adresy, označenia kont, hodnoty za slovami ako „heslo“ a všetko, čo v príkaze nasleduje za programom. Dlhé sa skrátia. |
| Zaplaví ho udalosťami alebo procesmi | Rovnaký riadok sa za minútu zapíše päťkrát, potom sa iba počíta; bežných je z jedného zdroja za minútu najviac 200. Chyby majú vlastný strop 1 000 a za opakovanie sa pri nich pokladá iba ten istý celý text, aby ich bežné udalosti nevytlačili. Súbor má najviac 5 MB, časť z nich je vyhradená na dôležité riadky a koniec. Uchová sa 10 súborov. |
| Zmení si uloženú snímku v `dohlad-stav` | Je to súbor konta, preto sa mu neverí: pevný tvar, strop 4 MB, texty sa čistia znova. Dostane sa z neho iba do porovnania „medzi behmi“. |
| Obsadí jeho miesto v relácii | Dohľad sa potom nespustí a denník to povie. ZORE to neprekáža. |

**Čo sa zaručiť nedá:**
- Kto zmenu naozaj urobil, sa bez práv správcu zistiť nedá. Značka je odvodená z miesta, z času a zo záznamu na vrátenie. Zmena, ktorú urobí niekto iný práve počas inštalátora, vyzerá ako jeho.
- Mená, ktoré ZORA nepozná, napríklad v názve programu, úlohy alebo politiky, ostanú. Pozná mená všetkých kont, ktoré majú v počítači priečinok.
- Denníky zásad a SMB Dohľad skúsi tiež, ale na skúšobnom Windows 11 ich bežné konto čítať nesmie. Čo sa čítať nedá, povie na začiatku súboru.
- Denník `Security`, úlohy iných kont, zápisy na disk a do registra počas behu a procesy kratšie než sekunda Dohľad nevidí.
- Pri vypnutí alebo reštarte Dohľad ukončí Windows. Porovnanie s poslednou snímkou preto zapíše hneď, ako sa vypnutie ohlási; čo sa zmení potom, povie až ďalšie spustenie.
- Dohľad beží z toho istého súboru, takže kým neskončí, `Zora.exe` sa nedá vymeniť a USB kľúč s ním bezpečne odobrať.
- `Start-Process -Wait` čaká aj naň, beh bez otázok sa preto vo vývojovej verzii vráti o niekoľko sekúnd neskôr.

## Čo po ZORE ostane

- `%LOCALAPPDATA%\Zora`: záznam na vrátenie (`<číslo>.json`, zmizne po vrátení), priečinky `logy` a `profily`, zámok, prázdny súbor `dennik-vypnuty`, ak si denník vypol, a priečinok `WebView2` so súbormi prehliadača, ktorý kreslí okno. Beží v súkromnom režime, takže texty z okna si neukladá.
- `%LOCALAPPDATA%\Zora\pred-a-po`: posledné porovnanie pred a po, necelý kilobajt čísel a časov. Vráteniu neprekáža a vrátením nezmizne.
- Vo vývojovej verzii `%LOCALAPPDATA%\Zora\dohlad-stav`: posledná snímka Dohľadu a po ktorý záznam prečítal denníky udalostí, okolo dvesto kilobajtov. Sú v ňom názvy služieb, programov, úloh a politík, nie hodnoty. Zmaže ho „Zmazať denníky“.
- Ak ZORA odobrala aplikácie: `%LOCALAPPDATA%\Zora\aplikacie.json` s menami ich balíkov. Zmizne po vrátení.
- Ak si pripojil sieťový disk: údaje k serveru v Správcovi poverení s poznámkou „ZORA“ a `HKCU\Network\<písmeno>`. Oboje zmizne po vrátení. Prieskumník si môže disk poznačiť aj sám.
- `HKLM\SOFTWARE\Zora`: záznam na vrátenie zmien počítača. Po vrátení ostane iba prázdny kľúč, po behu bez otázok s právami správcu aj hodnota `PoslednyBeh` a po páde skrytej časti `PoslednaChyba`. Keď skrytú časť niečo ukončí hneď po začatí behu, ostane po nej prázdny záznam; pri vracaní sa preskočí.
- Ak ZORA pridala program: `HKLM\SOFTWARE\Zora\Programy\<označenie>` s názvom, verziou a miestom v zozname nainštalovaných. Zmizne po odinštalovaní cez ZORU. Po výpadku počas inštalácie aj priečinok `Program Files\Zora-<číslice>`, uprace ho ďalšia inštalácia alebo odinštalovanie.
- Prehliadač, ktorý si domovskú stránku už prečítal zo súboru `initial_preferences`, má ju vo svojom profile a po vrátení mu ostane. Rovnako vo Firefoxe ostane zapnutá lišta záložiek. Do profilov prehliadačov ZORA nezapisuje, preto to nevracia. Súbor sám sa vráti alebo zmaže.
- Bod obnovenia, ak ho ZORA vytvorila; zmaže ho Windows, keď potrebuje miesto, alebo človek v Ochrane systému.
- Prázdny kľúč v `…\Explorer\StartupApproved`, ak pred vypnutím programu nebol. Keď program po vypnutí odinštaluješ, ostane po ňom aj poznámka Windows, rovnako ako po Správcovi úloh.
- Prázdne kľúče politík v `HKLM\SOFTWARE\Policies`, ak pred nastavením neboli. Hodnoty sa pri vrátení zmažú, prázdny kľúč nič nemení.
- `%LOCALAPPDATA%\Zora\nova-verzia.json`: či smie ZORA zisťovať novú verziu, kedy to skúsila a kedy sa jej to podarilo, akú najvyššiu videla a ktorú si človek odložil. Prázdny súbor `caka-na-restart` vznikne po behu, ktorý potrebuje reštart, a zmizne po ňom.
- Nová verzia `Zora-1.2.3.exe` vedľa programu alebo v Stiahnutých, ak si ju človek dal stiahnuť. Keby ZORU niekto ukončil uprostred, ostane tam nedokončený súbor s príponou `.cast`; ďalšie stiahnutie ho zmaže.
- Priečinok `logy` vedľa programu, ak sa tam dá zapisovať, a profily, ktoré si tam človek uložil. Nič iné tam ZORA nedáva.

V záznamoch na vrátenie je pôvodný aj nový názov počítača, pracovnej skupiny a disku, inak by sa vrátiť nedali. Záznam konta obsahuje aj cesty k jeho vlastným zvukom a pri sieťovom disku písmeno, cestu a meno; v `logy` je iba druh schémy, písmeno disku a výsledok. Heslo nie je nikde. Tieto záznamy ostávajú iba v počítači a z neho ich ZORA nikam neposiela. V `HKLM` ich prečíta každé konto, rovnako ako dnešný názov.

V zázname na vrátenie aj v `logy` sú názvy programov po štarte, ktoré ZORA menila; cesty k nim nie. Meno konta v takom názve sa v `logy` nahradí značkou.

Záznam v `logy` je obyčajný text. Meno počítača je iba v názve súboru; v obsahu sa mená konta, počítača a pracovnej skupiny, cesta k profilu a cesty v sieti nahradia značkou, aj keď prídu v texte chyby od Windows. Pri zmene názvu, aj názvu disku, je v ňom iba „názov počítača: <pôvodný> → <nový>“. Vždy vzniká nový súbor, existujúci sa neprepíše. Priečinok, ktorý je v skutočnosti odkazom inam, sa odmietne a počas zakladania súboru ho nikto nevymení. Kto môže zapisovať do priečinka programu, môže tam záznam zmeniť alebo zmazať; ZORA z neho nikdy nič nečíta.

Volania Windows sú iba v `crates/zora-win`, všade inde je `unsafe` zakázané.

## Podpísané vydanie

- **Vydanie opisuje `zora-vydanie.json`**: druh zoznamu, deň, verzia a pri každom súbore procesor, veľkosť a SHA-256. V `zora-vydanie.podpis` sú dva podpisy tých istých bajtov, ECDSA P-384 a SLH-DSA-SHA2-128s. Počíta ich `crates/zora-sign`, rozhoduje `crates/zora-core/src/signed.rs` a `release.rs`. SHA-256 samotného súboru počíta Windows (CNG).
- **Platia iba oba naraz.** Podpis P-384 stojí na eliptickej krivke, SLH-DSA (FIPS 205) iba na odtlačku SHA-256, ktorý má odolať aj kvantovému počítaču. Kým drží aspoň jeden z nich, podpis sa bez kľúčov vyrobiť nedá. Cesta s jedným podpisom v kóde nie je.
- **Podpisuje sa aj účel:** pred zoznamom je `ZORA vydanie v1` a koniec riadka. Podpis na iný účel, napríklad budúci `ZORA programy v1`, za vydanie neprejde.
- **Súbor podpisu má presný tvar:** tri riadky v danom poradí a presne 10 722 bajtov. Komentár, medzera, iné konce riadkov, veľké číslice, riadok navyše či iný zápis tých istých čísel sú chyba. K jednému zoznamu môže existovať viac platných podpisov, preto sa na bajty podpisu nič neviaže.
- **Overuje sa v pevnom poradí:** veľkosť (zoznam najviac 16 KB, podpis najviac svoju presnú dĺžku) → oba podpisy nad surovými bajtmi → až potom JSON → druh → formát → obsah → verzia vyššia než tá, ktorá beží, a nie nižšia než najvyššia, akú už ZORA videla → veľkosť a odtlačok súboru. Neznáme, opakované alebo chýbajúce pole je chyba. Novší formát znamená „stiahni ručne“. Poradie zoznamov určuje verzia, hodiny vlastníka o ničom nerozhodujú.
- **Dve dvojice kľúčov**, hlavná a záložná. Platí podpis ktoroukoľvek celou dvojicou, nikdy nie polovica z jednej a polovica z druhej. Kľúč SLH-DSA smú mať spoločný, P-384 nie. Verejné sú v `nastroje/verejne-kluce.txt` a zabudujú sa do programu. Kým nie sú nastavené všetky, neplatí žiadny podpis a vydanie sa nedá zostaviť. S verejným skúšobným kľúčom, ktorého tajná časť je zverejnená, sa program nepreloží.
- **Tajné kľúče** má iba vlastník: P-384 v dvoch hardvérových kľúčoch, SLH-DSA v súbore, ktorý Windows zašifroval pre jeho konto (DPAPI) a ktorý otvorí iba to konto. Záloha je pod heslom na disku s iným písmenom; či je to naozaj USB kľúč, nástroj nezisťuje (AES-256-GCM, kľúč cez PBKDF2-HMAC-SHA-256 s miliónom krokov, počíta ich Windows). Nič z toho nie je na GitHube, v repozitári ani v skriptoch; skúšobné kľúče vzniknú pri každej skúške nanovo.
- **`Zora-podpis.exe`** (`crates/zora-signer`) je samostatný nástroj vlastníka, `Zora.exe` ho nemá a na ničom z neho nezávisí. Tajnú hodnotu nevypíše ani v chybe, na príkazovom riadku ju neprijme, po použití ju v pamäti prepíše, existujúci súbor neprepíše a do priečinka s repozitárom kľúč neuloží. Hotový podpis vydá, iba keď ho prijme kód ZORY. Hardvérový kľúč sa do dvojice zapíše až po skúšobnom podpise na iný účel než vydanie.
- **Pečiatka v programe** hovorí verziu, commit, značku vydania, adresu vydaní a verejné kľúče. Značku dostane iba zostava z `vydanie.yml`. Vývojovú ani skúšobnú zostavu skript vlastníka nepodpíše a `xtask verify-exe` stráži, že bežný program nehľadá nové verzie inde než na stránke projektu.
- **Vydanie sa zostavuje iba zo značky** v hlavnej vetve, bez medzipamäte. Právo zapisovať má jediná úloha, v ktorej nie je kód z repozitára ani cudzia akcia, a výsledkom je koncept.

| Kto a čo skúsi | Čo tomu bráni |
|---|---|
| Ovládne GitHub a zverejní vlastný program | ZORA ho bez podpisu vlastníka neprijme. Vlastník podpisuje iba súbor, ktorý sám vyskúšal; skript mu ukáže verziu a commit. |
| Zapíše do repozitára a vymení niektorý z verejných kľúčov, aby sa ním dalo podpísať až ďalšie vydanie | Skripty porovnajú všetky kľúče v programe s vlastníkovou kópiou mimo repozitára a pri rozdiele sa zastavia. Zmenu oproti predošlej značke ohlási aj `xtask release`. |
| Zmení v repozitári samotné skripty alebo nástroj | Vlastník spúšťa svoju kópiu; skripty spustené odinakiaľ sa samy zastavia. Nástroj schváli raz podľa celého odtlačku a commitu, ktorý prešiel nezávislou kontrolou, a skripty potom iný nespustia. |
| Zavírí počítač vlastníka | Druhý podpis by urobiť vedel, prvý nie: kľúč P-384 je v zariadení, ktoré pýta PIN, prípadne dotyk. Mohol by však podstrčiť iný súbor. Preto skript pred podpisom porovná program s odtlačkom, ktorý pri zostavení zapísal GitHub. Nepomôže to proti programu, ktorý ovláda aj to, čo vlastník vidí a sťahuje. |
| Ukradne počítač, súbor s kľúčom alebo zálohu | Bez hardvérového kľúča mu nestačia. Súbor sa na inom počítači ani v inom konte otvoriť nedá bez hesla do Windows; z ukradnutého disku sa však dá skúšať, takže chráni iba natoľko, nakoľko je to heslo dobré. Záloha má heslo aspoň z 12 znakov. |
| Ukradne hardvérový kľúč | Potrebuje aj PIN alebo PUK a súbor z počítača. Predvolený PUK je verejne známy, preto ho návod káže zmeniť. |
| Omylom sa vymenia obe dvojice naraz | `over-vydanie.ps1` zistí, či dvojicu, ktorá podpísala, pozná aj predošlé `Zora.exe`, `podpis-vydanie.ps1` si od výmeny pamätá, ktorá dvojica smie podpisovať, a `xtask` overí podpis kľúčmi z predošlej značky. Vydanie, ktoré by predošlá ZORA neprijala, neprejde. |
| Zverejní sa iný súbor než ten, ktorý sa podpísal | Úloha „Overenie vydania“ po zverejnení stiahne súbory z tej istej adresy ako ZORA a overí ich jej kódom. |

**Čo to nezaručí:**

- Podpis nehovorí, že program nemá chybu. Commit a značku v programe napísala zostava na GitHube; kto by ju ovládol, napísal by hocijaké, preto vlastník skúša práve ten súbor, ktorý podpisuje. To isté platí pre `Zora-podpis.exe`: odtlačok a commit zastavia výmenu súboru aj nepreskúmanú zmenu v repozitári, nie však ovládnutú zostavu na GitHube ani chybu, ktorú kontrola prehliadla.
- Ukradnutej dvojici verí staršia ZORA, kým ju človek nevymení; kto ňou podpíše zoznam s vysokým číslom verzie, zastaví tým, čo ho videli, aj ďalšie oznámenia.
- Kým je hardvérový kľúč zasunutý a odomknutý PIN-om, cudzí program pod kontom vlastníka by ním vedel podpísať aj niečo iné. Bráni tomu dotyk pri každom podpise, ak ho zariadenie vie, a to, že sa kľúč po podpise hneď vyberie.
- Kým je aj kľúč P-384 iba v súbore (náhradné riešenie bez hardvérového kľúča), vydanie podpíše každý, kto ovládne konto vlastníka.
- DPAPI chráni súbor pred iným kontom a pred ukradnutým diskom, nie pred programom, ktorý beží pod kontom vlastníka. Kópie tajných hodnôt v registroch procesora a na zásobníku sa prepísať nedajú.
- Zoznam nemá dobu platnosti: keď niekto novú verziu zadržiava a posiela posledný zoznam, ktorý ZORA pozná, ZORA to nespozná.
- Kontroluje sa iba nadväznosť na predošlé vydanie. Kto preskočil vydanie, v ktorom sa menili kľúče, môže potrebovať ručné stiahnutie; pravidlo v [docs/vydanie.md](vydanie.md) tomu predchádza.
- Kto môže prepísať `Zora.exe` na počítači, vymení aj kľúče v ňom.

## Nová verzia

Okno novú verziu iba oznámi, na požiadanie stiahne a overí. **Súbor vymení človek**, bežiaci `Zora.exe` ZORA nikdy nemení. Rozhoduje `crates/zora-update`, kedy sa to smie, stráži `app/src/updates.rs`.

- **Kedy sa pripojí:** po otvorení okna a zistení stavu volieb, najviac raz za deň, alebo keď človek stlačí „Zistiť teraz“ či „Stiahnuť a overiť“. Pokus si zapíše vopred; keď sa zapísať nedá, nepripojí sa.
- **Kedy nikdy:** bez nastavených podpisových kľúčov, s právami správcu, v behu bez otázok, v skrytej časti, kým sa nastavuje, vracia, inštaluje alebo sa čaká na reštart, ani v inom okne toho istého konta. Keď práca v tom istom okne začne počas sťahovania, sťahovanie sa zastaví.
- **Kam:** iba na `https://github.com/tarzanislav/zora/releases`, adresa je v programe napevno. GitHub presmeruje na svoje úložisko, to smie byť iba na https. Inú adresu má len skúšobná zostava, a tú spozná jej pečiatka.
- **Čo sa server dozvie:** adresu počítača v sieti ako pri každom spojení, názov ZORA a jej verziu. Nič o počítači ani o konte, žiadne cookies ani prihlásenie.
- **Vypnúť** sa to dá v Nastaveniach a v profile. Poškodená pamäť konta znamená vypnuté.
- **Kam sa uloží:** vedľa programu, a kde sa zapisovať nedá, do Stiahnutých, pod názvom `Zora-1.2.3.exe`. Existujúci súbor sa nikdy neprepíše. Kým sa sťahuje, má inú príponu; `.exe` dostane až po overení veľkosti a odtlačku a overí sa ešte raz. Čo nesedí, to sa zmaže.

| Kto a čo skúsi | Čo tomu bráni |
|---|---|
| Ovládne GitHub alebo účet projektu | Bez kľúčov vlastníka nevyrobí zoznam, ktorému ZORA uverí. Stránka „Čo je nové“ podpísaná nie je, tam vie napísať čokoľvek. |
| Podvrhne odpoveď v sieti, pošle iný, skrátený alebo nekonečný súbor | Spojenie musí mať dôveryhodný certifikát. Zoznam má najviac 16 KB, podpis 10 722 bajtov a každý z nich polminúty; program má presnú dĺžku a odtlačok z podpísaného zoznamu. |
| Podsunie starý, riadne podpísaný zoznam s verziou, ktorá má známu chybu | Verzia musí byť vyššia než tá, ktorá beží, a nie nižšia než najvyššia, akú už konto videlo. |
| Zablokuje sieť alebo stále posiela posledný zoznam, ktorý ZORA pozná | Zabrániť sa tomu nedá. Výpadok ZORA nehlási, aby nevyrušovala; kedy sa jej to naposledy podarilo, je v Nastaveniach. |
| Ovládne stránku okna | Vie spustiť zisťovanie, stiahnutie podpísanej verzie, vypnúť zisťovanie a otvoriť jednu pevnú adresu. Verziu, adresu ani priečinok neurčí. |
| Má bežné konto a mení jeho súbory | Pamäť konta vie prepísať, a tak oznámenie potlačiť alebo falošne ukázať; stiahnuť sa dá aj tak iba podpísaná verzia. Stiahnutý súbor pod tým istým kontom vie vymeniť, ako každý iný. |

Stiahnutý súbor nemá značku pôvodu z internetu, takže SmartScreen sa naň nepýta; o pôvode rozhodol podpis vlastníka. Antivírus ho kontroluje ako každý iný. Práca v inom okne, ktorá začne až počas sťahovania, ho nezastaví.

## Prehľad počítača a návrh

„O počítači“ a začiatok záznamu ukazujú vydanie Windows, výrobcu, model, druh počítača, batériu a koľko kapacity jej ostalo, procesor, pamäť, disk s Windows, Modern Standby, zariadenia s chybou, počet programov po štarte, či sa čaká na reštart a ako dlho Windows beží. Návrh pre tento počítač k tomu zistí, či je v ňom Wi-Fi a či obraz nekreslí iba základný adaptér Microsoftu.

- Číta sa cez funkcie Windows a register pod prihláseným kontom, bez práv správcu a bez iných programov. Nič sa podľa neho samo nemení ani neodosiela.
- **Návrh** tvoria pevné pravidlá v `crates/zora-core/src/audit.rs` a šablóny v `catalog/sablony.json`, zabudované do programu a overené ako katalóg. „Použiť návrh“ zmení iba zaškrtnutie, nastaví sa až po „Spustiť“ a potvrdení. Do profilu sa ukladá výsledný výber, nie šablóna.
- **Ovládače** ZORA iba číta a radí. Nesťahuje ich ani nemení.
- **Programy po štarte:** v prehľade v zázname je len ich počet. Návrh menuje tie, ktoré navrhuje vypnúť, a dovedie k ich zoznamu; „Použiť návrh“ ich nezaškrtne, vyberá si ich vždy človek.
- Sériové čísla, adresy ani mená sa nečítajú. Pri zariadení sa berie názov z ovládača, nie ten, ktorý mu dal človek; celý prehľad navyše prejde tým istým čistením ako ostatný záznam. Výrobca a model v zázname sú.
- Výsledok krátkeho behu v `HKLM` prehľad neobsahuje.

## Pred a po

Porovnanie ukazuje, čo sa behom naozaj zmenilo. Pravidlá sú v `crates/zora-core/src/comparison.rs`, meranie v `crates/zora-win/src/measure.rs`.

- **Meria sa** voľné miesto na disku s Windows, počet zapnutých programov po štarte bez ochrany počítača, počet aplikácií z upratovania v konte a počet spustených služieb. Iba sa číta, bez práv správcu, pred behom, po ňom a raz po reštarte, keď človek ZORU otvorí. Na pozadí nebeží nič a žiadna úloha sa neplánuje.
- **Nemeria sa** procesor, pamäť, počet procesov ani rýchlosť. Prvé tri závisia od toho, čo má človek práve otvorené, po reštarte by preto vždy vyšli lepšie a ZORA by si pripísala, čo nespravila. Dĺžku štartu si Windows zapisuje do denníka `Diagnostics-Performance`, ten však smie čítať iba správca.
- **Čo kolíše aj samo,** je výsledok, až keď sa zmenilo viac: miesto aspoň o pol GB, služby aspoň o desať. Inak ZORA povie „bez merateľnej zmeny“. Služby porovná až po reštarte a iba keď počítač pred behom aj potom bežal aspoň desať minút; hneď po behu bežia aj tie, ktoré Windows spustil kvôli nemu.
- **Reštart** sa pozná podľa času od štartu Windows: buď počítač beží kratšie než predtým, alebo jeho odhadovaný štart (čas mínus beh) padol až za prvé meranie, takže sa spozná aj reštart, po ktorom počítač beží dlhšie než pri prvom meraní. Známa drobnosť: posun hodín dopredu o viac, než ako dlho počítač beží, vyzerá rovnako a porovnanie pred a po tým môže zbytočne označiť reštart; nič sa tým nepokazí, iba sa stav po behu zmeria znova.
- **Súbor** `pred-a-po` v priečinku konta má iba čísla a časy, nie mená ani názvy. Drží posledné porovnanie a stav pred predošlým behom. Zapisuje sa cez dočasný súbor a premenovanie, prvý raz tesne pred prvou zmenou, takže prežije aj výpadok. Číta sa najviac 8 KB; poškodený, cudzí alebo z inej verzie sa ignoruje. Kto ovláda konto, vie čísla v ňom zmeniť; nič sa podľa nich nenastavuje ani nevracia.
- **S právami správcu** sa porovná iba voľné miesto a súbor nevznikne: konto ani súbory programov sa vtedy nečítajú.

## Čo ZORA ochrániť nevie

- **Program, ktorý už beží pod kontom používateľa.** Môže zmeniť, čo okno ukazuje, alebo spustiť pravú ZORU a poslať skrytej časti vlastnú žiadosť. Človek uvidí bežnú otázku UAC pre ZORU. Ak ju potvrdí, takýto program dosiahne nanajvýš to, že sa vykonajú voľby počítača z katalógu, vypnú sa niektoré programy po štarte, počítač alebo skupina dostanú iný povolený názov alebo sa vrátia posledné zmeny; čo z nich vrátiť nejde, na to môže ZORA zabudnúť. Program zo zoznamu pridá alebo odinštaluje, iba keď to človek potvrdí ešte v okienku skrytej časti. Preto do katalógu nepatrí nič, čo by sa takto dalo zneužiť na získanie práv.
- **Vymenený súbor ešte pred spustením.** Kto môže zapisovať do priečinka s programom, môže doň dať iný `Zora.exe`. ZORA na taký priečinok upozorní, podvrhnutý program však neupozorní na nič. Kým nie je vydanie podpísané, UAC ukazuje neznámeho vydavateľa a pomôže iba porovnať SHA-256.
- **Správcu počítača** a kohokoľvek, kto jeho práva už má. Patrí sem aj konto, ktoré ich má stále (vypnuté UAC, vstavaný správca): na vlastnej ploche sa mu okno otvorí s nimi a program pod tým istým kontom ho môže ovládnuť.
- **Rovnaké meno konta v dvoch doménach.** Či program beží pod prihláseným kontom, sa pozná iba podľa mena.
- **Iné konto s právami počas toho istého času.** „Posledné zmeny počítača“ sú spoločné: ak medzitým nastavil počítač niekto iný, ponúkne sa jeho beh. Pred vrátením to vidno. Keby taký beh pribudol počas otázky UAC, skrytá časť vrátenie odmietne.

## Ako sa to skúša

- Na každom systéme: reč medzi časťami (hranice dĺžky, skrátené, cudzie a náhodné správy), odmietnuté označenia a názvy, podvrhnutý názov a zvuky v zázname, rozdelenie a spojenie výsledkov, odmietnuté UAC, pád skrytej časti uprostred, súbežné behy, posudzovanie práv priečinka, zlé, poškodené a náhodné profily, návratové kódy behu bez otázok.
- Podpísaný zoznam: každý zmenený, chýbajúci aj pridaný bajt, cudzí kľúč, nenastavené kľúče, iný druh, staršia verzia, starší zoznam, opakované a neznáme polia. Na Windows to isté so skutočným podpisom, ktorý vytvorili skripty vlastníka vo Windows PowerShell 5.1 aj v 7; ten istý priečinok overí aj `over-vydanie.ps1`, cez .NET a vlastným výpočtom. Hardvérový kľúč v nich zastupuje kľúč, ktorý má Windows na disku. Skripty musia odmietnuť podstrčený kľúč, vývojovú aj skúšobnú zostavu, vydanie, ktoré by predošlá verzia neprijala, a nezasunutý kľúč.
- Nová verzia na každom systéme: raz za deň, vypnuté, chýbajúce kľúče, poškodená pamäť, práca v tomto aj inom okne, čakanie na reštart, staršia, rovnaká a odložená verzia, zlý podpis, skrátený a vymenený súbor, existujúci súbor. Na jednorazovom Windows 11 `app/tests/novinka.ps1`: vydanie podpíšu skripty, overí `xtask signed` a program, ktorý vydania hľadá na tom istom stroji, ho oznámi, stiahne a overí; skúška sleduje každú požiadavku, ktorú server dostane.
- Heslo: po celom behu aj po chybe sa hľadá v správach pre okno, v súhrne, v oboch záznamoch a vo výpise `zora-cli`. Profil ho neobsahuje a súbor s ním sa odmietne.
- Programy na každom systéme: čítanie zoznamu, vek, porovnanie verzií, dĺžka a zmenený obsah prenosu, odmietnuté označenia, výber odinštalátora a výsledok podľa kódu aj nájdeného programu.
- Programy na jednorazovom Windows 11: `crates/zora-cli/tests/programy.ps1` s vlastným malým inštalátorom prejde útoky z tabuľky, sťahovanie zo skúšobného servera, výpadok siete uprostred, súbor veľký 400 MB s meraním pamäte oboch častí, celý zoznam naraz aj s veľkosťou okienka, zabité okno aj skrytú časť, dva behy naraz, limit, balík MSI aj s prepísanými premennými konta, povolenie od iného konta správcu a odinštalovanie. Pravé programy zo zoznamu stiahne, nainštaluje a odinštaluje `crates/zora-cli/tests/zoznam.ps1` a najmenší z nich v okne hotového programu `app/tests/programy.ps1`: celý zoznam raz týždenne a na požiadanie, pri zmene na vetve iba to, čo sa zmenilo, a Chrome. Pri ňom skúša aj podvrhy: nastavenia dopísané pod platným podpisom, zmenený bajt, balík pre iný procesor a Chrome Beta. Porovná pritom počítač pred a po: služby, ovládače, úlohy, bránu, premenné, čo sa spúšťa po štarte a po prihlásení, register konta, prípony súborov a práva nových priečinkov. Čo program pridáva a jeho opis to nehovorí, je chyba.
- Upratovanie na každom systéme: zakázané balíky, prísne čítanie zoznamu aj záznamu, chyba Windows, bežiaca aplikácia a balík, ktorý medzitým zanikol. Na jednorazovom Windows 11 `app/tests/aplikacie.ps1`: odobratie dvoch aplikácií, vrátenie s vypnutou sieťou, bežiaca aplikácia, balík, ktorý má už iba iné konto, a balík, ktorý niekto odstránil všetkým; čo konto má, hovorí PowerShell.
- Bod obnovenia a SMB 1 na každom systéme: poradie, beh bez zmien, úspech bez nového bodu, prerušený beh, podvrhnutý záznam. Na jednorazovom Windows 11 `crates/zora-win/src/tests/restore_point.rs` a `smb1.rs`: či bod naozaj vznikol, hovorí zoznam bodov aj tieňové kópie, stav súčasti `dism.exe` aj WMI. Čo sa prejaví až po reštarte, sa tam overiť nedá.
- Prehliadače na každom systéme: adresy, stropy, podvrhnuté polia, presná podoba zoznamu pre prehliadač, cudzie politiky a cudzí súbor, vrátenie a to, že adresy ani názvy odkazov nie sú v zázname, denníku ani správe. Na jednorazovom Windows 11 `app/tests/prehliadace.ps1`: z profilu so 60 odkazmi ukážu priečinok aj domovskú stránku skutočný Chrome, Edge aj Firefox v novom profile a po vrátení ich neukážu. Že domovskú stránku otvorí aj Chrome, ktorý pribudol v tom istom behu, overí `crates/zora-cli/tests/zoznam.ps1`. Profil prihlásený kontom Microsoft ani aktualizácia prehliadača sa tam overiť nedá.
- V okne: prehliadač so zástupným programom a údajmi zo skutočného kódu okna.
- Na jednorazovom Windows: kanál, držanie súboru a záznamy v registri (`crates/zora-win/src/tests.rs` a `tests/`) a celá cesta aj s útokmi z tabuľky (`crates/zora-cli/tests/skryta-cast.ps1`). Že okno bez potvrdenia počítač nemení, kontroluje `app/tests/okno.ps1`; celé nastavenie, vrátenie, odmietnuté povolenie, dve okná a násilné ukončenie `app/tests/nastavenie.ps1`. Pri ikonách a zvukoch sa výsledok porovná aj s tým, čo ukazujú a zapisujú vlastné okná Windows (`app/tests/okna-windows.ps1`). Sieťový disk skúša `app/tests/disk.ps1`: pripojenie, stav po novom prihlásení, chyby a vrátenie. Výsledok porovná s tým, čo urobí `cmdkey` a `net use`. Server je tam ten istý počítač a k nemu sa Windows hlási prihláseným kontom, nech sú údaje zapamätané akokoľvek; či použije tie zapamätané, preto overí vlastný skúšobný server na inom porte, ktorý sa tvári ako iný počítač (`crates/zora-win/src/tests/cudzi-server.rs`). Nakoniec sa hľadá heslo vo všetkých súboroch ZORY, WebView2 aj v dočasných. Profil a beh bez otázok pod kontom, s právami správcu, pod kontom SYSTEM aj bez človeka pri obrazovke skúša `app/tests/profil.ps1`. Programy po štarte skúšajú vlastné neškodné položky na všetkých piatich miestach (`crates/zora-win/src/tests/programy.ps1`): celú cestu cez UAC aj podvrhnutú žiadosť o vypnutie Zabezpečenia Windows `skryta-cast.ps1`, okno a stranu Spustenie v Nastaveniach `nastavenie.ps1`, profil `profil.ps1`.

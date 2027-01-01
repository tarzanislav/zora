# Vydanie novej verzie

GitHub program zostaví, podpísať ho však vieš iba ty. Každé vydanie má **dva podpisy naraz** a ZORA ho prijme, iba keď sedia oba:

- prvý urobí tvoj **hardvérový kľúč** (P-384), z ktorého sa tajná časť skopírovať nedá;
- druhý urobí **súbor v tvojom počítači** (SLH-DSA), ktorý otvorí iba tvoje konto Windows.

Kto má iba jedno z nich, vydanie nepodpíše. Hardvérové kľúče máš dva, hlavný a záložný. Každý s tým istým súborom tvorí jednu **dvojicu** a na podpis stačí jedna dvojica.

Všetko potrebné máš vo svojom priečinku `C:\Users\<ty>\ZORA-podpis`:

| Čo | Načo | Je to tajné? |
|---|---|---|
| `nastroje` | tvoja vlastná kópia skriptov a program `Zora-podpis.exe`; skripty priamo z GitHubu nespúšťaj, zmeniť ich môže každý, kto zapíše do repozitára | nie |
| `kluce` | súbor s druhým kľúčom | **áno, nikam ho neposielaj** |
| `moje-kluce.txt` | tvoje štyri verejné kľúče; podľa nich skript spozná, že ti niekto do programu podstrčil iný | nie |
| `moj-nastroj.txt` | odtlačok `Zora-podpis.exe`, ktorý si schválil | nie |
| `vydanie` | nové vydanie, ktoré práve podpisuješ | nie |
| `Zora.exe` | posledné zverejnené vydanie | nie |

## Raz na začiatku

Priprav si: dva hardvérové kľúče, ktoré vedia PIV a **P-384**, prázdny USB kľúč na zálohu, papier a pero. Obom hardvérovým kľúčom nastav v programe od výrobcu vlastný PIN, a ak to vedia, aj dotyk pri každom podpise.

### 1. Získaj pravý nástroj

Programu `Zora-podpis.exe` dávaš do rúk tajný kľúč, preto si najprv over, že je to ten pravý. Od toho, kto pripravuje kód, si vyžiadaj dve veci: **commit**, ktorý prešiel nezávislou kontrolou, a **odtlačok** nástroja z neho.

1. Na stránke projektu na GitHube otvor „Actions“, vľavo „Podpisový nástroj“, stlač „Run workflow“ a počkaj na zelenú značku.
2. Otvor ten beh. Commit, ktorý je pri ňom, musí byť ten skontrolovaný. Keď nie je, ďalej nepokračuj.
3. Dole na tej istej stránke je poznámka „Zora-podpis.exe“ s odtlačkom SHA-256. Porovnaj ho s tým, ktorý ti prišiel, a opíš si ho na papier.
4. Na tej istej stránke stiahni „Zora-podpis“ a rozbaľ ho.
5. Klikni na commit, stlač „Browse files“, potom „Code“ a „Download ZIP“. Aj tento súbor rozbaľ.
6. V priečinku `C:\Users\<ty>` vytvor priečinok `ZORA-podpis`, skopíruj doň zo ZIP priečinok `nastroje` a do priečinka `nastroje` pridaj `Zora-podpis.exe`.

### 2. Vytvor kľúče

1. Otvor `ZORA-podpis\nastroje`, klikni pravým tlačidlom na prázdne miesto a vyber „Otvoriť v termináli“. Sem píš všetky príkazy z tohto návodu.
2. Zasuň iba hlavný kľúč a spusti `powershell -ExecutionPolicy Bypass -File vytvor-kluc.ps1 -Ktory hlavny`.
3. Skript sa prvý raz opýta na odtlačok nástroja. Vlož celý zo stránky na GitHube, alebo napíš z papiera aspoň prvých 16 znakov. Keď nesedí, skript skončí; nástroj nepoužívaj a stiahni ho znova.
4. Klávesom Enter potvrď vytvorenie kľúča a zadaj PIN, ktorý si vypýta Windows.
5. Vymeň hlavný kľúč za záložný a spusti `powershell -ExecutionPolicy Bypass -File vytvor-kluc.ps1 -Ktory zalozny`.
6. Oba odtlačky dvojíc, ktoré skript ukázal, si opíš na papier.

### 3. Zazálohuj súbor s kľúčom

1. Zasuň USB kľúč a v Prieskumníkovi sa pozri, aké má písmeno, napríklad `E:`.
2. Spusti `powershell -ExecutionPolicy Bypass -File zaloha-klucov.ps1 -Kam E:\`.
3. Dvakrát napíš nové heslo zálohy, aspoň 12 znakov. Pri písaní ho nevidno. Nástroj zálohu hneď skúšobne otvorí.
4. Heslo napíš na papier. **Bez hesla zálohu neotvorí nikto, ani ten, kto pripravuje kód.**

### 4. Dokonči to

1. Všetky štyri riadky zo súboru `moje-kluce.txt` pošli tomu, kto pripravuje kód; patria do `nastroje/verejne-kluce.txt` a tajné nie sú.
2. Hlavný kľúč maj pri sebe. Záložný kľúč a USB so zálohou odlož na iné miesto než počítač a papier s heslom na tretie.

**Keď Windows kľúč v zariadení vytvoriť nevie:** vytvor ho v programe od výrobcu (P-384, miesto na podpis) aj s certifikátom, ktorý sa volá presne `ZORA-hlavny` alebo `ZORA-zalozny`, a ku každému príkazu pridaj `-Kde certifikat`. Iné certifikáty v počítači si skript nevšíma.

**Kým hardvérový kľúč nemáš,** radšej počkaj. Ak počkať nechceš, `-Kde subor` uloží aj prvý kľúč do súboru. Potom však vydanie podpíše každý, kto ovládne tvoj počítač, a neskôr sa dá vymeniť iba jedna dvojica naraz.

## Pred každým vydaním: ten, kto pripravuje kód

1. Nastaví verziu v `Cargo.toml`, napíše jej časť `## 1.2.3` do `docs/zmeny.md` a vytvorí vzorky záznamov (`cargo test -p zora-core --test changes -- --ignored write_samples`).
2. Počká, kým sú kontroly hlavnej vetvy zelené.
3. Vytvorí na nej značku: `git tag v1.2.3` a `git push origin v1.2.3`.

Značka spustí na GitHube úlohu „Vydanie“. Tá všetko skontroluje, zostaví program a pripraví koncept vydania, ktorý vidíš iba ty. Vo výpise upozorní, keď sú kľúče iné než v predošlom vydaní. Iba táto zostava má v sebe značku vydania; inú ti skript podpísať nedá.

## Pri každom vydaní: ty

1. Vyprázdni priečinok `ZORA-podpis\vydanie` a stiahni doň `Zora.exe` z konceptu (na GitHube „Releases“, verzia označená „Draft“).
2. Vyskúšaj ho na skúšobnom počítači.
3. Zasuň hlavný kľúč a spusti `powershell -ExecutionPolicy Bypass -File podpis-vydanie.ps1 -Ktory hlavny`.
4. Skript sa zastaví a čaká na tvoje rozhodnutie. Porovnaj oba odtlačky s papierom a commit so značkou na GitHube. **Sedí všetko:** napíš číslo verzie. **Nesedí čokoľvek:** stlač iba Enter a nič sa nepodpíše.
5. Zadaj PIN, ktorý si vypýta Windows, a keď skript skončí, hardvérový kľúč hneď vyber.
6. Spusti `powershell -ExecutionPolicy Bypass -File over-vydanie.ps1`; iba pri úplne prvom vydaní pridaj na koniec `-Prve`. Trvá to niekoľko sekúnd.
7. Skript má napísať „V PORIADKU“ a SHA-256 programu. Porovnaj ho so súborom `SHA256SUMS.txt`, ktorý ku konceptu pridal GitHub. Keď je rovnaký, pridaj ku konceptu súbory `zora-vydanie.json` a `zora-vydanie.podpis` a stlač „Publish release“. Pri čomkoľvek inom nič nezverejňuj.
8. Skopíruj `Zora.exe` z priečinka `vydanie` do `ZORA-podpis`, starý prepíš.
9. Na GitHube v časti „Actions“ počkaj, kým bude úloha „Overenie vydania“ zelená; keď je červená, vydanie zmaž a daj vedieť tomu, kto pripravuje kód.

`Zora.exe` po podpise už nesmie nikto zmeniť.

**Raz za rok** vyskúšaj rezervu: jedno vydanie podpíš záložnou dvojicou (krok 3 s `-Ktory zalozny`) a skús otvoriť zálohu cez `powershell -ExecutionPolicy Bypass -File obnova-klucov.ps1 -Subor E:\<názov zálohy>`. V počítači, kde kľúče sú, obnova nič nezmení, iba overí heslo aj USB kľúč.

Svoju kópiu skriptov a nástroj nahraď, iba keď sa zmenili a vieš prečo. Nový nástroj over rovnako ako prvý; starý súbor `moj-nastroj.txt` pritom zmaž.

## Čo stráži kto

- **`podpis-vydanie.ps1`** podpíše iba vydanie zo značky, a iba keď verí presne tvojim dvom dvojiciam. Hotový podpis hneď overí kód, aký má ZORA.
- **`over-vydanie.ps1`** overí oba podpisy dvoma nezávislými výpočtami a zistí, či nové vydanie prijme aj to posledné zverejnené.
- **Všetky skripty** spustia iba ten `Zora-podpis.exe`, ktorý si schválil.
- **„Overenie vydania“** na GitHube po zverejnení stiahne súbory z tej istej adresy ako ZORA a overí ich jej kódom. Dá sa spustiť aj ručne.

## Keď sa niečo stane

Pri každej výmene platí jedno pravidlo: **vydanie prijme iba tá ZORA, ktorá pozná dvojicu, ktorou je podpísané.** Preto sa nikdy nemenia obe dvojice naraz a nové vydanie vždy podpisuje tá, ktorá ostala. Po každej výmene si na papier opíš nový odtlačok, znova urob zálohu a nové riadky z `moje-kluce.txt` pošli tomu, kto pripravuje kód.

### Skript ťa zastavil

- **Hlási cudziu dvojicu:** nepodpisuj. Niekto zmenil `nastroje/verejne-kluce.txt` v repozitári; zmeň heslo ku GitHubu a zisti, kto to bol.
- **Hlási iný nástroj:** nepodpisuj, kým nevieš, kto `Zora-podpis.exe` vymenil. Ak to nebol nikto z vás, ber to ako cudzieho v počítači.

### Stratil sa alebo pokazil hardvérový kľúč

Sám nestačí: cudzí by k nemu potreboval tvoj PIN aj súbor z počítača.

- **Záložný:** zasuň nový, spusti `vytvor-kluc.ps1 -Ktory zalozny` a na otázku, či má starú dvojicu nahradiť, napíš `zalozny`. Podpisuj ďalej hlavnou.
- **Hlavný:** zasuň nový, spusti `vytvor-kluc.ps1 -Ktory hlavny` a na tú istú otázku napíš `hlavny`. Toto **aj všetky ďalšie vydania podpisuj záložnou** dvojicou (`-Ktory zalozny`), lebo iba tú poznajú všetky verzie. Novú hlavnú si nechaj ako rezervu na inom mieste.

### Pokazil sa alebo zmizol počítač

1. Na novom počítači si znova získaj nástroj podľa časti „Získaj pravý nástroj“.
2. Zasuň USB so zálohou a spusti `powershell -ExecutionPolicy Bypass -File obnova-klucov.ps1 -Subor E:\<názov zálohy>`; záloh môže byť viac, vyber tú s najvyšším číslom.
3. Napíš heslo z papiera a ukázané odtlačky porovnaj so svojimi. Keď nesedia, nič nepodpisuj.
4. Do `ZORA-podpis` skopíruj `Zora.exe` posledného zverejneného vydania.

Ak počítač niekto ukradol, pokračuj ešte ďalšou časťou.

### Súbor s kľúčom alebo záloha je v cudzích rukách

Sám nestačí, cudzí by potreboval aj tvoj hardvérový kľúč a PIN. Vymeň ho preto pokojne, v dvoch vydaniach:

1. Zmeň si heslo do Windows. Zasuň záložný kľúč, spusti `vytvor-kluc.ps1 -Ktory zalozny -NovySlhdsa` a na otázku napíš `zalozny`. Najbližšie vydanie podpíš **hlavnou** dvojicou.
2. Pri ďalšom vydaní, najskôr o niekoľko týždňov, zasuň hlavný kľúč, spusti `vytvor-kluc.ps1 -Ktory hlavny -NovySlhdsa` a na otázku napíš `hlavny`. Toto aj všetky ďalšie vydania podpisuj **záložnou** dvojicou.

Kto si vydanie z prvého kroku nestiahol, druhé už jeho ZORA neprijme a musí si ho stiahnuť ručne. Napíš to na stránku projektu.

### Cudzí má hardvérový kľúč s PIN-om aj súbor

Vie podpísať vydanie, ktoré ZORA prijme. Hneď vymeň dvojicu, ktorú má, rovnako ako pri strate hardvérového kľúča, a zmeň heslo ku GitHubu. Kto novú verziu nemá, jeho ZORA ukradnutej dvojici ešte verí, preto o tom napíš aj na stránku projektu. To isté platí pri `-Kde subor`, keď má cudzí tvoj počítač; tam sú v ohrození obe dvojice.

### Prišiel si o všetko

Stratené sú oba hardvérové kľúče, alebo súbor aj záloha, prípadne heslo zálohy. ZORA u ľudí už nič neprijme: vytvor nové dvojice a napíš na stránku projektu, že novú verziu si treba stiahnuť ručne.

## Dá rovnaký commit rovnaký súbor?

Na rovnakom stroji GitHubu áno, aj v inom priečinku; dá sa to zopakovať úlohou „Dve zostavy“. Bez voľby `/Brepro` by bol v programe čas zostavenia. Rozdiel urobí aj iné miesto knižníc na disku, lebo ich cesty ostávajú v programe. Vydanie má v sebe navyše značku, preto sa od vývojovej zostavy toho istého commitu líši. Iný súbor treba čakať aj po zmene prekladača alebo nástrojov Microsoftu, takže staršie vydanie sa neskôr nemusí dať zostaviť na bajt rovnako. To isté platí pre `Zora-podpis.exe`: druhý beh úlohy „Podpisový nástroj“ z toho istého commitu má dať rovnaký odtlačok, kým GitHub stroj nezmení.

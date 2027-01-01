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

Priprav si: dva hardvérové kľúče s programom od výrobcu, **dva** USB kľúče na zálohu, nálepky, papier a pero. Hardvérový kľúč musí vedieť PIV s kľúčom **P-384**, vytvoriť ho priamo v sebe a mať ovládač pre Windows; dotyk pri podpise je výhoda.

### 1. Priprav hardvérové kľúče

Kým neskončíš, pracuj vždy iba s jedným zasunutým kusom. Program od výrobcu by inak mohol prepísať kľúč v tom druhom.

1. Nainštaluj program a ovládač od výrobcu. Ovládač, ktorý je vo Windows, na P-384 nestačí.
2. Kusy označ nálepkami „hlavný“ a „záložný“.
3. Na každom zmeň **PIN, PUK aj kľúč správy**, ak ho má, a zapíš si ich na papier. Predvolené hodnoty pozná každý a kto má PUK, nastaví si vlastný PIN.
4. Na mieste na podpisovanie (Digital Signature, označené `9c`) **vytvor priamo v zariadení** kľúč P-384, nedovážaj ho zo súboru. Ak zariadenie vie dotyk pri každom podpise, zapni ho hneď teraz; predvolene je vypnutý a neskôr sa zmeniť nedá.
5. K tomu kľúču vytvor certifikát s vlastným podpisom a s názvom (Subject, CN) presne `ZORA-hlavny` v hlavnom a `ZORA-zalozny` v záložnom. Platí často iba rok; skriptom na tom nezáleží, obnovovať ho netreba.

Po niekoľkých zlých PIN-och za sebou, zvyčajne troch, sa zariadenie zamkne. Odomkneš ho v programe od výrobcu cez PUK. Keď zamkneš aj PUK, kľúč v zariadení je stratený a postupuj podľa časti „Stratil sa alebo pokazil hardvérový kľúč“.

### 2. Získaj pravý nástroj

Programu `Zora-podpis.exe` dávaš do rúk tajný kľúč, preto si najprv over, že je to ten pravý. Od toho, kto pripravuje kód, si vyžiadaj dve veci: **commit**, ktorý prešiel nezávislou kontrolou, a **odtlačok** nástroja z neho.

1. Na stránke projektu na GitHube otvor „Actions“, vľavo „Podpisový nástroj“, stlač „Run workflow“ a počkaj na zelenú značku.
2. Otvor ten beh. Commit, ktorý je pri ňom, musí byť ten skontrolovaný. Keď nie je, ďalej nepokračuj.
3. Dole na tej istej stránke je poznámka „Zora-podpis.exe“ s odtlačkom SHA-256. Porovnaj ho s tým, ktorý ti prišiel, a stránku nechaj otvorenú.
4. Na tej istej stránke stiahni „Zora-podpis“ a rozbaľ ho.
5. Klikni na commit, stlač „Browse files“, potom „Code“ a „Download ZIP“. Aj tento súbor rozbaľ.
6. V priečinku `C:\Users\<ty>` vytvor priečinok `ZORA-podpis`, skopíruj doň zo ZIP priečinok `nastroje` a do priečinka `nastroje` pridaj `Zora-podpis.exe`.

### 3. Priprav dvojice

1. Otvor `ZORA-podpis\nastroje`, klikni pravým tlačidlom na prázdne miesto a vyber „Otvoriť v termináli“. Sem píš všetky príkazy z tohto návodu.
2. Zasuň iba hlavný kľúč, pol minúty počkaj a spusti `powershell -ExecutionPolicy Bypass -File vytvor-kluc.ps1 -Ktory hlavny`.
3. Skript sa prvý raz opýta na odtlačok nástroja. Skopíruj celý zo stránky na GitHube. Keď nesedí, skript skončí; nástroj nepoužívaj a stiahni ho znova.
4. Skript skúšobne podpíše: zadaj PIN, ktorý si vypýta Windows, a ak zariadenie bliká, dotkni sa ho. Kým skúška neprejde, nič sa nezapíše a skript povie, čo skontrolovať.
5. Vymeň hlavný kľúč za záložný a spusti `powershell -ExecutionPolicy Bypass -File vytvor-kluc.ps1 -Ktory zalozny`.
6. Oba odtlačky dvojíc, ktoré skript ukázal, si opíš na papier.

### 4. Zazálohuj súbor s kľúčom

1. Zasuň prvý USB kľúč a v Prieskumníkovi sa pozri, aké má písmeno, napríklad `E:`.
2. Spusti `powershell -ExecutionPolicy Bypass -File zaloha-klucov.ps1 -Kam E:\`.
3. Dvakrát napíš nové heslo zálohy, aspoň 12 znakov. Pri písaní ho nevidno, preto si všimni, aké rozloženie klávesnice máš zapnuté; na inom by sa líšilo napríklad y a z. Nástroj zálohu hneď skúšobne otvorí.
4. To isté urob na druhom USB kľúči.
5. Heslo napíš na papier. **Bez hesla zálohu neotvorí nikto, ani ten, kto pripravuje kód.** Ak ho zabudneš a počítač funguje, stačí urobiť novú zálohu s novým heslom.

### 5. Dokonči to

1. Štyri riadky s kľúčmi zo súboru `moje-kluce.txt` pošli tomu, kto pripravuje kód; patria do `nastroje/verejne-kluce.txt` a tajné nie sú.
2. Hlavný kľúč maj pri sebe. Záložný kľúč odlož s jedným USB na iné miesto než počítač, druhý USB na ďalšie a papier s PIN-mi, PUK-mi a heslom zvlášť.

**Kým hardvérový kľúč nemáš,** radšej počkaj. Ak počkať nechceš, `-Kde subor` pri každom príkaze s `-Ktory` uloží aj prvý kľúč do súboru. Potom však vydanie podpíše každý, kto ovládne tvoj počítač, a neskôr sa dá vymeniť iba jedna dvojica naraz.

### 6. Pred úplne prvým vydaním vyskúšaj obe dvojice

Kým nič nevyšlo, dá sa všetko zahodiť a začať znova. Potom už nie, preto prvý koncept podpíš najprv záložnou dvojicou:

1. Urob kroky 1 až 6 z časti „Pri každom vydaní: ty“ so záložným kľúčom a s `-Ktory zalozny`.
2. Keď skript napíše „V PORIADKU“, zmaž z priečinka `vydanie` súbory `zora-vydanie.json` a `zora-vydanie.podpis`. Nič nezverejňuj.
3. Pokračuj krokom 3 s hlavným kľúčom.

## Pred každým vydaním: ten, kto pripravuje kód

1. Nastaví verziu v `Cargo.toml`, napíše jej časť `## 1.2.3` do `docs/zmeny.md` a vytvorí vzorky záznamov (`cargo test -p zora-core --test changes -- --ignored write_samples`).
2. Počká, kým sú kontroly hlavnej vetvy zelené.
3. Vytvorí na nej značku: `git tag v1.2.3` a `git push origin v1.2.3`.

Značka spustí na GitHube úlohu „Vydanie“. Tá všetko skontroluje, zostaví program a pripraví koncept vydania, ktorý vidíš iba ty. Vo výpise upozorní, keď sú kľúče iné než v predošlom vydaní. Iba táto zostava má v sebe značku vydania; inú ti skript podpísať nedá.

## Pri každom vydaní: ty

1. Vyprázdni priečinok `ZORA-podpis\vydanie` a stiahni doň z konceptu `Zora.exe` aj `SHA256SUMS.txt` (na GitHube „Releases“, verzia označená „Draft“).
2. Vyskúšaj ho na skúšobnom počítači.
3. Zasuň hlavný kľúč a spusti `powershell -ExecutionPolicy Bypass -File podpis-vydanie.ps1 -Ktory hlavny`. Ak si niekedy vymenil niektorú dvojicu, podpisuje tá, ktorá vtedy ostala; pri inej ťa skript zastaví a povie, čo napísať.
4. Skript najprv porovná `Zora.exe` s odtlačkom, ktorý zapísal GitHub. **Keď nesedí, nič nepodpisuj a počítač ber ako podozrivý:** súbor stiahni na inom počítači a daj vedieť tomu, kto pripravuje kód.
5. Potom sa zastaví a čaká na tvoje rozhodnutie. Porovnaj oba odtlačky kľúčov s papierom a commit so značkou na GitHube. **Sedí všetko:** napíš číslo verzie. **Nesedí čokoľvek:** stlač iba Enter a nič sa nepodpíše. Nakoniec zadaj PIN, prípadne sa zariadenia dotkni, a keď skript skončí, hneď ho vyber.
6. Spusti `powershell -ExecutionPolicy Bypass -File over-vydanie.ps1`; iba pri úplne prvom vydaní pridaj na koniec `-Prve`. Trvá to niekoľko sekúnd, na niektorých počítačoch až pol minúty.
7. Keď skript napíše „V PORIADKU“, pridaj ku konceptu súbory `zora-vydanie.json` a `zora-vydanie.podpis` a stlač „Publish release“. Pri čomkoľvek inom nič nezverejňuj.
8. Skopíruj `Zora.exe` z priečinka `vydanie` do `ZORA-podpis`, starý prepíš.
9. Na GitHube v časti „Actions“ počkaj, kým bude úloha „Overenie vydania“ zelená; keď je červená, vydanie zmaž a daj vedieť tomu, kto pripravuje kód.

`Zora.exe` po podpise už nesmie nikto zmeniť.

**Raz za rok** vyskúšaj rezervu, nič sa pri tom nezmení:

- Zasuň záložný kľúč a spusti `powershell -ExecutionPolicy Bypass -File vytvor-kluc.ps1 -Ktory zalozny`. Skript ním iba skúšobne podpíše.
- Pri oboch USB kľúčoch spusti `powershell -ExecutionPolicy Bypass -File obnova-klucov.ps1 -Subor E:\<názov zálohy>`. Overí heslo a povie, či v zálohe niektorý kľúč nechýba.

Svoju kópiu skriptov a nástroj nahraď, iba keď sa zmenili a vieš prečo. Nový nástroj over rovnako ako prvý; starý súbor `moj-nastroj.txt` pritom zmaž.

## Čo stráži kto

- **`podpis-vydanie.ps1`** podpíše iba ten súbor, ktorý zostavil GitHub zo značky, a iba keď verí presne tvojim dvom dvojiciam. Po výmene kľúčov nepustí dvojicu, ktorú staršie ZORY nepoznajú. Hotový podpis hneď overí kód, aký má ZORA.
- **`over-vydanie.ps1`** overí oba podpisy dvoma nezávislými výpočtami a zistí, či nové vydanie prijme aj to posledné zverejnené.
- **`vytvor-kluc.ps1`** nezapíše dvojicu, ktorou hardvérový kľúč nevie naozaj podpísať.
- **Všetky skripty** spustia iba ten `Zora-podpis.exe`, ktorý si schválil.
- **„Overenie vydania“** na GitHube po zverejnení stiahne súbory z tej istej adresy ako ZORA a overí ich jej kódom. Dá sa spustiť aj ručne.

## Keď sa niečo stane

Pri každej výmene platí jedno pravidlo: **vydanie prijme iba tá ZORA, ktorá pozná dvojicu, ktorou je podpísané.** Preto sa nikdy nemenia obe dvojice naraz a toto aj všetky ďalšie vydania podpisuje tá, ktorá ostala. Skript si ju zapamätá a inú nepustí. Po každej výmene si na papier opíš nový odtlačok, znova urob zálohu a nové riadky z `moje-kluce.txt` pošli tomu, kto pripravuje kód.

### Skript ťa zastavil

- **Hlási cudziu dvojicu:** nepodpisuj. Niekto zmenil `nastroje/verejne-kluce.txt` v repozitári; zmeň heslo ku GitHubu a zisti, kto to bol.
- **Hlási, že `Zora.exe` nie je ten, ktorý zostavil GitHub:** nepodpisuj a počítač ber ako podozrivý. Nepoužívaj v ňom hardvérový kľúč, kým nevieš, čo sa stalo.
- **Hlási iný nástroj:** nepodpisuj, kým nevieš, kto `Zora-podpis.exe` vymenil. Ak to nebol nikto z vás, ber to ako cudzieho v počítači.

### Stratil sa alebo pokazil hardvérový kľúč

Sám nestačí: cudzí by k nemu potreboval tvoj PIN alebo PUK aj súbor z počítača.

1. Kus, ktorý ti ostal, vytiahni. Nový priprav podľa časti „Priprav hardvérové kľúče“ s tým istým názvom certifikátu, aký mal stratený.
2. V počítači ostal certifikát strateného. Otvor `certmgr.msc`, časť Osobné, a starý `ZORA-hlavny` alebo `ZORA-zalozny` zmaž; skript by inak našiel dva.
3. Spusti `vytvor-kluc.ps1` s `-Ktory hlavny` alebo `-Ktory zalozny` podľa toho, ktorý sa stratil, a na otázku, či má starú dvojicu nahradiť, napíš to isté slovo.
4. Nový kus je odteraz rezerva, aj keď sa volá hlavný. Podpisuj tým, ktorý ostal.

### Pokazil sa alebo zmizol počítač

1. Na novom počítači si znova získaj nástroj podľa časti „Získaj pravý nástroj“ a nainštaluj program a ovládač k hardvérovému kľúču.
2. Zasuň USB so zálohou a spusti `powershell -ExecutionPolicy Bypass -File obnova-klucov.ps1 -Subor E:\<názov zálohy>`; záloh môže byť viac, vyber tú s najvyšším číslom.
3. Napíš heslo z papiera a ukázané odtlačky porovnaj so svojimi. Keď nesedia, nič nepodpisuj. Keď skript heslo neprijme, skontroluj rozloženie klávesnice a skús aj druhý USB kľúč.
4. Keď skript hlási, že chýba `moje-kluce.txt`, **nevytváraj nové kľúče**. Založ ho a skopíruj doň štyri riadky z `nastroje/verejne-kluce.txt` posledného vydania. Ak si niekedy menil dvojicu, pridaj aj riadok `# Odteraz podpisuje dvojica: hlavny` alebo `zalozny`, podľa toho, ktorá vtedy ostala. Potom spusti obnovu znova.
5. Do `ZORA-podpis` skopíruj `Zora.exe` posledného zverejneného vydania.

Ak počítač niekto ukradol, pokračuj ešte ďalšou časťou.

### Súbor s kľúčom alebo záloha je v cudzích rukách

Sám nestačí, cudzí by potreboval aj tvoj hardvérový kľúč a PIN. Vymeň ho preto pokojne, v dvoch vydaniach:

1. Zmeň si heslo do Windows. Zasuň záložný kľúč, spusti `vytvor-kluc.ps1 -Ktory zalozny -NovySlhdsa` a na otázku napíš `zalozny`. Najbližšie vydanie podpisuje hlavná dvojica.
2. Pri ďalšom vydaní, najskôr o niekoľko týždňov, zasuň hlavný kľúč, spusti `vytvor-kluc.ps1 -Ktory hlavny -NovySlhdsa` a na otázku napíš `hlavny`. Toto aj všetky ďalšie vydania podpisuje záložná dvojica.

Ak po skoršej výmene podpisuješ záložnou dvojicou, vymeň v oboch krokoch slová hlavný a záložný.

Kto si vydanie z prvého kroku nestiahol, druhé už jeho ZORA neprijme a musí si ho stiahnuť ručne. Napíš to na stránku projektu.

### Cudzí má hardvérový kľúč s PIN-om aj súbor

Vie podpísať vydanie, ktoré ZORA prijme. Hneď vymeň dvojicu, ktorú má, rovnako ako pri strate hardvérového kľúča, a zmeň heslo ku GitHubu. Kto novú verziu nemá, jeho ZORA ukradnutej dvojici ešte verí, preto o tom napíš aj na stránku projektu. To isté platí pri `-Kde subor`, keď má cudzí tvoj počítač; tam sú v ohrození obe dvojice.

### Prišiel si o všetko

Stratené sú oba hardvérové kľúče, alebo súbor aj záloha, prípadne heslo zálohy. ZORA u ľudí už nič neprijme: vytvor nové dvojice a napíš na stránku projektu, že novú verziu si treba stiahnuť ručne.

## Dá rovnaký commit rovnaký súbor?

Na rovnakom stroji GitHubu áno, aj v inom priečinku; dá sa to zopakovať úlohou „Dve zostavy“. Bez voľby `/Brepro` by bol v programe čas zostavenia. Rozdiel urobí aj iné miesto knižníc na disku, lebo ich cesty ostávajú v programe. Vydanie má v sebe navyše značku, preto sa od vývojovej zostavy toho istého commitu líši. Iný súbor treba čakať aj po zmene prekladača alebo nástrojov Microsoftu, takže staršie vydanie sa neskôr nemusí dať zostaviť na bajt rovnako. To isté platí pre `Zora-podpis.exe`: druhý beh úlohy „Podpisový nástroj“ z toho istého commitu má dať rovnaký odtlačok, kým GitHub stroj nezmení.

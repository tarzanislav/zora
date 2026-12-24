# Vydanie novej verzie

GitHub program zostaví, podpísať ho však vieš iba ty. Podpisový kľúč nie je na GitHube ani v žiadnom súbore. Všetko potrebné máš vo svojom priečinku `C:\Users\<ty>\ZORA-podpis`:

| Čo | Načo |
|---|---|
| `nastroje` | tvoja vlastná kópia skriptov; tie z GitHubu nespúšťaj, zmeniť ich môže každý, kto zapíše do repozitára |
| `moje-kluce.txt` | tvoje dva verejné kľúče; podľa nich skript spozná, že ti niekto do programu podstrčil iný |
| `vydanie` | nové vydanie, ktoré práve podpisuješ |
| `Zora.exe` | posledné zverejnené vydanie |

## Raz na začiatku: dva kľúče

1. Priprav dva hardvérové kľúče, ktoré vedia PIV a P-256, a v programe od výrobcu im nastav vlastný PIN, a ak to vedia, aj dotyk pri každom podpise.
2. Na stránke projektu na GitHube stlač „Code“, potom „Download ZIP“ a stiahnutý súbor rozbaľ.
3. V priečinku `C:\Users\<ty>` vytvor priečinok `ZORA-podpis` a skopíruj doň z rozbaleného ZIP priečinok `nastroje`.
4. Otvor `ZORA-podpis\nastroje`, klikni pravým tlačidlom na prázdne miesto a vyber „Otvoriť v termináli“; sem píš všetky príkazy z tohto návodu.
5. Zasuň iba hlavný kľúč a spusti `powershell -ExecutionPolicy Bypass -File vytvor-kluc.ps1 -Ktory hlavny`.
6. Vymeň ho za záložný a spusti `powershell -ExecutionPolicy Bypass -File vytvor-kluc.ps1 -Ktory zalozny`.
7. Oba odtlačky, ktoré skript ukázal, si opíš na papier.
8. Oba riadky zo súboru `moje-kluce.txt` pošli tomu, kto pripravuje kód; patria do `nastroje/verejne-kluce.txt` a tajné nie sú.
9. Hlavný kľúč maj pri sebe, záložný odlož na inom mieste.

**Keď Windows kľúč v zariadení vytvoriť nevie:** vytvor ho v programe od výrobcu (P-256, miesto na podpis) aj s certifikátom, ktorý sa volá presne `ZORA-hlavny` alebo `ZORA-zalozny`, a ku každému príkazu pridaj `-Kde certifikat`. Iné certifikáty v počítači si skript nevšíma.

**Kým hardvérový kľúč nemáš:** dočasne poslúži čip TPM s `-Kde pocitac`. Druhý kľúč potom musí byť v inom počítači; prenes tam celý priečinok `ZORA-podpis` a po vytvorení kľúča ho prines späť.

## Pred každým vydaním: ten, kto pripravuje kód

1. Nastaví verziu v `Cargo.toml`, napíše jej časť `## 1.2.3` do `docs/zmeny.md` a vytvorí vzorky záznamov (`cargo test -p zora-core --test changes -- --ignored write_samples`).
2. Počká, kým sú kontroly hlavnej vetvy zelené.
3. Vytvorí na nej značku: `git tag v1.2.3` a `git push origin v1.2.3`.

Značka spustí na GitHube úlohu „Vydanie“. Tá všetko skontroluje, zostaví program a pripraví koncept vydania, ktorý vidíš iba ty. Vo výpise upozorní, keď sú kľúče iné než v predošlom vydaní. Iba táto zostava má v sebe značku vydania; inú ti skript podpísať nedá.

## Pri každom vydaní: ty

1. Vyprázdni priečinok `ZORA-podpis\vydanie` a stiahni doň `Zora.exe` z konceptu (na GitHube „Releases“, verzia označená „Draft“).
2. Vyskúšaj ho na skúšobnom počítači.
3. Spusti `powershell -ExecutionPolicy Bypass -File podpis-vydanie.ps1 -Ktory hlavny`.
4. Porovnaj odtlačky kľúčov s papierom a commit so značkou na GitHube.
5. Napíš číslo verzie a zadaj PIN, ktorý si vypýta Windows.
6. Spusti `powershell -ExecutionPolicy Bypass -File over-vydanie.ps1`; iba pri úplne prvom vydaní pridaj na koniec `-Prve`.
7. Keď skript napíše „V PORIADKU“, pridaj ku konceptu súbory `zora-vydanie.json` a `zora-vydanie.podpis` a stlač „Publish release“.
8. Skopíruj `Zora.exe` z priečinka `vydanie` do `ZORA-podpis`, starý prepíš.
9. Na GitHube v časti „Actions“ počkaj, kým bude úloha „Overenie vydania“ zelená; keď je červená, vydanie zmaž a daj vedieť tomu, kto pripravuje kód.

`Zora.exe` po podpise už nesmie nikto zmeniť. Raz za rok podpíš vydanie aj záložným kľúčom (krok 3 s `-Ktory zalozny`), aby si vedel, že funguje.

Svoju kópiu skriptov nahraď, iba keď sa zmenili a vieš prečo.

## Čo stráži kto

- **`podpis-vydanie.ps1`** podpíše iba vydanie zo značky, a iba keď verí presne tvojim dvom kľúčom.
- **`over-vydanie.ps1`** overí podpis dvoma nezávislými spôsobmi a zistí, či nové vydanie prijme aj to posledné zverejnené.
- **„Overenie vydania“** na GitHube po zverejnení stiahne súbory z tej istej adresy ako ZORA a overí ich jej kódom. Dá sa spustiť aj ručne.

## Keď sa niečo stane

- **Skript hlási cudzí kľúč:** nepodpisuj. Niekto zmenil `nastroje/verejne-kluce.txt` v repozitári; zmeň heslo ku GitHubu a zisti, kto to bol.
- **Jeden kľúč sa stratil alebo pokazil:** vytvor nový skriptom `vytvor-kluc.ps1`; keď sa opýta, či má starý nahradiť, napíš jeho názov. Riadok s novým kľúčom pošli tomu, kto pripravuje kód, a vydanie podpíš tým druhým, ktorý ostal.
- **Kľúč má niekto cudzí:** urob to isté hneď a zmeň aj heslo ku GitHubu. Kto novú verziu nemá, jeho ZORA uniknutému kľúču ešte verí, preto o tom napíš aj na stránku projektu.
- **Nikdy nemeň oba kľúče naraz.** Staršie ZORY by nové vydanie odmietli; zastaví ťa aj `over-vydanie.ps1` a úlohy na GitHube.
- **Prišiel si o oba:** ZORA u ľudí už nič neprijme a novú verziu si musia stiahnuť ručne.

## Dá rovnaký commit rovnaký súbor?

Na rovnakom stroji GitHubu áno, aj v inom priečinku; dá sa to zopakovať úlohou „Dve zostavy“. Bez voľby `/Brepro` by bol v programe čas zostavenia. Rozdiel urobí aj iné miesto knižníc na disku, lebo ich cesty ostávajú v programe. Vydanie má v sebe navyše značku, preto sa od vývojovej zostavy toho istého commitu líši. Iný súbor treba čakať aj po zmene prekladača alebo nástrojov Microsoftu, takže staršie vydanie sa neskôr nemusí dať zostaviť na bajt rovnako.

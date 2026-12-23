# Vydanie novej verzie

GitHub program zostaví, podpísať ho však vieš iba ty. Podpisový kľúč nie je na GitHube ani v žiadnom súbore. Skripty sú v priečinku `nastroje`; spúšťaj ich v PowerShelli otvorenom v tomto priečinku.

## Raz na začiatku: dva kľúče

1. Priprav dva hardvérové kľúče, ktoré vedia PIV a P-256. Hlavný maj pri sebe, záložný odlož na inom mieste. V programe od výrobcu im nastav vlastný PIN, a ak to vedia, aj dotyk pri každom podpise.
2. Zasuň iba hlavný kľúč a spusti:
   `powershell -ExecutionPolicy Bypass -File vytvor-kluc.ps1 -Ktory hlavny`
3. Vymeň ho za záložný a spusti to isté s `-Ktory zalozny`.
4. Vypísané riadky `hlavny: …` a `zalozny: …` patria do súboru `verejne-kluce.txt`. Tajné nie sú. Odtlačky kľúčov si zapíš na papier.

Keď Windows kľúč v zariadení vytvoriť nevie, vytvor ho v programe od výrobcu (P-256, miesto na podpis, aj s certifikátom) a ku každému príkazu pridaj `-Kde certifikat`. Kým hardvérový kľúč nemáš, dočasne poslúži čip TPM s `-Kde pocitac`; druhý kľúč potom musí byť v inom počítači.

## Pri každom vydaní

Príprava v kóde: verzia v `Cargo.toml`, jej časť `## 1.2.3` v `docs/zmeny.md` a vzorky záznamov (`cargo test -p zora-core --test changes -- --ignored write_samples`). Keď sú kontroly hlavnej vetvy zelené, vznikne na nej značka `v1.2.3` a GitHub pripraví koncept vydania.

1. Z konceptu stiahni `Zora.exe` do prázdneho priečinka, napríklad `C:\Vydanie`, a vyskúšaj ho na skúšobnom počítači.
2. Podpíš ho: `powershell -ExecutionPolicy Bypass -File podpis-vydanie.ps1 -Priecinok C:\Vydanie -Ktory hlavny`
   Porovnaj commit so značkou na GitHube a skontroluj dátum. Súhlas je napísané číslo verzie, PIN si vypýta Windows.
3. Over ho: `powershell -ExecutionPolicy Bypass -File over-vydanie.ps1 -Priecinok C:\Vydanie`
4. Ku konceptu pridaj `zora-vydanie.json` a `zora-vydanie.podpis` a zverejni ho.

Raz za rok podpíš vydanie aj záložným kľúčom (krok 2 s `-Ktory zalozny`), aby si vedel, že funguje. `Zora.exe` po podpise už nesmie nikto zmeniť.

## Keď sa niečo stane

- **Jeden kľúč sa stratil alebo pokazil:** ďalšie vydanie podpíš druhým. Vytvor nový a v `verejne-kluce.txt` nahraď iba ten stratený. Kľúč, ktorým podpisuješ, tam musí ostať.
- **Kľúč má niekto cudzí:** hneď vydaj verziu, v ktorej je nahradený, a podpíš ju druhým. Zmeň aj heslo ku GitHubu. Kto novú verziu nemá, jeho ZORA uniknutému kľúču ešte verí, preto o tom napíš aj na stránku projektu.
- **Prišiel si o oba:** ZORA u ľudí už nič neprijme a novú verziu si musia stiahnuť ručne.

## Dá rovnaký commit rovnaký súbor?

Na rovnakom stroji GitHubu áno, aj v inom priečinku; dá sa to zopakovať úlohou „Dve zostavy“. Bez voľby `/Brepro` by bol v programe čas zostavenia. Rozdiel urobí aj iné miesto knižníc na disku, lebo ich cesty ostávajú v programe. Iný súbor treba čakať aj po zmene prekladača alebo nástrojov Microsoftu, takže staršie vydanie sa neskôr nemusí dať zostaviť na bajt rovnako.

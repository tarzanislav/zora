#Requires -Version 5.1
<#
Podpíše vyskúšané vydanie. Do priečinka so Zora.exe pridá zora-vydanie.json a zora-vydanie.podpis.
Na PIN sa pýta Windows, skript ho nevidí. Nič sa nesťahuje ani neposiela.

  podpis-vydanie.ps1 -Priecinok C:\Vydanie -Ktory hlavny

-Kde je to isté ako pri vytvor-kluc.ps1. Druhým kľúčom sa podpisuje rovnako, podpis k prvému pribudne.
#>
param(
    [Parameter(Mandatory = $true)] [string] $Priecinok,
    [Parameter(Mandatory = $true)] [ValidateSet('hlavny', 'zalozny')] [string] $Ktory,
    [ValidateSet('kluc', 'certifikat', 'pocitac', 'skuska')] [string] $Kde = 'kluc',
    [string] $SuborKlucov
)
. (Join-Path $PSScriptRoot 'spolocne.ps1')

$Priecinok = (Resolve-Path -LiteralPath $Priecinok).ProviderPath
$verejne = CitajSuborKlucov $SuborKlucov
$program = CitajProgram $Priecinok $verejne
$cestaZoznamu = Join-Path $Priecinok $Zoznam
$cestaPodpisov = Join-Path $Priecinok $Podpisy

if (Test-Path -LiteralPath $cestaZoznamu) {
    # Zoznam, ktorý nepodpísal prvý kľúč, mohol podstrčiť hocikto.
    $bajty = CitajZoznam $Priecinok $program
    $podpisane = @(CitajPodpisy $Priecinok $verejne | Where-Object { PlatiPodlaWindows $verejne[$_.Meno] (Odtlacok $bajty) $_.Podpis })
    if (-not $podpisane) { throw "$Zoznam nie je podpísaný. Zmaž ho aj s $Podpisy a skús to znova." }
    if ($podpisane.Meno -contains $Ktory) { throw "Kľúč $Ktory už toto vydanie podpísal." }
} else {
    if (Test-Path -LiteralPath $cestaPodpisov) { throw "Zmaž $Podpisy, zoznam k nemu chýba." }
    $cas = [DateTime]::UtcNow
    $pevne = [Globalization.CultureInfo]::InvariantCulture
    # Poradie je čas podpisu, takže medzi vydaniami nikdy neklesne a netreba si ho pamätať.
    $bajty = [Text.Encoding]::UTF8.GetBytes((TextZoznamu $program $cas.ToString('yyyyMMddHHmm', $pevne) $cas.ToString('yyyy-MM-dd', $pevne)))
}

''
"Zora.exe z commitu $($program.Commit). Podpíše ju $Ktory kľúč takto:"
[Text.Encoding]::UTF8.GetString($bajty)
'Podpíš iba ten súbor, ktorý si sám vyskúšal, a iba keď má značka na GitHube ten istý commit.'
'Skontroluj aj dátum. Keby bol v budúcnosti, ZORA by ďalšie vydania odmietala.'
if ((Read-Host 'Na súhlas napíš číslo verzie') -cne $program.Verzia) { throw 'Nič sa nepodpísalo.' }

if ($Kde -eq 'certifikat') {
    $najdeny = Certifikaty | Where-Object { $_.Kluc -ceq $verejne[$Ktory] } | Select-Object -First 1
    if (-not $najdeny) { throw "Certifikát ku kľúču $Ktory tu nie je. Je zasunutý správny kľúč?" }
    $podpisovac = SukromnyKluc $najdeny.Certifikat
} else {
    $kluc = [Security.Cryptography.CngKey]::Open("ZORA-$Ktory", [Security.Cryptography.CngProvider]::new($Uloziska[$Kde]))
    if ((VerejnyKluc $kluc) -cne $verejne[$Ktory]) { throw "V zariadení je iný kľúč, než je v súbore s verejnými kľúčmi." }
    $podpisovac = [Security.Cryptography.ECDsaCng]::new($kluc)
}
$sprava = Odtlacok $bajty
$podpis = Hex ($podpisovac.SignHash((Bajty $sprava)))
if (-not (PlatiPodlaWindows $verejne[$Ktory] $sprava $podpis)) { throw 'Podpis sa nepodaril, súbory ostali bez zmeny.' }

[IO.File]::AppendAllText($cestaPodpisov, "$(Odtlacok (Bajty $verejne[$Ktory])) $podpis`n")
[IO.File]::WriteAllBytes($cestaZoznamu, $bajty)
''
"Podpísané. K vydaniu na GitHube pridaj $Zoznam a $Podpisy, potom všetko over skriptom over-vydanie.ps1."

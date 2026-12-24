#Requires -Version 5.1
<#
Podpíše vyskúšané vydanie. K Zora.exe v priečinku ZORA-podpis\vydanie pridá zora-vydanie.json
a zora-vydanie.podpis. Na PIN sa pýta Windows, skript ho nevidí. Nič sa nesťahuje ani neposiela.

  podpis-vydanie.ps1 -Ktory hlavny

-Kde je to isté ako pri vytvor-kluc.ps1. Druhým kľúčom sa podpisuje rovnako, podpis k prvému pribudne.
#>
param(
    [Parameter(Mandatory = $true)] [ValidateSet('hlavny', 'zalozny')] [string] $Ktory,
    [ValidateSet('kluc', 'certifikat', 'pocitac')] [string] $Kde = 'kluc'
)
. (Join-Path $PSScriptRoot 'spolocne.ps1')

$kluce = CitajMojeKluce
$program = CitajProgram $Nove
PorovnajKluce $program $kluce

if (Test-Path -LiteralPath $Zoznam) {
    # Zoznam, ktorý nepodpísal prvý kľúč, mohol podstrčiť hocikto.
    $bajty = CitajZoznam $program
    $podpisane = @(CitajPodpisy $kluce | Where-Object { PlatiPodlaWindows $kluce[$_.Meno] (Odtlacok $bajty) $_.Podpis })
    if (-not $podpisane) { throw "$Zoznam nie je podpísaný. Zmaž ho aj s $Podpisy a skús to znova." }
    if ($podpisane.Meno -contains $Ktory) { throw "Kľúč $Ktory už toto vydanie podpísal." }
} else {
    if (Test-Path -LiteralPath $Podpisy) { throw "Zmaž $Podpisy, zoznam k nemu chýba." }
    $dnes = [DateTime]::UtcNow.ToString('yyyy-MM-dd', [Globalization.CultureInfo]::InvariantCulture)
    $bajty = [Text.Encoding]::UTF8.GetBytes((TextZoznamu $program $dnes))
}

''
"Zora.exe je z commitu $($program.Commit). Kľúč $Ktory podpíše toto:"
[Text.Encoding]::UTF8.GetString($bajty)
'Podpíš iba ten súbor, ktorý si sám vyskúšal, a iba keď má značka na GitHube ten istý commit.'
if ((Read-Host 'Na súhlas napíš číslo verzie') -cne $program.Verzia) { throw 'Nič sa nepodpísalo.' }

$podpisovac = OtvorKluc $Ktory $Kde
if ((VerejnyKluc $podpisovac.Key) -cne $kluce[$Ktory]) { throw "V zariadení je iný kľúč, než je $Ktory v súbore $MojeKluce." }
$sprava = Odtlacok $bajty
$podpis = Hex ($podpisovac.SignHash((Bajty $sprava)))
if (-not (PlatiPodlaWindows $kluce[$Ktory] $sprava $podpis)) { throw 'Podpis sa nepodaril, súbory ostali bez zmeny.' }

[IO.File]::AppendAllText($Podpisy, "$(Odtlacok (Bajty $kluce[$Ktory])) $podpis`n")
[IO.File]::WriteAllBytes($Zoznam, $bajty)
''
'Podpísané. Teraz to over skriptom over-vydanie.ps1.'

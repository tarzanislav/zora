#Requires -Version 5.1
<#
Podpíše vyskúšané vydanie oboma podpismi naraz. V priečinku ZORA-podpis\vydanie musí byť Zora.exe
a SHA256SUMS.txt z toho istého konceptu; skript k nim pridá zora-vydanie.json a zora-vydanie.podpis. Na PIN sa pýta Windows, skript ho nevidí. Nič sa nesťahuje ani
neposiela.

  podpis-vydanie.ps1 -Ktory hlavny

-Kde je to isté ako pri vytvor-kluc.ps1. Vydanie podpisuje jedna dvojica, hlavná alebo záložná.
#>
param(
    [Parameter(Mandatory = $true)] [ValidateSet('hlavny', 'zalozny')] [string] $Ktory,
    [ValidateSet('kluc', 'subor')] [string] $Kde = 'kluc'
)
. (Join-Path $PSScriptRoot 'spolocne.ps1')

OverNastroj
$kluce = CitajMojeKluce
$podpisuje = KtoPodpisuje ([IO.File]::ReadAllText($MojeKluce))
if ($podpisuje -and $podpisuje -cne $Ktory) {
    throw "Od výmeny kľúčov podpisuje iba dvojica $podpisuje, druhú ZORY u ľudí so staršou verziou nepoznajú. Spusti to s -Ktory $podpisuje."
}
$program = CitajProgram $Nove
PorovnajKluce $program $kluce
if (-not (Test-Path -LiteralPath $Sucty)) { throw "Chýba $Sucty. Stiahni ho z toho istého konceptu ako Zora.exe." }
if ([IO.File]::ReadAllText($Sucty) -cnotmatch "\A$($program.Odtlacok) [ *]Zora\.exe\r?\n?\z") {
    throw 'Zora.exe nie je ten súbor, ktorý zostavil GitHub. Nič nepodpisuj a tento počítač ber ako podozrivý.'
}
'Zora.exe je ten istý súbor, ktorý zostavil GitHub.'
foreach ($subor in $Zoznam, $SuborPodpisu) {
    if (Test-Path -LiteralPath $subor) { throw "$subor tu už je. Ak chceš vydanie podpísať odznova, zmaž zoznam aj podpis." }
}
$dnes = [DateTime]::UtcNow.ToString('yyyy-MM-dd', [Globalization.CultureInfo]::InvariantCulture)
$bajty = [Text.Encoding]::UTF8.GetBytes((TextZoznamu $program $dnes))

''
"Zora.exe je z commitu $($program.Commit). Dvojica $Ktory podpíše toto:"
[Text.Encoding]::UTF8.GetString($bajty)
'Podpíš iba ten súbor, ktorý si sám vyskúšal, a iba keď má značka na GitHube ten istý commit.'
if ((Read-Host 'Na súhlas napíš číslo verzie') -cne $program.Verzia) { throw 'Nič sa nepodpísalo.' }

# Podpis P-384 urobí zariadenie, druhý podpis a zloženie oboch nástroj. Kľúč v súbore použije nástroj sám.
$parametre = 'podpis', $MojeKluce, $Ktory, $Tajne, $Zoznam, $SuborPodpisu
if ($Kde -eq 'kluc') {
    $podpisovac = OtvorKluc $Ktory
    if ((VerejnyKluc $podpisovac.Key) -cne ($kluce[$Ktory] -split "`n")[0]) { throw "V zariadení je iný kľúč, než je $Ktory v súbore $MojeKluce." }
    $parametre += PodpisZariadenia $podpisovac (Sprava $bajty)
}
[IO.File]::WriteAllBytes($Zoznam, $bajty)
try {
    SpustiNastroj $parametre
} catch {
    Remove-Item -LiteralPath $Zoznam
    if (Test-Path -LiteralPath $SuborPodpisu) { Remove-Item -LiteralPath $SuborPodpisu }
    throw
}
''
'Podpísané oboma podpismi. Teraz to over skriptom over-vydanie.ps1.'

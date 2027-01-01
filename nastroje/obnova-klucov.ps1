#Requires -Version 5.1
<#
Na novom alebo preinštalovanom počítači obnoví tajné kľúče zo zálohy a povie, keď v nej niektorý chýba. Čo
v priečinku ZORA-podpis už je, neprepíše, takže sa ním dá záloha aj vyskúšať. Na heslo sa pýta Zora-podpis.exe, skript ho nevidí.

  obnova-klucov.ps1 -Subor <súbor zálohy na USB kľúči>
#>
param([Parameter(Mandatory = $true)] [string] $Subor)
. (Join-Path $PSScriptRoot 'spolocne.ps1')

OverNastroj
if (-not (Test-Path -LiteralPath $Subor -PathType Leaf)) { throw "Súbor $Subor tu nie je." }
$zaloha = (Resolve-Path -LiteralPath $Subor).ProviderPath
$obnovene = @(SpustiNastroj 'obnova', $zaloha, $Tajne)
$verejne = Join-Path (Split-Path -Parent $zaloha) 'moje-kluce.txt'
if (-not (Test-Path -LiteralPath $MojeKluce) -and (Test-Path -LiteralPath $verejne)) { Copy-Item -LiteralPath $verejne -Destination $MojeKluce }
$kluce = CitajMojeKluce
$chyba = foreach ($meno in $kluce.Keys) {
    $p384, $slhdsa = $kluce[$meno] -split "`n"
    if ($obnovene -cnotcontains "slhdsa $slhdsa") { "$meno-slhdsa" }
    if ($obnovene -cnotcontains "p384 $p384") { "Kľúč $meno-p384 v zálohe nie je, má byť v hardvérovom kľúči." | Out-Host }
}
if ($chyba) { throw "V zálohe chýba $($chyba -join ' a '). Na počítači, kde ten kľúč ešte je, urob novú zálohu skriptom zaloha-klucov.ps1. Kým ho nemáš, touto dvojicou sa podpísať nedá." }
'Tajné kľúče zo zálohy sú v poriadku. Porovnaj odtlačky s papierom, pri rozdiele nič nepodpisuj:'
foreach ($meno in $kluce.Keys) { "  $($meno.PadRight(8)) $(OdtlacokDvojice $kluce[$meno])" }

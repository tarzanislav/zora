#Requires -Version 5.1
<#
Na novom alebo preinštalovanom počítači obnoví tajné kľúče zo zálohy. Čo v priečinku ZORA-podpis už je,
neprepíše. Na heslo sa pýta Zora-podpis.exe, skript ho nevidí.

  obnova-klucov.ps1 -Subor <súbor zálohy na USB kľúči>
#>
param([Parameter(Mandatory = $true)] [string] $Subor)
. (Join-Path $PSScriptRoot 'spolocne.ps1')

OverNastroj
if (-not (Test-Path -LiteralPath $Subor -PathType Leaf)) { throw "Súbor $Subor tu nie je." }
$zaloha = (Resolve-Path -LiteralPath $Subor).ProviderPath
$null = SpustiNastroj 'obnova', $zaloha, $Tajne
$verejne = Join-Path (Split-Path -Parent $zaloha) 'moje-kluce.txt'
if (-not (Test-Path -LiteralPath $MojeKluce) -and (Test-Path -LiteralPath $verejne)) { Copy-Item -LiteralPath $verejne -Destination $MojeKluce }
'Tajné kľúče sú obnovené. Porovnaj odtlačky s papierom, pri rozdiele nič nepodpisuj:'
$kluce = CitajMojeKluce
foreach ($meno in $kluce.Keys) { "  $($meno.PadRight(8)) $(OdtlacokDvojice $kluce[$meno])" }

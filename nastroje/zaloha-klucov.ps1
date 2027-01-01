#Requires -Version 5.1
<#
Zazálohuje tajné kľúče zo súborov na iný disk, najlepšie na USB kľúč, a zálohu hneď skúšobne otvorí.
Na heslo sa pýta Zora-podpis.exe, skript ho nevidí. Kľúč v hardvérovom kľúči sa zazálohovať nedá, na to je
záložná dvojica. K zálohe pridá aj moje-kluce.txt, ten tajný nie je.

  zaloha-klucov.ps1 -Kam E:\
#>
param([Parameter(Mandatory = $true)] [string] $Kam)
. (Join-Path $PSScriptRoot 'spolocne.ps1')

OverNastroj
if (-not (Test-Path -LiteralPath $Kam -PathType Container)) { throw "Priečinok $Kam tu nie je. Zasuň USB kľúč a pozri sa v Prieskumníkovi, aké má písmeno." }
$ciel = (Resolve-Path -LiteralPath $Kam).ProviderPath
if (-not (Test-Path -LiteralPath $Tajne)) { throw "V priečinku $Moje ešte nie sú žiadne kľúče v súboroch." }
SpustiNastroj 'zaloha', $Tajne, $ciel
Copy-Item -LiteralPath $MojeKluce -Destination $ciel
''
'Rovnako ju urob aj na druhý USB kľúč. Zálohy odlož na iné miesta než počítač a heslo na papier zvlášť, bez neho sa otvoriť nedajú.'

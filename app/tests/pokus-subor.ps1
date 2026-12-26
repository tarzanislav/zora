# Pokus: čo rozhoduje, či Chrome použije súbor pre prvé otvorenie.
$ErrorActionPreference = 'Stop'
. ./app/tests/spolocne.ps1
$praca = "$env:SystemDrive\pokus-subor"; New-Item -ItemType Directory $praca -Force | Out-Null
$adr = 'https://example.com/domov'
$chrome = "$env:ProgramFiles\Google\Chrome\Application\chrome.exe"
$edge = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"
function Nas($p) {
    $p['homepage'] = $adr; $p['homepage_is_newtabpage'] = $false
    $p['browser'] = @{ show_home_button = $true }; $p['session'] = @{ restore_on_startup = 4; startup_urls = @($adr) }; $p
}
function Skus($opis, $exe, $obsah) {
    $s = Join-Path (Split-Path $exe) 'initial_preferences'
    if ($obsah) { [IO.File]::WriteAllText($s, $obsah) } else { Remove-Item $s -ErrorAction SilentlyContinue }
    $udaje = "$praca\$([guid]::NewGuid())"; New-Item -ItemType Directory $udaje | Out-Null
    $meno = [IO.Path]::GetFileNameWithoutExtension($exe)
    Start-Process $exe "--user-data-dir=`"$udaje`""
    Start-Sleep 14
    $id = (Get-Process $meno).Id
    $okna = $uia::RootElement.FindAll($dieta, [Windows.Automation.Condition]::TrueCondition) | Where-Object { $_.Current.ProcessId -in $id } | ForEach-Object { $_.Current.Name }
    $okna0 = $okna -join ' / '
    Get-Process $meno | Stop-Process -Force -ErrorAction SilentlyContinue; Start-Sleep 2
    $prefs = Get-Content -Raw "$udaje\Default\Preferences" -ErrorAction SilentlyContinue
    $j = if ($prefs) { $prefs | ConvertFrom-Json -AsHashtable }
    Write-Output ("::notice title=Pokus::{0}: okná [{1}]; homepage {2}; restore {3}; urls {4}; first_run {5}" -f $opis, $okna0, $j.homepage, $j.session.restore_on_startup, ($j.session.startup_urls -join ','), (Test-Path "$udaje\First Run"))
}
$sub = Join-Path (Split-Path $chrome) 'initial_preferences'
$povodny = if (Test-Path $sub) { Get-Content -Raw $sub }
Write-Output "::notice title=Pôvodný Chrome::$povodny"
$es = Join-Path (Split-Path $edge) 'initial_preferences'
Write-Output "::notice title=Pôvodný Edge::$(if (Test-Path $es) { Get-Content -Raw $es })"
$dist = ($povodny | ConvertFrom-Json -AsHashtable)
$iba = Nas @{} | ConvertTo-Json -Depth 5 -Compress
$spolu = Nas ($povodny | ConvertFrom-Json -AsHashtable) | ConvertTo-Json -Depth 5 -Compress
Skus 'Chrome iba naše' $chrome $iba
Skus 'Chrome naše aj distribution' $chrome $spolu
foreach ($k in @($dist.distribution.Keys)) {
    $bez = Nas ($povodny | ConvertFrom-Json -AsHashtable); $bez.distribution.Remove($k)
    Skus "Chrome bez distribution.$k" $chrome ($bez | ConvertTo-Json -Depth 5 -Compress)
}
$pk = 'HKLM:\SOFTWARE\Policies\Google\Chrome'
if (-not (Test-Path $pk)) { New-Item -Force $pk | Out-Null }
Set-ItemProperty $pk PromotionsEnabled 0 -Type DWord
Skus 'Chrome iba naše, PromotionsEnabled 0' $chrome $iba
Skus 'Chrome naše aj distribution, PromotionsEnabled 0' $chrome $spolu
Remove-ItemProperty $pk PromotionsEnabled
Set-ItemProperty $pk BackgroundModeEnabled 0 -Type DWord
Skus 'Chrome iba naše, BackgroundModeEnabled 0' $chrome $iba
Remove-ItemProperty $pk BackgroundModeEnabled
Set-ItemProperty $pk ManagedBookmarks '[{"toplevel_name":"X"},{"name":"A","url":"https://example.org/"}]'
Skus 'Chrome iba naše, ManagedBookmarks' $chrome $iba
Skus 'Chrome naše aj distribution, ManagedBookmarks' $chrome $spolu
Remove-ItemProperty $pk ManagedBookmarks
Skus 'Edge iba naše' $edge $iba
Skus 'Edge naše aj distribution' $edge $spolu
if ($povodny) { [IO.File]::WriteAllText($sub, $povodny) } else { Remove-Item $sub }
Remove-Item $es -ErrorAction SilentlyContinue

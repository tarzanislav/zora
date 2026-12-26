# Pokus: čo Chrome bez politík urobí so stránkou, keď najprv ponúka prihlásenie.
$ErrorActionPreference = 'Stop'
. ./app/tests/spolocne.ps1
$adr = 'https://example.com/domov'
$app = "$env:ProgramFiles\Google\Chrome\Application"
$p = Get-Content -Raw "$app\initial_preferences" | ConvertFrom-Json -AsHashtable
$p['homepage'] = $adr; $p['homepage_is_newtabpage'] = $false
$p['browser'] = @{ show_home_button = $true }; $p['session'] = @{ restore_on_startup = 4; startup_urls = @($adr) }
[IO.File]::WriteAllText("$app\initial_preferences", ($p | ConvertTo-Json -Depth 5))
$udaje = "$env:SystemDrive\pokus-prihlasenie"; New-Item -ItemType Directory $udaje | Out-Null
Start-Process "$app\chrome.exe" "--user-data-dir=$udaje"
function Okna { $id = (Get-Process chrome).Id; $uia::RootElement.FindAll($dieta, [Windows.Automation.Condition]::TrueCondition) | Where-Object { $_.Current.ProcessId -in $id } }
Start-Sleep 20
foreach ($o in Okna) { $script:okno = $o; "::notice title=Pred::[$($o.Current.Name)] $((Obsah | ForEach-Object { "$($_.Druh):$($_.Nazov)" } | Select-Object -First 60) -join ' | ')" }
$stlacene = $null
foreach ($o in Okna) {
    $script:okno = $o
    $t = Prvky $druhy::Button | Where-Object { $_.Current.Name -match 'without|signed out|Don.t sign|No thanks|Not now|Skip' } | Select-Object -First 1
    if ($t) { $stlacene = $t.Current.Name; Stlac $t; break }
}
Start-Sleep 12
foreach ($o in Okna) { $script:okno = $o; "::notice title=Po stlačení <$stlacene>::[$($o.Current.Name)] $((Obsah | ForEach-Object { "$($_.Druh):$($_.Nazov)" } | Select-Object -First 60) -join ' | ')" }
Get-Process chrome | Stop-Process -Force

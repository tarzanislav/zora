. $PSScriptRoot/spolocne.ps1
function Panel { $koren.FindFirst([Windows.Automation.TreeScope]::Children, [Windows.Automation.PropertyCondition]::new($A::ClassNameProperty, 'Shell_TrayWnd')) }
function Vrch([string] $re) { $koren.FindAll([Windows.Automation.TreeScope]::Children, $vsetko) | Where-Object { $_.Current.Name -match $re } | Select-Object -First 1 }
function Pohlad([string] $kedy, [string] $slovo = 'pocasie') {
    "-- $kedy"
    "   PANEL: $(Nazvy (Panel) 40)"
    [Reg]::Klaves(0x5B); Start-Sleep 6
    "   STARTMENU: $(Nazvy (Vrch '^Start$') 70)"
    Snimka "$kedy-start"
    foreach ($z in $slovo.ToUpper().ToCharArray()) { [Reg]::Klaves([byte] $z) }
    Start-Sleep 10
    "   HLADANIE: $(Nazvy (Vrch '^Search$') 90)"
    "   okna: $(($koren.FindAll([Windows.Automation.TreeScope]::Children, $vsetko) | ForEach-Object { $_.Current.Name + '/' + $_.Current.ClassName }) -join ' ; ')"
    Snimka "$kedy-hladanie"
    [Reg]::Klaves(0x1B); Start-Sleep 1; [Reg]::Klaves(0x1B); Start-Sleep 1
}
function Znova { Stop-Process -Name explorer, SearchHost, StartMenuExperienceHost, ShellExperienceHost -Force -ErrorAction SilentlyContinue; Start-Sleep 4; if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { Start-Process explorer }; Start-Sleep 15 }
$P = 'HKLM:\SOFTWARE\Policies\Microsoft'
function Daj([string] $k, [string] $h, [int] $d) { if (-not (Test-Path $k)) { New-Item $k -Force | Out-Null }; Set-ItemProperty $k $h $d -Type DWord; "   zapis $k $h = $d" }
function Zmaz([string] $k, [string] $h) { Remove-ItemProperty $k $h -ErrorAction SilentlyContinue }
"spustene: $((Get-Process explorer, SearchHost, StartMenuExperienceHost, Widgets, WidgetService -ErrorAction SilentlyContinue).Name -join ', ')"
Pohlad 'zaciatok'
Daj "$P\Windows\Explorer" HideTaskViewButton 1; Daj "$P\Windows\Explorer" HideRecommendedSection 1; Daj "$P\Dsh" AllowNewsAndInterests 0; Daj "$P\Windows\Windows Search" SearchOnTaskbarMode 1
Start-Sleep 5; "   PANEL hned po zapise: $(Nazvy (Panel) 40)"
Znova
Pohlad 'panel-politiky'
Zmaz "$P\Windows\Explorer" HideRecommendedSection; Znova
Daj "$P\Windows\Windows Search" ConnectedSearchUseWeb 0; Znova; Pohlad 'ConnectedSearchUseWeb'
Zmaz "$P\Windows\Windows Search" ConnectedSearchUseWeb
Daj "$P\Windows\Windows Search" DisableWebSearch 1; Znova; Pohlad 'DisableWebSearch'
Zmaz "$P\Windows\Windows Search" DisableWebSearch
Daj "$P\Windows\Explorer" DisableSearchBoxSuggestions 1; Znova; Pohlad 'HKLM-DisableSearchBoxSuggestions'
Zmaz "$P\Windows\Explorer" DisableSearchBoxSuggestions
Daj 'HKCU:\Software\Policies\Microsoft\Windows\Explorer' DisableSearchBoxSuggestions 1; Znova; Pohlad 'HKCU-DisableSearchBoxSuggestions'
Zmaz 'HKCU:\Software\Policies\Microsoft\Windows\Explorer' DisableSearchBoxSuggestions
Daj 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Search' BingSearchEnabled 0; Znova; Pohlad 'BingSearchEnabled'
Zmaz 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Search' BingSearchEnabled
Daj "$P\Windows\Windows Search" EnableDynamicContentInWSB 0; Znova; Pohlad 'bez-obrazkov'

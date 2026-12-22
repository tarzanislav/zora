. $PSScriptRoot/spolocne.ps1
"== priehladnost za behu"
$c = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
$ui = 'Add-Type -AssemblyName System.Runtime.WindowsRuntime; $null=[Windows.UI.ViewManagement.UISettings,Windows.UI.ViewManagement,ContentType=WindowsRuntime]; $u=[Windows.UI.ViewManagement.UISettings]::new(); foreach($i in 1..20){ "  " + (Get-Date).ToString("HH:mm:ss") + " " + $u.AdvancedEffectsEnabled; Start-Sleep 2 }'
$j = Start-Job -ScriptBlock { param($u) powershell -NoProfile -Command $u } -ArgumentList $ui
Start-Sleep 18; Set-ItemProperty $c EnableTransparency 0 -Type DWord; "  zapisana 0 o $((Get-Date).ToString('HH:mm:ss'))"; Receive-Job $j -Wait
Set-ItemProperty $c EnableTransparency 1 -Type DWord
function Znova { Stop-Process -Name explorer, SearchHost, StartMenuExperienceHost -Force -ErrorAction SilentlyContinue; Start-Sleep 4; if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { Start-Process explorer }; Start-Sleep 15 }
function Hladaj([string] $kedy) { [Reg]::Klaves(0x5B); Start-Sleep 5; foreach ($z in 'POCASIE'.ToCharArray()) { [Reg]::Klaves([byte] $z) }; Start-Sleep 9; Snimka $kedy; [Reg]::Klaves(0x1B); Start-Sleep 1; [Reg]::Klaves(0x1B); Start-Sleep 1 }
foreach ($i in 1..5) { [Reg]::Klaves(0x0D); Start-Sleep 5 }
Znova; Hladaj 'a-predtym'
$b = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Search'
Set-ItemProperty $b BingSearchEnabled 0 -Type DWord; Hladaj 'b-hned-po-zapise'; Znova; Hladaj 'c-po-novom-spusteni'
Remove-ItemProperty $b BingSearchEnabled; Znova; Hladaj 'd-po-vrateni'
# Prieskumnik: otazka a jednotky netreba, citaju sa z toho isteho kluca ako okno Moznosti priecinka

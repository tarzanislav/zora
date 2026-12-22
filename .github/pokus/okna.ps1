. $PSScriptRoot/spolocne.ps1
function Okno { $koren.FindAll([Windows.Automation.TreeScope]::Children, $vsetko) | Where-Object { $_.Current.Name -match '^(Settings|Nastavenia)$' } | Select-Object -First 1 }
function Prepinace($okno) { $okno.FindAll([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.PropertyCondition]::new($Aut::IsTogglePatternAvailableProperty, $true)) }
function Stav($p) { $p.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Current.ToggleState }
$prva = $true
foreach ($strana in 'privacy-feedback','privacy','search-permissions','search','notifications','personalization-start','taskbar','colors','easeofaccess-keyboard','deviceusage','personalization-lockscreen','easeofaccess-visualeffects') {
    "== STRANA $strana"
    try {
        Start-Process "ms-settings:$strana"; Start-Sleep $(if ($prva) { 15 } else { 5 }); $prva = $false
        $okno = Okno
        if (-not $okno) { '   okno Nastavenia sa neukazalo'; Snimka "chyba-$strana"; continue }
        foreach ($i in 1..2) { $okno.FindAll([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.PropertyCondition]::new($Aut::IsExpandCollapsePatternAvailableProperty, $true)) | ForEach-Object {
            if ($_.Current.ControlType.ProgrammaticName -match 'ComboBox') { return }
            try { $v = $_.GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern); if ($v.Current.ExpandCollapseState -eq 'Collapsed') { $v.Expand(); Start-Sleep -Milliseconds 700 } } catch {} } }
        "   texty: $(Nazvy $okno 140)"
        $zoznam = @(Prepinace $okno)
        "   prepinacov: $($zoznam.Count)"
        for ($i = 0; $i -lt $zoznam.Count -and $i -lt 30; $i++) {
            try {
                $p = $zoznam[$i]; $n = "$($p.Current.Name) <$($p.Current.AutomationId)>"; if (-not $p.Current.IsEnabled) { "   PREPINAC $n je neaktivny ($(Stav $p))"; continue }
                foreach ($krok in 1..2) {
                    $a = [Reg]::Snimka(); $s = Stav $p
                    $p.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle(); Start-Sleep -Milliseconds 1800
                    "   PREPINAC $n : $s -> $(Stav $p)"; Rozdiel $a
                }
            } catch { "   PREPINAC $n chyba: $_" }
        }
        if ($strana -in 'taskbar') {
            $okno.FindAll([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.PropertyCondition]::new($Aut::ControlTypeProperty, [Windows.Automation.ControlType]::ComboBox)) | ForEach-Object {
                try {
                    $c = $_; $v = $c.GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern); $v.Expand(); Start-Sleep 1
                    $pol = @($c.FindAll([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.PropertyCondition]::new($Aut::ControlTypeProperty, [Windows.Automation.ControlType]::ListItem)))
                    "   VYBER $($c.Current.Name): $(($pol | ForEach-Object { $_.Current.Name + $(if ($_.GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Current.IsSelected) { '*' }) }) -join ', ')"
                    foreach ($q in $pol) { $a = [Reg]::Snimka(); $m = $q.Current.Name; $q.GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Select(); Start-Sleep 2; "   VYBER $($c.Current.Name) = $m"; Rozdiel $a; try { $v.Expand(); Start-Sleep 1 } catch {} }
                    try { $v.Collapse() } catch {}
                } catch { "   VYBER chyba: $_" }
            }
        }
        if ($strana -in 'privacy-general', 'taskbar', 'colors', 'personalization-start') { Snimka $strana }
    } catch { "   strana chyba: $_ $($_.InvocationInfo.ScriptLineNumber)" }
}
"== priehladnost zapisom do registra"
$c = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
$ui = 'Add-Type -AssemblyName System.Runtime.WindowsRuntime; $null=[Windows.UI.ViewManagement.UISettings,Windows.UI.ViewManagement,ContentType=WindowsRuntime]; $u=[Windows.UI.ViewManagement.UISettings]::new(); foreach($i in 1..12){ "  stary proces: " + $u.AdvancedEffectsEnabled + ", novy objekt: " + [Windows.UI.ViewManagement.UISettings]::new().AdvancedEffectsEnabled; Start-Sleep 3 }'
$pred = (Get-ItemProperty $c).EnableTransparency; "  dnes: $pred"
$j = Start-Job -ScriptBlock { param($u) powershell -NoProfile -Command $u } -ArgumentList $ui
Start-Sleep 14; Set-ItemProperty $c EnableTransparency 0 -Type DWord; '  zapisana 0'; Receive-Job $j -Wait
if ($null -ne $pred) { Set-ItemProperty $c EnableTransparency $pred -Type DWord } else { Remove-ItemProperty $c EnableTransparency }

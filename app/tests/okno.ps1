# Hotový Zora.exe očami čítačky obrazovky (UI Automation): ukazuje všetky voľby katalógu so
# skutočným stavom, Popis aj „Iba ukáž“, a počítač pri tom nezmení. Iba číta a kliká v okne ZORY.
param([Parameter(Mandatory)] [string] $Zora)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
[Console]::OutputEncoding = [Text.Encoding]::UTF8
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes

$Zora = (Resolve-Path $Zora).Path
$koren = "$PSScriptRoot/../.."
$katalog = 'pocitac', 'konto' | ForEach-Object { (Get-Content "$koren/catalog/$_.json" -Raw | ConvertFrom-Json).settings }
# Server katalóg nepozná, tam sa žiadna voľba netýka.
$windows11 = (Get-CimInstance Win32_OperatingSystem).ProductType -eq 1
$stavy = 'Treba zmeniť', 'Už nastavené', 'Netýka sa', 'Nedá sa zistiť'

$uia = [Windows.Automation.AutomationElement]
$druhy = [Windows.Automation.ControlType]
$vsade = [Windows.Automation.TreeScope]::Descendants
$dieta = [Windows.Automation.TreeScope]::Children

function Over([bool] $plati, [string] $inak) { if (-not $plati) { throw $inak } }
function Podmienka($vlastnost, $hodnota) { [Windows.Automation.PropertyCondition]::new($vlastnost, $hodnota) }

function Prvky($druh) { $script:okno.FindAll($vsade, (Podmienka $uia::ControlTypeProperty $druh)) }

# Všetko, čo okno čítačke povie, v poradí na stránke: druh prvku a jeho názov.
function Obsah {
    $script:okno.FindAll($vsade, [Windows.Automation.Condition]::TrueCondition) | ForEach-Object {
        $udaje = $_.Current
        if ($udaje.Name.Trim()) {
            [pscustomobject]@{ Druh = $udaje.ControlType.ProgrammaticName -replace '^ControlType\.'; Nazov = $udaje.Name.Trim(); Prvok = $_ }
        }
    }
}

function Texty { (Obsah).Nazov }

function Tlacidlo([string] $vzor) {
    $najdene = Prvky $druhy::Button | Where-Object { $_.Current.Name -match $vzor } | Select-Object -First 1
    Over ($null -ne $najdene) "chýba tlačidlo $vzor"
    $najdene
}

function Stlac($tlacidlo) { $tlacidlo.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() }

# Okno sa počas čítania prekresľuje, zmiznutý prvok preto nie je chyba.
function Pockaj([string] $naco, [scriptblock] $kym, [int] $sekund = 60) {
    $dokedy = [DateTime]::UtcNow.AddSeconds($sekund)
    while ([DateTime]::UtcNow -lt $dokedy) {
        try { $vysledok = & $kym } catch { $vysledok = $null }
        if ($vysledok) { return $vysledok }
        Start-Sleep -Milliseconds 50
    }
    throw "nedočkal som sa: $naco"
}

# Spustí ZORU a počká, kým ukáže stav. Vráti čas v milisekundách.
function Spusti {
    $hodiny = [Diagnostics.Stopwatch]::StartNew()
    $script:proces = Start-Process $Zora -PassThru
    $moje = Podmienka $uia::ProcessIdProperty $proces.Id
    $script:okno = Pockaj 'okno' { $uia::RootElement.FindFirst($dieta, $moje) }
    $stav = [Windows.Automation.OrCondition]::new([Windows.Automation.Condition[]]@(
            $stavy | ForEach-Object { Podmienka $uia::NameProperty $_ }))
    $null = Pockaj 'stav volieb' { $okno.FindFirst($vsade, $stav) }
    $hodiny.ElapsedMilliseconds
}

function Rodina([int] $id) {
    $vsetky = Get-CimInstance Win32_Process
    $moje = @($id)
    do { $pocet = $moje.Count; $moje = @($id) + @($vsetky | Where-Object { $_.ParentProcessId -in $moje -and $_.ProcessId -ne $id } | ForEach-Object ProcessId) } while ($moje.Count -ne $pocet)
    $moje
}

function Zatvor {
    $rodina = Rodina $proces.Id
    $null = (Get-Process -Id $proces.Id).CloseMainWindow()
    Over $proces.WaitForExit(20000) 'okno sa nezatvorilo'
    $null = Pockaj 'koniec procesov okna' { -not (Get-Process -Id $rodina -ErrorAction SilentlyContinue) } 20
}

function StavPocitaca { (& pwsh -NoProfile -File "$koren/crates/zora-win/src/tests/stav.ps1" | Out-String) + "kód $LASTEXITCODE" }

$pred = StavPocitaca
Over $pred.EndsWith('kód 0') "stav počítača sa nedá odčítať: $pred"
try {
    $prvy = Spusti

    # ---- zoznam ----
    $najdene = [ordered]@{}
    foreach ($skupina in 0..3) {
        $skupiny = @(Prvky $druhy::Button | Where-Object { $_.Current.Name -match 'vybrané \d+ z \d+' })
        Stlac $skupiny[$skupina]
        Start-Sleep -Milliseconds 300
        # stav voľby nasleduje v riadku za jej políčkom
        $volba = $null
        foreach ($cast in Obsah) {
            if ($cast.Druh -eq 'CheckBox') { $volba = $cast }
            elseif ($volba -and $cast.Nazov -in $stavy) {
                $prepinac = $volba.Prvok.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
                $najdene[$volba.Nazov] = "$($cast.Nazov)$(if ($prepinac.Current.ToggleState -eq 'On') { ', zaškrtnuté' })"
                $volba = $null
            }
        }
    }
    $prehlad = ($najdene.GetEnumerator() | ForEach-Object { "$($_.Key): $($_.Value)" }) -join '; '
    $chyba = $katalog.name | Where-Object { -not $najdene.Contains($_) }
    Over (-not $chyba -and $najdene.Count -eq $katalog.Count) "v okne chýba: $($chyba -join ', '); vidno: $prehlad"
    $zle = $najdene.Values | Where-Object { if ($windows11) { $_ -notmatch '^(Treba zmeniť|Už nastavené), zaškrtnuté$' } else { $_ -ne 'Netýka sa' } }
    Over (-not $zle) "nečakaný stav volieb: $prehlad"

    # ---- popis: sleduje zameranie a ukazuje skutočný stav ----
    Stlac (Tlacidlo '^Počítač')
    try { $okno.SetFocus() } catch { }
    foreach ($id in 'pocitac.pomoc-na-dialku', 'pocitac.casove-pasmo') {
        $volba = $katalog | Where-Object id -EQ $id
        $policko = Pockaj $volba.name { Prvky $druhy::CheckBox | Where-Object { $_.Current.Name -eq $volba.name } }
        $policko.SetFocus()
        $null = Pockaj "popis voľby $($volba.name)" { (Texty) -contains $volba.description } 10
    }
    $pasmo = Get-TimeZone
    $nove = Get-TimeZone -Id 'Central Europe Standard Time'
    if ($windows11 -and $pasmo.Id -ne $nove.Id) {
        foreach ($text in $pasmo.DisplayName, $nove.DisplayName) { Over ((Texty) -contains $text) "v popise pásma chýba $text" }
    }

    # ---- výber a Iba ukáž ----
    if ($windows11) {
        $policko.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
        $null = Pockaj 'menej vybraných' { (Texty) -contains '8 vybraných volieb' } 10
        $policko.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
        $null = Pockaj 'znova všetky' { (Texty) -contains '9 vybraných volieb' } 10
        Stlac (Tlacidlo '^Iba ukáž$')
        $suhrn = Pockaj 'náhľad' { Texty | Where-Object { $_ -match '^Zmeniť treba' } | Select-Object -First 1 }
        $menene = @($najdene.Keys | Where-Object { $najdene[$_] -match '^Treba zmeniť' })
        $vKonte = @($katalog | Where-Object { $_.scope -eq 'account' -and $_.name -in $menene }).Count
        Over ($suhrn -match "^Zmeniť treba $($menene.Count) \w+: $($menene.Count - $vKonte) v počítači, $vKonte v konte\.") "súhrn nesedí so zoznamom ($prehlad): $suhrn"
        $texty = Texty
        $chyba = $katalog.name | Where-Object { $_ -notin $texty }
        Over (-not $chyba) "v náhľade chýba: $($chyba -join ', ')"
        # register a služby slovami, nie technickým názvom a číslom
        foreach ($text in 'rozhoduje Windows', 'zakázaná', 'vypnuté pre všetky jednotky') { Over ($texty -contains $text) "v náhľade chýba „$text“" }
        $technicke = $texty | Where-Object { $_ -match 'fAllowToGetHelp|NoDriveType|ModeEnabled|RemoteRegistry|nenastavené' }
        Over (-not $technicke) "v náhľade je technický názov: $($technicke -join ', ')"
        Stlac (Tlacidlo '^Späť na výber$')
        $null = Pockaj 'návrat na výber' { Tlacidlo '^Iba ukáž$' } 10
    } else {
        Over (-not (Tlacidlo '^Iba ukáž$').Current.IsEnabled) '„Iba ukáž“ má byť bez vybraných volieb vypnuté'
        $suhrn = 'žiadna voľba sa netýka, „Iba ukáž“ je vypnuté'
    }
    $zmena = Prvky $druhy::Button | ForEach-Object { $_.Current.Name } | Where-Object { $_ -match 'Spustiť|Vrátiť|Nastaviť' }
    Over (-not $zmena) "okno má tlačidlo na zmenu: $zmena"
    $upozornenie = Texty | Where-Object { $_ -match 'v tomto priečinku' } | Select-Object -First 1
    Zatvor
    $druhy_ = Spusti
    Zatvor

    # ---- v pokoji, bez čítačky obrazovky ----
    $proces = Start-Process $Zora -PassThru
    Start-Sleep 20
    $rodina = Rodina $proces.Id
    $cas = { (Get-Process -Id $rodina -ErrorAction SilentlyContinue | ForEach-Object { $_.TotalProcessorTime.TotalMilliseconds } | Measure-Object -Sum).Sum }
    $zaciatok = & $cas
    Start-Sleep 10
    $praca = (& $cas) - $zaciatok
    $pamat = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object IDProcess -In $rodina
    $mb = { param($id) [Math]::Round(($pamat | Where-Object IDProcess -In $id | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB) }
    $spolu = & $mb $rodina
    $sama = & $mb $proces.Id
    Zatvor
} catch {
    $vidno = try { (Obsah | ForEach-Object { "$($_.Druh):$($_.Nazov.Substring(0, [Math]::Min(40, $_.Nazov.Length)))" }) -join ' | ' } catch { 'nič' }
    Write-Output "::error file=app/tests/okno.ps1,line=$($_.InvocationInfo.ScriptLineNumber)::$_%0Av okne vidno: $vidno"
    if ($proces) { Stop-Process -Id $proces.Id -Force -ErrorAction SilentlyContinue }
    exit 1
}
$po = StavPocitaca
if ($po -ne $pred) {
    $rozdiel = Compare-Object ($pred -split "`r?`n") ($po -split "`r?`n") | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }
    Write-Output "::error::okno zmenilo počítač: $($rozdiel -join '; ')"
    exit 1
}
Write-Output "::notice title=Okno::stav volieb vidno za $prvy ms, pri druhom spustení za $druhy_ ms; pamäť $spolu MB ($sama MB Zora.exe, zvyšok $($rodina.Count - 1) procesov WebView2); v pokoji $praca ms práce procesora za 10 s; počítač je bez zmeny"
Write-Output "::notice title=Voľby v okne::$prehlad. $suhrn$(if ($upozornenie) { " Upozornenie: $upozornenie" })"
exit 0

# Hotový Zora.exe očami čítačky obrazovky (UI Automation): ukazuje všetky voľby katalógu so
# skutočným stavom, Popis aj „Iba ukáž“, a bez potvrdenia počítač nezmení. Iba číta a kliká v okne
# ZORY. Skutočné nastavenie skúša nastavenie.ps1.
param([Parameter(Mandatory)] [string] $Zora)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
. $PSScriptRoot/spolocne.ps1

$Zora = (Resolve-Path $Zora).Path
$koren = "$PSScriptRoot/../.."
$katalog = 'pocitac', 'konto' | ForEach-Object { (Get-Content "$koren/catalog/$_.json" -Raw | ConvertFrom-Json).settings }
$programy = @((Get-Content "$koren/catalog/programy.json" -Raw | ConvertFrom-Json).programs)
$aplikacie = @((Get-Content "$koren/catalog/aplikacie.json" -Raw | ConvertFrom-Json).apps)
$nazvy = @($katalog.name) + @($programy.name) + @($aplikacie.name)
# Programy po štarte majú vlastnú skupinu v konte aj v počítači, ak tam nejaké sú.
$poStarte = @(& pwsh -NoProfile -File "$koren/crates/zora-win/src/tests/programy.ps1") -notmatch 'StartupApproved|\[desktop\.ini\]'
$skupinyStartu = @(if ($poStarte -match '^(HKCU|Startup)') { 'konto' }) + @(if ($poStarte -match '^(HKLM|CommonStartup)') { 'počítač' })
$pocetSkupin = (Get-Content "$koren/catalog/pocitac.json" -Raw | ConvertFrom-Json).groups.Count + $skupinyStartu.Count + [int] ($programy.Count -gt 0) + [int] ($aplikacie.Count -gt 0)
# Server katalóg nepozná, tam sa žiadna voľba netýka.
$windows11 = (Get-CimInstance Win32_OperatingSystem).ProductType -eq 1

# Spustí ZORU a počká, kým ukáže stav. Vráti čas v milisekundách.
function Spusti {
    $hodiny = [Diagnostics.Stopwatch]::StartNew()
    $script:proces = Start-Process $Zora -PassThru
    CakajNaOkno
    $hodiny.ElapsedMilliseconds
}

# Názov voľby, programu alebo aplikácie na odobratie → jej stav a či je zaškrtnutá. Dlaždice ukazujú všetky skupiny naraz.
function Zoznam([switch] $Naraz) {
    $najdene = [ordered]@{}
    foreach ($skupina in $(if ($Naraz) { 0 } else { 0..($pocetSkupin - 1) })) {
        $skupiny = @(Prvky $druhy::Button | Where-Object { $_.Current.Name -match 'vybrané \d+ z \d+' })
        Over ($skupiny.Count -eq $(if ($Naraz) { 0 } else { $pocetSkupin })) "tlačidiel skupín je $($skupiny.Count)"
        if (-not $Naraz) { Stlac $skupiny[$skupina] }
        Start-Sleep -Milliseconds 300
        # Pri SMB 1 odpovedá Windows dlhšie, okno ho preto doplní až po ostatných.
        $null = Pockaj 'zistený stav volieb' { (Texty) -notcontains 'Zisťuje sa…' }
        # stav voľby nasleduje v riadku za jej políčkom
        $volba = $null
        foreach ($cast in Obsah) {
            if ($cast.Druh -eq 'CheckBox') { $volba = $cast }
            elseif ($volba -and $cast.Nazov -in $stavy -and $volba.Nazov -in $nazvy) {
                $prepinac = $volba.Prvok.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
                $najdene[$volba.Nazov] = "$($cast.Nazov)$(if ($prepinac.Current.ToggleState -eq 'On') { ', zaškrtnuté' })"
                $volba = $null
            }
        }
    }
    $najdene
}

$vzhlady = 'Obzor', 'Svetlá v oknách', 'Dlaždice'
function Vzhlad([string] $nazov) { Vyber 'Vzhľad okna' $nazov $vzhlady.IndexOf($nazov) }

$pred = StavPocitaca
Over $pred.EndsWith('kód 0') "stav počítača sa nedá odčítať: $pred"
# Aplikácie, ktoré toto konto nemá, sa ho netýkajú.
$chybaju = $katalog | Where-Object {
    $balik = $_.operations[0].'background-app'.package
    $balik -and $pred -notmatch "(?m)^pozadie $([regex]::Escape($balik)) ="
} | ForEach-Object name
$netykaSa = @(NetykaSa)
$chybaju = @($chybaju) + @($katalog | Where-Object id -In $netykaSa | ForEach-Object name)
try {
    $prvy = Spusti

    # ---- zoznam ----
    $najdene = Zoznam
    $prehlad = ($najdene.GetEnumerator() | ForEach-Object { "$($_.Key): $($_.Value)" }) -join '; '
    $chyba = $nazvy | Where-Object { -not $najdene.Contains($_) }
    Over (-not $chyba -and $najdene.Count -eq $nazvy.Count) "v okne chýba: $($chyba -join ', '); vidno: $prehlad"
    # Voľby, do ktorých treba niečo napísať, sú prázdne a nezaškrtnuté.
    $sTextom = $katalog | Where-Object { @($_.operations[0].PSObject.Properties.Name)[0] -in 'text', 'network-login' } | ForEach-Object name
    Over (@($sTextom).Count -eq 4) "volieb s textom je $(@($sTextom).Count)"
    $nezaskrtnute = $katalog | Where-Object { -not $_.recommended } | ForEach-Object name
    $vybrane = @($katalog | Where-Object { $_.recommended -and $_.name -notin $chybaju }).Count
    $zle = $najdene.Keys | Where-Object {
        $stav = $najdene[$_]
        # Programy a aplikácie nikdy nie sú vopred zaškrtnuté.
        if ($_ -in $programy.name) { $stav -notin $stavyProgramov }
        elseif ($_ -in $aplikacie.name) { $stav -notin $stavyAplikacii }
        elseif (-not $windows11 -or $_ -in $chybaju) { $stav -ne 'Netýka sa' }
        elseif ($_ -in $sTextom) { $stav -ne 'Nezadané' }
        elseif ($_ -in $nezaskrtnute) { $stav -notmatch '^(Treba zmeniť|Už nastavené)$' }
        else { $stav -notmatch '^(Treba zmeniť|Už nastavené), zaškrtnuté$' }
    }
    Over (-not $zle) "nečakaný stav volieb: $($zle -join ', '); vidno: $prehlad"

    if ($windows11) {
        Stlac (Tlacidlo '^Sieť')
        foreach ($dnes in (Get-CimInstance Win32_ComputerSystem).Workgroup, [Net.Dns]::GetHostName()) {
            $null = Pockaj 'dnešný názov pri poli' { (Texty) -contains "Dnes: $dnes" } 10
        }
    }

    # ---- programy po štarte: každý má radu a nič nie je zaškrtnuté ----
    foreach ($skupina in $skupinyStartu) {
        Stlac (Tlacidlo "^Po štarte: $skupina")
        $null = Pockaj "programy po štarte, $skupina" { MaText '^Zaškrtnuté sa už samo nespustí' } 10
        $programov = @($poStarte -match $(if ($skupina -eq 'konto') { '^(HKCU|Startup)' } else { '^(HKLM|CommonStartup)' })).Count
        $policka = @(Prvky $druhy::CheckBox)
        $rady = @(Texty | Where-Object { $_ -in 'Navrhujem vypnúť', 'Rozhodni sám', 'Ponechať', 'Ostáva', 'Vypnuté', 'Netýka sa' }).Count
        Over ($policka.Count -eq $programov -and $rady -ge $programov) "skupina ${skupina}: programov $programov, políčok $($policka.Count), rád $rady"
        Over (-not ($policka | Where-Object { $_.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Current.ToggleState -eq 'On' })) 'program po štarte je vopred zaškrtnutý'
    }

    # ---- vzhľady: každý je inak rozložený a ukazuje tie isté voľby v rovnakom stave ----
    foreach ($vzhlad in 'Svetlá v oknách', 'Dlaždice', 'Obzor') {
        $ako = Vzhlad $vzhlad
        Start-Sleep -Milliseconds 300
        $vlavo = (Tlacidlo 'režim$').Current.BoundingRectangle.X - $okno.Current.BoundingRectangle.X -lt $okno.Current.BoundingRectangle.Width / 2
        Over ($vlavo -eq ($vzhlad -eq 'Svetlá v oknách')) "rozloženie vzhľadu $vzhlad"
        $inak = Zoznam -Naraz:($vzhlad -eq 'Dlaždice')
        $inak = ($inak.GetEnumerator() | ForEach-Object { "$($_.Key): $($_.Value)" }) -join '; '
        Over ($inak -eq $prehlad) "vzhľad $vzhlad ukazuje iné voľby: $inak; Obzor: $prehlad"
    }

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

    # ---- návrh a prehľad počítača; údaje porovnáva s nezávislým zdrojom skúška v zora-win ----
    $zaver, $navrh = OtvorNavrh
    $sablony = (Get-Content "$koren/catalog/sablony.json" -Raw | ConvertFrom-Json).templates
    VyberSablonu $sablony[1] 1 $zaver
    foreach ($cast in 'Nenavrhujem', 'Použiť návrh') { Over ((Texty) -contains $cast) "v návrhu chýba $cast" }
    $dovodov = @(Texty | Where-Object { $_ -match '^.{5,}, lebo .{10,}\.' }).Count
    Over ($dovodov -ge 3) "návrh má iba $dovodov dôvodov"
    # Vstavaný správca má práva stále, Nastavenia by dostali tie isté.
    $odkaz = Prvky $druhy::Button | Where-Object { $_.Current.Name -match '^Otvoriť (voliteľné|úložisko|programy)' } | Select-Object -First 1
    if ($odkaz) {
        Stlac $odkaz
        $otvorenie = Pockaj 'odmietnuté otvorenie Nastavení' { MaText '^Nastavenia sa neotvorili\. ZORA beží s právami správcu' } 10
        Over (-not (Get-Process SystemSettings -ErrorAction SilentlyContinue)) 'Nastavenia sa otvorili s právami správcu'
    } else { $otvorenie = 'odkaz do Nastavení tu nie je' }
    foreach ($cast in @(Obsah | Where-Object Nazov -EQ 'O počítači')) {
        $vzor = $null
        if ($cast.Prvok.TryGetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern, [ref] $vzor)) { $vzor.Expand(); break }
        if ($cast.Prvok.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref] $vzor)) { $vzor.Invoke(); break }
    }
    $procesor = ((Get-CimInstance Win32_Processor | Select-Object -First 1).Name -replace '\s+', ' ').Trim()
    $null = Pockaj 'procesor v prehľade' { MaText "^$([regex]::Escape($procesor))" } 10
    $nezistene = @(Texty | Where-Object { $_ -eq 'nezistené' }).Count
    (Tlacidlo '^Návrh').GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern).Collapse()
    $null = Pockaj 'zavretý návrh' { -not (MaText '^(Slabší|Bežný|Výkonný) počítač: ') } 10

    # ---- výber a Iba ukáž ----
    if ($windows11) {
        $policko.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
        $null = Pockaj 'menej vybraných' { (Texty) -contains "$($vybrane - 1) vybraných volieb" } 10
        $policko.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
        $null = Pockaj 'znova všetky' { (Texty) -contains "$vybrane vybraných volieb" } 10
        Stlac (Tlacidlo '^Iba ukáž$')
        $suhrn = Pockaj 'náhľad' { Texty | Where-Object { $_ -match '^Zmeniť treba' } | Select-Object -First 1 }
        $menene = @($najdene.Keys | Where-Object { $najdene[$_] -eq 'Treba zmeniť, zaškrtnuté' })
        $vKonte = @($katalog | Where-Object { $_.scope -eq 'account' -and $_.name -in $menene }).Count
        Over ($suhrn -match "^Zmeniť treba $($menene.Count) \w+: $($menene.Count - $vKonte) v počítači, $vKonte v konte\.") "súhrn nesedí so zoznamom ($prehlad): $suhrn"
        $texty = Texty
        $chyba = $katalog.name | Where-Object { $_ -notin $texty -and $_ -notin $nezaskrtnute -and $_ -notin $chybaju }
        Over (-not $chyba) "v náhľade chýba: $($chyba -join ', ')"
        # register a služby slovami, nie technickým názvom a číslom
        foreach ($text in 'rozhoduje Windows', 'zakázaná', 'vypnuté pre všetky jednotky') { Over ($texty -contains $text) "v náhľade chýba <$text>" }
        $technicke = $texty | Where-Object { $_ -match 'fAllowToGetHelp|NoDriveType|ModeEnabled|RemoteRegistry|nenastavené' }
        Over (-not $technicke) "v náhľade je technický názov: $($technicke -join ', ')"
        Stlac (Tlacidlo '^Späť na výber$')
        $null = Pockaj 'návrat na výber' { Tlacidlo '^Iba ukáž$' } 10
    } else {
        Over (-not (Tlacidlo '^Iba ukáž$').Current.IsEnabled) '„Iba ukáž“ má byť bez vybraných volieb vypnuté'
        $suhrn = 'žiadna voľba sa netýka, „Iba ukáž“ je vypnuté'
    }
    # ---- bez potvrdenia sa nezmení nič; niet čo vrátiť ----
    if ($windows11) {
        Stlac (Tlacidlo '^Spustiť vybrané$')
        $null = Pockaj 'potvrdenie' { (Texty) -contains 'Naozaj to nastaviť?' }
        Stlac (Tlacidlo '^Späť na výber$')
        $null = Pockaj 'návrat na výber' { Tlacidlo '^Spustiť vybrané$' } 10
    } else {
        Over (-not (Tlacidlo '^Spustiť vybrané$').Current.IsEnabled) '„Spustiť vybrané“ má byť bez vybraných volieb vypnuté'
    }
    Stlac (Tlacidlo '^Vrátiť zmeny$')
    $null = Pockaj 'niet čo vrátiť' { Texty | Where-Object { $_ -match 'Niet čo vrátiť' } } 10
    $upozornenie = (Texty | Where-Object { $_ -match 'v tomto priečinku|Voľby konta sa nezmenia' }) -join ' '
    # Vstavaný správca týchto strojov má práva stále, okno na to musí upozorniť.
    $spravca = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrators')
    Over (-not $spravca -or $upozornenie -match 'Voľby konta sa nezmenia: toto konto má práva správcu stále') "chýba upozornenie na konto: $upozornenie"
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
Write-Output "::notice title=Okno::stav volieb vidno za $prvy ms, pri druhom spustení za $druhy_ ms; pamäť $spolu MB ($sama MB Zora.exe, zvyšok $($rodina.Count - 1) procesov WebView2); v pokoji $praca ms práce procesora za 10 s; návrh pre tento počítač vidno za $navrh ms ($zaver Nezistených údajov: $nezistene, dôvodov: $dovodov; $otvorenie); počítač je bez zmeny"
Write-Output "::notice title=Vzhľady::Svetlá v oknách, Dlaždice aj Obzor ukazujú tie isté voľby v rovnakom stave, naposledy prepnuté $ako"
Write-Output "::notice title=Voľby v okne::$prehlad. $suhrn$(if ($upozornenie) { " Upozornenie: $upozornenie" })"
exit 0

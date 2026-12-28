# Dohľad v hotovom Zora.exe na Windows 11: čo zapíše o zmenách ZORY, inštalátora a niekoho iného, o násilne
# ukončenom okne a o tom, čo sa stalo medzi behmi; kedy odmietne a či po ňom nič neostane. Zostava pre
# vydanie ho spustiť nesmie.
#
# Mení Windows a heslo konta, preto patrí iba na jednorazový stroj.
param(
    [Parameter(Mandatory)] [string] $Zora,
    # Ten istý program so značkou vydania.
    [Parameter(Mandatory)] [string] $Vydana,
    # Kam uložiť skutočný súbor na prezretie.
    [string] $Priklad
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') {
    Write-Output '::error::táto skúška mení Windows, spúšťaj ju iba na jednorazovom stroji'
    exit 1
}
. $PSScriptRoot/spolocne.ps1
Add-Type -Namespace Zora -Name Zmrazenie -MemberDefinition @'
    [DllImport("ntdll.dll")] public static extern int NtSuspendProcess(IntPtr proces);
    [DllImport("ntdll.dll")] public static extern int NtResumeProcess(IntPtr proces);
'@

$praca = "$env:SystemDrive\zora-dohlad"
$vedla = "$praca\program"
$profil = "$env:LOCALAPPDATA\Zora"
# Dané na príkazový riadok a do registra; v súbore Dohľadu byť nesmie.
$tajne = 'tajne-' + (Get-Random -Minimum 100000 -Maximum 999999)
$politika = 'HKLM:\SOFTWARE\Policies\ZoraSkuska'
$dobre = [Collections.Generic.List[string]]::new()

function Precitaj([string] $cesta) {
    $prud = [IO.File]::Open($cesta, 'Open', 'Read', 'ReadWrite,Delete')
    try { [IO.StreamReader]::new($prud, [Text.UTF8Encoding]::new($false, $true)).ReadToEnd() } finally { $prud.Dispose() }
}

function Dohlady([string] $priecinok = $profil) { @(Get-ChildItem "$priecinok\logy\dohlad-*" -ErrorAction SilentlyContinue | Sort-Object LastWriteTimeUtc, Name) }

# Posledný súbor, bez mien a tajomstva. `$cely` hovorí, či sa má končiť normálne.
function Dohlad([bool] $cely = $true) {
    $subor = (Dohlady)[-1]
    $text = Precitaj $subor.FullName
    foreach ($zle in $env:USERNAME, $env:COMPUTERNAME, ('\' * 2), $tajne, 'TAJNA-SKUP') {
        if ($text.Contains($zle, 'OrdinalIgnoreCase')) {
            $riadky = $text -split "`r`n" | Where-Object { $_.Contains($zle, 'OrdinalIgnoreCase') } | Select-Object -First 3
            throw "v súbore je, čo tam nepatrí: $(($riadky -join ' | ').Replace($zle, '<TU>', 'OrdinalIgnoreCase'))"
        }
    }
    Over ($text.TrimEnd().EndsWith('Koniec Dohľadu.') -eq $cely) "súbor $($subor.Name) má byť celý: ${cely}: $text"
    $text
}

function Obsahuje([string] $text, [string[]] $vzory) { foreach ($vzor in $vzory) { Over ($text -match "(?m)$vzor") "chýba <$vzor>: $text" } }

# Počká, kým sa riadok objaví v rozpísanom súbore.
function Zapise([string] $vzor, [int] $sekund = 30) {
    $script:cakam = ''
    try { $null = Pockaj $vzor { $script:cakam = Precitaj (Dohlady)[-1].FullName; $script:cakam -match "(?m)$vzor" } $sekund } catch { throw "$_ v: $script:cakam" }
}

function Bezi { @(Get-CimInstance Win32_Process -Filter "CommandLine LIKE '%--dohlad %'" | Where-Object Name -EQ 'Zora.exe') }

# Koľko sekúnd po konci ZORY skončil aj Dohľad; potom už nesmie bežať žiadny jej proces.
function KoniecDohladu {
    $hodiny = [Diagnostics.Stopwatch]::StartNew()
    $null = Pockaj 'koniec Dohľadu' { -not (Get-Process Zora -ErrorAction SilentlyContinue) } 15
    [Math]::Round($hodiny.Elapsed.TotalSeconds, 1)
}

function ZatvorOkno {
    $null = (Get-Process -Id $proces.Id).CloseMainWindow()
    Over $proces.WaitForExit(20000) 'okno sa nezatvorilo'
    KoniecDohladu
}

function Nastav {
    Potvrdenie '^Spustiť vybrané$' 'Naozaj to nastaviť?'
    Stlac (Tlacidlo '^Nastaviť \d+')
}

function Vrat {
    Potvrdenie '^Vrátiť zmeny$' 'Naozaj vrátiť posledné zmeny?'
    Stlac (Tlacidlo '^Vrátiť zmeny$')
}

# Časy z denníka: kedy bol program pripravený, okno vytvorené a stav volieb zistený.
function Casy {
    $text = Pockaj 'stav volieb v denníku' {
        $t = Precitaj (Get-ChildItem "$profil\logy\dennik-*" | Sort-Object LastWriteTimeUtc, Name | Select-Object -Last 1).FullName
        if ($t -match '  inspect: v poriadku') { $t }
    } 30
    foreach ($vzor in 'program je pripravený', 'okno: vytvorené', 'inspect: v poriadku') { [int] [regex]::Match($text, "(?m)^ *(\d+)  $vzor").Groups[1].Value }
}

try {
    if (Test-Path $profil) { Remove-Item $profil -Recurse -Force }
    if (Test-Path HKLM:\SOFTWARE\Zora) { Remove-Item HKLM:\SOFTWARE\Zora -Recurse -Force }
    New-Item -ItemType Directory $vedla | Out-Null
    Copy-Item $Zora "$vedla\Zora.exe"
    tzutil /s 'Pacific Standard Time'
    PripravKonto
    $kod = '{5A2D3F60-7C1B-4E52-9A44-0C6D1E2F3A51}'
    & (Get-Command pwsh).Source -NoProfile -NonInteractive -File "$PSScriptRoot/../../crates/zora-cli/tests/balik.ps1" "$praca\skuska.msi" $kod 'Skuska dohladu'
    $pred = StavPocitaca

    # ---- ktoré denníky vie bežné konto čítať ----
    $zdroj = Get-Content "$PSScriptRoot/../../crates/zora-watch/src/events.rs" -Raw
    $dennikyWindows = [regex]::Matches($zdroj.Substring($zdroj.IndexOf('pub const CHANNELS'), 4000), '"(System|Application|Setup|Microsoft-Windows-[^"]+/[^"]+)"') | ForEach-Object { $_.Groups[1].Value } | Select-Object -Unique
    $zoznam = ($dennikyWindows | ForEach-Object { "'$_'" }) -join ', '
    $cita = AkoKonto "foreach (`$k in $zoznam) { `$co = try { `"číta sa, naposledy `$((Get-WinEvent -LogName `$k -MaxEvents 1 -ErrorAction Stop).Id)`" } catch { `"`$(`$_.FullyQualifiedErrorId -replace ',.*')`" }; `"`$k = `$co`" }"
    $prehlad = foreach ($riadok in $cita -split "`r?`n") {
        $nazov, $co = $riadok -split ' = ', 2
        $o = wevtutil gl $nazov 2>&1 | Out-String
        "${nazov}: $co; zapnutý: $([regex]::Match($o, 'enabled: (\w+)').Groups[1].Value); práva: $([regex]::Match($o, 'channelAccess: (\S+)').Groups[1].Value)"
    }
    Oznam notice 'Denníky udalostí a ich práva' ($prehlad -join "`n")

    # ---- náhradný príkaz, keď Windows ZORU nepustí ----
    foreach ($shell in 'powershell.exe', 'pwsh.exe') {
        Set-Content "$praca\nahrada.ps1" @'
Get-WinEvent -FilterHashtable @{LogName='Microsoft-Windows-CodeIntegrity/Operational','Microsoft-Windows-Windows Defender/Operational','Application','System';StartTime=(Get-Date).AddMinutes(-30)} -EA SilentlyContinue | Sort TimeCreated | fl TimeCreated,LogName,Id,ProviderName,Message | Out-File windows-udalosti.txt -Width 400
'@
        Remove-Item "$praca\windows-udalosti.txt" -ErrorAction SilentlyContinue
        $chyba = AkoKonto "Set-Location '$praca'; & $shell -NoProfile -ExecutionPolicy Bypass -File '$praca\nahrada.ps1'; `"kód `$LASTEXITCODE`""
        $vysledok = if (Test-Path "$praca\windows-udalosti.txt") {
            $text = Get-Content "$praca\windows-udalosti.txt" -Raw
            $z = [regex]::Matches($text, '(?m)^LogName\s*: (.+?)\s*$') | ForEach-Object { $_.Groups[1].Value } | Group-Object | ForEach-Object { "$($_.Name) $($_.Count)" }
            "súbor $([Math]::Round((Get-Item "$praca\windows-udalosti.txt").Length / 1KB)) KB: $($z -join ', ')"
        } else { 'súbor NEVZNIKOL' }
        $nahrada += "${shell}: $vysledok; $chyba`n"
    }
    Oznam notice 'Náhradný príkaz pod bežným kontom' $nahrada

    # ---- beh, v ktorom mení ZORA, inštalátor aj niekto iný ----
    Spusti
    $casy = @{ s = @(, (Casy)); bez = @() }
    $moj = @(Bezi)
    Over ($moj.Count -eq 1 -and $moj[0].ParentProcessId -eq $proces.Id) "Dohľad nebeží práve raz: $($moj.CommandLine -join '; ')"
    $dohlad = Get-Process -Id $moj[0].ProcessId
    Zapise 'snímka   počítač   '
    Over ([bool] (MaText 'beží Dohľad')) 'okno nepovedalo, že Dohľad beží'
    $cudzie = $dohlad.Modules.FileName | Where-Object { $_ -notlike "$env:SystemRoot\System32\*" -and $_ -notlike "$env:SystemRoot\WinSxS\*" -and $_ -ne "$vedla\Zora.exe" }
    Over (-not $cudzie) "Dohľad načítal: $($cudzie -join ', ')"
    $moduly = $dohlad.Modules.FileName | ForEach-Object { Split-Path $_ -Leaf }
    Over (-not ($moduly -match 'WebView2')) 'Dohľad načítal WebView2'

    # Pokojných desať sekúnd: koľko Dohľad spotrebuje, keď sa nič nedeje.
    Start-Sleep 5
    $dohlad.Refresh(); $zaciatok = $dohlad.TotalProcessorTime.TotalMilliseconds
    Start-Sleep 20
    $dohlad.Refresh(); $pokoj = $dohlad.TotalProcessorTime.TotalMilliseconds - $zaciatok
    $pamat = [Math]::Round($dohlad.PrivateMemorySize64 / 1MB, 1)

    # Zmeny mimo ZORY, urobené s právami správcu.
    New-Item $politika -Force | Out-Null
    Set-ItemProperty $politika Hodnota $tajne
    New-Service ZoraSkuska -BinaryPathName "C:\Windows\System32\cmd.exe /c $tajne" -StartupType Manual | Out-Null
    $msi = Start-Process msiexec.exe '/i', "$praca\skuska.msi", '/qn' -Wait -PassThru
    Over ($msi.ExitCode -eq 0) "balík sa nenainštaloval: $($msi.ExitCode)"
    $null = AkoKonto "cmd.exe /c 'ping -n 4 127.0.0.1 >nul & rem $tajne'"
    Zapise 'proces   koniec    cmd\.exe'

    # Zmrazené okno: Dohľad si to musí všimnúť a prežiť to.
    $null = [Zora.Zmrazenie]::NtSuspendProcess($proces.Handle)
    Start-Sleep 8
    $null = [Zora.Zmrazenie]::NtResumeProcess($proces.Handle)
    Zapise 'okno ZORY znova odpovedá'

    Nastav
    Nadpis 'Hotovo'
    Zapise 'snímka   snímka    po skončení skrytej časti'
    # Miesto, ktoré pozná katalóg, ale zmenil ho niekto iný. Služba je na čistom stroji zakázaná.
    Set-Service RemoteRegistry -StartupType Manual
    # Druhé okno: Dohľad ostáva jediný.
    $prve = $proces, $okno
    Spusti
    Start-Sleep 3
    $dvaja = @(Bezi)
    $null = (Get-Process -Id $proces.Id).CloseMainWindow()
    Over $proces.WaitForExit(20000) 'druhé okno sa nezatvorilo'
    $proces, $okno = $prve
    $null = Pockaj 'jediný Dohľad' { @(Bezi).Count -eq 1 -and (Bezi)[0].ProcessId -eq $dohlad.Id } 30
    $koniec = @(ZatvorOkno)
    $text = Dohlad
    if ($Priklad) { Copy-Item (Dohlady)[-1].FullName $Priklad }
    Over ((Precitaj (Dohlady $vedla)[-1].FullName) -eq $text -and (Dohlady $vedla)[-1].Name -eq (Dohlady)[-1].Name) 'kópia vedľa programu je iná'
    Obsahuje $text @(
        '^ZORA \d+\.\d+\.\d+, commit \w+ – Dohľad, ', '^Windows: 11 '
        '^ +\d+  \d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d{3}  dohľad   začiatok  Dohľad beží\.'
        '  windows  denníky   číta sa: System, Application', '  snímka   začiatok  .*služby \d+.*programy \d+.*úlohy \d+'
        '  proces   nový      Zora\.exe .*skrytá časť ZORY', '  proces   koniec    Zora\.exe .*kód 0 – skrytá časť ZORY'
        '  proces   nový      msiexec\.exe .*inštaluje niekto iný', '  proces   nový      cmd\.exe', '  proces   koniec    cmd\.exe .*kód 0'
        '  stav     POZOR     okno ZORY neodpovedá', '  dohľad   spotreba  '
        '  windows  udalosť   Application: MsiInstaller 1033: Windows Installer nainštaloval – program: Skuska dohladu, verzia: 1\.0\.0'
        '  windows  udalosť   System: Service Control Manager 7045: pribudla služba – služba: ZoraSkuska'
        '\[mimo ZORY\] HKLM\\SOFTWARE\\Policies\\ZoraSkuska\\Hodnota: nie je → REG_SZ, \d+ B'
        '\[mimo ZORY\] služba ZoraSkuska: nie je → ručne', '\[mimo ZORY\] program Skuska dohladu: nie je → 1\.0\.0'
        '^===== Čo sa zmenilo od začiatku po koniec =====', '^--- ZORA: [1-9]\d* ---', '^--- mimo ZORY: [1-9]\d* ---'
        '\[mimo ZORY, miesto voľby pocitac\.[\w-]+\] služba RemoteRegistry: zakázané → ručne'
        '\[ZORA pocitac\.automaticke-prehravanie\] ', '\[ZORA konto\.pripony-suborov\] '
    )
    # Tá istá značka je aj vo vysvetlivkách v hlavičke.
    $nevidel = $text -split "`r`n" -match '^ +\d+ .*\[ZORA ohlásila, Dohľad nevidel\]'
    Over (-not $nevidel) "ZORA hlási niečo, čo na počítači nie je: $($nevidel -join ' | ')"
    $posledna = $text.Substring($text.IndexOf('===== Čo sa zmenilo'))
    Over ($posledna -match '(?s)--- mimo ZORY: .*ZoraSkuska\\Hodnota' -and $posledna -notmatch '(?s)--- mimo ZORY: .*\[ZORA ') "zmeny nie sú rozdelené: $posledna"
    $velkost = [Math]::Round((Dohlady)[-1].Length / 1KB)
    $spotreba = [regex]::Match($text, 'Dohľad sám: .+').Value.Trim()
    $nacitanie = [regex]::Match($text, 'prečítaná .+? od začiatku').Value
    # Kým bol otvorený, súbor sa vymeniť nedal; teraz už musí ísť preč.
    Move-Item "$vedla\Zora.exe" "$vedla\Stara.exe"
    Move-Item "$vedla\Stara.exe" "$vedla\Zora.exe"
    $dobre.Add("celý beh: $velkost KB, $(($text -split "`n").Count) riadkov; $nacitanie; koniec Dohľadu $($koniec[0]) s po okne; $spotreba")
    $dobre.Add("v pokoji: $([Math]::Round($pokoj / 200, 2)) % jedného jadra (20 s), vlastná pamäť $pamat MB; Dohľadov pri dvoch oknách: $($dvaja.Count), potom jeden; $($moduly.Count) knižníc, všetky od Windows")

    # ---- medzi behmi a násilné ukončenie ----
    Set-ItemProperty $politika Medzitym 1 -Type DWord
    Set-Service ZoraSkuska -StartupType Disabled
    Start-Process msiexec.exe '/x', $kod, '/qn' -Wait
    Spusti
    $casy.s += , (Casy)
    Zapise 'snímka   počítač   '
    Vrat
    Nadpis 'Hotovo'
    Zapise 'snímka   snímka    po skončení skrytej časti'
    Stop-Process -Id $proces.Id -Force
    $koniec += KoniecDohladu
    $text = Dohlad
    Obsahuje $text @(
        '  medzi    behmi     minulý Dohľad bol \d{4}-', '  medzi    zmena     \[mimo ZORY\] HKLM\\SOFTWARE\\Policies\\ZoraSkuska\\Medzitym: nie je → REG_DWORD, 4 B'
        '  medzi    zmena     \[mimo ZORY\] služba ZoraSkuska: ručne → zakázané', '  medzi    zmena     \[mimo ZORY\] program Skuska dohladu: 1\.0\.0 → nie je'
        '  medzi    udalosť   Application: MsiInstaller 1034', '\[ZORA vrátila pocitac\.automaticke-prehravanie\] '
        '  proces   koniec    Zora\.exe .*kód 0xffffffff – ZORA'
    )
    $dobre.Add("medzi behmi: $(([regex]::Matches($text, '(?m)  medzi    zmena ')).Count) zmien, $(([regex]::Matches($text, '(?m)  medzi    (udalosť|varovanie|CHYBA|KRITICKÁ) ')).Count) udalostí; ukončené okno: kód zapísaný, Dohľad skončil o $($koniec[1]) s")
    Set-Service RemoteRegistry -StartupType Disabled
    Over (-not (Compare-Object ($pred -split "`n") ((StavPocitaca) -split "`n"))) 'po vrátení nie je pôvodný stav'

    # ---- kto Dohľad spustiť nesmie ----
    $pocet = (Dohlady).Count
    $kody = AkoKonto "foreach (`$p in '--dohlad', '--dohlad 4', `"--dohlad `$PID`", '--dohlad x', '--dohlad 1 2') { (Start-Process '$vedla\Zora.exe' `$p -Wait -PassThru).ExitCode }"
    Over (($kody -split '\s+' -join ' ') -eq '1 1 1 1 1') "cudzí program dostal: $kody"
    $spravca = Start-Process "$vedla\Zora.exe" '--iba-ukaz nie-je' -PassThru
    $pocas = 0
    while (-not $spravca.HasExited) { $pocas += @(Bezi).Count; Start-Sleep -Milliseconds 100 }
    Over ($pocas -eq 0 -and (Dohlady).Count -eq $pocet) "s právami správcu: procesov $pocas, súborov $((Dohlady).Count) namiesto $pocet"
    $dobre.Add('cudzí program ani správca Dohľad nespustia, súbor nevznikne')

    # ---- beh bez otázok ----
    Set-Content "$vedla\Zora.json" '{ "format": 1, "volby": [{ "id": "pocitac.pomoc-na-dialku" }] }'
    $kod = AkoKonto "`$b = Start-Process '$vedla\Zora.exe' '--iba-ukaz Zora' -PassThru; `$null = `$b.Handle; `$b.WaitForExit(); `$b.ExitCode"
    $null = KoniecDohladu
    $text = Dohlad
    Over ($kod -eq '2' -and (Dohlady).Count -eq $pocet + 1) "beh bez otázok: kód $kod, súborov $((Dohlady).Count)"
    Remove-Item "$vedla\Zora.json"

    # ---- zmazanie z okna ----
    Spusti
    $casy.s += , (Casy)
    Zapise 'snímka   počítač   '
    (Tlacidlo '^Nastavenia$').GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
    Stlac (Pockaj 'ponuka' { Tlacidlo '^Zmazať denníky$' } 10)
    Stlac (Pockaj 'otázka' { Tlacidlo '^Zmazať$' } 10)
    $null = Pockaj 'zmazané denníky' { MaText '^Denníky sú zmazané\.$' } 15
    Over ((Dohlady).Count -eq 1 -and (Dohlady $vedla).Count -eq 1) "po zmazaní ostalo: $((Dohlady).Name -join ', ')"
    $null = ZatvorOkno

    # ---- zostava pre vydanie ----
    $pocet = (Dohlady).Count
    $program = $vedla
    $vedla = "$praca\vydana"
    New-Item -ItemType Directory $vedla | Out-Null
    Copy-Item $Vydana "$vedla\Zora.exe"
    $kod = AkoKonto "(Start-Process '$vedla\Zora.exe' `"--dohlad `$PID`" -Wait -PassThru).ExitCode"
    Over ($kod -eq '4') "vydaná zostava prepínač pozná: $kod"
    foreach ($i in 1..3) {
        Spusti
        $casy.bez += , (Casy)
        Over (@(Bezi).Count -eq 0 -and -not (MaText 'beží Dohľad')) 'vydaná zostava Dohľad spustila'
        Zatvor
    }
    Over ((Dohlady).Count -eq $pocet -and (Dohlady $vedla).Count -eq 0) 'vydaná zostava založila súbor Dohľadu'
    $dobre.Add('zostava so značkou vydania: žiadny proces, žiadny súbor, prepínač nepozná')

    # ---- čas do okna ----
    $ukaz = { param($ktore) ($ktore | ForEach-Object { $_ -join '/' }) -join ', ' }
    $dobre.Add("štart v ms (pripravený/okno/stav volieb): s Dohľadom $(& $ukaz $casy.s); bez neho $(& $ukaz $casy.bez)")
} catch {
    $vidno = try { (Texty | ForEach-Object { $_.Substring(0, [Math]::Min(60, $_.Length)) }) -join ' | ' } catch { 'nič' }
    $vidno = $vidno -replace [regex]::Escape($env:LOCALAPPDATA), '%LOCALAPPDATA%'
    $dennik = try { (Precitaj (Get-ChildItem "$profil\logy\dennik-*" | Sort-Object LastWriteTimeUtc | Select-Object -Last 1).FullName) -split "`n" | Where-Object { $_ -match 'Dohľad|CHYBA|PÁD' } } catch { 'nie je' }
    Oznam error "Dohľad: riadok $(([regex]::Matches($_.ScriptStackTrace, 'dohlad\.ps1: \w+ (\d+)') | ForEach-Object { $_.Groups[1].Value }) -join ' < ')" "$_`nv okne vidno: $vidno`ndenník: $($dennik -join ' | ')`nprešlo:`n$($dobre -join "`n")"
    # Celý súbor do výpisu, poznámka má strop.
    try { Write-Output '######## posledný súbor Dohľadu'; Precitaj (Dohlady)[-1].FullName } catch { }
    exit 1
} finally {
    Get-Process Zora -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    sc.exe delete ZoraSkuska 2>&1 | Out-Null
    Remove-Item $politika -Recurse -Force -ErrorAction SilentlyContinue
}
Oznam notice 'Dohľad' ($dobre -join "`n")
exit 0

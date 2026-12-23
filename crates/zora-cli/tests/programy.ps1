# Inštalácia programov na skutočnom Windows 11, aj očami útočníka: okno bez práv správcu → prenos →
# chránený priečinok → okienko → inštalátor → záznam → odinštalovanie. Inštalátor je vlastný malý
# program z repozitára a zoznam programov si skúška napíše sama a zabuduje do zora-cli, takže v ZORE
# na to nie sú žiadne zadné dvierka.
#
# Mení Windows, zakladá konto a dôveru vlastnému certifikátu, preto patrí iba na jednorazový stroj.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') {
    Write-Output '::error::táto skúška mení Windows, spúšťaj ju iba na jednorazovom stroji'
    exit 1
}
$koren = (Resolve-Path "$PSScriptRoot/../../..").Path
$praca = "$env:SystemDrive\zora-programy"
$program = "$praca\program"
$vedla = "$program\Zora-programy"
$odlozene = "$praca\odlozene"
$pf = $env:ProgramFiles
$zoznam = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall'
$zaznamy = 'HKLM:\SOFTWARE\Zora\Programy'
. $PSScriptRoot/spolocne.ps1
New-Item -ItemType Directory $praca, $program, $vedla, $odlozene | Out-Null

# ---- inštalátor a zoznam ----

rustc --edition 2024 -O -C target-feature=+crt-static -o "$praca\instalator.exe" "$koren\crates\zora-win\src\tests\instalator.rs"
Over ($LASTEXITCODE -eq 0) 'skúšobný inštalátor sa nezostavil'
$velkost = (Get-Item "$praca\instalator.exe").Length
$odtlacok = (Get-FileHash "$praca\instalator.exe").Hash.ToLower()

# Balík MSI bez súborov: založí cieľový priečinok a do registra zapíše, kde je. Skladá ho sám Windows.
$balik = "$praca\balik.msi"
$kodBalika = '{5A2D3F60-7C1B-4E52-9A44-0C6D1E2F3A41}'
function VyrobBalik {
    $msi = New-Object -ComObject WindowsInstaller.Installer
    function Volaj($co, [string] $ako, [string] $meno, [object[]] $udaje) { $co.GetType().InvokeMember($meno, $ako, $null, $co, $udaje) }
    $databaza = Volaj $msi InvokeMethod OpenDatabase @($balik, 3)
    $prikazy = @(
        'CREATE TABLE `Property` (`Property` CHAR(72) NOT NULL, `Value` CHAR(0) NOT NULL LOCALIZABLE PRIMARY KEY `Property`)'
        'CREATE TABLE `Directory` (`Directory` CHAR(72) NOT NULL, `Directory_Parent` CHAR(72), `DefaultDir` CHAR(255) NOT NULL LOCALIZABLE PRIMARY KEY `Directory`)'
        'CREATE TABLE `Component` (`Component` CHAR(72) NOT NULL, `ComponentId` CHAR(38), `Directory_` CHAR(72) NOT NULL, `Attributes` SHORT NOT NULL, `Condition` CHAR(255), `KeyPath` CHAR(72) PRIMARY KEY `Component`)'
        'CREATE TABLE `Feature` (`Feature` CHAR(38) NOT NULL, `Feature_Parent` CHAR(38), `Title` CHAR(64) LOCALIZABLE, `Description` CHAR(255) LOCALIZABLE, `Display` SHORT, `Level` SHORT NOT NULL, `Directory_` CHAR(72), `Attributes` SHORT NOT NULL PRIMARY KEY `Feature`)'
        'CREATE TABLE `FeatureComponents` (`Feature_` CHAR(38) NOT NULL, `Component_` CHAR(72) NOT NULL PRIMARY KEY `Feature_`, `Component_`)'
        'CREATE TABLE `File` (`File` CHAR(72) NOT NULL, `Component_` CHAR(72) NOT NULL, `FileName` CHAR(255) NOT NULL LOCALIZABLE, `FileSize` LONG NOT NULL, `Version` CHAR(72), `Language` CHAR(20), `Attributes` SHORT, `Sequence` SHORT NOT NULL PRIMARY KEY `File`)'
        'CREATE TABLE `Media` (`DiskId` SHORT NOT NULL, `LastSequence` SHORT NOT NULL, `DiskPrompt` CHAR(64) LOCALIZABLE, `Cabinet` CHAR(255), `VolumeLabel` CHAR(32), `Source` CHAR(72) PRIMARY KEY `DiskId`)'
        'CREATE TABLE `Registry` (`Registry` CHAR(72) NOT NULL, `Root` SHORT NOT NULL, `Key` CHAR(255) NOT NULL LOCALIZABLE, `Name` CHAR(255) LOCALIZABLE, `Value` CHAR(0) LOCALIZABLE, `Component_` CHAR(72) NOT NULL PRIMARY KEY `Registry`)'
        'CREATE TABLE `CreateFolder` (`Directory_` CHAR(72) NOT NULL, `Component_` CHAR(72) NOT NULL PRIMARY KEY `Directory_`, `Component_`)'
        'CREATE TABLE `InstallExecuteSequence` (`Action` CHAR(72) NOT NULL, `Condition` CHAR(255), `Sequence` SHORT PRIMARY KEY `Action`)'
        "INSERT INTO ``Directory`` (``Directory``, ``DefaultDir``) VALUES ('TARGETDIR', 'SourceDir')"
        "INSERT INTO ``Directory`` (``Directory``, ``Directory_Parent``, ``DefaultDir``) VALUES ('ProgramFiles64Folder', 'TARGETDIR', '.')"
        "INSERT INTO ``Directory`` (``Directory``, ``Directory_Parent``, ``DefaultDir``) VALUES ('INSTALLDIR', 'ProgramFiles64Folder', 'Inde')"
        "INSERT INTO ``Component`` (``Component``, ``ComponentId``, ``Directory_``, ``Attributes``, ``KeyPath``) VALUES ('Jeden', '{5A2D3F60-7C1B-4E52-9A44-0C6D1E2F3A42}', 'INSTALLDIR', 260, 'Kde')"
        "INSERT INTO ``Feature`` (``Feature``, ``Display``, ``Level``, ``Attributes``) VALUES ('Vsetko', 1, 1, 0)"
        "INSERT INTO ``FeatureComponents`` (``Feature_``, ``Component_``) VALUES ('Vsetko', 'Jeden')"
        "INSERT INTO ``Media`` (``DiskId``, ``LastSequence``) VALUES (1, 0)"
        "INSERT INTO ``Registry`` (``Registry``, ``Root``, ``Key``, ``Name``, ``Value``, ``Component_``) VALUES ('Kde', 2, 'SOFTWARE\ZoraSkuskaMsi', 'Kde', '[INSTALLDIR]', 'Jeden')"
        "INSERT INTO ``CreateFolder`` (``Directory_``, ``Component_``) VALUES ('INSTALLDIR', 'Jeden')"
    )
    $vlastnosti = [ordered]@{ ProductCode = $kodBalika; UpgradeCode = '{5A2D3F60-7C1B-4E52-9A44-0C6D1E2F3A43}'; ProductName = 'Skuska balika'; ProductVersion = '1.0.0'; ProductLanguage = '1033'; Manufacturer = 'ZORA' }
    $prikazy += $vlastnosti.Keys | ForEach-Object { "INSERT INTO ``Property`` (``Property``, ``Value``) VALUES ('$_', '$($vlastnosti[$_])')" }
    $kroky = [ordered]@{
        CostInitialize = 800; FileCost = 900; CostFinalize = 1000; InstallValidate = 1400; InstallInitialize = 1500; ProcessComponents = 1600; UnpublishFeatures = 1800
        RemoveRegistryValues = 2600; RemoveFolders = 3600; CreateFolders = 3700; WriteRegistryValues = 5000; RegisterUser = 6000; RegisterProduct = 6100
        PublishFeatures = 6300; PublishProduct = 6400; InstallFinalize = 6600
    }
    $prikazy += $kroky.Keys | ForEach-Object { "INSERT INTO ``InstallExecuteSequence`` (``Action``, ``Sequence``) VALUES ('$_', $($kroky[$_]))" }
    foreach ($prikaz in $prikazy) {
        $pohlad = Volaj $databaza InvokeMethod OpenView @($prikaz)
        $null = Volaj $pohlad InvokeMethod Execute $null
        $null = Volaj $pohlad InvokeMethod Close $null
    }
    $suhrn = Volaj $databaza GetProperty SummaryInformation @(10)
    # druh počítača a jazyk, označenie balíka, najnižšia verzia Windows Installer, bez súborov vedľa balíka
    foreach ($udaj in @(2, 'Skuska balika'), @(7, 'x64;1033'), @(9, '{5A2D3F60-7C1B-4E52-9A44-0C6D1E2F3A44}'), @(14, 500), @(15, 2)) { $null = Volaj $suhrn SetProperty Property $udaj }
    $null = Volaj $suhrn InvokeMethod Persist $null
    $null = Volaj $databaza InvokeMethod Commit $null
    foreach ($co in $suhrn, $databaza, $msi) { $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($co) }
    [GC]::Collect(); [GC]::WaitForPendingFinalizers()
}
VyrobBalik

# Označenie, priečinok, čo má inštalátor navyše urobiť a limit v minútach.
$programy = @(
    @('dobry', 'Skuska dobra', '/POTOMOK ', 5), @('dlhy', 'Skuska dlha', '/CAKAJ=12 ', 5),
    @('chybny', 'Skuska chybna', '/NEHLAS /KOD=5 ', 5), @('zaseknuty', 'Skuska zaseknuta', '/CAKAJ=100 ', 1),
    @('presmerovany', 'Skuska presmerovana', '', 5), @('http', 'Skuska http', '', 5), @('iny', 'Skuska ina', '', 5),
    @('dlhsi', 'Skuska dlhsia', '', 5), @('kratsi', 'Skuska kratsia', '', 5), @('chyba', 'Skuska 404', '', 5)
) | ForEach-Object {
    [ordered]@{
        id = "program.$($_[0])"; name = $_[1]; publisher = "Vydavateľ $($_[0])"; license = 'Apache-2.0'
        website = 'https://localhost/'; description = 'Iba na skúšku.'; side_effect = 'Žiadny.'; version = '1.0'
        verified = [DateTime]::UtcNow.ToString('yyyy-MM-dd'); url = "https://localhost/$($_[0])"; size = $velkost; sha256 = $odtlacok
        kind = 'nullsoft'; parameters = "/S $($_[2])/D={target}"; uninstall = '/S'; folder = $_[1]
        installed = [ordered]@{ key = $_[1]; name = $_[1] }; updates_itself = $false; minutes = $_[3]; signer = $null
    }
}
$msi = [ordered]@{}
foreach ($pole in $programy[0].Keys) { $msi[$pole] = $programy[0][$pole] }
$msi.id = 'program.balik'; $msi.name = $msi.folder = 'Skuska balika'; $msi.publisher = 'Vydavateľ balika'
$msi.kind = 'msi'; $msi.parameters = 'INSTALLDIR="{target}"'; $msi.uninstall = $null; $msi.url = 'https://localhost/balik'
$msi.installed = [ordered]@{ key = $null; name = 'Skuska balika' }
$msi.size = (Get-Item $balik).Length; $msi.sha256 = (Get-FileHash $balik).Hash.ToLower()
$programy += $msi
$subor = "$koren\catalog\programy.json"
$povodny = [IO.File]::ReadAllText($subor)
try {
    [IO.File]::WriteAllText($subor, ([ordered]@{ format = 1; number = 1; programs = $programy } | ConvertTo-Json -Depth 5))
    cargo build -p zora-cli --locked
    Over ($LASTEXITCODE -eq 0) 'zora-cli so skúšobným zoznamom sa nezostavila'
    Copy-Item "$koren\target\debug\zora-cli.exe" $program
    Copy-Item "$koren\app\zora.manifest" "$program\zora-cli.exe.manifest"
} finally { [IO.File]::WriteAllText($subor, $povodny) }

function Prichystaj([string[]] $mena) { foreach ($meno in $mena) { Copy-Item "$praca\instalator.exe" "$vedla\$meno-1.0.exe" -Force } }

# ---- stav ----

function Chranene { @(Get-ChildItem $pf -Directory | Where-Object Name -Match '^Zora-[0-9a-f]{32}$') }
function Procesy([string] $vzor) { @(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -like $vzor }) }
function JeV([string] $priecinok) { (Test-Path "$zoznam\$priecinok") -and (Test-Path "$pf\$priecinok\program.exe") }
function Zaznam([string] $meno) { (Get-ItemProperty "$zaznamy\program.$meno" -ErrorAction SilentlyContinue).Zaznam }
function Cisto {
    Over (-not (Chranene)) "ostal chránený priečinok: $((Chranene).Name -join ', ')"
    Over (-not (Test-Path "$pf\Zora.lock")) 'ostal zámok'
    Over (-not (Procesy "$pf\Zora-*")) 'beží niečo z chráneného priečinka'
    Over (-not (Test-Path "$env:LOCALAPPDATA\Zora\programy")) 'ostali stiahnuté súbory'
}

# Vydáva sa za okno: hovorí so skrytou časťou jej rečou. Na výzvu pošle, čo vráti $obsah; $null znamená,
# že sa odpojí. Vráti správy a kód skrytej časti.
function Utok([string[]] $mena, [scriptblock] $obsah) {
    $kluc = NahodnyKluc
    $kanal = [IO.Pipes.NamedPipeServerStream]::new("zora-$kluc", 'InOut', 1, 'Byte', 'Asynchronous', 65536, 65536)
    $spravy = [Collections.Generic.List[object]]::new()
    function Citaj([int] $pocet) {
        $data = [byte[]]::new($pocet)
        for ($mam = 0; $mam -lt $pocet; $mam += $citanie.Result) {
            $citanie = $kanal.ReadAsync($data, $mam, $pocet - $mam)
            $koniec = try { -not $citanie.Wait(120000) } catch { $true }
            if ($koniec -or $citanie.Result -eq 0) { return $null }
        }
        , $data
    }
    function Posli([byte[]] $data) { try { $null = $kanal.WriteAsync($data, 0, $data.Length).Wait(60000) } catch { } }
    try {
        $proces = Start-Process "$program\zora-cli.exe" "--skryta-cast $kluc" -PassThru -WindowStyle Hidden
        $null = $proces.Handle
        Over $kanal.WaitForConnectionAsync().Wait(30000) 'skrytá časť sa nepripojila'
        while ($hlavicka = Citaj 4) {
            $sprava = ([Text.Encoding]::UTF8.GetString((Citaj ([BitConverter]::ToInt32($hlavicka, 0)))) | ConvertFrom-Json).message
            $spravy.Add($sprava)
            if ($sprava -eq 'ready') {
                $ziadost = @{ version = 4; message = @{ set = @($mena | ForEach-Object { [ordered]@{ id = "program.$_"; text = $null } }) } } | ConvertTo-Json -Depth 5 -Compress
                $text = [Text.Encoding]::UTF8.GetBytes($ziadost)
                Posli ([BitConverter]::GetBytes($text.Length) + $text)
            } elseif ($sprava -eq 'confirming') {
                Klikni (CakajNaOkienko $proces) 6
            } elseif ($sprava.content) {
                $data = & $obsah $sprava.content
                if ($null -eq $data) { break }
                Posli $data
            } elseif ($sprava -eq 'finished') { break }
        }
    } finally { $kanal.Dispose() }
    Over $proces.WaitForExit(60000) 'skrytá časť neskončila'
    [pscustomobject]@{ Spravy = $spravy; Kod = $proces.ExitCode; Text = ($spravy | ConvertTo-Json -Depth 9 -Compress) }
}

# Skúška, ktorá zlyhala uprostred, nesmie pokaziť ďalšiu: zavrie okienko a ukončí, čo po nej beží.
function Pokus([string] $nazov, [scriptblock] $telo) {
    $zlych = $chyby.Count
    Skuska $nazov $telo
    if ($chyby.Count -eq $zlych) { return }
    if ((NajdiOkienko) -ne [IntPtr]::Zero) { try { Klikni (NajdiOkienko) 7 } catch { } }
    Get-Process zora-cli -ErrorAction SilentlyContinue | Stop-Process -Force
    Procesy "$pf\Zora-*" | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
}

$dobryObsah = [IO.File]::ReadAllBytes("$praca\instalator.exe")
$bezny = NoveHeslo zora-skuska3 -nove
$null = Prihlaseny

# ---- celá cesta ----

Pokus 'inštalátor sa bez ZORY dá oklamať (kontrola skúšky)' {
    $env:ZORA_NACITANE = $praca
    rustc --edition 2024 -A unexpected_cfgs --crate-type cdylib -C target-feature=+crt-static -o "$odlozene\pomoc.dll" "$koren\crates\zora-win\src\tests\podstrcena.rs"
    New-Item -Force HKCU:\Software\ZoraSkuska | Out-Null
    Set-ItemProperty HKCU:\Software\ZoraSkuska Path "$praca\inde\Oklamany"
    New-Item -ItemType Directory "$praca\temp" | Out-Null
    Copy-Item "$odlozene\pomoc.dll" "$praca\temp\zora-skuska-pomoc.dll"
    $predtym = $env:TEMP, $env:TMP
    try {
        $env:TEMP = $env:TMP = "$praca\temp"
        & "$praca\instalator.exe" /S
    } finally { $env:TEMP, $env:TMP = $predtym }
    $sprava = Get-Content "$praca\inde\Oklamany\sprava.txt" -Raw
    Obsahuje $sprava 'kniznica=true'
    Remove-Item "$zoznam\Oklamany" -Recurse
}
Pokus 'celá cesta: potvrdenie, vlastné prostredie, nič nebeží a nič neostane' {
    Prichystaj dobry
    $utok = @{
        TEMP = "$praca\temp"; TMP = "$praca\temp"; ProgramFiles = "$praca\inde"; ProgramW6432 = "$praca\inde"
        windir = "$praca\inde"; SystemDrive = "$praca\inde"; PATH = "$praca\temp"
    }
    $vystup = SPremennymi $utok { param($nastav) Beh 'nastav program.dobry' 6 $nastav }
    Obsahuje $vystup 'nainštalovaný a overený'
    Obsahuje $vystup 'kod 0'
    foreach ($cast in 'Skuska dobra 1.0', 'Vydavateľ dobry') { Obsahuje $script:text $cast }
    Over (JeV 'Skuska dobra') 'program v Program Files alebo v zozname nie je'
    $sprava = Get-Content "$pf\Skuska dobra\sprava.txt" -Raw
    $chranene = [regex]::Match($sprava, '(?m)^priecinok=(.*?)\r?$').Groups[1].Value
    Over ($chranene -match '^C:\\Program Files\\Zora-[0-9a-f]{32}$') "pracovný priečinok: $sprava"
    foreach ($riadok in "subor=$chranene\dobry-1.0.exe", 'vedla=dobry-1.0.exe', 'kniznica=false', 'plocha=Zora-', "env TEMP=$chranene", "env TMP=$chranene",
        "env USERPROFILE=$chranene", "env ProgramFiles=$pf", "env SystemRoot=$env:SystemRoot", "riadok=/S /POTOMOK /D=$pf\Skuska dobra") { Obsahuje $sprava $riadok }
    Over (-not $sprava.Contains($praca) -and -not $sprava.Contains($env:USERNAME)) "do prostredia sa dostalo konto: $sprava"
    Over (-not (Test-Path "$praca\inde\Skuska dobra") ) 'program je na podvrhnutom mieste'
    # Okno tam píše so svojimi právami; čo zapíše program s právami správcu, patrí skupine Administrators.
    $navyse = Get-ChildItem "$praca\temp" -Force | Where-Object { $_.Name -ne 'zora-skuska-pomoc.dll' -and (Get-Acl $_.FullName).Owner -ne "$env:COMPUTERNAME\$env:USERNAME" }
    Over (-not $navyse) "s právami správcu vzniklo v TEMP konta: $($navyse.Name -join ', ')"
    Over (-not (Procesy "$pf\Skuska dobra\*")) 'potomok inštalátora beží ďalej'
    $zaznam = Zaznam dobry | ConvertFrom-Json
    Over ($zaznam.version -eq '1.0' -and $zaznam.entry.key -eq 'Skuska dobra' -and -not $zaznam.entry.wow64) "záznam: $(Zaznam dobry)"
    Cisto
    "$(([regex]::Matches($sprava, '(?m)^env ')).Count) premenných, okienko: $(($script:text -replace '\s+', ' ').Trim())"
}
Pokus 'druhý raz sa neinštaluje ani nepýta' {
    $vystup = AkoKonto (Prihlaseny) "& $program\zora-cli.exe nastav program.dobry --naozaj; 'kod ' + `$LASTEXITCODE"
    Obsahuje $vystup 'v počítači je verzia 1.0'
    Obsahuje $vystup 'kod 0'
}
Pokus 'okienko: program bez práv správcu naň neklikne, Nie neurobí nič' {
    Prichystaj dlhy
    $proces = SpustiAkoKonto (Prihlaseny) "& $program\zora-cli.exe nastav program.dlhy --naozaj" 'beh'
    $okienko = CakajNaOkienko $proces
    $klik = AkoKonto (Prihlaseny) @"
        Add-Type -Namespace Zora -Name Klik -MemberDefinition '[DllImport("user32.dll", SetLastError = true)] public static extern bool PostMessageW(IntPtr okno, uint sprava, IntPtr a, IntPtr b);'
        whoami /groups | Select-String 'S-1-16-\d+' | ForEach-Object { `$_.Matches.Value }
        'klik ' + [Zora.Klik]::PostMessageW([IntPtr] $okienko, 0x111, [IntPtr] 6, [IntPtr]::Zero) + ' chyba ' + [Runtime.InteropServices.Marshal]::GetLastWin32Error()
        # Klávesa pre Áno a to isté cez rozhranie pre čítačky obrazovky.
        Add-Type -AssemblyName System.Windows.Forms, UIAutomationClient, UIAutomationTypes
        try { [Windows.Forms.SendKeys]::SendWait('y'); 'klavesa odoslana' } catch { 'klavesa odmietnuta' }
        try {
            `$uia = [Windows.Automation.AutomationElement]
            `$ano = `$uia::FromHandle([IntPtr] $okienko).FindFirst('Descendants', [Windows.Automation.PropertyCondition]::new(`$uia::AutomationIdProperty, '6'))
            `$ano.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke(); 'citacka klikla'
        } catch { 'citacka odmietnuta' }
        Start-Sleep 1
"@
    Obsahuje $klik 'S-1-16-8192'
    Over ((NajdiOkienko) -eq $okienko) "okienko po pokusoch bez práv zmizlo: $klik"
    Over ($klik -match 'klik False chyba 5' -and $klik -notmatch 'citacka klikla') "pokusy: $klik"
    # Čo si okienko načítalo do programu s právami správcu.
    $skryta = Get-CimInstance Win32_Process -Filter "Name='zora-cli.exe'" | Where-Object { $_.CommandLine -like '*--skryta-cast*' }
    $kniznice = (Get-Process -Id $skryta.ProcessId).Modules.FileName
    $cudzie = $kniznice | Where-Object { $_ -notlike "$env:SystemRoot\System32\*" -and $_ -notlike "$env:SystemRoot\WinSxS\*" -and $_ -ne "$program\zora-cli.exe" }
    Over ($kniznice.Count -gt 5 -and -not $cudzie) "pri okienku je načítané: $($cudzie -join ', ')"
    Klikni $okienko 7
    $vystup = Dokonci $proces 'beh'
    Obsahuje $vystup 'nikto nepotvrdil'
    Over (-not (JeV 'Skuska dlha') -and -not (Zaznam dlhy)) 'nainštalovalo sa aj bez súhlasu'
    Cisto
    "$(($klik.Trim() -split '\r?\n') -join ', '); knižníc $($kniznice.Count), z WinSxS: $(($kniznice -like '*\WinSxS\*' | Split-Path -Leaf) -join ', ')"
}

# ---- útoky cez kanál ----

Pokus 'iný obsah v správnej dĺžke sa nespustí, ani keď sa zmení až uprostred' {
    foreach ($kde in 0, [int] ($velkost / 2), ($velkost - 1)) {
        $podvrh = [byte[]] $dobryObsah.Clone()
        $podvrh[$kde] = $podvrh[$kde] -bxor 1
        $odpoved = Utok dlhy { $podvrh }
        Over ($odpoved.Text -match '"failed":"[^"]*nie je ten') $odpoved.Text
        Over ($odpoved.Kod -eq 0 -and -not (JeV 'Skuska dlha') -and -not (Zaznam dlhy)) "miesto ${kde}: $($odpoved.Text)"
        Cisto
    }
}
Pokus 'kratší obsah a odpojenie nespustia nič a po sebe upracú' {
    foreach ($kolko in 0, 100000) {
        $script:kolko = $kolko
        $odpoved = Utok dlhy { if ($script:kolko) { $cast = $dobryObsah[0..($script:kolko - 1)]; $kanal.WriteAsync([byte[]] $cast, 0, $cast.Length).Wait(30000) | Out-Null }; $null }
        Over ($odpoved.Kod -eq 1 -and -not (JeV 'Skuska dlha') -and -not (Zaznam dlhy)) $odpoved.Text
        Cisto
    }
}
Pokus 'do chráneného priečinka sa počas prenosu nedostane nikto iný' {
    $odpoved = Utok presmerovany {
        $polovica = [int] ($velkost / 2)
        $kanal.WriteAsync($dobryObsah, 0, $polovica).Wait(30000) | Out-Null
        Start-Sleep 1
        $priecinok = (Chranene).FullName
        $script:prava = (Get-Acl $priecinok).Sddl
        $pokusy = "foreach (`$pokus in { Get-ChildItem '$priecinok' -ErrorAction Stop }, { Set-Content '$priecinok\version.dll' x -ErrorAction Stop }, { [IO.File]::OpenWrite('$priecinok\presmerovany-1.0.exe') }, " +
            "{ Rename-Item '$priecinok' Zora-x -ErrorAction Stop }, { Remove-Item '$priecinok' -Recurse -Force -ErrorAction Stop }, { New-Item -ItemType Directory '$pf\Zora-00000000000000000000000000000000' -ErrorAction Stop }, " +
            "{ [IO.File]::Open('$pf\Zora.lock', 'Open') }) { try { `$null = & `$pokus; `"PRESLO `$pokus`" } catch { 'odmietnute' } }"
        $script:pokusy = (AkoKonto $bezny $pokusy) + (AkoKonto (Prihlaseny) $pokusy)
        , [byte[]] $dobryObsah[$polovica..($velkost - 1)]
    }
    Over ([regex]::Matches($script:pokusy, 'odmietnute').Count -eq 14 -and $script:pokusy -notmatch 'PRESLO') $script:pokusy
    Over ($script:prava -match '^O:BA' -and $script:prava -match 'D:P(AI)?\(A;OICI;FA;;;SY\)\(A;OICI;FA;;;BA\)$') "práva: $script:prava"
    Over ($odpoved.Text -match '"installed"' -and (JeV 'Skuska presmerovana')) $odpoved.Text
    Cisto
    '14 pokusov'
}

# ---- nehody ----

Pokus 'zabité okno: rozbehnutý program sa dokončí a zapíše, ďalší sa nezačne' {
    Prichystaj dlhy, iny
    $proces = Zacni 'nastav program.dlhy program.iny'
    Vyprsi 'inštalátor beží' 60 { Procesy "$pf\Zora-*\dlhy-1.0.exe" }
    $okna = @(Get-CimInstance Win32_Process -Filter "Name='zora-cli.exe'" | Where-Object { $_.CommandLine -notlike '*--skryta-cast*' })
    Over ($okna.Count -eq 1) "okien: $($okna.Count)"
    Stop-Process -Id $okna[0].ProcessId -Force
    Vyprsi 'skrytá časť skončí' 60 { -not (Get-Process zora-cli -ErrorAction SilentlyContinue) }
    $null = $proces.WaitForExit(30000)
    Over ((JeV 'Skuska dlha') -and (Zaznam dlhy | ConvertFrom-Json).entry.key -eq 'Skuska dlha') "záznam: $(Zaznam dlhy)"
    Over (-not (JeV 'Skuska ina') -and -not (Zaznam iny)) 'začal sa ďalší program'
    # Stiahnuté súbory po zabitom okne uprace až jeho ďalšie spustenie, chránený priečinok sa uprace hneď.
    Over (-not (Chranene)) 'ostal chránený priečinok'
}
Pokus 'odinštalovanie: iba programy od ZORY a iba ich vlastným odinštalátorom' {
    New-Item "$zoznam\Cudzi program" | Out-Null
    Set-ItemProperty "$zoznam\Cudzi program" DisplayName 'Cudzi program 1.0'
    Set-ItemProperty "$zoznam\Cudzi program" UninstallString "$praca\instalator.exe"
    $pravy = (Get-ItemProperty "$zoznam\Skuska dobra").UninstallString
    Set-ItemProperty "$zoznam\Skuska dobra" UninstallString "$praca\instalator.exe"
    $vystup = Beh 'odinstaluj'
    foreach ($cast in 'Skuska dobra', 'Skuska dlha', 'Skuska presmerovana') { Obsahuje $script:text $cast }
    Over (-not $script:text.Contains('Cudzi')) "okienko: $script:text"
    Obsahuje $vystup 'odinštalátor nie je v priečinku programu'
    Over ((JeV 'Skuska dobra') -and [bool] (Zaznam dobry)) 'program s podvrhnutým odinštalátorom zmizol'
    foreach ($priecinok in 'Skuska dlha', 'Skuska presmerovana') { Over (-not (Test-Path "$zoznam\$priecinok") -and -not (Test-Path "$pf\$priecinok")) "ostal $priecinok" }
    Set-ItemProperty "$zoznam\Skuska dobra" UninstallString $pravy
    $vystup = Beh 'odinstaluj'
    Obsahuje $vystup 'kod 0'
    Over (-not (Test-Path "$pf\Skuska dobra") -and -not (Test-Path $zaznamy)) "ostalo: $vystup"
    Over (Test-Path "$zoznam\Cudzi program") 'zmizol cudzí program'
    Cisto
}
Pokus 'dva behy naraz: druhý sa odmietne; po páde skrytej časti ďalší beh uprace' {
    Prichystaj dlhy, dobry
    $proces = Zacni 'nastav program.dlhy'
    Vyprsi 'inštalátor beží' 60 { Procesy "$pf\Zora-*\dlhy-1.0.exe" }
    # Iné konto má vlastné okno, zámok okien ho preto nezastaví.
    $odpoved = Utok dobry { throw 'obsah sa nemal pýtať' }
    Over ($odpoved.Text -match 'iná ZORA' -and $odpoved.Text -notmatch 'confirming') $odpoved.Text
    $skryte = @(Get-CimInstance Win32_Process -Filter "Name='zora-cli.exe'" | Where-Object { $_.CommandLine -like '*--skryta-cast*' })
    Over ($skryte.Count -eq 1) "skrytých častí: $($skryte.Count)"
    Stop-Process -Id $skryte[0].ProcessId -Force
    $vystup = Dokonci $proces 'beh'
    Obsahuje $vystup 'pri ďalšom spustení'
    Over ((Chranene).Count -eq 1) 'po páde mal ostať chránený priečinok, skúška nič neskúša'
    Over ((Zaznam dlhy | ConvertFrom-Json).entry -eq $null -and [bool] (Zaznam dlhy)) "záznam: $(Zaznam dlhy)"
    # Inštalátor sa pádom ZORY neukončí.
    Vyprsi 'inštalátor skončí' 60 { -not (Procesy "$pf\Zora-*") }
    Over (JeV 'Skuska dlha') 'inštalátor sa nedokončil'
    $vystup = Beh 'nastav program.dobry'
    Obsahuje $vystup 'nainštalovaný a overený'
    Cisto
    $vystup = Beh 'odinstaluj'
    Over (-not (Test-Path "$pf\Skuska dlha") -and -not (Test-Path $zaznamy)) "program zo začatej inštalácie ostal: $vystup"
}
Pokus 'chyba inštalátora a limit: povie sa to, násilím sa nekončí, ďalší sa nezačne' {
    Prichystaj chybny, zaseknuty, dobry
    $vystup = Beh 'nastav program.chybny program.zaseknuty program.dobry'
    Obsahuje $vystup 'skončil s chybou 5'
    Obsahuje $vystup 'neskončil načas'
    Obsahuje $vystup 'predošlá inštalácia ešte neskončila'
    Over ([bool] (Procesy "$pf\Zora-*\zaseknuty-1.0.exe")) 'inštalátor sa ukončil násilím'
    Over (-not (JeV 'Skuska dobra')) 'ďalší program sa začal'
    # Kým beží, jeho dočasné súbory ostanú aj pri ďalšom behu.
    $null = Utok dobry { $null }
    Over ((Chranene).Count -ge 1) 'priečinok bežiaceho inštalátora zmizol'
    Vyprsi 'inštalátor skončí' 90 { -not (Procesy "$pf\Zora-*") }
    $null = Beh 'odinstaluj'
    Over (-not (Test-Path "$pf\Skuska zaseknuta")) 'ostal program'
}

Pokus 'balík MSI: nainštaluje ho Windows Installer do určeného priečinka a odinštaluje podľa kódu' {
    Copy-Item $balik "$vedla\balik-1.0.msi"
    $vystup = Beh 'nastav program.balik'
    Obsahuje $vystup 'nainštalovaný a overený'
    $kde = (Get-ItemProperty HKLM:\SOFTWARE\ZoraSkuskaMsi).Kde
    Over ($kde -eq "$pf\Skuska balika\" -and (Test-Path $kde)) "cieľ balíka: $kde"
    Over ((Zaznam balik | ConvertFrom-Json).entry.key -eq $kodBalika) "záznam: $(Zaznam balik)"
    Cisto
    $vystup = Beh 'odinstaluj'
    Obsahuje $vystup 'odinštalovaný'
    Over (-not (Test-Path "$zoznam\$kodBalika") -and -not (Test-Path $kde) -and -not (Zaznam balik)) "ostalo: $vystup"
    Cisto
}
Pokus 'povolenie od iného konta správcu: okienko, oddelená plocha aj odinštalovanie' {
    net localgroup Administrators zora-skuska3 /add | Out-Null
    Prichystaj dobry
    # Start-Process necháva novému kontu cudzí profil v premenných, prihlásenie by ich nastavilo samo.
    $svoje = '$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User; ' +
        '$env:USERPROFILE = (Get-ItemProperty "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$sid").ProfileImagePath; ' +
        '$env:LOCALAPPDATA = "$env:USERPROFILE\AppData\Local"; whoami'
    foreach ($krok in @('nastav program.dobry', 'nainštalovaný a overený'), @('odinstaluj', 'odinštalovaný')) {
        $proces = SpustiAkoKonto $bezny "$svoje; & $program\zora-cli.exe $($krok[0]) --naozaj" 'beh'
        Klikni (CakajNaOkienko $proces) 6
        $vystup = Dokonci $proces 'beh'
        Obsahuje $vystup 'zora-skuska3'
        Obsahuje $vystup $krok[1]
        if ($krok[0] -ne 'odinstaluj') { Obsahuje (Get-Content "$pf\Skuska dobra\sprava.txt" -Raw) 'plocha=Zora-' }
    }
    Over (-not (Test-Path "$pf\Skuska dobra") -and -not (Test-Path $zaznamy)) 'program ostal'
    Cisto
}

# ---- sťahovanie ----

Remove-Item "$vedla\*" -ErrorAction SilentlyContinue
Pokus 'sťahovanie: iba dôveryhodné https, presná dĺžka a obsah' {
    $certifikat = New-SelfSignedCertificate -DnsName localhost -CertStoreLocation Cert:\LocalMachine\My
    $server = Start-Process (Get-Command pwsh).Source -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-NonInteractive', '-File', "$PSScriptRoot\server.ps1", $certifikat.Thumbprint, "$praca\instalator.exe", $praca
    try {
        Vyprsi 'server' 30 { Test-Path "$praca\server.txt" }
        $prikaz = "& $program\zora-cli.exe nastav program.dobry --naozaj; 'kod ' + `$LASTEXITCODE"
        $vystup = AkoKonto (Prihlaseny) $prikaz
        Obsahuje $vystup 'nepreukázal dôveryhodným certifikátom'
        $dovera = [Security.Cryptography.X509Certificates.X509Store]::new('Root', 'LocalMachine')
        $dovera.Open('ReadWrite'); $dovera.Add([Security.Cryptography.X509Certificates.X509Certificate2]::new($certifikat.RawData)); $dovera.Close()
        # Súbor v priečinku vedľa programu je podvrh, stiahne sa pravý.
        Set-Content "$vedla\dobry-1.0.exe" podvrh
        $vystup = Beh 'nastav program.dobry program.presmerovany program.http program.iny program.dlhsi program.kratsi program.chyba'
        $cakane = [ordered]@{
            dobry = 'nainštalovaný'; presmerovany = 'nainštalovaný'; http = 'presmeroval inam'; iny = 'nie je ten'; dlhsi = 'inej dĺžky'
            kratsi = 'skôr, než prišiel celý'; chyba = 'odpoveď 404'
        }
        foreach ($meno in $cakane.Keys) {
            $cast = [regex]::Match($vystup, "\[program\.$meno\]\r?\n(.*)").Groups[1].Value
            Over $cast.Contains($cakane[$meno]) "${meno}: <$cast>; server: $(Get-Content "$praca\chyby-servera.txt" -Raw -ErrorAction SilentlyContinue)"
        }
        Over (-not (Test-Path "$praca\http.txt")) 'ZORA išla na nezabezpečenú adresu'
        foreach ($cast in 'Skuska http', 'Skuska ina') { Over (-not $script:text.Contains($cast)) "okienko sa pýta na nestiahnuté: $script:text" }
        $ziadosti = Get-Content "$praca\ziadosti.txt" -Raw
        Over ($ziadosti -match 'User-Agent: ZORA' -and $ziadosti -notmatch 'Authorization|Cookie' -and -not $ziadosti.Contains($env:USERNAME)) $ziadosti
        Cisto
        $null = Beh 'odinstaluj'
        ($vystup -split "`n" | Where-Object { $_ -match 'nepodarilo' } | ForEach-Object Trim) -join ' | '
    } finally { Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue }
}

net user zora-skuska3 /delete | Out-Null
if ($dobre.Count) { Sprava notice "Programy: prešlo $($dobre.Count)" $dobre }
if ($chyby.Count) {
    Sprava error "Programy: neprešlo $($chyby.Count)" $chyby
    exit 1
}
exit 0

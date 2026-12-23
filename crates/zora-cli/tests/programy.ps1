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

# ---- okienko skrytej časti ----

Add-Type -Namespace Zora -Name Okna -MemberDefinition @'
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string druh, string nazov);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr okno, IntPtr po, string druh, string nazov);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int InternalGetWindowText(IntPtr okno, System.Text.StringBuilder text, int dlzka);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr okno, uint sprava, IntPtr a, IntPtr b);
'@
function Okienko { [Zora.Okna]::FindWindowW([NullString]::Value, 'ZORA') }

function CakajNaOkienko($proces) {
    for ($i = 0; $i -lt 240 -and (Okienko) -eq [IntPtr]::Zero; $i++) {
        Over (-not $proces.HasExited) "okienko sa neukázalo a okno skončilo: $(Get-Content "$praca\beh.txt" -Raw -ErrorAction SilentlyContinue)"
        Start-Sleep -Milliseconds 250
    }
    $okienko = Okienko
    Over ($okienko -ne [IntPtr]::Zero) 'okienko sa neukázalo'
    Start-Sleep -Milliseconds 500
    $text = ''
    $cast = [IntPtr]::Zero
    while (($cast = [Zora.Okna]::FindWindowExW($okienko, $cast, 'Static', [NullString]::Value)) -ne [IntPtr]::Zero) {
        $riadky = [Text.StringBuilder]::new(4096)
        $null = [Zora.Okna]::InternalGetWindowText($cast, $riadky, 4096)
        $text += $riadky.ToString()
    }
    $script:text = $text
    $okienko
}

# 6 je Áno, 7 je Nie.
function Klikni([IntPtr] $okienko, [int] $odpoved) {
    Over ([Zora.Okna]::PostMessageW($okienko, 0x111, [IntPtr] $odpoved, [IntPtr]::Zero)) 'na okienko sa nedá kliknúť'
    for ($i = 0; $i -lt 40 -and (Okienko) -ne [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 250 }
    Over ((Okienko) -eq [IntPtr]::Zero) 'okienko sa po kliknutí nezavrelo'
}

# Spustí zora-cli pod prihláseným kontom bez práv správcu, odpovie v okienku a vráti bežiaci proces.
function Zacni([string] $prikaz, [int] $odpoved = 6, [string] $pred = '') {
    $proces = SpustiAkoKonto (Prihlaseny) "$pred; & $program\zora-cli.exe $prikaz --naozaj; 'kod ' + `$LASTEXITCODE" 'beh'
    Klikni (CakajNaOkienko $proces) $odpoved
    $proces
}
function Beh([string] $prikaz, [int] $odpoved = 6, [string] $pred = '') { Dokonci (Zacni $prikaz $odpoved $pred) 'beh' }

# ---- stav ----

function Chranene { @(Get-ChildItem $pf -Directory | Where-Object Name -Match '^Zora-[0-9a-f]{32}$') }
function Procesy([string] $vzor) { @(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -like $vzor }) }
function JeV([string] $priecinok) { (Test-Path "$zoznam\$priecinok") -and (Test-Path "$pf\$priecinok\program.exe") }
function Zaznam([string] $meno) { (Get-ItemProperty "$zaznamy\program.$meno" -ErrorAction SilentlyContinue).Zaznam }
function Vyprsi([string] $naco, [int] $sekund, [scriptblock] $kym) {
    for ($i = 0; $i -lt $sekund * 4; $i++) { if (& $kym) { return }; Start-Sleep -Milliseconds 250 }
    throw "nedočkal som sa: $naco"
}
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

$dobryObsah = [IO.File]::ReadAllBytes("$praca\instalator.exe")
$bezny = NoveHeslo zora-skuska3 -nove
$null = Prihlaseny

# ---- celá cesta ----

Skuska 'inštalátor sa bez ZORY dá oklamať (kontrola skúšky)' {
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
Skuska 'celá cesta: potvrdenie, vlastné prostredie, nič nebeží a nič neostane' {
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
    Over (-not (Test-Path "$praca\inde\Skuska dobra") -and -not (Test-Path "$praca\temp\*" -Include '*-1.0.exe', 'Zora-*')) 'niečo vzniklo na podvrhnutom mieste'
    Over (-not (Procesy "$pf\Skuska dobra\*")) 'potomok inštalátora beží ďalej'
    $zaznam = Zaznam dobry | ConvertFrom-Json
    Over ($zaznam.version -eq '1.0' -and $zaznam.entry.key -eq 'Skuska dobra' -and -not $zaznam.entry.wow64) "záznam: $(Zaznam dobry)"
    Cisto
    "$(([regex]::Matches($sprava, '(?m)^env ')).Count) premenných, okienko: $(($script:text -replace '\s+', ' ').Trim())"
}
Skuska 'druhý raz sa neinštaluje ani nepýta' {
    $vystup = AkoKonto (Prihlaseny) "& $program\zora-cli.exe nastav program.dobry --naozaj; 'kod ' + `$LASTEXITCODE"
    Obsahuje $vystup 'v počítači je verzia 1.0'
    Obsahuje $vystup 'kod 0'
}
Skuska 'okienko: program bez práv správcu naň neklikne, Nie neurobí nič' {
    Prichystaj dlhy
    $proces = SpustiAkoKonto (Prihlaseny) "& $program\zora-cli.exe nastav program.dlhy --naozaj" 'beh'
    $okienko = CakajNaOkienko $proces
    $klik = AkoKonto (Prihlaseny) @"
        Add-Type -Namespace Zora -Name Klik -MemberDefinition '[DllImport("user32.dll", SetLastError = true)] public static extern bool PostMessageW(IntPtr okno, uint sprava, IntPtr a, IntPtr b);'
        whoami /groups
        'klik ' + [Zora.Klik]::PostMessageW([IntPtr] $okienko, 0x111, [IntPtr] 6, [IntPtr]::Zero) + ' chyba ' + [Runtime.InteropServices.Marshal]::GetLastWin32Error()
"@
    Obsahuje $klik 'S-1-16-8192'
    Over ((Okienko) -eq $okienko) "okienko po kliknutí bez práv zmizlo: $klik"
    Over ($klik -match 'klik False chyba 5') "kliknutie: $klik"
    Klikni $okienko 7
    $vystup = Dokonci $proces 'beh'
    Obsahuje $vystup 'nikto nepotvrdil'
    Over (-not (JeV 'Skuska dlha') -and -not (Zaznam dlhy)) 'nainštalovalo sa aj bez súhlasu'
    Cisto
}

# ---- útoky cez kanál ----

Skuska 'iný obsah v správnej dĺžke sa nespustí, ani keď sa zmení až uprostred' {
    foreach ($kde in 0, [int] ($velkost / 2), ($velkost - 1)) {
        $podvrh = [byte[]] $dobryObsah.Clone()
        $podvrh[$kde] = $podvrh[$kde] -bxor 1
        $odpoved = Utok dlhy { $podvrh }
        Over ($odpoved.Text -match '"failed":"[^"]*nie je ten') $odpoved.Text
        Over ($odpoved.Kod -eq 0 -and -not (JeV 'Skuska dlha') -and -not (Zaznam dlhy)) "miesto ${kde}: $($odpoved.Text)"
        Cisto
    }
}
Skuska 'kratší obsah a odpojenie nespustia nič a po sebe upracú' {
    foreach ($kolko in 0, 100000) {
        $script:kolko = $kolko
        $odpoved = Utok dlhy { if ($script:kolko) { $cast = $dobryObsah[0..($script:kolko - 1)]; $kanal.WriteAsync([byte[]] $cast, 0, $cast.Length).Wait(30000) | Out-Null }; $null }
        Over ($odpoved.Kod -eq 1 -and -not (JeV 'Skuska dlha') -and -not (Zaznam dlhy)) $odpoved.Text
        Cisto
    }
}
Skuska 'do chráneného priečinka sa počas prenosu nedostane nikto iný' {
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

Skuska 'zabité okno: rozbehnutý program sa dokončí a zapíše, ďalší sa nezačne' {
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
Skuska 'odinštalovanie: iba programy od ZORY a iba ich vlastným odinštalátorom' {
    New-Item "$zoznam\Cudzi program" | Out-Null
    Set-ItemProperty "$zoznam\Cudzi program" DisplayName 'Cudzi program 1.0'
    Set-ItemProperty "$zoznam\Cudzi program" UninstallString "$praca\instalator.exe"
    $pravy = (Get-ItemProperty "$zoznam\Skuska dobra").UninstallString
    Set-ItemProperty "$zoznam\Skuska dobra" UninstallString "$praca\instalator.exe"
    $vystup = Beh 'odinstaluj'
    foreach ($cast in 'Skuska dobra', 'Skuska dlha', 'Skuska presmerovana') { Obsahuje $script:text $cast }
    Over (-not $script:text.Contains('Cudzi')) "okienko: $script:text"
    Obsahuje $vystup 'odinštalátor nie je v priečinku programu'
    Over ((JeV 'Skuska dobra') -and (Zaznam dobry)) 'program s podvrhnutým odinštalátorom zmizol'
    foreach ($priecinok in 'Skuska dlha', 'Skuska presmerovana') { Over (-not (Test-Path "$zoznam\$priecinok") -and -not (Test-Path "$pf\$priecinok")) "ostal $priecinok" }
    Set-ItemProperty "$zoznam\Skuska dobra" UninstallString $pravy
    $vystup = Beh 'odinstaluj'
    Obsahuje $vystup 'kod 0'
    Over (-not (Test-Path "$pf\Skuska dobra") -and -not (Test-Path $zaznamy)) "ostalo: $vystup"
    Over (Test-Path "$zoznam\Cudzi program") 'zmizol cudzí program'
    Cisto
}
Skuska 'dva behy naraz: druhý sa odmietne; po páde skrytej časti ďalší beh uprace' {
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
    Over ((Zaznam dlhy | ConvertFrom-Json).entry -eq $null -and (Zaznam dlhy)) "záznam: $(Zaznam dlhy)"
    # Inštalátor sa pádom ZORY neukončí.
    Vyprsi 'inštalátor skončí' 60 { -not (Procesy "$pf\Zora-*") }
    Over (JeV 'Skuska dlha') 'inštalátor sa nedokončil'
    $vystup = Beh 'nastav program.dobry'
    Obsahuje $vystup 'nainštalovaný a overený'
    Cisto
    $vystup = Beh 'odinstaluj'
    Over (-not (Test-Path "$pf\Skuska dlha") -and -not (Test-Path $zaznamy)) "program zo začatej inštalácie ostal: $vystup"
}
Skuska 'chyba inštalátora a limit: povie sa to, násilím sa nekončí, ďalší sa nezačne' {
    Prichystaj chybny, zaseknuty, dobry
    $vystup = Beh 'nastav program.chybny program.zaseknuty program.dobry'
    Obsahuje $vystup 'skončil s chybou 5'
    Obsahuje $vystup 'neskončil načas'
    Obsahuje $vystup 'predošlá inštalácia ešte neskončila'
    Over (Procesy "$pf\Zora-*\zaseknuty-1.0.exe") 'inštalátor sa ukončil násilím'
    Over (-not (JeV 'Skuska dobra')) 'ďalší program sa začal'
    # Kým beží, jeho dočasné súbory ostanú aj pri ďalšom behu.
    $null = Utok dobry { $null }
    Over ((Chranene).Count -ge 1) 'priečinok bežiaceho inštalátora zmizol'
    Vyprsi 'inštalátor skončí' 90 { -not (Procesy "$pf\Zora-*") }
    $null = Beh 'odinstaluj'
    Over (-not (Test-Path "$pf\Skuska zaseknuta")) 'ostal program'
}

# ---- sťahovanie ----

Remove-Item "$vedla\*"
Skuska 'sťahovanie: iba dôveryhodné https, presná dĺžka a obsah' {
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

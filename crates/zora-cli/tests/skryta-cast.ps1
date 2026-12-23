# Celá cesta okno → skrytá časť s právami správcu na skutočnom Windows, aj očami útočníka.
# Výsledok kontrolujú nástroje Windows, nie ZORA.
#
# Mení Windows a zakladá dočasné konto, preto patrí iba na jednorazový stroj.
param(
    # zora-cli.exe: celá cesta s voľbami. Treba Windows 11, Server katalóg nepozná.
    [string] $Cli,
    # Zora.exe: okno, zámok súboru a podstrčené knižnice.
    [string] $Zora
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') {
    Write-Output '::error::táto skúška mení Windows, spúšťaj ju iba na jednorazovom stroji'
    exit 1
}
[Console]::OutputEncoding = [Text.Encoding]::UTF8

$praca = "$env:SystemDrive\zora-skuska"
$program = "$praca\program"
$nacitane = "$praca\nacitane"
$zaznamy = 'HKLM:\SOFTWARE\Zora'
$stav = (Resolve-Path "$PSScriptRoot/../../zora-win/src/tests/stav.ps1").Path
$manifest = "$PSScriptRoot/../../../app/zora.manifest"
$pomoc = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows NT\Terminal Services'
$pripony = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced'
$uac = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System'
$dobre = [Collections.Generic.List[string]]::new()
$chyby = [Collections.Generic.List[string]]::new()
New-Item -ItemType Directory $praca, $program, $nacitane | Out-Null

function Skuska([string] $nazov, [scriptblock] $telo) {
    try {
        $poznamka = & $telo
        $dobre.Add("$nazov$(if ($poznamka) { " ($poznamka)" })")
    } catch {
        $chyby.Add("${nazov}: $_ [riadok $($_.InvocationInfo.ScriptLineNumber)]")
    }
}

function Over([bool] $plati, [string] $inak) {
    if (-not $plati) { throw $inak }
}

function Obsahuje([string] $text, [string] $cast) {
    Over $text.Contains($cast) "chýba <$cast> vo výstupe: $($text.Trim())"
}

# ---- kto spúšťa ----

# So zvýšenými právami, teda ako „Spustiť ako správca“.
function AkoSpravca([string[]] $parametre) {
    (& "$program\zora-cli.exe" @parametre 2>&1 | Out-String) + "kód $LASTEXITCODE"
}

# Pod iným kontom, pri novom prihlásení vždy bez práv správcu.
function AkoKonto([pscredential] $konto, [string] $prikazy) {
    Set-Content "$praca\konto.ps1" "[Console]::OutputEncoding = [Text.Encoding]::UTF8`n& { $prikazy } *> $praca\konto.txt"
    Remove-Item "$praca\konto.txt" -ErrorAction SilentlyContinue
    $proces = Start-Process (Get-Command pwsh).Source -Credential $konto -WorkingDirectory $praca -PassThru `
        -LoadUserProfile -ArgumentList '-NoProfile', '-NonInteractive', '-File', "$praca\konto.ps1"
    Over $proces.WaitForExit(180000) 'program iného konta neskončil'
    Get-Content "$praca\konto.txt" -Raw
}

function AkoBezny([string] $prikazy) { AkoKonto $bezny $prikazy }

# Náhodné heslo sa nikdy nevypíše a so strojom zanikne.
function NoveHeslo([string] $meno, [switch] $nove) {
    $znaky = [char[]](48..57 + 65..90 + 97..122)
    $tajne = -join (1..12 | ForEach-Object { $znaky[[Security.Cryptography.RandomNumberGenerator]::GetInt32($znaky.Count)] }) + 'a1'
    if ($nove) { net user $meno $tajne /add | Out-Null } else { net user $meno $tajne | Out-Null }
    Over ($LASTEXITCODE -eq 0) "konto $meno sa nepodarilo pripraviť"
    [pscredential]::new("$env:COMPUTERNAME\$meno", (ConvertTo-SecureString $tajne -AsPlainText -Force))
}

function Zaznamy { Get-ChildItem $zaznamy -ErrorAction SilentlyContinue }

function NahodnyKluc { -join (1..64 | ForEach-Object { '{0:x}' -f (Get-Random -Maximum 16) }) }

function Stav {
    $p = (Get-ItemProperty $pomoc -ErrorAction SilentlyContinue).fAllowToGetHelp
    "$(tzutil /g), pomoc $p, skryté $((Get-ItemProperty $pripony).HideFileExt)"
}

# Skupina a všetky názvy počítača, ktoré má Windows v registri: ten po reštarte aj dnešný.
function Nazvy { (& pwsh -NoProfile -File $stav -Nazvy) -join '; ' }

# Prihlásené konto bez práv správcu, teda obyčajný dvojklik. Vstavaného správcu UAC inak
# neobmedzuje; platí to pre jeho nové prihlásenie.
function Prihlaseny {
    if (-not $script:prihlaseny) {
        Set-ItemProperty $uac FilterAdministratorToken 1
        $script:prihlaseny = NoveHeslo $env:USERNAME
    }
    $script:prihlaseny
}

# Akými premennými vie konto ovplyvniť aj svoje programy s právami správcu.
function SPremennymi([Collections.IDictionary] $premenne, [scriptblock] $telo) {
    $kluc = Get-Item HKCU:\Environment
    $predtym = @{}
    foreach ($meno in $kluc.GetValueNames()) { $predtym[$meno] = $kluc.GetValue($meno, $null, 'DoNotExpandEnvironmentNames') }
    try {
        foreach ($meno in $premenne.Keys) { Set-ItemProperty HKCU:\Environment $meno $premenne[$meno] }
        # okno ich dostane aj priamo, tak ako od programu, ktorý by ho spustil
        & $telo (($premenne.Keys | ForEach-Object { "`$env:$_ = '$($premenne[$_])'" }) -join '; ')
    } finally {
        foreach ($meno in $premenne.Keys) {
            if ($predtym.ContainsKey($meno)) { Set-ItemProperty HKCU:\Environment $meno $predtym[$meno] -Type ExpandString }
            else { Remove-ItemProperty HKCU:\Environment $meno }
        }
    }
}

# Názov zostavy s comctl32 na tomto stroji. Zároveň zistí, či ju priečinok „<program>.local“
# podvrhne programu s rovnakým manifestom, aký má Zora.exe; každý pokus má čerstvú kópiu.
function Zostava {
    if (-not $script:zostava) {
        $prava = & "$praca\kontrola.exe" comctl32.dll
        Over ($prava -like "$env:SystemRoot\WinSxS\*") "comctl32 je z $prava"
        $script:zostava = Split-Path (Split-Path $prava) -Leaf
        $sam = "$praca\zostava"
        New-Item -ItemType Directory $sam | Out-Null
        $moznosti = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options'
        $vysledky = foreach ($ako in 'priamo', 'cez UAC', 's DevOverrideEnable') {
            $subor = "$sam\$($ako -replace ' ', '-').exe"
            Copy-Item "$praca\kontrola.exe" $subor
            NastrazZostavu $subor
            if ($ako -eq 'cez UAC') {
                AkoKonto (Prihlaseny) "Start-Process '$subor' comctl32.dll -Verb RunAs -Wait" | Out-Null
            } else {
                if ($ako -ne 'priamo') { Set-ItemProperty $moznosti DevOverrideEnable 1 -Type DWord }
                & $subor comctl32.dll | Out-Null
                Remove-ItemProperty $moznosti DevOverrideEnable -ErrorAction SilentlyContinue
            }
            "$ako $(if (Test-Path "$nacitane\comctl32.dll") { 'ÁNO' } else { 'nie' })"
            Remove-Item "$nacitane\*"
        }
        $dobre.Add("podvrhne .local zostavu nechránenému programu: $($vysledky -join ', ')")
    }
    $script:zostava
}

# Nastraží vedľa programu podvrh zostavy.
function NastrazZostavu([string] $subor) {
    $priecinok = "$subor.local\$(Zostava)"
    New-Item -ItemType Directory $priecinok | Out-Null
    Copy-Item "$praca\podstrcena.dll" "$priecinok\comctl32.dll"
}

# Okienko „ZORA“, ktoré kreslí Windows, nie program. Skúsi ho aj zavrieť.
function Okienko($proces) {
    for ($i = 0; $i -lt 40; $i++) {
        $okienko = [Zora.Okna]::FindWindowW([NullString]::Value, 'ZORA')
        if ($okienko -ne [IntPtr]::Zero) { break }
        Start-Sleep -Milliseconds 500
    }
    Over ($okienko -ne [IntPtr]::Zero) 'okienko sa neukázalo'
    $majitel = 0
    $null = [Zora.Okna]::GetWindowThreadProcessId($okienko, [ref] $majitel)
    Over ($majitel -ne $proces.Id) 'okienko kreslí sám program'
    $moduly = (Get-Process -Id $proces.Id).Modules.FileName
    $cudzie = $moduly | Where-Object { $_ -notlike "$env:SystemRoot\System32\*" -and $_ -notlike '*\Zora.exe' }
    Over (-not $cudzie) "pri okienku je načítané: $($cudzie -join ', ')"
    $null = [Zora.Okna]::PostMessageW($okienko, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
    Start-Sleep 2
    if (Get-Process -Id $proces.Id -ErrorAction SilentlyContinue) {
        Stop-Process -Id $proces.Id -Force
        'okienko sa ukázalo'
    } else { 'okienko sa ukázalo a po zatvorení program skončil' }
}

function ZostavNastrahu {
    Add-Type -Namespace Zora -Name Okna -MemberDefinition @'
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string druh, string nazov);
        [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr okno, out int proces);
        [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr okno, uint sprava, IntPtr a, IntPtr b);
'@
    Add-Type -Namespace Zora -Name Chyby -MemberDefinition '[DllImport("kernel32.dll")] public static extern uint SetErrorMode(uint mode);'
    $null = [Zora.Chyby]::SetErrorMode(1) # chyba pri štarte je kód ukončenia, nie okno s hlásením
    if (-not (Test-Path "$praca\podstrcena.dll")) {
        $zdroj = "$PSScriptRoot/../../zora-win/src/tests/podstrcena.rs"
        $env:ZORA_NACITANE = $nacitane
        rustc --edition 2024 -A unexpected_cfgs --crate-type cdylib -C target-feature=+crt-static -o "$praca\podstrcena.dll" $zdroj
        rustc --edition 2024 -A unexpected_cfgs --cfg kontrola -C target-feature=+crt-static -C link-arg=/MANIFEST:EMBED -C "link-arg=/MANIFESTINPUT:$((Resolve-Path $manifest).Path)" -o "$praca\kontrola.exe" $zdroj
    }
}

# Pridá k programu knižnicu pod menom každej knižnice Windows a overí, že nástraha funguje.
function Nastraz([string] $priecinok) {
    $mena = Get-ChildItem "$env:SystemRoot\System32\*.dll" -Name
    # Jeden súbor môže mať najviac 1024 mien, preto je kópií viac.
    for ($i = 0; $i -lt $mena.Count; $i++) {
        $kopia = "$priecinok\kopia-$([Math]::Floor($i / 1000)).bin"
        if ($i % 1000 -eq 0) { Copy-Item "$praca\podstrcena.dll" $kopia }
        New-Item -ItemType HardLink "$priecinok\$($mena[$i])" -Target $kopia | Out-Null
    }
    Copy-Item "$praca\kontrola.exe" $priecinok
    & "$priecinok\kontrola.exe" version.dll | Out-Null
    Over (Test-Path "$nacitane\version.dll") 'nechránený program podstrčenú knižnicu nenačítal, skúška nič neskúša'
    Remove-Item "$nacitane\*"
    $mena.Count
}

# Knižnice, ktoré program načíta pri štarte, skúša po jednej: pri probléme povie, ktorá to je.
function Vinnici([string] $subor) {
    # Obsadený kanál zdrží skrytú časť hneď po štarte, takže sa dá pozrieť, čo má načítané.
    $kluc = NahodnyKluc
    $kanal = [IO.Pipes.NamedPipeServerStream]::new("zora-$kluc", 'InOut', 1)
    $obsadil = [IO.Pipes.NamedPipeClientStream]::new('.', "zora-$kluc", 'InOut')
    $obsadil.Connect(5000)
    $proces = Start-Process $subor "--skryta-cast $kluc" -PassThru -WindowStyle Hidden
    Start-Sleep 3
    $cesty = (Get-Process -Id $proces.Id).Modules.FileName | Where-Object { $_ -like "$env:SystemRoot\*" }
    $nacital = $cesty | ForEach-Object { Split-Path $_ -Leaf }
    Stop-Process -Id $proces.Id -Force
    $obsadil.Dispose(); $kanal.Dispose()
    Over ($nacital.Count -gt 5) "program načítal iba: $nacital"
    $zostavy = $cesty -like '*\WinSxS\*'
    Over (-not $zostavy) "zo zostáv načítal: $($zostavy -join ', ')"
    $sam = "$praca\sam-$(Get-Random)"
    New-Item -ItemType Directory $sam | Out-Null
    Copy-Item $subor "$sam\Skusany.exe"
    $vinnici = foreach ($meno in $nacital) {
        Copy-Item "$praca\podstrcena.dll" "$sam\$meno"
        $proces = Start-Process "$sam\Skusany.exe" '--skryta-cast x' -PassThru -Wait -WindowStyle Hidden
        if ($proces.ExitCode -ne 1 -or (Test-Path "$nacitane\$meno")) { $meno }
        Remove-Item "$sam\$meno"
    }
    Remove-Item "$nacitane\*"
    Over (-not $vinnici) "vedľa programu nájde: $($vinnici -join ', ')"
    $nacital.Count
}

function NicNenacitane {
    $nasli = Get-ChildItem $nacitane -Name
    Over (-not $nasli) "načítalo sa: $($nasli -join ', ')"
}

# Kanál vytvorí iný proces než ten, ktorý skrytú časť spustil. Nesmie dostať ani bajt.
function CudziKanal([string] $subor) {
    $kluc = NahodnyKluc
    $kanal = [IO.Pipes.NamedPipeServerStream]::new("zora-$kluc", 'InOut', 1, 'Byte', 'Asynchronous')
    try {
        # Čaká sa už vopred: kto sa pripojí a hneď odíde, toho by neskoršie čakanie nevidelo.
        $pripojenie = $kanal.WaitForConnectionAsync()
        $proces = Start-Process cmd.exe "/v:on /d /c start /wait `"`" `"$subor`" --skryta-cast $kluc & exit !errorlevel!" -PassThru -WindowStyle Hidden
        $null = $proces.Handle # bez toho by sa stratil kód ukončenia
        Over $pripojenie.Wait(30000) 'skrytá časť sa nepripojila, skúška nič neskúša'
        $citanie = $kanal.ReadAsync([byte[]]::new(16), 0, 16)
        Over $citanie.Wait(30000) 'skrytá časť sa neodpojila'
        Over ($citanie.Result -eq 0) 'skrytá časť cudziemu programu niečo poslala'
        Over $proces.WaitForExit(30000) 'skrytá časť neskončila'
        Over ($proces.ExitCode -eq 1) "kód $($proces.ExitCode)"
    } finally { $kanal.Dispose() }
    foreach ($zle in '--skryta-cast', '--skryta-cast ..\x', "--skryta-cast $kluc", "--skryta-cast $kluc nastav") {
        $proces = Start-Process $subor $zle -PassThru -WindowStyle Hidden
        $null = $proces.Handle
        Over $proces.WaitForExit(90000) "<$zle> neskončilo"
        Over ($proces.ExitCode -eq 1) "<$zle> skončilo s kódom $($proces.ExitCode)"
    }
}

# Vydáva sa za okno: sám spustí skrytú časť a hovorí s ňou jej rečou. Pri každej správe si poznačí,
# čo má skrytá časť načítané; naposledy pri poslednej, teda na konci jej práce.
function Rozhovor([string] $subor, [string] $ziadost) {
    $kluc = NahodnyKluc
    # Bez vyrovnávacej pamäte čaká skrytá časť pri každej správe, kým ju niekto neprečíta.
    $kanal = [IO.Pipes.NamedPipeServerStream]::new("zora-$kluc", 'InOut', 1, 'Byte', 'Asynchronous', 0, 0)
    function Citaj([int] $pocet) {
        $data = [byte[]]::new($pocet)
        for ($mam = 0; $mam -lt $pocet; $mam += $citanie.Result) {
            $citanie = $kanal.ReadAsync($data, $mam, $pocet - $mam)
            Over $citanie.Wait(60000) 'skrytá časť mlčí'
            Over ($citanie.Result -gt 0) 'skrytá časť skončila predčasne'
        }
        , $data
    }
    try {
        $proces = Start-Process $subor "--skryta-cast $kluc" -PassThru -WindowStyle Hidden
        Over $kanal.WaitForConnectionAsync().Wait(30000) 'skrytá časť sa nepripojila'
        do {
            $dlzka = [BitConverter]::ToInt32((Citaj 4), 0)
            $script:nacitala = (Get-Process -Id $proces.Id).Modules.FileName
            $sprava = ([Text.Encoding]::UTF8.GetString((Citaj $dlzka)) | ConvertFrom-Json).message
            $sprava
            if ($sprava -eq 'ready') {
                $text = [Text.Encoding]::UTF8.GetBytes("{`"version`":3,`"message`":$ziadost}")
                $data = [BitConverter]::GetBytes($text.Length) + $text
                Over $kanal.WriteAsync([byte[]] $data, 0, $data.Length).Wait(30000) 'skrytá časť žiadosť neprečítala'
            }
        } until ($sprava -eq 'finished')
    } finally { $kanal.Dispose() }
}

function IbaSystemove([string] $subor) {
    $cudzie = $script:nacitala | Where-Object { $_ -notlike "$env:SystemRoot\System32\*" -and $_ -ne $subor }
    Over ($script:nacitala.Count -gt 5 -and -not $cudzie) "na konci práce má načítané: $($cudzie -join ', ')"
}

# Sieťový disk potrebuje server a heslo, má vlastnú skúšku app/tests/disk.ps1. Voľba, ktorá sa s inou
# vylučuje, sa s ňou naraz nastaviť nedá.
$katalog = 'pocitac', 'konto' | ForEach-Object { (Get-Content "$PSScriptRoot/../../../catalog/$_.json" -Raw | ConvertFrom-Json).settings } | Where-Object { $_.id -ne 'konto.sietovy-disk' -and -not $_.excludes }
$texty = @{ 'pocitac.skupina' = 'SKUPINA'; 'pocitac.nazov' = 'PC-01'; 'pocitac.nazov-disku' = 'WIN11' }
$vsetky = @{ set = @($katalog | Where-Object scope -EQ 'computer' | ForEach-Object { [ordered]@{ id = $_.id; text = $texty[$_.id] } }) } | ConvertTo-Json -Depth 4 -Compress

# ---- Zora.exe ----

if ($Zora) {
    $okno = "$praca\okno"
    New-Item -ItemType Directory $okno | Out-Null
    Copy-Item $Zora "$okno\Zora.exe"
    Skuska 'Zora.exe: cudzí program so skrytou časťou nehovorí' { CudziKanal "$okno\Zora.exe" }
    ZostavNastrahu
    Skuska 'Zora.exe: pri štarte nenačíta žiadnu knižnicu vedľa seba' { "$(Vinnici "$okno\Zora.exe") knižníc po jednej" }
    Skuska 'Zora.exe: podstrčené knižnice nenačíta a súbor sa počas behu nedá vymeniť' {
        $pocet = Nastraz $okno
        $proces = Start-Process "$okno\Zora.exe" -PassThru
        try {
            Start-Sleep 15
            Over (-not $proces.HasExited) "program sa ukončil s kódom $($proces.ExitCode)"
            Over ([bool](Get-Process msedgewebview2 -ErrorAction SilentlyContinue)) 'okno sa nenačítalo'
            NicNenacitane
            $cudzie = (Get-Process -Id $proces.Id).Modules.FileName | Where-Object { $_ -like "$okno\*" -and $_ -notlike '*\Zora.exe' }
            Over (-not $cudzie) "načítané: $cudzie"
            Set-Content "$praca\podvrh.exe" 'podvrh'
            foreach ($pokus in { Rename-Item "$okno\Zora.exe" 'Stara.exe' }, { Remove-Item "$okno\Zora.exe" -Force },
                { Copy-Item "$praca\podvrh.exe" "$okno\Zora.exe" -Force }, { Move-Item "$praca\podvrh.exe" "$okno\Zora.exe" -Force }) {
                $preslo = try { & $pokus; $true } catch { $false }
                Over (-not $preslo) "prešlo: $pokus"
            }
        } finally { Stop-Process -Id $proces.Id -Force -ErrorAction SilentlyContinue }
        "$pocet názvov"
    }
    Skuska 'Zora.exe: podvrh zostavy v priečinku .local nenačíta okno ani skrytá časť' {
        $sam = "$praca\local"
        New-Item -ItemType Directory $sam | Out-Null
        Copy-Item $Zora "$sam\Zora.exe"
        NastrazZostavu "$sam\Zora.exe"
        $proces = Start-Process "$sam\Zora.exe" '--skryta-cast x' -PassThru -Wait
        NicNenacitane
        Over ($proces.ExitCode -eq 1) "skrytá časť skončila s kódom $($proces.ExitCode)"
        $poznamka = Okienko (Start-Process "$sam\Zora.exe" -PassThru)
        NicNenacitane
        "$(Zostava); $poznamka"
    }
    Skuska 'Zora.exe: so stálymi právami správcu na ploche iného konta okno neotvorí' {
        $sam = "$praca\cudzia"
        New-Item -ItemType Directory $sam | Out-Null
        Copy-Item $Zora "$sam\Zora.exe"
        $relacia = (Get-Process -Id $PID).SessionId
        $prikaz = "-NoProfile -NonInteractive -Command `"& '$PSScriptRoot\cudzia-plocha.ps1' '$sam\Zora.exe' $relacia *> '$sam\ako.txt'`""
        $akcia = New-ScheduledTaskAction -Execute (Get-Command pwsh).Source -Argument $prikaz
        Register-ScheduledTask zora-skuska -Action $akcia -User SYSTEM -RunLevel Highest | Out-Null
        [Diagnostics.Process]::EnterDebugMode() # inak sa do procesu konta SYSTEM nedá pozrieť
        try {
            Start-ScheduledTask zora-skuska
            for ($i = 0; $i -lt 60 -and -not ($proces = Get-Process Zora -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 500 }
            Over ([bool] $proces) "program sa nespustil: $(Get-Content "$sam\ako.txt" -ErrorAction SilentlyContinue)"
            $majitel = (Get-CimInstance Win32_Process -Filter "ProcessId=$($proces.Id)" | Invoke-CimMethod -MethodName GetOwner).User
            Over ($majitel -eq 'SYSTEM' -and $proces.SessionId -eq $relacia) "beží pod $majitel v relácii $($proces.SessionId)"
            Okienko $proces
        } finally {
            Get-Process Zora -ErrorAction SilentlyContinue | Stop-Process -Force
            [Diagnostics.Process]::LeaveDebugMode()
            Unregister-ScheduledTask zora-skuska -Confirm:$false
        }
    }
    Skuska 'Zora.exe: skrytá časť má na konci práce iba knižnice zo System32' {
        $spravy = Rozhovor "$okno\Zora.exe" $vsetky
        Over (($spravy | Where-Object set).Count -eq @($katalog | Where-Object scope -EQ 'computer').Count) "správy: $($spravy | ConvertTo-Json -Depth 9 -Compress)"
        IbaSystemove "$okno\Zora.exe"
        "$($script:nacitala.Count) modulov"
    }
    Skuska 'Zora.exe: ako správca nenačíta prehliadač, ktorý určilo konto' {
        # Pravý prehliadač na ceste, ktorú určí konto. Mohol by tam byť hocijaký iný.
        $prehliadac = "$praca\prehliadac"
        $pravy = Split-Path (Get-ChildItem "${env:ProgramFiles(x86)}\Microsoft\EdgeWebView\Application\*\EBWebView" | Select-Object -Last 1).FullName
        New-Item -ItemType Junction $prehliadac -Target $pravy | Out-Null
        New-Item -ItemType Directory "$praca\cista" | Out-Null
        Copy-Item $Zora "$praca\cista\Zora.exe"
        SPremennymi @{ WEBVIEW2_BROWSER_EXECUTABLE_FOLDER = $prehliadac } {
            param($nastav)
            foreach ($ako in '', '-Verb RunAs') {
                $text = AkoKonto (Prihlaseny) "whoami /groups; $nastav; Start-Process '$praca\cista\Zora.exe' $ako; Start-Sleep 10"
                Over ($text -match 'S-1-16-8192') 'okno nebeží so strednou úrovňou'
                $proces = Get-Process Zora
                $prehliadace = $proces.Modules.FileName -like '*\EmbeddedBrowserWebView.dll'
                if ($ako) {
                    Over (-not $prehliadace) "prehliadač sa načítal s právami správcu: $prehliadace"
                    Okienko $proces
                } else {
                    # Bez práv správcu sa odtiaľ načítať má; dokazuje to, že by ho skúška videla.
                    "bez práv správcu: $(if ($prehliadace) { $prehliadace } else { "NEOVERENÉ, nenačítal sa; modulov $($proces.Modules.Count)" })"
                    $proces | Stop-Process -Force
                    Start-Sleep 2
                    # Okienko s chybou by prežilo aj program a zmiatlo by ďalší pokus.
                    $zvysok = [Zora.Okna]::FindWindowW([NullString]::Value, 'ZORA')
                    if ($zvysok -ne [IntPtr]::Zero) {
                        'ukázal chybu štartu'
                        $null = [Zora.Okna]::PostMessageW($zvysok, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
                        Start-Sleep 2
                    }
                }
            }
        }
    }
}

# ---- zora-cli ----

if ($Cli) {
    Copy-Item $Cli "$program\zora-cli.exe"
    # rovnaký manifest ako Zora.exe, inak by sa knižnice zo zostáv správali inak
    Copy-Item $manifest "$program\zora-cli.exe.manifest"
    $bezny = NoveHeslo zora-skuska -nove

    tzutil /s 'Pacific Standard Time'
    $povodne = Stav
    $povodneNazvy = Nazvy
    $volby = 'pocitac.casove-pasmo', 'pocitac.pomoc-na-dialku', 'konto.pripony-suborov'
    $politika = Get-ItemProperty $uac
    $dobre.Add("stroj: EnableLUA $($politika.EnableLUA), správca $($politika.ConsentPromptBehaviorAdmin), bežné konto $($politika.ConsentPromptBehaviorUser); $povodne")

    $druhe = NoveHeslo zora-skuska2 -nove

    Skuska 'cudzí program so skrytou časťou nehovorí' { CudziKanal "$program\zora-cli.exe" }

    Skuska 'bežné konto miesto na záznamy vopred nepripraví ani nezablokuje' {
        $von = AkoBezny @"
            New-Item -ItemType Directory '$env:ProgramData\Zora' | Out-Null
            foreach (`$kluc in 'SOFTWARE\Zora', 'SOFTWARE\Zora\9999999999999') {
                try { [Microsoft.Win32.Registry]::LocalMachine.CreateSubKey(`$kluc).Name } catch { 'odmietnute' }
            }
"@
        Over ([regex]::Matches($von, 'odmietnute').Count -eq 2 -and -not (Test-Path $zaznamy)) $von
        Over (Test-Path "$env:ProgramData\Zora") "priečinok sa nepodarilo nastražiť: $von"
    }
    Skuska 'bez --naozaj sa nič nezmení' {
        AkoSpravca ukaz | Out-Null
        AkoSpravca (@('nastav') + $volby) | Out-Null
        Over ((Stav) -eq $povodne) "stav je $(Stav)"
        Over (-not (Test-Path $zaznamy)) 'vzniklo miesto na záznamy'
    }
    Skuska 'ako správca: počítač sa nastaví, konto sa vynechá s vysvetlením' {
        $text = AkoSpravca (@('nastav') + $volby + '--naozaj')
        Obsahuje $text 'zmenené a overené'
        Obsahuje $text 'dvojklikom'
        $cakane = $povodne -replace '^.*, skryté', 'Central Europe Standard Time, pomoc 0, skryté'
        Over ((Stav) -eq $cakane) "stav je $(Stav): $text"
        $beh = @(Zaznamy)
        Over ($beh.Count -eq 1 -and $beh[0].GetValueKind('Zaznam') -eq 'String') "záznamy: $beh"
        Over (($beh[0].GetValue('Zaznam') | ConvertFrom-Json).entries.Count -eq 2) $beh[0].GetValue('Zaznam')
        Over (-not (Get-ChildItem "$env:ProgramData\Zora")) 'v podstrčenom priečinku niečo pribudlo'
    }
    Skuska 'bežné konto záznam prečíta, ale nezmení nič' {
        $beh = "SOFTWARE\Zora\$((Zaznamy).PSChildName)"
        $pred = (Get-ItemProperty "HKLM:\$beh").Zaznam
        $von = AkoBezny @"
            'precitane ' + (Get-ItemProperty 'HKLM:\$beh').Zaznam.Length
            `$hklm = [Microsoft.Win32.Registry]::LocalMachine
            `$pokusy = { `$hklm.CreateSubKey('SOFTWARE\Zora\9999999999999') }, { `$hklm.OpenSubKey('$beh', `$true) }, { `$hklm.OpenSubKey('SOFTWARE\Zora', `$true) },
                { `$hklm.DeleteSubKey('$beh') }, { `$hklm.DeleteSubKeyTree('SOFTWARE\Zora') }, { Rename-Item 'HKLM:\$beh' '1' -ErrorAction Stop },
                { `$hklm.OpenSubKey('$beh', 'ReadWriteSubTree', 'ChangePermissions') }, { `$hklm.OpenSubKey('$beh', 'ReadWriteSubTree', 'TakeOwnership') }
            foreach (`$pokus in `$pokusy) { try { `$null = & `$pokus; "PRESLO `$pokus" } catch { 'odmietnute' } }
"@
        Over ([regex]::Matches($von, 'odmietnute').Count -eq 8 -and $von -match 'precitane [1-9]' -and $von -notmatch 'PRESLO') $von
        Over ((Get-ItemProperty "HKLM:\$beh").Zaznam -eq $pred) 'záznam sa zmenil'
        '8 pokusov'
    }
    Skuska 'poškodený záznam sa odmietne s dôvodom a ostane' {
        $pred = Stav
        foreach ($zly in @('DWord', 1), @('String', '{}'), @('String', 'x'), @('ExpandString', 'x'), @('Binary', [byte[]] (1, 2))) {
            $kluc = New-Item "$zaznamy\9999999999999"
            New-ItemProperty $kluc.PSPath Zaznam -PropertyType $zly[0] -Value $zly[1] | Out-Null
            Obsahuje (AkoSpravca vrat, --naozaj) 'záznamy počítača v registri'
            Over ((Stav) -eq $pred -and (Test-Path $kluc.PSPath)) "$($zly[0]): stav je $(Stav)"
            Remove-Item $kluc.PSPath
        }
    }
    Skuska 'vrátenie: najprv iba ukáže, potom obnoví presne pôvodný stav' {
        $pred = Stav
        AkoSpravca vrat | Out-Null
        Over ((Stav) -eq $pred) 'vrátenie bez --naozaj niečo zmenilo'
        $text = AkoSpravca vrat, --naozaj
        Over ((Stav) -eq $povodne) "stav je $(Stav): $text"
        Over (-not (Zaznamy)) 'záznam ostal'
    }

    Skuska 'beh, ktorý sa vrátiť nedá, ani prázdny záznam nezakryjú skorší' {
        AkoSpravca nastav, pocitac.pomoc-na-dialku, --naozaj | Out-Null
        $skorsi = (Zaznamy).PSChildName
        # Novší beh s voľbou, ktorú táto ZORA nepozná, a záznam po skrytej časti ukončenej na začiatku.
        $neznamy = (Get-ItemProperty "$zaznamy\$skorsi").Zaznam.Replace('pocitac.pomoc-na-dialku', 'pocitac.zrusena')
        New-ItemProperty (New-Item "$zaznamy\9999999999998").PSPath Zaznam -Value $neznamy | Out-Null
        New-Item "$zaznamy\9999999999999" | Out-Null
        foreach ($pokus in 1, 2) { Obsahuje (AkoSpravca vrat, --naozaj) 'odmietnuté' }
        Over (@(Zaznamy).Count -eq 3) 'neúspešné vrátenie záznam zmazalo'
        AkoSpravca uzavri, --naozaj | Out-Null
        $ostalo = (Zaznamy).PSChildName -join ' '
        Over ($ostalo -eq "$skorsi 9999999999999") "po uzavretí ostalo: $ostalo"
        $text = AkoSpravca vrat, --naozaj
        Remove-Item "$zaznamy\9999999999999"
        Over ((Stav) -eq $povodne -and -not (Zaznamy)) "stav je $(Stav): $text"
    }

    Skuska 'bežné konto bez potvrdenia UAC nič nezmení' {
        Set-ItemProperty $uac ConsentPromptBehaviorUser 0
        try {
            $von = AkoBezny "& $program\zora-cli.exe nastav $($volby -join ' ') --naozaj; 'kod ' + `$LASTEXITCODE"
        } finally { Set-ItemProperty $uac ConsentPromptBehaviorUser $politika.ConsentPromptBehaviorUser }
        Obsahuje $von 'vynechané'
        Obsahuje $von 'kod 1'
        Over ((Stav) -eq $povodne) "stav je $(Stav): $von"
        Over (-not (Zaznamy)) 'vznikol záznam'
        ($von -split "`n" | Where-Object { $_ -match 'vynechané' } | Select-Object -Unique | ForEach-Object Trim) -join ' | '
    }

    Skuska 'otázka UAC ostane bez hesla správcu; na kanál okna sa iné bežné konto nepripojí' {
        Set-Content "$praca\caka.ps1" "[Console]::OutputEncoding = [Text.Encoding]::UTF8`n& $program\zora-cli.exe nastav pocitac.pomoc-na-dialku --naozaj *> $praca\caka.txt"
        $ine = Start-Process (Get-Command pwsh).Source -Credential $bezny -WorkingDirectory $praca -PassThru `
            -ArgumentList '-NoProfile', '-NonInteractive', '-File', "$praca\caka.ps1"
        for ($i = 0; $i -lt 60 -and -not (Get-Process consent -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 500 }
        try {
            Over ([bool](Get-Process consent -ErrorAction SilentlyContinue)) 'otázka UAC sa neukázala'
            # Kto kanál otvoriť smie a kto nie: rovnaký pokus pod kontom okna a pod iným bežným kontom.
            $kanal = [IO.Directory]::GetFiles('\\.\pipe\') -match 'zora-[0-9a-f]{64}$'
            Over (@($kanal).Count -eq 1) "kanál okna sa nenašiel: $kanal"
            $pokus = "try { `$null = [IO.FileStream]::new('$kanal', 'Open', 'Read', 'ReadWrite'); 'PRIPOJENE' } catch { `$_.Exception.GetBaseException().GetType().Name }"
            $von = AkoKonto $druhe $pokus
            Over ($von -match 'UnauthorizedAccess') "iné bežné konto: $von"
            $von = AkoBezny $pokus
            Over ($von -match 'PRIPOJENE') "konto okna sa nepripojilo, skúška nič neskúša: $von"
        } finally { taskkill /f /im consent.exe 2>&1 | Out-Null }
        Over $ine.WaitForExit(60000) 'okno po zatvorení otázky neskončilo'
        $text = Get-Content "$praca\caka.txt" -Raw
        Obsahuje $text 'vynechané'
        Over ((Stav) -eq $povodne) "stav je $(Stav): $text"
        ($text -split "`n" | Where-Object { $_ -match 'vynechané' } | ForEach-Object Trim) -join ' | '
    }

    # Stroj potvrdzuje UAC sám, bez okna. Inak je to skutočná cesta: okno so strednou úrovňou
    # požiada Windows, a ten spustí skrytú časť s vysokou.
    function Stredna([string] $vystup) {
        Over ($vystup -match 'S-1-16-8192') "okno nebeží so strednou úrovňou: $([regex]::Match($vystup, 'S-1-16-\d+').Value)"
    }
    Skuska 'cez UAC: okno bez práv pod iným kontom správcu zmení iba počítač' {
        net localgroup Administrators zora-skuska /add | Out-Null
        $text = AkoBezny "whoami /groups; & $program\zora-cli.exe nastav $($volby -join ' ') --naozaj; & $program\zora-cli.exe vrat"
        Stredna $text
        Obsahuje $text 'zmenené a overené'
        Obsahuje $text 'pod iným kontom'
        Obsahuje $text 'Pomoc na diaľku: zakázaná → rozhoduje Windows'
        Over ((tzutil /g) -eq 'Central Europe Standard Time') "stav je $(Stav): $text"
        $text = AkoBezny "& $program\zora-cli.exe vrat --naozaj"
        Over ((Stav) -eq $povodne) "stav je $(Stav): $text"
    }
    Skuska 'obyčajný dvojklik prihláseného konta: konto aj počítač, druhý beh, vrátenie' {
        $ja = Prihlaseny
        Stredna (AkoKonto $ja 'whoami /groups')
        $text = AkoKonto $ja "& $program\zora-cli.exe nastav $($volby -join ' ') --naozaj; 'kod ' + `$LASTEXITCODE"
        Over ((Stav) -eq 'Central Europe Standard Time, pomoc 0, skryté 0') "stav je $(Stav): $text"
        Obsahuje $text 'kod 0'
        Over (@(Zaznamy).Count -eq 1 -and @(Get-ChildItem "$env:LOCALAPPDATA\Zora\*.json").Count -eq 1) 'má byť jeden záznam počítača a jeden konta'
        Obsahuje (AkoKonto $ja "& $program\zora-cli.exe nastav $($volby -join ' ') --naozaj") 'vracať netreba nič'
        $text = AkoKonto $ja "& $program\zora-cli.exe vrat --naozaj"
        Over ((Stav) -eq $povodne) "stav je $(Stav): $text"
        Over (-not (Zaznamy) -and -not (Get-ChildItem "$env:LOCALAPPDATA\Zora\*.json")) 'záznam ostal'
    }

    Skuska 'názov počítača a skupina cez UAC: zmena, druhý beh a vrátenie ešte pred reštartom' {
        $prikaz = "& $program\zora-cli.exe nastav pocitac.skupina=SKUPINA pocitac.nazov=PC-01 --naozaj"
        # Iné nástroje Windows čítajú stav hneď po každom kroku, pod tým istým prihlásením.
        Copy-Item $stav "$praca\stav.ps1"
        $citaj = "'STAV ' + ((& $praca\stav.ps1 -Nazvy) -join '; ')"
        $text = AkoKonto (Prihlaseny) "$prikaz; $citaj; $prikaz; $citaj; & $program\zora-cli.exe vrat --naozaj; $citaj"
        $stavy = @([regex]::Matches($text, '(?m)^STAV (.*?)\r?$') | ForEach-Object { $_.Groups[1].Value })
        Over ($stavy.Count -eq 3) $text
        $cakane = $povodneNazvy -replace '(nazov novy \w+ = String )[^;]*', '${1}PC-01' -replace 'skupina = .*', 'skupina = SKUPINA'
        Over ($stavy[0] -eq $cakane -and $stavy[1] -eq $cakane) "po nastavení: $($stavy[0..1] -join ' | '): $text"
        Obsahuje $text 'čaká na reštart, zatiaľ platí'
        Obsahuje $text 'vracať netreba nič'
        Over ($stavy[2] -eq $povodneNazvy -and (Nazvy) -eq $povodneNazvy) "po vrátení: $($stavy[2])"
        Over (-not (Zaznamy)) 'záznam ostal'
    }
    Skuska 'ikony, zvuky a zvuk pri spustení cez UAC: zmena, druhý beh, podvrhnutý záznam a presné vrátenie' {
        $prikaz = "& $program\zora-cli.exe nastav konto.ikony-na-ploche konto.bez-zvukov pocitac.bez-zvuku-pri-spusteni --naozaj"
        $vsetko = { (& pwsh -NoProfile -File $stav) -join "`n" }
        Restart-Service RemoteRegistry # po desiatich minútach nečinnosti sa zastaví sama
        $pred = & $vsetko
        $text = AkoKonto (Prihlaseny) $prikaz
        $po = & $vsetko
        foreach ($riadok in 'ikony\NewStartPanel [{645FF040-5081-101B-9F08-00AA002F954E}] = DWord 0', 'zvuky\Schemes [] = String .None', 'zvuk pri spusteni = DWord 1') {
            Over $po.Contains($riadok) "neplatí ${riadok}: $text"
        }
        Obsahuje $text 'zvuky Windows: '
        Over ([regex]::Matches($text, 'zvuky Windows: ').Count -eq 1) "zvuky majú mať jeden riadok: $text"
        Obsahuje (AkoKonto (Prihlaseny) $prikaz) 'vracať netreba nič'
        # Záznam konta môže zmeniť ktorýkoľvek jeho program. Názov, ktorý by ukázal na iný kľúč, neprejde.
        $zaznam = Get-ChildItem "$env:LOCALAPPDATA\Zora\*.json" | Sort-Object Name | Select-Object -Last 1
        $pravy = [IO.File]::ReadAllText($zaznam.FullName)
        Obsahuje $pravy '"SystemHand"'
        [IO.File]::WriteAllText($zaznam.FullName, $pravy.Replace('"SystemHand"', '"..\\..\\SystemHand"'))
        $text = AkoKonto (Prihlaseny) "& $program\zora-cli.exe vrat --naozaj"
        Obsahuje $text 'odmietnuté: hodnota v zázname nie je prípustná'
        $zvuky = { param($stav) ($stav -split "`n" -match '^zvuky') -join "`n" }
        Over ((& $zvuky (& $vsetko)) -eq (& $zvuky $po)) "podvrhnutý záznam zmenil zvuky: $text"
        [IO.File]::WriteAllText($zaznam.FullName, $pravy)
        $text = AkoKonto (Prihlaseny) "& $program\zora-cli.exe vrat --naozaj"
        $teraz = & $vsetko
        $rozdiel = Compare-Object ($pred -split "`n") ($teraz -split "`n") | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }
        Over (-not $rozdiel) "po vrátení: $($rozdiel -join '; '): $text"
        Over (-not (Zaznamy) -and -not (Get-ChildItem "$env:LOCALAPPDATA\Zora\*.json")) 'záznam ostal'
        "$(($pred -split "`n" -match '^(ikony|zvuky)').Count) riadkov registra konta"
    }
    Skuska 'celý katalóg naraz: nastavenie, nezávislé overenie, druhý beh a presné vrátenie' {
        $prikaz = "& $program\zora-cli.exe nastav $(($katalog.id | ForEach-Object { if ($texty[$_]) { "$_=$($texty[$_])" } else { $_ } }) -join ' ') --naozaj"
        $vsetko = { @(& pwsh -NoProfile -File $stav) }
        Restart-Service RemoteRegistry
        $pred = & $vsetko
        $text = AkoKonto (Prihlaseny) $prikaz
        $po = & $vsetko
        $ciel = @(& pwsh -NoProfile -File $stav -Ciel | Where-Object { $_ -match '^(katalog|pozadie) ' }) + 'disk = WIN11', 'lepkave = String 506', 'skupina = SKUPINA'
        $chyba = $ciel | Where-Object { $_ -notin $po -and $_.Replace('Disabled Stopped', 'nie je') -notin $po }
        Over ($ciel.Count -gt 40 -and -not $chyba) "neplatí $($chyba -join '; '): $text"
        Obsahuje (AkoKonto (Prihlaseny) $prikaz) 'vracať netreba nič'
        Over (-not (Compare-Object $po (& $vsetko))) 'druhý beh niečo zmenil'
        $text = AkoKonto (Prihlaseny) "& $program\zora-cli.exe vrat --naozaj"
        $rozdiel = Compare-Object $pred (& $vsetko) | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }
        Over (-not $rozdiel) "po vrátení: $($rozdiel -join '; '): $text"
        Over (-not (Zaznamy) -and -not (Get-ChildItem "$env:LOCALAPPDATA\Zora\*.json")) 'záznam ostal'
        "$($katalog.Count) volieb, overených riadkov $($ciel.Count), porovnaných $($pred.Count)"
    }
    Skuska 'programy po štarte na piatich miestach cez UAC: vypnutie, druhý beh, presné vrátenie; ochranu nevypne nikto' {
        $programy = { @(& pwsh -NoProfile -File "$PSScriptRoot/../../zora-win/src/tests/programy.ps1" @args) }
        & $programy '-Vytvor' | Out-Null
        try {
            $moje = 'konto.run:ZoraSkuska\konto žltá', 'konto.priecinok:ZoraSkuska konto.lnk', 'pocitac.run:ZoraSkuska\..\počítač', 'pocitac.run32:ZoraSkuska 32', 'pocitac.priecinok:ZoraSkuska výber.lnk'
            $prikaz = "& $program\zora-cli.exe nastav $(($moje | ForEach-Object { "'$_'" }) -join ' ') --naozaj; 'kod ' + `$LASTEXITCODE"
            $pred = & $programy
            Over (@($pred -match '\[ZoraSkuska').Count -eq 5) "skúšobné položky nevznikli: $($pred -join '; ')"
            $text = AkoKonto (Prihlaseny) $prikaz
            $po = & $programy
            $nove = @($po | Where-Object { $_ -notin $pred })
            Over ($nove.Count -eq 5 -and -not ($nove -notmatch '\\StartupApproved\\\w+ \[ZoraSkuska.*\] = Binary 3 0 0 0 (\d+ ){7}\d+$') -and -not ($pred | Where-Object { $_ -notin $po })) "po vypnutí: $($nove -join '; '): $text"
            Obsahuje $text 'spustenie po prihlásení: zapnuté → vypnuté'
            Obsahuje $text 'kod 0'
            Obsahuje (AkoKonto (Prihlaseny) $prikaz) 'vracať netreba nič'
            Over (-not (Compare-Object $po (& $programy))) 'druhý beh niečo zmenil'
            # Podvrhnutá žiadosť: ochrana, neznámy program, program konta. S poslednými sa nevykoná ani zvyšok.
            $hklm = { @(& $programy) -match '^HKLM' }
            $predtym = & $hklm
            Over ([bool] ($predtym -match '\\Run \[SecurityHealth\] ')) 'tento stroj Zabezpečenie Windows pri štarte nemá, skúška nič neskúša'
            $ochrana = foreach ($id in 'pocitac.run:SecurityHealth', 'pocitac.run:securityhealth', 'pocitac.run32:SecurityHealth', 'pocitac.run:Nie je tu') {
                $odpoved = Rozhovor "$program\zora-cli.exe" "{`"set`":[{`"id`":`"$id`",`"text`":null}]}" | Where-Object set
                Over ([bool] $odpoved.set.report.'not-applicable') "$id prešlo: $($odpoved | ConvertTo-Json -Depth 9 -Compress)"
                $odpoved.set.report.'not-applicable'
            }
            foreach ($id in 'konto.run:ZoraSkuska\\konto žltá', 'pocitac.run:', 'pocitac.runonce:X', 'HKLM\\Run:X') {
                $odpoved = try { Rozhovor "$program\zora-cli.exe" "{`"set`":[{`"id`":`"pocitac.pomoc-na-dialku`",`"text`":null},{`"id`":`"$id`",`"text`":null}]}" | Out-String } catch { "$_" }
                Over ($odpoved -match 'skončila predčasne') "$id prešlo: $odpoved"
            }
            Over (-not (Compare-Object $predtym (& $hklm)) -and (Stav) -eq $povodne) "podvrhnutá žiadosť niečo zmenila: $(Stav)"
            $text = AkoKonto (Prihlaseny) "& $program\zora-cli.exe nastav pocitac.run:SecurityHealth --naozaj"
            Obsahuje $text 'netýka sa: chráni počítač'
            $text = AkoKonto (Prihlaseny) "& $program\zora-cli.exe vrat --naozaj"
            $rozdiel = Compare-Object $pred (& $programy) | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }
            Over (-not $rozdiel -and -not (Zaznamy)) "po vrátení: $($rozdiel -join '; '): $text"
            "podvrhnuté žiadosti: $(($ochrana | Select-Object -Unique) -join ' | ')"
        } finally { & $programy '-Zmaz' | Out-Null }
    }
    Skuska 'skrytá časť zlý, chýbajúci ani cudzí text neprijme a nezmení nič' {
        $skupina = (Get-CimInstance Win32_ComputerSystem).Workgroup
        $zle = '"pocitac.nazov","text":"PC 01"', '"pocitac.nazov","text":null', '"pocitac.nazov","text":"1234567890123456"', '"pocitac.pomoc-na-dialku","text":"PC-01"',
            '"pocitac.nazov-disku","text":"C:"', '"pocitac.nazov-disku","text":"a\u202eb"', "`"pocitac.nazov`",`"text`":`"$skupina`"", "`"pocitac.skupina`",`"text`":`"$env:COMPUTERNAME`""
        foreach ($text in $zle) {
            $odpoved = try { Rozhovor "$program\zora-cli.exe" "{`"set`":[{`"id`":`"pocitac.edge-na-pozadi`",`"text`":null},{`"id`":$text}]}" | Out-String } catch { "$_" }
            Over ($odpoved -match 'skončila predčasne') "$text prešlo: $odpoved"
        }
        Over ((Nazvy) -eq $povodneNazvy -and (Stav) -eq $povodne -and -not (Zaznamy)) "stav je $(Nazvy)"
        "$($zle.Count) žiadostí"
    }

    Skuska 'dve voľby, ktoré sa vylučujú, skrytá časť odmietne a nezmení nič' {
        Restart-Service RemoteRegistry
        $pred = @(& pwsh -NoProfile -File $stav)
        $dvojica = 'pocitac.obrazovka-spanok', 'pocitac.spanok-v-sieti'
        foreach ($poradie in $dvojica, $dvojica[1, 0]) {
            $ziadost = '{"set":[' + (($poradie | ForEach-Object { "{`"id`":`"$_`",`"text`":null}" }) -join ',') + ']}'
            $odpoved = try { Rozhovor "$program\zora-cli.exe" $ziadost | Out-String } catch { "$_" }
            Over ($odpoved -match 'skončila predčasne') "prešlo $($poradie -join ' a '): $odpoved"
        }
        Obsahuje (AkoSpravca (@('nastav') + $dvojica + '--naozaj')) 'vylučujú'
        Over (-not (Compare-Object $pred @(& pwsh -NoProfile -File $stav)) -and -not (Zaznamy)) 'niečo sa zmenilo'
        $text = AkoSpravca 'nastav', 'pocitac.spanok-v-sieti', '--naozaj'
        $spanok = @(& pwsh -NoProfile -File $stav) -match '^siet 29f6c1db '
        Over ($spanok -and -not ($spanok -notmatch '= 3600$')) "spánok v sieti: $($spanok -join '; '): $text"
        $text = AkoSpravca 'vrat', '--naozaj'
        Over (-not (Compare-Object $pred @(& pwsh -NoProfile -File $stav))) "po vrátení: $text"
        "samotný spánok v sieti nastavený na $($spanok.Count) plánoch a vrátený"
    }

    ZostavNastrahu
    Skuska 'podvrh zostavy v priečinku .local nenačíta okno ani skrytá časť' {
        $sam = "$praca\local"
        New-Item -ItemType Directory $sam | Out-Null
        Copy-Item $Cli "$sam\zora-cli.exe"
        Copy-Item $manifest "$sam\zora-cli.exe.manifest"
        NastrazZostavu "$sam\zora-cli.exe"
        $text = & "$sam\zora-cli.exe" nastav pocitac.pomoc-na-dialku --naozaj 2>&1 | Out-String
        NicNenacitane
        Over ((Stav) -eq $povodne) "stav je $(Stav): $text"
        Obsahuje $text '.local'
        & "$sam\zora-cli.exe" --skryta-cast x
        Over ($LASTEXITCODE -eq 1) "skrytá časť skončila s kódom $LASTEXITCODE"
        "$(Zostava)"
    }
    Skuska 'premenné prostredia konta na skrytej časti nič nezmenia' {
        $falosne = "$praca\falosne"
        New-Item -ItemType Directory "$falosne\ProgramData", "$falosne\Temp", "$falosne\Windows\System32" | Out-Null
        $null = Nastraz "$falosne\Windows\System32"
        $premenne = [ordered]@{
            ProgramData = "$falosne\ProgramData"; SystemDrive = $falosne; windir = "$falosne\Windows"
            TEMP = "$falosne\Temp"; TMP = "$falosne\Temp"; PATH = "$falosne\Windows\System32"
        }
        Set-Content "$praca\kde.ps1" "[Environment]::GetFolderPath('CommonApplicationData'), `$env:ProgramData, `$env:SystemDrive, `$env:windir, `$env:TEMP -join ' | ' | Set-Content $praca\kde.txt"
        SPremennymi $premenne {
            param($nastav)
            $pwsh = (Get-Command pwsh).Source
            $null = AkoKonto (Prihlaseny) "$nastav; Start-Process '$pwsh' -Verb RunAs -Wait -ArgumentList '-NoProfile', '-File', '$praca\kde.ps1'"
            Remove-Item "$falosne\ProgramData\*", "$falosne\Temp\*" -Recurse -Force
            $text = AkoKonto (Prihlaseny) "$nastav; & $program\zora-cli.exe nastav $($volby -join ' ') --naozaj"
            $dobre.Add("priečinok ProgramData a premenné, ako ich vidí program s právami správcu: $(Get-Content "$praca\kde.txt" -ErrorAction SilentlyContinue)")
            Over ((Stav) -eq 'Central Europe Standard Time, pomoc 0, skryté 0') "stav je $(Stav): $text"
            $text = AkoKonto (Prihlaseny) "$nastav; & $program\zora-cli.exe vrat --naozaj"
            Over ((Stav) -eq $povodne) "stav je $(Stav): $text"
            Over (-not (Zaznamy)) 'záznam ostal'
            # Okno tam píše so svojimi právami (vyrovnávacia pamäť Windows). Čo zapíše program s právami
            # správcu, patrí skupine Administrators, a to by konto vedelo presmerovať inam.
            $vsetko = Get-ChildItem "$falosne\ProgramData", "$falosne\Temp" -Recurse -Force
            $navyse = $vsetko | Where-Object { (Get-Acl $_.FullName).Owner -ne "$env:COMPUTERNAME\$env:USERNAME" }
            Over (-not $navyse) "s právami správcu tam vzniklo: $($navyse.FullName -join ', ')"
            NicNenacitane
            "súborov od okna $(@($vsetko).Count), od skrytej časti 0"
        }
    }
    Skuska 'skrytá časť má na konci práce so všetkými voľbami iba knižnice zo System32' {
        $spravy = Rozhovor "$program\zora-cli.exe" $vsetky
        Over (($spravy | Where-Object { $_.set.report.changed }).Count -ge 20) "správy: $($spravy | ConvertTo-Json -Depth 9 -Compress)"
        IbaSystemove "$program\zora-cli.exe"
        $nastavilo = $script:nacitala.Count
        $null = Rozhovor "$program\zora-cli.exe" "{`"undo`":{`"record`":$((Zaznamy).PSChildName),`"close`":false}}"
        IbaSystemove "$program\zora-cli.exe"
        Over ((Stav) -eq $povodne -and (Nazvy) -eq $povodneNazvy -and -not (Zaznamy)) "stav je $(Stav), $(Nazvy)"
        "$nastavilo modulov"
    }
    Skuska 'pri štarte sa nenačíta žiadna knižnica vedľa programu' { "$(Vinnici "$program\zora-cli.exe") knižníc po jednej" }
    Skuska 'podstrčené knižnice nenačíta okno ani skrytá časť' {
        $pocet = Nastraz $program
        $text = AkoSpravca nastav, pocitac.pomoc-na-dialku, --naozaj
        Obsahuje $text 'zmenené a overené'
        $text = AkoSpravca vrat, --naozaj
        Obsahuje $text 'vrátené a overené'
        NicNenacitane
        "$pocet názvov"
    }

    Skuska 'USB kľúč (exFAT): program funguje a na priečinok upozorní' {
        $usb = 'U:'
        "create vdisk file=$praca\kluc.vhd maximum=64`nattach vdisk`ncreate partition primary`nformat fs=exfat quick`nassign letter=$($usb[0])" | diskpart | Out-Null
        try {
            Copy-Item $Cli "$usb\zora-cli.exe"
            $text = & "$usb\zora-cli.exe" nastav pocitac.pomoc-na-dialku --naozaj 2>&1 | Out-String
            Obsahuje $text 'zmenené a overené'
            Obsahuje $text 'Upozornenie: súbory v priečinku programu'
            Obsahuje (& "$usb\zora-cli.exe" vrat --naozaj 2>&1 | Out-String) 'vrátené a overené'
            Over ((Stav) -eq $povodne) "stav je $(Stav)"
        } finally { "select vdisk file=$praca\kluc.vhd`ndetach vdisk" | diskpart | Out-Null }
    }
    net user zora-skuska /delete | Out-Null
    # Keby niektorá skúška zlyhala uprostred, stroj nesmie ostať premenovaný.
    if ((Nazvy) -ne $povodneNazvy) {
        $chyby.Add("názvy ostali zmenené: $(Nazvy)")
        Rename-Computer ([Net.Dns]::GetHostName()) -Force -WarningAction SilentlyContinue
        $skupina = [regex]::Match($povodneNazvy, 'skupina = (.*)').Groups[1].Value
        $null = Get-CimInstance Win32_ComputerSystem | Invoke-CimMethod -MethodName JoinDomainOrWorkgroup -Arguments @{ Name = $skupina; FJoinOptions = [uint32] 0 }
    }
}

function Sprava([string] $druh, [string] $nazov, $riadky) {
    $text = ($riadky -join "`n").Replace('%', '%25').Replace("`r", '').Replace("`n", '%0A')
    Write-Output "::$druh title=${nazov}::$text"
}
# 1 vždy rovnaké, 2 zvýšené cez UAC
Add-Type -Namespace Zora -Name Token -MemberDefinition '[DllImport("advapi32.dll")] public static extern bool GetTokenInformation(IntPtr token, int druh, out int udaj, int dlzka, out int treba);'
$druh = $treba = 0
$null = [Zora.Token]::GetTokenInformation([Security.Principal.WindowsIdentity]::GetCurrent().Token, 18, [ref] $druh, 4, [ref] $treba)
$dobre.Add("druh práv tohto stroja: $druh")
if ($dobre.Count) { Sprava notice "Skrytá časť: prešlo $($dobre.Count)" $dobre }
if ($chyby.Count) {
    Sprava error "Skrytá časť: neprešlo $($chyby.Count)" $chyby
    exit 1
}
exit 0

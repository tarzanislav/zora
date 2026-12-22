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
$zaznamy = "$env:ProgramData\Zora"
$pomoc = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows NT\Terminal Services'
$pripony = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced'
$uac = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System'
$dobre = [Collections.Generic.List[string]]::new()
$chyby = [Collections.Generic.List[string]]::new()
New-Item -ItemType Directory $praca, $program, $nacitane, "$praca\ciel" | Out-Null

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
    Over $text.Contains($cast) "chýba „$cast“ vo výstupe: $($text.Trim())"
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

function Stav {
    $p = (Get-ItemProperty $pomoc -ErrorAction SilentlyContinue).fAllowToGetHelp
    "$(tzutil /g), pomoc $p, skryté $((Get-ItemProperty $pripony).HideFileExt)"
}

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

# Názov zostavy s comctl32 na tomto stroji a dôkaz, že ju priečinok „<program>.local“ podvrhne
# programu s rovnakým manifestom, aký má Zora.exe.
function Zostava {
    if (-not $script:zostava) {
        $sam = "$praca\zostava"
        New-Item -ItemType Directory $sam | Out-Null
        Copy-Item "$praca\kontrola.exe" $sam
        Copy-Item "$PSScriptRoot/../../../app/zora.manifest" "$sam\kontrola.exe.manifest"
        $prava = & "$sam\kontrola.exe" comctl32.dll
        Over ($prava -like "$env:SystemRoot\WinSxS\*") "comctl32 je z $prava"
        $meno = Split-Path (Split-Path $prava) -Leaf
        New-Item -ItemType Directory "$sam\kontrola.exe.local\$meno" | Out-Null
        Copy-Item "$praca\podstrcena.dll" "$sam\kontrola.exe.local\$meno\comctl32.dll"
        $podvrh = & "$sam\kontrola.exe" comctl32.dll
        Over (Test-Path "$nacitane\comctl32.dll") "nechránený program podvrh nenačítal, comctl32 je z $podvrh"
        Remove-Item "$nacitane\*"
        $script:zostava = $meno
    }
    $script:zostava
}

# Nastraží vedľa programu podvrh zostavy.
function NastrazZostavu([string] $subor) {
    $priecinok = "$subor.local\$(Zostava)"
    New-Item -ItemType Directory $priecinok | Out-Null
    Copy-Item "$praca\podstrcena.dll" "$priecinok\comctl32.dll"
}

function ZostavNastrahu {
    Add-Type -Namespace Zora -Name Chyby -MemberDefinition '[DllImport("kernel32.dll")] public static extern uint SetErrorMode(uint mode);'
    $null = [Zora.Chyby]::SetErrorMode(1) # chyba pri štarte je kód ukončenia, nie okno s hlásením
    if (-not (Test-Path "$praca\podstrcena.dll")) {
        $zdroj = "$PSScriptRoot/../../zora-win/src/tests/podstrcena.rs"
        $env:ZORA_NACITANE = $nacitane
        rustc --edition 2024 -A unexpected_cfgs --crate-type cdylib -C target-feature=+crt-static -o "$praca\podstrcena.dll" $zdroj
        rustc --edition 2024 -A unexpected_cfgs --cfg kontrola -C target-feature=+crt-static -o "$praca\kontrola.exe" $zdroj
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
    $kluc = -join (1..64 | ForEach-Object { '{0:x}' -f (Get-Random -Maximum 16) })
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

# Cudzí program vytvorí kanál a sám spustí skrytú časť. Nesmie dostať ani bajt.
function CudziKanal([string] $subor) {
    $kluc = -join (1..64 | ForEach-Object { '{0:x}' -f (Get-Random -Maximum 16) })
    $kanal = [IO.Pipes.NamedPipeServerStream]::new("zora-$kluc", 'InOut', 1, 'Byte', 'Asynchronous')
    try {
        $proces = Start-Process $subor "--skryta-cast $kluc" -PassThru -WindowStyle Hidden
        $null = $proces.Handle # bez toho by sa stratil kód ukončenia
        Over $kanal.WaitForConnectionAsync().Wait(30000) 'skrytá časť sa nepripojila, skúška nič neskúša'
        $citanie = $kanal.ReadAsync([byte[]]::new(16), 0, 16)
        Over $citanie.Wait(30000) 'skrytá časť sa neodpojila'
        Over ($citanie.Result -eq 0) 'skrytá časť cudziemu programu niečo poslala'
        Over $proces.WaitForExit(30000) 'skrytá časť neskončila'
        Over ($proces.ExitCode -eq 1) "kód $($proces.ExitCode)"
    } finally { $kanal.Dispose() }
    foreach ($zle in '--skryta-cast', '--skryta-cast ..\x', "--skryta-cast $kluc", "--skryta-cast $kluc nastav") {
        $proces = Start-Process $subor $zle -PassThru -WindowStyle Hidden
        $null = $proces.Handle
        Over $proces.WaitForExit(90000) "„$zle“ neskončilo"
        Over ($proces.ExitCode -eq 1) "„$zle“ skončilo s kódom $($proces.ExitCode)"
    }
}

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
        $proces = Start-Process "$sam\Zora.exe" -PassThru
        Start-Sleep 10
        Stop-Process -Id $proces.Id -Force -ErrorAction SilentlyContinue
        NicNenacitane
        Over (-not (Get-Process msedgewebview2 -ErrorAction SilentlyContinue)) 'okno sa otvorilo'
        "$(Zostava)"
    }
    Skuska 'Zora.exe: ako správca nenačíta prehliadač, ktorý určilo konto' {
        $prehliadac = "$praca\prehliadac"
        $druh = @{ AMD64 = 'x64'; ARM64 = 'arm64' }[$env:PROCESSOR_ARCHITECTURE]
        New-Item -ItemType Directory "$prehliadac\EBWebView\$druh" | Out-Null
        Copy-Item "$praca\podstrcena.dll" "$prehliadac\EBWebView\$druh\EmbeddedBrowserWebView.dll"
        SPremennymi @{ WEBVIEW2_BROWSER_EXECUTABLE_FOLDER = $prehliadac } {
            param($nastav)
            foreach ($ako in '', '-Verb RunAs') {
                $text = AkoKonto (Prihlaseny) "whoami /groups; $nastav; Start-Process '$okno\Zora.exe' $ako; Start-Sleep 10"
                $modul = Test-Path "$nacitane\EmbeddedBrowserWebView.dll"
                Remove-Item "$nacitane\*"
                $bezi = Get-Process Zora -ErrorAction SilentlyContinue
                $bezi | Stop-Process -Force
                if ($ako) {
                    Over (-not $modul) 'podvrh sa načítal s právami správcu'
                    Over ([bool]$bezi) 'program nič neukázal'
                } else {
                    Over ($text -match 'S-1-16-8192') 'okno nebeží so strednou úrovňou'
                    Over $modul 'podvrh sa nenačítal ani bez práv správcu, skúška nič neskúša'
                }
            }
        }
    }
}

# ---- zora-cli ----

if ($Cli) {
    Copy-Item $Cli "$program\zora-cli.exe"
    $bezny = NoveHeslo zora-skuska -nove

    tzutil /s 'Pacific Standard Time'
    $povodne = Stav
    $volby = 'pocitac.casove-pasmo', 'pocitac.pomoc-na-dialku', 'konto.pripony-suborov'
    $politika = Get-ItemProperty $uac
    $dobre.Add("stroj: EnableLUA $($politika.EnableLUA), správca $($politika.ConsentPromptBehaviorAdmin), bežné konto $($politika.ConsentPromptBehaviorUser); $povodne")

    $druhe = NoveHeslo zora-skuska2 -nove

    Skuska 'cudzí program so skrytou časťou nehovorí' { CudziKanal "$program\zora-cli.exe" }

    # Priečinok na záznamy je podozrivý: voľba sa nevykoná a povie sa prečo.
    function Podozrive([string] $preco) {
        $text = AkoSpravca nastav, pocitac.pomoc-na-dialku, --naozaj
        Obsahuje $text 'nemožno veriť'
        Obsahuje $text $preco
        Over ((Stav) -eq $povodne) "stav sa zmenil: $(Stav)"
        Over (-not (Get-ChildItem $zaznamy, "$praca\ciel" -Force)) 'v podozrivom priečinku niečo pribudlo'
    }
    Skuska 'priečinok na záznamy vopred vytvorený bežným kontom je odmietnutý' {
        $von = AkoBezny "New-Item -ItemType Directory $zaznamy"
        Over ((Get-Acl $zaznamy).Owner -like '*\zora-skuska') "nepodarilo sa nastražiť: $von"
        Podozrive 'bežné konto'
    }
    Skuska 'priečinok s cudzím vlastníkom a správnymi právami je odmietnutý' {
        icacls $zaznamy /inheritance:r /grant '*S-1-5-32-544:(OI)(CI)F' '*S-1-5-18:(OI)(CI)F' | Out-Null
        Podozrive 'bežné konto'
    }
    Remove-Item $zaznamy -Recurse -Force -ErrorAction SilentlyContinue
    Skuska 'priečinok ako odkaz je odmietnutý' {
        $von = AkoBezny "cmd /d /c mklink /J $zaznamy $praca\ciel"
        Over ([bool](Get-Item $zaznamy).LinkType) "nepodarilo sa nastražiť: $von"
        Podozrive 'odkaz na iné miesto'
    }
    if (Test-Path $zaznamy) { [IO.Directory]::Delete($zaznamy) }
    Skuska 'priečinok správcu, do ktorého smú zapisovať bežné kontá, je odmietnutý' {
        New-Item -ItemType Directory $zaznamy | Out-Null
        Podozrive 'bežné konto'
    }
    Remove-Item $zaznamy -Recurse -Force -ErrorAction SilentlyContinue

    Skuska 'bez --naozaj sa nič nezmení' {
        AkoSpravca ukaz | Out-Null
        AkoSpravca (@('nastav') + $volby) | Out-Null
        Over ((Stav) -eq $povodne) "stav je $(Stav)"
        Over (-not (Test-Path $zaznamy)) 'vznikol priečinok na záznamy'
    }
    Skuska 'ako správca: počítač sa nastaví, konto sa vynechá s vysvetlením' {
        $text = AkoSpravca (@('nastav') + $volby + '--naozaj')
        Obsahuje $text 'zmenené a overené'
        Obsahuje $text 'dvojklikom'
        $cakane = $povodne -replace '^.*, skryté', 'Central Europe Standard Time, pomoc 0, skryté'
        Over ((Stav) -eq $cakane) "stav je $(Stav): $text"
        $prava = (Get-Acl $zaznamy).Sddl
        $casti = [regex]::Matches($prava, '\(.*?\)').Value | Sort-Object
        Over ($prava -like 'O:BAG:*D:P*') "práva: $prava"
        Over (($casti -join '') -eq '(A;OICI;0x1200a9;;;BU)(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)') "práva: $prava"
        Over (@(Get-ChildItem $zaznamy).Count -eq 1) 'má byť práve jeden záznam'
    }
    Skuska 'bežné konto záznam prečíta, ale nezmení nič' {
        $zaznam = (Get-ChildItem $zaznamy).FullName
        $odtlacok = (Get-FileHash $zaznam).Hash
        $von = AkoBezny @"
            'precitane ' + (Get-Content $zaznam -Raw).Length
            `$pokusy = {[IO.File]::WriteAllText('$zaznamy\9999999999999.json', 'x')}, {[IO.File]::AppendAllText('$zaznam', 'x')},
                {[IO.File]::Delete('$zaznam')}, {[IO.File]::Move('$zaznam', '$zaznam.x')}, {[IO.Directory]::Move('$zaznamy', '$zaznamy-2')},
                {[IO.Directory]::Delete('$zaznamy', `$true)}, {[IO.Directory]::CreateDirectory('$zaznamy\x').Name},
                {`$p = Get-Acl '$zaznam'; Set-Acl '$zaznam' `$p -ErrorAction Stop}, {cmd /d /c mklink /H '$praca\pevny.json' '$zaznam' 2>`$null; if (`$LASTEXITCODE) { throw 'x' }}
            foreach (`$pokus in `$pokusy) { try { & `$pokus; "PRESLO `$pokus" } catch { 'odmietnute' } }
"@
        Over ([regex]::Matches($von, 'odmietnute').Count -eq 9 -and $von -match 'precitane [1-9]' -and $von -notmatch 'PRESLO') $von
        Over ((Get-FileHash $zaznam).Hash -eq $odtlacok) 'záznam sa zmenil'
        '9 pokusov'
    }
    Skuska 'podvrhnutý záznam s cudzím vlastníkom sa nepoužije' {
        $podvrh = "$zaznamy\9999999999999.json"
        Copy-Item (Get-ChildItem $zaznamy).FullName $podvrh
        icacls $podvrh /setowner zora-skuska | Out-Null
        $pred = Stav
        $text = AkoSpravca vrat, --naozaj
        Remove-Item $podvrh -Force
        Obsahuje $text 'bežné konto'
        Over ((Stav) -eq $pred) "stav je $(Stav)"
    }
    Skuska 'vrátenie: najprv iba ukáže, potom obnoví presne pôvodný stav' {
        $pred = Stav
        AkoSpravca vrat | Out-Null
        Over ((Stav) -eq $pred) 'vrátenie bez --naozaj niečo zmenilo'
        $text = AkoSpravca vrat, --naozaj
        Over ((Stav) -eq $povodne) "stav je $(Stav): $text"
        Over (-not (Get-ChildItem $zaznamy)) 'záznam ostal'
    }

    Skuska 'bežné konto bez potvrdenia UAC nič nezmení' {
        Set-ItemProperty $uac ConsentPromptBehaviorUser 0
        try {
            $von = AkoBezny "& $program\zora-cli.exe nastav $($volby -join ' ') --naozaj; 'kod ' + `$LASTEXITCODE"
        } finally { Set-ItemProperty $uac ConsentPromptBehaviorUser $politika.ConsentPromptBehaviorUser }
        Obsahuje $von 'vynechané'
        Obsahuje $von 'kod 1'
        Over ((Stav) -eq $povodne) "stav je $(Stav): $von"
        Over (-not (Get-ChildItem $zaznamy)) 'vznikol záznam'
        ($von -split "`n" | Where-Object { $_ -match 'vynechané' } | Select-Object -Unique | ForEach-Object Trim) -join ' | '
    }

    Skuska 'otázka UAC ostane bez hesla správcu; správca pod iným kontom smie okno iba spoznať' {
        Add-Type -Namespace Zora -Name Proces -MemberDefinition @'
            [DllImport("kernel32.dll")] public static extern IntPtr OpenProcess(uint pravo, bool dedit, int cislo);
            [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr proces);
            [DllImport("ntdll.dll")] public static extern int RtlAdjustPrivilege(int pravo, bool zapnut, bool vlakno, out bool predtym);
'@
        Set-Content "$praca\caka.ps1" "[Console]::OutputEncoding = [Text.Encoding]::UTF8`n& $program\zora-cli.exe nastav pocitac.pomoc-na-dialku --naozaj *> $praca\caka.txt"
        $ine = Start-Process (Get-Command pwsh).Source -Credential $bezny -WorkingDirectory $praca -PassThru `
            -ArgumentList '-NoProfile', '-NonInteractive', '-File', "$praca\caka.ps1"
        for ($i = 0; $i -lt 60 -and -not (Get-Process consent -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 500 }
        $ladenie = $predtym = $true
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
            # Výsada na ladenie obchádza všetky práva a PowerShell ju má zapnutú, skrytá časť nie.
            $null = [Zora.Proces]::RtlAdjustPrivilege(20, $false, $false, [ref] $ladenie)
            # zistiť súbor, čítať údaje, čítať pamäť, ukončiť, zmeniť práva
            $smie = foreach ($pravo in 0x1000, 0x400, 0x10, 0x1, 0x40000) {
                $proces = [Zora.Proces]::OpenProcess($pravo, $false, (Get-Process zora-cli).Id)
                $proces -ne [IntPtr]::Zero
                if ($proces -ne [IntPtr]::Zero) { $null = [Zora.Proces]::CloseHandle($proces) }
            }
            Over (($smie -join ' ') -eq 'True False False False False') "práva na okno: $smie"
        } finally {
            $null = [Zora.Proces]::RtlAdjustPrivilege(20, $ladenie, $false, [ref] $predtym)
            taskkill /f /im consent.exe 2>&1 | Out-Null
        }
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
        Obsahuje $text '0 → nenastavené'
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
        Over (@(Get-ChildItem $zaznamy, "$env:LOCALAPPDATA\Zora").Count -eq 2) 'majú byť dva záznamy'
        Obsahuje (AkoKonto $ja "& $program\zora-cli.exe nastav $($volby -join ' ') --naozaj") 'vracať netreba nič'
        $text = AkoKonto $ja "& $program\zora-cli.exe vrat --naozaj"
        Over ((Stav) -eq $povodne) "stav je $(Stav): $text"
        Over (-not (Get-ChildItem $zaznamy, "$env:LOCALAPPDATA\Zora")) 'záznam ostal'
    }

    ZostavNastrahu
    Skuska 'podvrh zostavy v priečinku .local nenačíta okno ani skrytá časť' {
        $sam = "$praca\local"
        New-Item -ItemType Directory $sam | Out-Null
        Copy-Item $Cli "$sam\zora-cli.exe"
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
            $text = AkoKonto (Prihlaseny) "$nastav; Start-Process '$pwsh' -Verb RunAs -Wait -ArgumentList '-NoProfile', '-File', '$praca\kde.ps1'; & $program\zora-cli.exe nastav $($volby -join ' ') --naozaj"
            $dobre.Add("priečinok ProgramData a premenné, ako ich vidí program s právami správcu: $(Get-Content "$praca\kde.txt" -ErrorAction SilentlyContinue)")
            Over ((Stav) -eq 'Central Europe Standard Time, pomoc 0, skryté 0') "stav je $(Stav): $text"
            $navyse = Get-ChildItem "$falosne\ProgramData", "$falosne\Temp" -Recurse -Name
            $text = AkoKonto (Prihlaseny) "$nastav; & $program\zora-cli.exe vrat --naozaj"
            Over ((Stav) -eq $povodne) "stav je $(Stav): $text"
            Over (-not $navyse) "v podvrhnutých priečinkoch vzniklo: $($navyse -join ', ')"
            NicNenacitane
        }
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

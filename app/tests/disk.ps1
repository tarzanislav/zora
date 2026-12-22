# Sieťový adresár ako disk na Windows 11: hotový Zora.exe aj zora-cli od zadania hesla až po stav po
# ďalšom prihlásení. Serverom je ten istý počítač, iba nakoniec prihlásenie overí cudzí. Čo ostalo,
# zisťujú net use, cmdkey a register, nie ZORA; na konci sa heslo hľadá vo všetkých súboroch, ktoré
# po nej ostali.
#
# Mení Windows, zakladá kontá a zdieľané adresáre, preto patrí iba na jednorazový stroj. Heslá sú
# náhodné a nikdy sa nevypíšu; ZORA ich dostane iba rúrou alebo poľom okna, nie v príkaze.
param([Parameter(Mandatory)] [string] $Zora, [Parameter(Mandatory)] [string] $Cli)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') {
    Write-Output '::error::táto skúška mení Windows, spúšťaj ju iba na jednorazovom stroji'
    exit 1
}
. $PSScriptRoot/spolocne.ps1

$praca = "$env:SystemDrive\zora-disk"
$vedla = "$praca\program"
$profil = "$env:LOCALAPPDATA\Zora"
$lsa = 'HKLM:\SYSTEM\CurrentControlSet\Control\Lsa'
$server = 'localhost'
$podpriecinok = 'pod priečinok'
$dobre = [Collections.Generic.List[string]]::new()
$neoverene = ''
$chyby = [Collections.Generic.List[string]]::new()

function Cesta([string] $server, [string] $adresar) { ('\' * 2) + "$server\$adresar" }
$cesta = Cesta $server "zora-adresar\$podpriecinok"

# ---- to isté konto v novom prihlásení, teda ako po zapnutí počítača ----

# Vstup dostane program rúrou. Vráti jeho výpis a kód.
function VNovom([string] $program, [string[]] $parametre, [string] $vstup = '', [int] $sekund = 180) {
    $start = [Diagnostics.ProcessStartInfo]::new($program)
    foreach ($parameter in $parametre) { $start.ArgumentList.Add($parameter) }
    $start.UserName = $env:USERNAME
    $start.Domain = $env:COMPUTERNAME
    $start.Password = $konto.Password
    $start.LoadUserProfile = $true
    $start.WorkingDirectory = $praca
    $start.UseShellExecute = $false
    $start.RedirectStandardInput = $start.RedirectStandardOutput = $start.RedirectStandardError = $true
    $utf8 = [Text.UTF8Encoding]::new($false)
    $start.StandardInputEncoding = $start.StandardOutputEncoding = $start.StandardErrorEncoding = $utf8
    $beh = [Diagnostics.Process]::Start($start)
    $von, $chyby = $beh.StandardOutput.ReadToEndAsync(), $beh.StandardError.ReadToEndAsync()
    $beh.StandardInput.Write($vstup)
    $beh.StandardInput.Close()
    if (-not $beh.WaitForExit($sekund * 1000)) {
        taskkill /f /t /pid $beh.Id 2>&1 | Out-Null
        throw "$(Split-Path $program -Leaf) neskončil do $sekund s"
    }
    "$($von.Result)$($chyby.Result)kód $($beh.ExitCode)"
}

function Skript([string] $nazov, [string] $obsah) {
    Set-Content "$praca\$nazov.ps1" "[Console]::OutputEncoding = [Text.UTF8Encoding]::new(`$false)`n$obsah" -Encoding utf8BOM
}

function Spust([string] $nazov, [string] $vstup = '') { VNovom $pwsh @('-NoProfile', '-NonInteractive', '-File', "$praca\$nazov.ps1") $vstup }

# Príkaz zora-cli; heslo dostane na vstup, tak ako od človeka.
function Prikaz([string[]] $parametre, [string] $tajne = '') {
    $von = VNovom $Cli $parametre "$tajne`r`n"
    foreach ($heslo in $hesla) { Over (-not $von.Contains($heslo)) 'zora-cli vypísala heslo' }
    $von
}

function Obsahuje([string] $text, [string[]] $casti) {
    foreach ($cast in $casti) { Over $text.Contains($cast) "chýba <$cast> vo výstupe: $($text.Trim())" }
}

# Čo v konte po sieťových diskoch ostáva: register a Správca poverení.
function Siet { (Spust 'siet').Trim() }

# Pripojí disk iba zapamätanými údajmi, zapíše a prečíta súbor. Vráti, pod ktorým kontom.
function PoPrihlaseni { (Spust 'prihlasenie').Trim() }

# Po novom prihlásení sa disk musí obnoviť presne tak, ako keď ho pripojil sám Windows.
function ObnoviSa {
    $von = PoPrihlaseni
    Obsahuje $von 'obnovenie 0', 'súbor <zapísané>'
    Over ($von -eq $podlaWindows) "disk sa obnovil inak ($von) než po nástrojoch Windows ($podlaWindows)"
}

# Čo rozhoduje o ďalšom prihlásení: písmeno, kam disk vedie, cez akú sieť a zapamätané údaje.
function Podstatne([string] $stav) {
    [regex]::Matches($stav, 'register \w:|(ProviderName|RemotePath)=[^,\r\n]*|poverenie [^\r\n]*').Value -join '; '
}

function CoZmenilo([string] $pred, [string] $po) {
    $rozdiel = Compare-Object ($pred -split '[,\r\n]+\s*') ($po -split '[,\r\n]+\s*')
    if ($rozdiel) { ($rozdiel | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }) -join ' ' } else { 'nič' }
}

# Kto sa po novom prihlásení hlási k serveru a či pozná heslo. Vlastník súboru to na tomto stroji
# nepovie: keď je server ten istý počítač, Windows zapamätané údaje obíde a vezme prihlásené konto,
# aj keď ich uložil cmdkey. Odpoveď preto dá skúšobný server, ktorý sa tvári ako iný počítač, iba
# overí prihlásenie a odmietne ho. Beží na vlastnom porte, do servera Windows sa nezasahuje.
function KtoSaHlasi([string] $server, [string] $tajne) {
    $start = [Diagnostics.ProcessStartInfo]::new("$praca\cudzi-server.exe")
    $start.UseShellExecute = $false
    $start.RedirectStandardInput = $start.RedirectStandardOutput = $start.RedirectStandardError = $true
    $start.StandardInputEncoding = $start.StandardOutputEncoding = $start.StandardErrorEncoding = [Text.UTF8Encoding]::new($false)
    $program = [Diagnostics.Process]::Start($start)
    try {
        $program.StandardInput.WriteLine($tajne)
        $program.StandardInput.Close()
        $kroky, $riadok = $program.StandardError.ReadToEndAsync(), $program.StandardOutput.ReadLineAsync()
        if (-not $riadok.Wait(20000) -or $riadok.Result -ne 'čaká') { return 'skúšobný server sa nespustil' }
        $pripojenie = Spust 'cudzi' "$server`r`n"
        Start-Sleep 1
    } finally {
        if (-not $program.HasExited) { $program.Kill() }
    }
    $hlasia = @(($program.StandardOutput.ReadToEnd() -split "`r?`n") -ne '' | Select-Object -Unique)
    if ($hlasia) { $hlasia -join '; ' } else { "nik; $pripojenie; $($kroky.Result)" -replace '\s+', ' ' }
}

function Zdielaj([string] $nazov, [string] $komu) { New-SmbShare $nazov "$praca\server" -FullAccess $komu | Out-Null }

# ---- hľadanie hesla v súboroch ----

# Nájde text v súbore, nech je zapísaný ako UTF-8 alebo UTF-16.
function VSubore([string] $subor, [string[]] $texty) {
    $latin = [Text.Encoding]::Latin1
    try { $prud = [IO.File]::Open($subor, 'Open', 'Read', 'ReadWrite, Delete') } catch { $script:necitatelne++; return }
    $pamat = [IO.MemoryStream]::new()
    try { $prud.CopyTo($pamat) } finally { $prud.Dispose() }
    $obsah = $latin.GetString($pamat.ToArray())
    foreach ($text in $texty) {
        foreach ($kod in [Text.Encoding]::UTF8, [Text.Encoding]::Unicode) {
            if ($obsah.Contains($latin.GetString($kod.GetBytes($text)), 'Ordinal')) { return $subor }
        }
    }
}

function Prehladaj([string[]] $priecinky, [string[]] $texty) {
    $subory = $priecinky | ForEach-Object { Get-ChildItem $_ -Recurse -Force -File -ErrorAction SilentlyContinue } | ForEach-Object FullName
    $script:prehladanych = @($subory).Count
    $script:necitatelne = 0
    foreach ($subor in $subory) { VSubore $subor $texty }
}

# ---- okno ----

function PustiVolbu([string] $disk, [string] $meno, [string] $tajne) {
    Napis 'Adresár v sieti' $disk
    Napis 'Meno konta na serveri' $meno
    if ($tajne) { Napis 'Heslo' $tajne }
    $null = Pockaj 'voľba sa zaškrtne sama' { JeZaskrtnute 'Sieťový adresár ako disk' } 10
}

function Nastav([string] $koniec, [int] $sekund = 120) {
    Potvrdenie '^Spustiť vybrané$' 'Naozaj to nastaviť?'
    Stlac (Tlacidlo '^Nastaviť 1 voľbu$')
    Nadpis $koniec $sekund
}

function NaVyber {
    Stlac (Tlacidlo '^Späť na výber$')
    $null = Pockaj 'návrat na výber' { Tlacidlo '^Vrátiť zmeny$' } 10
    Start-Sleep 1
}

function PoleHesla { Prvky $druhy::Edit | Where-Object { $_.Current.Name -eq 'Heslo' } }

# Heslo nesmie byť v ničom, čo okno povie čítačke, ani v názve okna.
function BezHesla {
    $vidno = (Texty) + $okno.Current.Name + (PoleHesla).GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value
    foreach ($heslo in $hesla) { Over (-not ($vidno -join "`n").Contains($heslo)) 'heslo vidí aj čítačka obrazovky' }
}

function Upratane([string] $kde) {
    $teraz = Siet
    Over ($teraz -eq $pred) "${kde}: v konte ostalo: $teraz"
    Over (-not (Get-ChildItem "$profil\*.json" -ErrorAction SilentlyContinue)) "${kde}: ostal záznam na vrátenie"
}

# Jedna časť skúšky. Po chybe uprace nástrojmi Windows a pokračuje ďalšou, aby jeden beh ukázal všetko.
function Cast([string] $nazov, [scriptblock] $telo) {
    try {
        & $telo
    } catch {
        $vidno = try { (Texty | ForEach-Object { $_.Substring(0, [Math]::Min(60, $_.Length)) }) -join ' | ' } catch { 'nič' }
        $chyby.Add("$nazov, riadok $($_.InvocationInfo.ScriptLineNumber): $_ [v okne: $vidno]")
        if ($proces -and -not $proces.HasExited) { Stop-Process -Id $proces.Id -Force }
        $script:proces = $null
        Start-Sleep 2
        $null = Spust 'uprac'
        Remove-Item "$profil\*.json" -ErrorAction SilentlyContinue
    }
}

# Okno s jedinou vybranou skupinou Sieť a bez zaškrtnutých volieb; otvorené sa použije ďalej.
function Otvor {
    if ($proces -and -not $proces.HasExited) { return }
    Spusti
    $skupiny = { @(Prvky $druhy::Button | Where-Object { $_.Current.Name -match 'vybrané \d+ z \d+' }) }
    foreach ($poradie in 0..((& $skupiny).Count - 1)) {
        Stlac (& $skupiny)[$poradie]
        Start-Sleep -Milliseconds 300
        # Skupina zaškrtnutá iba sčasti sa najprv označí celá.
        $zrus = { Prvky $druhy::Button | Where-Object { $_.Current.Name -eq 'Zrušiť celú skupinu' } }
        $oznac = Prvky $druhy::Button | Where-Object { $_.Current.Name -eq 'Označiť celú skupinu' }
        if ($oznac) { Stlac $oznac; $null = Pockaj 'celá skupina' $zrus 10 }
        if (& $zrus) { Stlac (& $zrus) }
    }
    $null = Pockaj 'nič vybraté' { (Texty) -contains '0 vybraných volieb' } 10
    Stlac (Tlacidlo '^Sieť')
}

$hesla = @()
try {
    # ---- server a kontá ----
    New-Item -ItemType Directory $vedla, "$praca\server\$podpriecinok" | Out-Null
    Copy-Item $Zora "$vedla\Zora.exe"
    Copy-Item $Cli "$vedla\zora-cli.exe"
    $Cli = "$vedla\zora-cli.exe"
    $pwsh = (Get-Command pwsh).Source
    if (Test-Path $profil) { Remove-Item $profil -Recurse -Force }
    PripravKonto
    $znaky = [char[]](48..57 + 65..90 + 97..122)
    $spravne, $zle = 1..2 | ForEach-Object { -join (1..11 | ForEach-Object { $znaky[[Security.Cryptography.RandomNumberGenerator]::GetInt32($znaky.Count)] }) + 'Aa1' }
    $hesla = $spravne, $zle
    foreach ($heslo in $hesla) { Write-Output "::add-mask::$heslo" }
    New-LocalUser zora-konto -Password (ConvertTo-SecureString $spravne -AsPlainText -Force) | Out-Null
    $politika = "$praca\politika.inf"
    secedit /export /cfg $politika | Out-Null
    (Get-Content $politika) -replace '^(PasswordComplexity|MinimumPasswordLength) = \d+', '$1 = 0' | Set-Content $politika -Encoding unicode
    secedit /configure /db "$praca\politika.sdb" /cfg $politika /areas SECURITYPOLICY | Out-Null
    cmd /c 'net user zora-bez-hesla "" /add' | Out-Null
    Over ($LASTEXITCODE -eq 0) 'konto bez hesla sa nevytvorilo'
    Start-Service LanmanServer
    Zdielaj 'zora-adresar' 'Everyone'
    Zdielaj 'zora-iba' 'zora-konto'
    icacls "$praca\server" /grant 'zora-konto:(OI)(CI)F' 'zora-bez-hesla:(OI)(CI)F' | Out-Null

    Skript 'siet' @'
Get-ChildItem HKCU:\Network -ErrorAction SilentlyContinue | ForEach-Object {
    $kluc = $_
    $hodnoty = $kluc.GetValueNames() | Where-Object { $_ -ne 'UseOptions' } | Sort-Object | ForEach-Object { "$_=$($kluc.GetValue($_))" }
    "register $($kluc.PSChildName): $($hodnoty -join ', ')"
}
((cmdkey /list) -join "`n") -split "`n\s*`n" | Where-Object { $_ -match 'Domain:target=' } | ForEach-Object { 'poverenie ' + (($_ -replace '\s+', ' ').Trim()) }
'@
    Skript 'prihlasenie' @'
Add-Type -Namespace Zora -Name Siet -MemberDefinition '[DllImport("mpr.dll", CharSet = CharSet.Unicode)] public static extern int WNetRestoreSingleConnectionW(IntPtr okno, string disk, bool pytatSa);'
$kod = [Zora.Siet]::WNetRestoreSingleConnectionW([IntPtr]::Zero, 'Z:', $false)
$subor = [IO.Path]::Combine('Z:\', 'po-prihlaseni.txt')
try {
    [IO.File]::WriteAllText($subor, 'zapísané')
    "obnovenie $kod, súbor <$([IO.File]::ReadAllText($subor))>, zapísal ho $((Get-Acl $subor).Owner -replace '^.*\\')"
    [IO.File]::Delete($subor)
} catch { "obnovenie $kod, $_" }
'@
    rustc --edition 2024 -C target-feature=+crt-static -o "$praca\cudzi-server.exe" "$PSScriptRoot/../../crates/zora-win/src/tests/cudzi-server.rs"
    Over ($LASTEXITCODE -eq 0) 'cudzí server sa nepreložil'

    # Údaje od iného programu, tak ako keby ich zapamätal človek.
    Skript 'cmdkey' '$meno, $tajne = [Console]::In.ReadLine(), [Console]::In.ReadLine(); cmdkey /add:localhost /user:$meno /pass:$tajne | Out-Null; exit $LASTEXITCODE'
    # Bez písmena, mena a hesla; keby sa pýtal, nedostane nič.
    Skript 'cudzi' '$cesta = "\" * 2 + [Console]::In.ReadLine() + "\zora-cudzi"; $null | net.exe use $cesta /tcpport:4450 2>&1; exit $LASTEXITCODE'
    Skript 'cmdkey-zmaz' 'cmdkey /delete:localhost | Out-Null; exit $LASTEXITCODE'
    Skript 'uprac' 'Get-ChildItem HKCU:\Network -ErrorAction SilentlyContinue | ForEach-Object { net.exe use "$($_.PSChildName):" /delete /y }; [regex]::Matches((cmdkey /list) -join "`n", "Domain:target=(\S+)") | ForEach-Object { cmdkey "/delete:$($_.Groups[1].Value)" }'
    $savecred = "/d /c net.exe use Z: $(Cesta '127.0.0.1' 'zora-iba') /savecred /persistent:yes"

    $pred = Siet
    if ($pred -ne 'kód 0') {
        # Skúšky pred touto po sebe upratujú; čo sa po novom prihlásení vrátilo, treba vedieť.
        $chyby.Add("pred skúškou v konte ostalo: $pred")
        $null = Spust 'uprac'
        $pred = Siet
    }
    Over ($pred -eq 'kód 0') "konto sa nepodarilo upratať: $pred"
    # Nástroj na hľadanie musí heslo nájsť tam, kde naozaj je.
    New-Item -ItemType Directory "$praca\kontrola" | Out-Null
    [IO.File]::WriteAllBytes("$praca\kontrola\a.bin", [byte[]] (1, 2, 3) + [Text.Encoding]::Unicode.GetBytes("x$spravne"))
    [IO.File]::WriteAllText("$praca\kontrola\b.txt", "x${zle}x")
    Over (@(Prehladaj "$praca\kontrola" $hesla).Count -eq 2) 'hľadanie hesla nefunguje'
    Remove-Item "$praca\kontrola" -Recurse
    $docasnePred = @(Get-ChildItem $env:TEMP -Recurse -Force -File -ErrorAction SilentlyContinue | ForEach-Object FullName)

    Cast 'čo po sebe nechá sám Windows' {
        $von = try { VNovom "$env:SystemRoot\System32\cmd.exe" @($savecred -split ' ') "zora-konto`r`n$spravne`r`n" 40 } catch { "$_" }
        $windows = Siet
        $null = VNovom "$env:SystemRoot\System32\cmd.exe" @('/d', '/c', 'net.exe use Z: /delete /y & cmdkey /delete:127.0.0.1')
        $dobre.Add("net use /savecred: $((($von -replace [regex]::Escape($spravne), '<heslo>') -replace '\s+', ' ').Trim()); ostalo: $windows")
        Over ((Siet) -eq $pred) "po net use sa neupratalo: $(Siet)"

        # To isté, čo robí ZORA, iba nástrojmi Windows: podľa toho sa potom porovnáva.
        Obsahuje (Spust 'cmdkey' "zora-konto`r`n$spravne`r`n") 'kód 0'
        Obsahuje (VNovom "$env:SystemRoot\System32\net.exe" @('use', 'Z:', $cesta, '/persistent:yes')) 'kód 0'
        $script:nastrojmi = Siet
        $script:podlaWindows = PoPrihlaseni
        Obsahuje $podlaWindows 'obnovenie 0', 'súbor <zapísané>'
        $zmenilo = CoZmenilo $nastrojmi (Siet)
        ObnoviSa
        $dobre.Add("cmdkey a net use: $nastrojmi; po novom prihlásení: $podlaWindows; Windows pri obnovení v konte zmenil: $zmenilo")
        $null = Spust 'uprac'
        Over ((Siet) -eq $pred) "po nástrojoch Windows sa neupratalo: $(Siet)"
    }

    Cast 'okno: zlé heslo' {
        Otvor
        Napis 'Adresár v sieti' "$cesta\.."
        $null = Pockaj 'dôvod pri zlej ceste' { MaText '^Časť cesty je prázdna alebo má na kraji bodku' } 10
        Napis 'Adresár v sieti' $cesta
        Napis 'Meno konta na serveri' 'zora-konto'
        $null = Pockaj 'dôvod pri chýbajúcom hesle' { MaText '^Napíš heslo, alebo označ' } 10
        Napis 'Heslo' $zle
        $null = Pockaj 'voľba sa zaškrtne sama' { JeZaskrtnute 'Sieťový adresár ako disk' } 10
        Over (PoleHesla).Current.IsPassword 'pole nie je heslo'
        BezHesla
        Nastav 'Nepodarilo sa'
        $chyba = MaText 'neprijal meno alebo heslo'
        Over ([bool] $chyba) "iný dôvod: $((Texty) -join ' | ')"
        Upratane 'zlé heslo'
        Stlac (Tlacidlo '^Skúsiť znova$')
        $null = Pockaj 'heslo sa po behu vymazalo' { MaText '^Napíš heslo, alebo označ' } 15
        $dobre.Add("zlé heslo: $chyba")
    }

    Cast 'okno: server neodpovedá, okno medzitým reaguje' {
        Otvor
        PustiVolbu (Cesta '192.0.2.1' 'adresar') 'zora-konto' $zle
        Potvrdenie '^Spustiť vybrané$' 'Naozaj to nastaviť?'
        $hodiny = [Diagnostics.Stopwatch]::StartNew()
        Stlac (Tlacidlo '^Nastaviť 1 voľbu$')
        $null = Pockaj 'správa, že sa čaká' { MaText 'čaká sa na server' } 10
        $rezim = (Tlacidlo 'režim$').Current.Name
        Stlac (Tlacidlo 'režim$')
        $null = Pockaj 'okno počas čakania reaguje' { (Tlacidlo 'režim$').Current.Name -ne $rezim } 5
        $caka = [bool] (MaText 'čaká sa na server')
        Nadpis 'Nepodarilo sa' 120
        Over ($caka -and [bool] (MaText 'server sa nenašiel alebo neodpovedá')) "počas čakania $caka; $((Texty) -join ' | ')"
        $dobre.Add('server neodpovedá: {0:n0} s, okno medzitým reagovalo' -f $hodiny.Elapsed.TotalSeconds)
        Upratane 'nedostupný server'
        NaVyber
    }

    Cast 'okno: správne heslo, druhý beh a vrátenie' {
        Otvor
        PustiVolbu $cesta 'zora-konto' $spravne
        BezHesla
        Potvrdenie '^Spustiť vybrané$' 'Naozaj to nastaviť?'
        foreach ($text in 'disk Z', 'údaje k serveru', $cesta) { Over ((Texty) -contains $text) "v potvrdení chýba $text" }
        Over ((Siet) -eq $pred) 'niečo sa zmenilo ešte pred potvrdením'
        $hodiny = [Diagnostics.Stopwatch]::StartNew()
        Stlac (Tlacidlo '^Nastaviť 1 voľbu$')
        Nadpis 'Hotovo'
        $trvalo = $hodiny.Elapsed.TotalSeconds
        $script:zora = Siet
        Obsahuje $zora 'register Z: ', "RemotePath=$cesta,", 'ProviderName=Microsoft Windows Network', 'target=localhost', 'User: zora-konto'
        ObnoviSa
        # Obnovuje Windows a poznačí si pri tom svoje. Disk a údaje však musia ostať tie isté a ďalšie
        # prihlásenie musí dopadnúť rovnako.
        $po = Siet
        $zmenilo = CoZmenilo $zora $po
        Over ((Podstatne $po) -eq (Podstatne $zora) -and (Podstatne $zora).Contains($cesta)) "obnovenie zmenilo disk alebo údaje: $zmenilo"
        ObnoviSa
        $dobre.Add(("správne heslo za {0:n1} s; ostalo: {1}; rovnaké ako po nástrojoch Windows: {2}; po dvoch nových prihláseniach sa obnovil rovnako; Windows pri obnovení v konte zmenil: {3}" -f $trvalo, $zora, ($zora -eq $nastrojmi), $zmenilo))

        # druhý beh nič nemení a heslo naň netreba
        NaVyber
        BezHesla
        $null = Pockaj 'už nastavené' { (Texty) -contains 'Už nastavené' } 10
        Stlac (Tlacidlo '^Spustiť vybrané$')
        Nadpis 'Netreba zmeniť nič' 30
        NaVyber
        Potvrdenie '^Vrátiť zmeny$' 'Naozaj vrátiť posledné zmeny?'
        Stlac (Tlacidlo '^Vrátiť zmeny$')
        Nadpis 'Hotovo'
        Upratane 'vrátenie v okne'
        NaVyber
    }

    Cast 'okno: konto bez hesla' {
        Otvor
        Set-ItemProperty $lsa LimitBlankPasswordUse 0
        PustiVolbu (Cesta $env:COMPUTERNAME 'zora-adresar') 'zora-konto' $zle
        Napis 'Meno konta na serveri' 'zora-bez-hesla'
        (Policko 'Konto nemá heslo').GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
        $null = Pockaj 'varovanie pri poli' { MaText '^Bez hesla: k adresáru sa potom dostane každý' } 10
        Potvrdenie '^Spustiť vybrané$' 'Naozaj to nastaviť?'
        $varovanie = MaText '^Pozor! Bez hesla: k adresáru'
        Over ([bool] $varovanie) 'potvrdenie nevaruje pred prázdnym heslom'
        Stlac (Tlacidlo '^Nastaviť 1 voľbu$')
        Nadpis 'Hotovo'
        ObnoviSa
        Zatvor
        $script:proces = $null
        # disk je teraz zapamätaný, ale nepripojený, teda ako po vypnutí servera
        Obsahuje (Prikaz 'vrat', '--naozaj') 'vrátené a overené', 'kód 0'
        Upratane 'vrátenie po novom prihlásení'
        $dobre.Add("bez hesla: $varovanie Disk sa po novom prihlásení obnovil aj vrátil.")
    }
    Set-ItemProperty $lsa LimitBlankPasswordUse 1
    if ($proces -and -not $proces.HasExited) { Zatvor }

    $disk = "konto.sietovy-disk=Z:$cesta"
    $cudzi = Cesta $env:COMPUTERNAME 'zora-adresar'
    Cast 'zora-cli: chyby' {
        Obsahuje (Prikaz 'nastav', $disk, '--meno=zora-konto') 'nepripojený → ', 'Nič sa nezmenilo'
        $pokusy = @(
            @("konto.sietovy-disk=Z:$(Cesta $server 'zora-nie-je')", 'zora-konto', $spravne, 'taký adresár nie je'),
            @("konto.sietovy-disk=Z:$cesta\nie je", 'zora-konto', $spravne, 'taký adresár nie je'),
            @("konto.sietovy-disk=Z:$(Cesta 'zora-taky-nie-je' 'adresar')", 'zora-konto', $spravne, 'server sa nenašiel'),
            @("konto.sietovy-disk=Z:$cudzi", 'zora-bez-hesla', '', 'nemá heslo')
        )
        foreach ($pokus in $pokusy) {
            Obsahuje (Prikaz @('nastav', $pokus[0], "--meno=$($pokus[1])", '--naozaj') $pokus[2]) $pokus[3], 'všetko je ako predtým', 'kód 1'
            Upratane $pokus[3]
        }
    }

    Cast 'zora-cli: celá cesta' {
        Obsahuje (Prikaz @('nastav', $disk, '--meno=zora-konto', '--naozaj') $spravne) 'zmenené a overené', 'kód 0'
        Over ((Siet) -eq $zora) "zora-cli nechala niečo iné než okno: $(Siet)"
        Obsahuje (Prikaz @('nastav', $disk, '--meno=zora-konto', '--naozaj') $spravne) 'už bolo nastavené', 'kód 0'
        Obsahuje (Prikaz @('nastav', "konto.sietovy-disk=X:$cesta", '--meno=zora-konto', '--naozaj') $spravne) 'už je pripojený ako disk Z:', 'kód 1'
        Obsahuje (Prikaz @('nastav', "konto.sietovy-disk=Z:$cudzi", '--meno=zora-konto', '--naozaj') $spravne) 'je iný sieťový adresár', 'kód 1'
        Over ((Siet) -eq $zora) 'odmietnutý beh niečo zmenil'
        # heslo medzitým zmenil človek: jeho údaje ostanú, odpojí sa iba disk
        Obsahuje (Spust 'cmdkey' "zora-konto`r`n$spravne`r`n") 'kód 0'
        $von = Prikaz 'vrat', '--naozaj'
        Obsahuje $von 'vrátené a overené', 'medzitým to zmenil niekto iný'
        $po = Siet
        Over ($po -notmatch 'register' -and $po -match 'poverenie') "po zmene hesla ostalo: $po"
        $null = Spust 'cmdkey-zmaz'
        Upratane 'zmenené údaje'
    }

    Cast 'údaje, ktoré už Windows má' {
        $null = Spust 'cmdkey' "zora-konto`r`n$spravne`r`n"
        $po = Siet
        Obsahuje (Prikaz @('nastav', $disk, '--meno=zora-konto', '--naozaj') $spravne) 'ZORA ich nemení', 'kód 1'
        Over ((Siet) -eq $po) 'cudzie údaje sa zmenili'
        Obsahuje (Prikaz 'nastav', $disk, '--naozaj') 'zmenené a overené', 'kód 0'
        ObnoviSa
        Obsahuje (Prikaz 'vrat', '--naozaj') 'vrátené a overené', 'kód 0'
        Over ((Siet) -eq $po) "vrátenie siahlo na cudzie údaje: $(Siet)"
        $null = Spust 'cmdkey-zmaz'
        Upratane 'cudzie údaje'
        $dobre.Add('zora-cli: chýbajúci adresár, podpriečinok aj server, zakázané prázdne heslo, obsadené písmeno, cudzie aj zmenené údaje')
    }

    Cast 's právami správcu sa voľba vynechá' {
        $von = ("$spravne`r`n" | & $Cli nastav $disk --meno=zora-konto --naozaj 2>&1 | Out-String) + "kód $LASTEXITCODE"
        Over ($von -match 'vynechané: .*správcu' -and -not $von.Contains($spravne)) 'so zvýšenými právami sa voľba nevynechala'
        Upratane 'so zvýšenými právami'
    }

    Cast 'server, ktorý púšťa hostí' {
        Enable-LocalUser Guest
        Set-ItemProperty $lsa LimitBlankPasswordUse 0
        secedit /export /cfg $politika | Out-Null
        (Get-Content $politika) -replace '^SeDenyNetworkLogonRight.*', 'SeDenyNetworkLogonRight =' | Set-Content $politika -Encoding unicode
        secedit /configure /db "$praca\hostia.sdb" /cfg $politika /areas USER_RIGHTS | Out-Null
        Obsahuje (Prikaz @('nastav', $disk, '--meno=zora-nikto', '--naozaj') $zle) 'pustiť hosťa', 'kód 1'
        Disable-LocalUser Guest
        Upratane 'hosť'
        $dobre.Add('hosť: Windows odmietol a ZORA povedala prečo; so zvýšenými právami sa voľba vynechá')
    }

    Cast 'čo po ZORE ostalo' {
        $docasne = @(Get-ChildItem $env:TEMP -Recurse -Force -File -ErrorAction SilentlyContinue | ForEach-Object FullName | Where-Object { $_ -notin $docasnePred })
        $nasli = @($docasne | ForEach-Object { VSubore $_ $hesla })
        $nasli += Prehladaj $profil, $vedla $hesla
        Over (-not $nasli -and $necitatelne -eq 0) "nečitateľných súborov $necitatelne, heslo je v: $($nasli -join ', ')"
        $vsetkych = $prehladanych + $docasne.Count
        $menne = @(Prehladaj "$profil\WebView2" 'zora-konto', 'zora-adresar' | ForEach-Object { Split-Path $_ -Leaf })
        $webview = $prehladanych
        $logy = Get-ChildItem "$profil\logy", "$vedla\logy" -File
        foreach ($log in $logy) {
            $text = Get-Content $log -Raw
            foreach ($sukromne in 'localhost', '192.0.2.1', 'zora-', $podpriecinok, $env:USERNAME, $env:COMPUTERNAME, ('\' * 2)) {
                # označenie voľby v zázname byť má
                Over (-not ($text -replace 'konto\.sietovy-disk').Contains($sukromne, 'OrdinalIgnoreCase')) "v zázname $($log.Name) je <$sukromne>: $text"
            }
        }
        $script:ukazka = $logy | ForEach-Object { Get-Content $_ -Raw } | Where-Object { $_ -match 'disk Z: nepripojený' } | Select-Object -First 1
        $dobre.Add("heslo nie je v žiadnom z $vsetkych súborov (z toho WebView2 $webview); záznamov pre človeka $(@($logy).Count) bez servera, cesty a mena; meno alebo adresár v súboroch WebView2: $(if ($menne) { $menne -join ', ' } else { 'nie' })")
    }

    # Až na konci: nič iné od toho nezávisí.
    Cast 'cudzí server dostane zapamätané údaje' {
        $null = Spust 'cmdkey' "zora-konto`r`n$spravne`r`n"
        $kontrola = KtoSaHlasi $server $spravne
        $null = Spust 'uprac'
        Set-ItemProperty $lsa LimitBlankPasswordUse 0
        Obsahuje (Prikaz @('nastav', $disk, '--meno=zora-konto', '--naozaj') $spravne) 'zmenené a overené', 'kód 0'
        Obsahuje (Prikaz @('nastav', "konto.sietovy-disk=X:$cudzi", '--meno=zora-bez-hesla', '--naozaj')) 'zmenené a overené', 'kód 0'
        $sHeslom = KtoSaHlasi $server $spravne
        $bezHesla = KtoSaHlasi $env:COMPUTERNAME ''
        foreach ($beh in 1..2) { Obsahuje (Prikaz 'vrat', '--naozaj') 'vrátené a overené', 'kód 0' }
        Upratane 'dva behy po sebe'
        $von = "údaje od cmdkey: $kontrola | od ZORY: $sHeslom | od ZORY bez hesla: $bezHesla"
        if ($kontrola -eq 'zora-konto, heslo sedí') {
            Over ($sHeslom -eq $kontrola -and $bezHesla -eq 'zora-bez-hesla, heslo sedí') $von
            $dobre.Add("cudziemu serveru sa po novom prihlásení hlási: $von")
        } else {
            $script:neoverene = $von
        }
    }
} catch {
    $chyby.Add("príprava, riadok $($_.InvocationInfo.ScriptLineNumber): $_")
} finally {
    if ($proces -and -not $proces.HasExited) { Stop-Process -Id $proces.Id -Force }
    Set-ItemProperty $lsa LimitBlankPasswordUse 1
    Get-SmbShare zora-* -ErrorAction SilentlyContinue | Remove-SmbShare -Force
    foreach ($meno in 'zora-konto', 'zora-bez-hesla') { net user $meno /delete 2>&1 | Out-Null }
    Remove-Item "$praca\*.ps1", "$praca\server" -Recurse -Force -ErrorAction SilentlyContinue
}
# GitHub ukáže z jednej správy najviac 4 kB.
foreach ($chyba in $chyby) {
    foreach ($heslo in $hesla) { $chyba = $chyba.Replace($heslo, '<heslo>') }
    Oznam error 'Sieťový disk' $chyba
}
Oznam notice 'Sieťový disk' ($dobre -join "`n")
# Keď sa ani údaje od cmdkey nedajú na tomto stroji overiť, nie je to chyba ZORY, ale ani dôkaz.
if ($neoverene) { Oznam warning 'Sieťový disk: neoverené, čo dostane cudzí server' $neoverene }
if ($ukazka) { Oznam notice 'Záznam pre človeka so sieťovým diskom' $ukazka }
exit [int] ($chyby.Count -gt 0)

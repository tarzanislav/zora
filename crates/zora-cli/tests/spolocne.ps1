# Spoločné časti skúšok s viacerými kontami a právami. Načíta sa bodkou; pracuje v priečinku $praca
# a výsledky zbiera do $dobre a $chyby.
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$uac = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System'
$dobre = [Collections.Generic.List[string]]::new()
$chyby = [Collections.Generic.List[string]]::new()
# Číslo reči, ktorou sa skúška rozpráva so skrytou časťou; iné by odmietla hneď a skúška by nič neskúsila.
$rec = [int] [regex]::Match((Get-Content "$PSScriptRoot/../../zora-helper/src/protocol.rs" -Raw), 'const VERSION: u32 = (\d+);').Groups[1].Value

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

# Pod iným kontom, pri novom prihlásení vždy bez práv správcu. Výstup ide do súboru podľa $meno.
function SpustiAkoKonto([pscredential] $konto, [string] $prikazy, [string] $meno = 'konto') {
    Set-Content "$praca\$meno.ps1" "[Console]::OutputEncoding = [Text.Encoding]::UTF8`n& { $prikazy } *> $praca\$meno.txt"
    Remove-Item "$praca\$meno.txt" -ErrorAction SilentlyContinue
    Start-Process (Get-Command pwsh).Source -Credential $konto -WorkingDirectory $praca -PassThru `
        -LoadUserProfile -ArgumentList '-NoProfile', '-NonInteractive', '-File', "$praca\$meno.ps1"
}

function Dokonci($proces, [string] $meno = 'konto', [int] $minut = 5) {
    Over $proces.WaitForExit($minut * 60000) 'program iného konta neskončil'
    Get-Content "$praca\$meno.txt" -Raw
}

function AkoKonto([pscredential] $konto, [string] $prikazy) { Dokonci (SpustiAkoKonto $konto $prikazy) }

# Náhodné heslo sa nikdy nevypíše a so strojom zanikne.
function NoveHeslo([string] $meno, [switch] $nove) {
    # Windows žiada zložitosť: veľké aj malé písmeno, číslicu a znak, a heslo nesmie obsahovať meno konta.
    # Preto z každej skupiny aspoň jeden znak a zvyšok náhodne; heslo sa nikam nevypisuje. Dĺžka presne 14:
    # pri dlhšom hesle sa `net user` pýta na potvrdenie a bez odpovede zlyhá („No valid response“).
    $vel = [char[]](65..90); $mal = [char[]](97..122); $cis = [char[]](48..57); $zn = [char[]]'!@#%^*_-+='
    $vsetky = $vel + $mal + $cis + $zn
    $vyber = { param($pole) $pole[[Security.Cryptography.RandomNumberGenerator]::GetInt32($pole.Count)] }
    do {
        $tajne = -join (@((& $vyber $vel), (& $vyber $mal), (& $vyber $cis), (& $vyber $zn)) +
            (1..10 | ForEach-Object { & $vyber $vsetky }))
    } while ($meno -and $tajne -like "*$meno*")
    if ($nove) { net user $meno $tajne /add | Out-Null } else { net user $meno $tajne | Out-Null }
    Over ($LASTEXITCODE -eq 0) "konto $meno sa nepodarilo pripraviť"
    [pscredential]::new("$env:COMPUTERNAME\$meno", (ConvertTo-SecureString $tajne -AsPlainText -Force))
}

function NahodnyKluc { -join (1..64 | ForEach-Object { '{0:x}' -f (Get-Random -Maximum 16) }) }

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

# ---- okienko skrytej časti so zoznamom programov; zora-cli je v priečinku $program ----

Add-Type -Namespace Zora -Name Okienka -MemberDefinition @'
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string druh, string nazov);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr okno, IntPtr po, string druh, string nazov);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int InternalGetWindowText(IntPtr okno, System.Text.StringBuilder text, int dlzka);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr okno, uint sprava, IntPtr a, IntPtr b);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr okno, [Out] int[] miesto);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern bool SystemParametersInfoW(int co, int dlzka, [Out] int[] miesto, int zapis);
'@
function NajdiOkienko { [Zora.Okienka]::FindWindowW([NullString]::Value, 'ZORA') }

function CakajNaOkienko($proces, [int] $minut = 2) {
    for ($i = 0; $i -lt 240 * $minut -and (NajdiOkienko) -eq [IntPtr]::Zero; $i++) {
        Over (-not $proces.HasExited) "okienko sa neukázalo a okno skončilo: $(Get-Content "$praca\beh.txt" -Raw -ErrorAction SilentlyContinue)"
        Start-Sleep -Milliseconds 250
    }
    $okienko = NajdiOkienko
    Over ($okienko -ne [IntPtr]::Zero) 'okienko sa neukázalo'
    # Windows ho vytvorí skôr, než doň dá text; na zaťaženom stroji to trvá aj dlhšie.
    $text = ''
    for ($i = 0; $i -lt 40 -and -not $text; $i++) {
        Start-Sleep -Milliseconds 500
        $cast = [IntPtr]::Zero
        while (($cast = [Zora.Okienka]::FindWindowExW($okienko, $cast, 'Static', [NullString]::Value)) -ne [IntPtr]::Zero) {
            $riadky = [Text.StringBuilder]::new(4096)
            $null = [Zora.Okienka]::InternalGetWindowText($cast, $riadky, 4096)
            $text += $riadky.ToString()
        }
    }
    Over ([bool] $text) 'okienko nemá text'
    $script:text = $text
    $okienko
}

# Aké veľké je okienko v bodoch a či je v ňom vidno celý text: celé je na obrazovke a každý riadok má
# aspoň 13 bodov, čo je výška písma okienok na týchto strojoch. Bežne je to 15, preto sa výška prepočíta.
function MiestoOkienka([IntPtr] $okienko) {
    $ram = [int[]]::new(4); $obrazovka = [int[]]::new(4); $text = [int[]]::new(4)
    $null = [Zora.Okienka]::GetWindowRect($okienko, $ram)
    $null = [Zora.Okienka]::SystemParametersInfoW(0x30, 0, $obrazovka, 0)
    $cast = [IntPtr]::Zero; $vyska = 0
    while (($cast = [Zora.Okienka]::FindWindowExW($okienko, $cast, 'Static', [NullString]::Value)) -ne [IntPtr]::Zero) {
        $null = [Zora.Okienka]::GetWindowRect($cast, $text)
        $vyska = [Math]::Max($vyska, $text[3] - $text[1])
    }
    $riadkov = $script:text.Split("`n").Count
    $cely = $ram[0] -ge $obrazovka[0] -and $ram[1] -ge $obrazovka[1] -and $ram[2] -le $obrazovka[2] -and $ram[3] -le $obrazovka[3] -and $vyska -ge 13 * $riadkov
    [pscustomobject]@{ Sirka = $ram[2] - $ram[0]; Vyska = $ram[3] - $ram[1] + 2 * $riadkov; Text = $vyska; Riadkov = $riadkov; Obrazovka = "$($obrazovka[2]) × $($obrazovka[3])"; CelyText = $cely }
}

# 6 je Áno, 7 je Nie.
function Klikni([IntPtr] $okienko, [int] $odpoved) {
    Over ([Zora.Okienka]::PostMessageW($okienko, 0x111, [IntPtr] $odpoved, [IntPtr]::Zero)) 'na okienko sa nedá kliknúť'
    for ($i = 0; $i -lt 40 -and (NajdiOkienko) -ne [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 250 }
    Over ((NajdiOkienko) -eq [IntPtr]::Zero) 'okienko sa po kliknutí nezavrelo'
}

# Spustí zora-cli pod prihláseným kontom bez práv správcu, odpovie v okienku a vráti bežiaci proces.
function Zacni([string] $prikaz, [int] $odpoved = 6, [string] $pred = '') {
    $proces = SpustiAkoKonto (Prihlaseny) "$pred; & $program\zora-cli.exe $prikaz --naozaj; 'kod ' + `$LASTEXITCODE" 'beh'
    Klikni (CakajNaOkienko $proces) $odpoved
    $proces
}
function Beh([string] $prikaz, [int] $odpoved = 6, [string] $pred = '') { Dokonci (Zacni $prikaz $odpoved $pred) 'beh' }

# Vydáva sa za okno: hovorí so skrytou časťou jej rečou. Na výzvu pošle, čo vráti $obsah; $null znamená,
# že sa odpojí. Pred obsahom programu bez pevnej dĺžky ide jeho dĺžka v ôsmich bajtoch. Vráti správy a kód
# skrytej časti.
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
                $ziadost = @{ version = $rec; message = @{ set = @($mena | ForEach-Object { [ordered]@{ id = "program.$_"; text = $null } }) } } | ConvertTo-Json -Depth 5 -Compress
                $text = [Text.Encoding]::UTF8.GetBytes($ziadost)
                Posli ([BitConverter]::GetBytes($text.Length) + $text)
            } elseif ($sprava -eq 'confirming') {
                Klikni (CakajNaOkienko $proces) 6
            } elseif ($sprava.content) {
                $data = & $obsah $sprava.content
                if ($null -eq $data) { break }
                if ($sprava.content -eq 'program.chrome') { Posli ([BitConverter]::GetBytes([long] $data.Length)) }
                Posli $data
            } elseif ($sprava -eq 'finished') { break }
        }
    } finally { $kanal.Dispose() }
    Over $proces.WaitForExit(60000) 'skrytá časť neskončila'
    [pscustomobject]@{ Spravy = $spravy; Kod = $proces.ExitCode; Text = ($spravy | ConvertTo-Json -Depth 9 -Compress) }
}

function Vyprsi([string] $naco, [int] $sekund, [scriptblock] $kym) {
    for ($i = 0; $i -lt $sekund * 4; $i++) { if (& $kym) { return }; Start-Sleep -Milliseconds 250 }
    throw "nedočkal som sa: $naco"
}

# Jedna poznámka behu má najviac 4096 bajtov, dlhší výsledok sa rozdelí.
function Sprava([string] $druh, [string] $nazov, $riadky) {
    $casti = [Collections.Generic.List[string]]::new()
    foreach ($riadok in $riadky) {
        $riadok = "$riadok".Replace('%', '%25').Replace("`r", '').Replace("`n", '%0A')
        if ($casti.Count -and [Text.Encoding]::UTF8.GetByteCount($casti[-1] + $riadok) -lt 3900) { $casti[-1] += "%0A$riadok" } else { $casti.Add($riadok) }
    }
    for ($i = 0; $i -lt $casti.Count; $i++) { Write-Output "::$druh title=$nazov$(if ($i) { " – $($i + 1). časť" })::$($casti[$i])" }
}

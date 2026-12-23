# Spoločné časti skúšok s viacerými kontami a právami. Načíta sa bodkou; pracuje v priečinku $praca
# a výsledky zbiera do $dobre a $chyby.
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$uac = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System'
$dobre = [Collections.Generic.List[string]]::new()
$chyby = [Collections.Generic.List[string]]::new()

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

function Dokonci($proces, [string] $meno = 'konto') {
    Over $proces.WaitForExit(180000) 'program iného konta neskončil'
    Get-Content "$praca\$meno.txt" -Raw
}

function AkoKonto([pscredential] $konto, [string] $prikazy) { Dokonci (SpustiAkoKonto $konto $prikazy) }

# Náhodné heslo sa nikdy nevypíše a so strojom zanikne.
function NoveHeslo([string] $meno, [switch] $nove) {
    $znaky = [char[]](48..57 + 65..90 + 97..122)
    $tajne = -join (1..12 | ForEach-Object { $znaky[[Security.Cryptography.RandomNumberGenerator]::GetInt32($znaky.Count)] }) + 'a1'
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
'@
function NajdiOkienko { [Zora.Okienka]::FindWindowW([NullString]::Value, 'ZORA') }

function CakajNaOkienko($proces) {
    for ($i = 0; $i -lt 240 -and (NajdiOkienko) -eq [IntPtr]::Zero; $i++) {
        Over (-not $proces.HasExited) "okienko sa neukázalo a okno skončilo: $(Get-Content "$praca\beh.txt" -Raw -ErrorAction SilentlyContinue)"
        Start-Sleep -Milliseconds 250
    }
    $okienko = NajdiOkienko
    Over ($okienko -ne [IntPtr]::Zero) 'okienko sa neukázalo'
    Start-Sleep -Milliseconds 500
    $text = ''
    $cast = [IntPtr]::Zero
    while (($cast = [Zora.Okienka]::FindWindowExW($okienko, $cast, 'Static', [NullString]::Value)) -ne [IntPtr]::Zero) {
        $riadky = [Text.StringBuilder]::new(4096)
        $null = [Zora.Okienka]::InternalGetWindowText($cast, $riadky, 4096)
        $text += $riadky.ToString()
    }
    $script:text = $text
    $okienko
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

function Vyprsi([string] $naco, [int] $sekund, [scriptblock] $kym) {
    for ($i = 0; $i -lt $sekund * 4; $i++) { if (& $kym) { return }; Start-Sleep -Milliseconds 250 }
    throw "nedočkal som sa: $naco"
}

function Sprava([string] $druh, [string] $nazov, $riadky) {
    $text = ($riadky -join "`n").Replace('%', '%25').Replace("`r", '').Replace("`n", '%0A')
    Write-Output "::$druh title=${nazov}::$text"
}

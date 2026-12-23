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

function Sprava([string] $druh, [string] $nazov, $riadky) {
    $text = ($riadky -join "`n").Replace('%', '%25').Replace("`r", '').Replace("`n", '%0A')
    Write-Output "::$druh title=${nazov}::$text"
}

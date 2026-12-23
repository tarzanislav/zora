# Spoločné časti skriptov na podpis vydania. Samé o sebe nič nerobia.
# Bajty sa zapisujú malými šestnástkovými číslicami. Verejný kľúč je X a Y, podpis r a s za sebou.
Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Core

# Priečinok vlastníka v jeho profile, mimo repozitára: skripty, jeho dva verejné kľúče, posledné
# zverejnené vydanie a v priečinku „vydanie“ to nové.
$Moje = Join-Path ([Environment]::GetFolderPath('UserProfile')) 'ZORA-podpis'
$MojeKluce = Join-Path $Moje 'moje-kluce.txt'
$Predosle = Join-Path $Moje 'Zora.exe'
$Nove = Join-Path $Moje 'vydanie\Zora.exe'
$Zoznam = Join-Path $Moje 'vydanie\zora-vydanie.json'
$Podpisy = Join-Path $Moje 'vydanie\zora-vydanie.podpis'

# Súbory stiahnuté z GitHubu môže zmeniť každý, kto zapíše do repozitára, aj tento skript.
if ($PSScriptRoot -ne (Join-Path $Moje 'nastroje')) {
    throw "Spúšťaj iba vlastnú kópiu skriptov z priečinka $(Join-Path $Moje 'nastroje')."
}

# Kde je súkromný kľúč. Názvy patria časti Windows, ktorá kľúče spravuje. Kľúč, ktorý vytvoril program
# od výrobcu, nájde Windows podľa certifikátu.
$Uloziska = @{
    kluc    = 'Microsoft Smart Card Key Storage Provider'
    pocitac = 'Microsoft Platform Crypto Provider'
}

function Hex([byte[]] $Bajty) { ([BitConverter]::ToString($Bajty) -replace '-').ToLowerInvariant() }

function Bajty([string] $Hex) {
    $bajty = New-Object byte[] ($Hex.Length / 2)
    for ($i = 0; $i -lt $bajty.Length; $i++) { $bajty[$i] = [Convert]::ToByte($Hex.Substring(2 * $i, 2), 16) }
    , $bajty
}

function Odtlacok([byte[]] $Bajty) {
    $sha = [Security.Cryptography.SHA256]::Create()
    try { Hex ($sha.ComputeHash($Bajty)) } finally { $sha.Dispose() }
}

# Názov kľúča a kľúč. Kým nie sú nastavené oba, ďalej sa nejde.
function CitajKluce([string] $Text) {
    $kluce = [ordered]@{}
    foreach ($riadok in $Text -split "\r?\n") {
        if ($riadok -cmatch '^(hlavny|zalozny):\s*([0-9a-f]{128})\s*$') { $kluce[$Matches[1]] = $Matches[2] }
    }
    if ($kluce.Count -ne 2) { throw 'Chýba hlavný alebo záložný kľúč.' }
    $kluce
}

function CitajMojeKluce {
    if (-not (Test-Path -LiteralPath $MojeKluce)) { throw "Chýba $MojeKluce. Vytvorí ho skript vytvor-kluc.ps1." }
    CitajKluce ([IO.File]::ReadAllText($MojeKluce))
}

# Odtlačok kľúča po štvoriciach, aby sa dal porovnať s tým na papieri.
function OdtlacokKluca([string] $Kluc) { (Odtlacok (Bajty $Kluc)) -replace '(.{4})(?=.)', '$1 ' }

# Prečíta Zora.exe bez spustenia: verziu, commit a zabudované kľúče. Iný program a zostavu, ktorá nie je
# zo značky vydania, odmietne.
function CitajProgram([string] $Subor) {
    if (-not (Test-Path -LiteralPath $Subor)) { throw "Chýba súbor $Subor." }
    $bajty = [IO.File]::ReadAllBytes($Subor)
    # V tomto kódovaní je každý bajt jeden znak, takže miesto v texte je aj miesto v súbore.
    $text = [Text.Encoding]::GetEncoding(28591).GetString($bajty)
    $presne = [StringComparison]::Ordinal
    $znacka = "ZORA-PECIATKA`n"
    $od = $text.IndexOf($znacka, $presne)
    $do = $text.IndexOf("ZORA-PECIATKA-KONIEC`n", $presne)
    if ($od -lt 0 -or $do -lt $od -or $od -ne $text.LastIndexOf($znacka, $presne)) {
        throw "V súbore $Subor chýba pečiatka s verziou a kľúčmi. Nie je to vydanie ZORY."
    }
    $od += $znacka.Length
    $peciatka = [Text.Encoding]::UTF8.GetString($bajty, $od, $do - $od)
    if (-not ($peciatka -cmatch '(?s)^verzia: (\d+\.\d+\.\d+)\ncommit: ([0-9a-f]*)\nvydanie: ([^\n]*)\nadresa: ([^\n]*)\n(.*)$')) {
        throw "Pečiatka v súbore $Subor má iný tvar."
    }
    $verzia, $commit, $vydanie, $adresa, $kluce = $Matches[1..5]
    if ($commit.Length -ne 40 -or $vydanie -cne "v$verzia") {
        throw "$Subor nie je vydanie, ale vývojová zostava. Stiahni ten z konceptu vydania na GitHube."
    }
    if ($adresa -cne 'https://github.com/tarzanislav/zora/releases') { throw "$Subor je skúšobná zostava, nové verzie hľadá inde." }
    switch ([BitConverter]::ToUInt16($bajty, [BitConverter]::ToInt32($bajty, 0x3c) + 4)) {
        0x8664 { $procesor = 'x64' }
        0xaa64 { $procesor = 'arm64' }
        default { throw "$Subor je pre neznámy procesor." }
    }
    [pscustomobject]@{
        Verzia = $verzia; Commit = $commit; Procesor = $procesor; Velkost = $bajty.Length; Odtlacok = Odtlacok $bajty
        Kluce = CitajKluce $kluce
    }
}

# Nové vydanie smie veriť iba dvom kľúčom vlastníka. Oba odtlačky ukáže, pri rozdiele sa zastaví.
function PorovnajKluce($Program, $Kluce) {
    'Zora.exe verí týmto kľúčom:'
    foreach ($meno in $Kluce.Keys) { "  $($meno.PadRight(8)) $(OdtlacokKluca $Program.Kluce[$meno])" }
    foreach ($meno in $Kluce.Keys) {
        if ($Program.Kluce[$meno] -cne $Kluce[$meno]) {
            throw "Kľúč $meno v Zora.exe nie je ten tvoj z $MojeKluce. Ak si ho nemenil, niekto ho podstrčil do repozitára. Nepodpisuj a nezverejňuj to."
        }
    }
    'Oba sú tvoje.'
}

# Presné znenie zoznamu. Iné, hoci s rovnakým významom, sa neuzná.
function TextZoznamu($Program, [string] $Vydane) {
    @"
{
  "format": 1,
  "druh": "zora-vydanie",
  "vydane": "$Vydane",
  "verzia": "$($Program.Verzia)",
  "subory": [
    { "nazov": "Zora.exe", "architektura": "$($Program.Procesor)", "velkost": $($Program.Velkost), "sha256": "$($Program.Odtlacok)" }
  ]
}

"@ -replace "`r"
}

# Overí, že zoznam patrí k programu, a vráti jeho bajty.
function CitajZoznam($Program) {
    $bajty = [IO.File]::ReadAllBytes($Zoznam)
    $text = [Text.Encoding]::UTF8.GetString($bajty)
    $tvar = $text -cmatch '"vydane": "(\d{4}-\d\d-\d\d)"'
    # Obyčajné porovnanie v PowerShelli by neviditeľné znaky preskočilo.
    if (-not $tvar -or -not [string]::Equals($text, (TextZoznamu $Program $Matches[1]), [StringComparison]::Ordinal)) {
        throw "$Zoznam nepatrí k tomuto Zora.exe alebo ho niekto zmenil."
    }
    , $bajty
}

# Podpisy zoznamu týmito kľúčmi: názov kľúča a podpis. Či platia, tu ešte nie je isté. Súbor sa číta
# rovnako prísne ako v ZORE (parse_signatures), prekáža aj značka kódovania na začiatku.
function CitajPodpisy($Kluce) {
    $text = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($Podpisy))
    foreach ($riadok in ($text -replace "\r?\n\z") -split "\r?\n") {
        if (-not ($riadok -cmatch '\A([0-9a-f]{64}) ([0-9a-f]{128})\z')) { throw "$Podpisy je poškodený." }
        $kto, $podpis = $Matches[1..2]
        foreach ($meno in $Kluce.Keys) {
            if ((Odtlacok (Bajty $Kluce[$meno])) -ceq $kto) { [pscustomobject]@{ Meno = $meno; Podpis = $podpis } }
        }
    }
}

# Verejný kľúč pre Windows. Pred ním je hlavička: ECDSA P-256 a dĺžka súradnice 32. Bod inej krivky
# Windows odmietne.
function PreWindows([string] $Kluc) {
    [Security.Cryptography.CngKey]::Import((Bajty "4543533120000000$Kluc"), [Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob)
}

function PlatiPodlaWindows([string] $Kluc, [string] $Sprava, [string] $Podpis) {
    $verejny = PreWindows $Kluc
    $ecdsa = New-Object Security.Cryptography.ECDsaCng $verejny
    try { $ecdsa.VerifyHash((Bajty $Sprava), (Bajty $Podpis)) } finally { $ecdsa.Dispose(); $verejny.Dispose() }
}

function VerejnyKluc($Kluc) {
    $verejny = Hex ($Kluc.Export([Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob) | Select-Object -Skip 8)
    if ($verejny.Length -ne 128) { throw 'Nie je to kľúč P-256.' }
    (PreWindows $verejny).Dispose()
    $verejny
}

# Certifikát, ktorý v programe od výrobcu dostal názov ZORA-hlavny alebo ZORA-zalozny. Ostatné certifikáty
# v počítači sú súkromná vec vlastníka, skript ich nečíta ani nevypisuje.
function MojCertifikat([string] $Ktory) {
    $najdene = @(Get-ChildItem Cert:\CurrentUser\My | Where-Object { $_.Subject -ceq "CN=ZORA-$Ktory" })
    if (-not $najdene) { throw "Certifikát s názvom ZORA-$Ktory tu nie je. Zasuň kľúč a chvíľu počkaj." }
    if ($najdene.Count -gt 1) { throw "Certifikátov s názvom ZORA-$Ktory je tu viac. Staré zmaž v programe certmgr.msc, v časti Osobné." }
    $najdene[0]
}

# Otvorí súkromný kľúč a vráti, čím sa podpisuje. PIN si vypýta Windows.
function OtvorKluc([string] $Ktory, [string] $Kde) {
    try {
        $kluc = if ($Kde -eq 'certifikat') {
            [Security.Cryptography.X509Certificates.ECDsaCertificateExtensions]::GetECDsaPrivateKey((MojCertifikat $Ktory))
        } else {
            $poskytovatel = [Security.Cryptography.CngProvider]::new($Uloziska[$Kde])
            [Security.Cryptography.ECDsaCng]::new([Security.Cryptography.CngKey]::Open("ZORA-$Ktory", $poskytovatel))
        }
        if ($null -eq $kluc) { throw 'Certifikát nemá kľúč na podpis.' }
        $kluc
    } catch {
        throw "Kľúč $Ktory sa nedá otvoriť. Je zasunutý ten správny? $($_.Exception.Message)"
    }
}

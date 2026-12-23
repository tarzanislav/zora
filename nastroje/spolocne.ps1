# Spoločné časti skriptov na podpis vydania. Samé o sebe nič nerobia.
# Bajty sa zapisujú malými šestnástkovými číslicami. Verejný kľúč je X a Y, podpis r a s za sebou.
Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Core

$Zoznam = 'zora-vydanie.json'
$Podpisy = 'zora-vydanie.podpis'

# Kde môže byť súkromný kľúč. Názvy patria časti Windows, ktorá kľúče spravuje.
$Uloziska = @{
    kluc     = 'Microsoft Smart Card Key Storage Provider'
    pocitac  = 'Microsoft Platform Crypto Provider'
    skuska   = 'Microsoft Software Key Storage Provider'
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
    $verejne = [ordered]@{}
    foreach ($riadok in $Text -split "\r?\n") {
        if ($riadok -cmatch '^(hlavny|zalozny):\s*([0-9a-f]{128})\s*$') { $verejne[$Matches[1]] = $Matches[2] }
    }
    if ($verejne.Count -ne 2) { throw 'Verejné kľúče nie sú nastavené, chýba hlavný alebo záložný.' }
    $verejne
}

function CitajSuborKlucov([string] $Subor) {
    if (-not $Subor) { $Subor = Join-Path $PSScriptRoot 'verejne-kluce.txt' }
    CitajKluce ([IO.File]::ReadAllText((Resolve-Path -LiteralPath $Subor).ProviderPath))
}

# Prečíta Zora.exe bez spustenia: verziu, commit a zabudované kľúče. Iný program odmietne.
function CitajProgram([string] $Priecinok, $Verejne) {
    $bajty = [IO.File]::ReadAllBytes((Join-Path $Priecinok 'Zora.exe'))
    # V tomto kódovaní je každý bajt jeden znak, takže miesto v texte je aj miesto v súbore.
    $text = [Text.Encoding]::GetEncoding(28591).GetString($bajty)
    $presne = [StringComparison]::Ordinal
    $znacka = "ZORA-PECIATKA`n"
    $od = $text.IndexOf($znacka, $presne)
    $do = $text.IndexOf("ZORA-PECIATKA-KONIEC`n", $presne)
    if ($od -lt 0 -or $do -lt $od -or $od -ne $text.LastIndexOf($znacka, $presne)) {
        throw 'V Zora.exe chýba pečiatka s verziou a kľúčmi. Nie je to vydanie ZORY.'
    }
    $od += $znacka.Length
    $peciatka = [Text.Encoding]::UTF8.GetString($bajty, $od, $do - $od)
    if (-not ($peciatka -cmatch '(?s)^verzia: (\d+\.\d+\.\d+)\ncommit: ([0-9a-f]*)\n(.*)$')) { throw 'Pečiatka v Zora.exe má iný tvar.' }
    $verzia, $commit, $kluce = $Matches[1..3]
    if ($commit.Length -ne 40) { throw 'V Zora.exe chýba commit, takže nevznikol na GitHube. Nepodpisuj ho.' }
    $zabudovane = CitajKluce $kluce
    foreach ($meno in $Verejne.Keys) {
        if ($zabudovane[$meno] -cne $Verejne[$meno]) { throw "Zora.exe verí inému kľúču ($meno), než je v súbore s verejnými kľúčmi. Nepodpisuj ho." }
    }
    switch ([BitConverter]::ToUInt16($bajty, [BitConverter]::ToInt32($bajty, 0x3c) + 4)) {
        0x8664 { $procesor = 'x64' }
        0xaa64 { $procesor = 'arm64' }
        default { throw 'Zora.exe je pre neznámy procesor.' }
    }
    [pscustomobject]@{ Verzia = $verzia; Commit = $commit; Procesor = $procesor; Velkost = $bajty.Length; Odtlacok = Odtlacok $bajty }
}

# Presné znenie zoznamu. Iné, hoci s rovnakým významom, sa neuzná.
function TextZoznamu($Program, [string] $Poradie, [string] $Vydane) {
    @"
{
  "format": 1,
  "druh": "zora-vydanie",
  "poradie": $Poradie,
  "vydane": "$Vydane",
  "verzia": "$($Program.Verzia)",
  "subory": [
    { "nazov": "Zora.exe", "architektura": "$($Program.Procesor)", "velkost": $($Program.Velkost), "sha256": "$($Program.Odtlacok)" }
  ]
}

"@ -replace "`r"
}

# Overí, že zoznam v priečinku patrí k programu, a vráti jeho bajty.
function CitajZoznam([string] $Priecinok, $Program) {
    $bajty = [IO.File]::ReadAllBytes((Join-Path $Priecinok $Zoznam))
    $text = [Text.Encoding]::UTF8.GetString($bajty)
    $tvar = $text -cmatch '(?s)"poradie": (\d{12}),\s+"vydane": "(\d{4}-\d\d-\d\d)"'
    if (-not $tvar -or $text -cne (TextZoznamu $Program $Matches[1] $Matches[2])) { throw "$Zoznam nepatrí k tomuto Zora.exe alebo ho niekto zmenil." }
    , $bajty
}

# Podpisy zoznamu známymi kľúčmi: názov kľúča a podpis. Či platia, tu ešte nie je isté.
function CitajPodpisy([string] $Priecinok, $Verejne) {
    foreach ($riadok in [IO.File]::ReadAllLines((Join-Path $Priecinok $Podpisy))) {
        if (-not ($riadok -cmatch '^([0-9a-f]{64}) ([0-9a-f]{128})$')) { throw "$Podpisy je poškodený." }
        $kto, $podpis = $Matches[1..2]
        foreach ($meno in $Verejne.Keys) {
            if ((Odtlacok (Bajty $Verejne[$meno])) -ceq $kto) { [pscustomobject]@{ Meno = $meno; Podpis = $podpis } }
        }
    }
}

function PlatiPodlaWindows([string] $Kluc, [string] $Sprava, [string] $Podpis) {
    # Pred kľúčom je hlavička Windows: ECDSA P-256 a dĺžka súradnice 32.
    $verejny = [Security.Cryptography.CngKey]::Import((Bajty "4543533120000000$Kluc"), [Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob)
    $ecdsa = New-Object Security.Cryptography.ECDsaCng $verejny
    try { $ecdsa.VerifyHash((Bajty $Sprava), (Bajty $Podpis)) } finally { $ecdsa.Dispose(); $verejny.Dispose() }
}

function VerejnyKluc($Kluc) { Hex ($Kluc.Export([Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob)[8..71]) }

# Certifikáty tohto konta s kľúčom P-256, ktorým sa dá podpisovať, aj s ich verejným kľúčom.
function Certifikaty {
    foreach ($certifikat in Get-ChildItem Cert:\CurrentUser\My) {
        $kluc = $certifikat.PublicKey
        if ($certifikat.HasPrivateKey -and $kluc.EncodedParameters -and (Hex $kluc.EncodedParameters.RawData) -eq '06082a8648ce3d030107') {
            [pscustomobject]@{ Certifikat = $certifikat; Kluc = Hex ($kluc.EncodedKeyValue.RawData[1..64]) }
        }
    }
}

function SukromnyKluc($Certifikat) {
    [Security.Cryptography.X509Certificates.ECDsaCertificateExtensions]::GetECDsaPrivateKey($Certifikat)
}

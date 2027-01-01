# Spoločné časti skriptov na podpis vydania. Samé o sebe nič nerobia.
# Bajty sa zapisujú malými šestnástkovými číslicami. Vydanie má dva podpisy naraz, ECDSA P-384
# a SLH-DSA-SHA2-128s, a platí iba s oboma.
Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Core

# Priečinok vlastníka v jeho profile, mimo repozitára: skripty a nástroj, jeho verejné kľúče, tajné kľúče
# v súboroch, posledné zverejnené vydanie a v priečinku „vydanie“ to nové.
$Moje = Join-Path ([Environment]::GetFolderPath('UserProfile')) 'ZORA-podpis'
$MojeKluce = Join-Path $Moje 'moje-kluce.txt'
$Predosle = Join-Path $Moje 'Zora.exe'
$Nove = Join-Path $Moje 'vydanie\Zora.exe'
$Zoznam = Join-Path $Moje 'vydanie\zora-vydanie.json'
$SuborPodpisu = Join-Path $Moje 'vydanie\zora-vydanie.podpis'
$Tajne = Join-Path $Moje 'kluce'
$Nastroj = Join-Path $Moje 'nastroje\Zora-podpis.exe'
$MojNastroj = Join-Path $Moje 'moj-nastroj.txt'

# Súbory stiahnuté z GitHubu môže zmeniť každý, kto zapíše do repozitára, aj tento skript.
if ($PSScriptRoot -ne (Join-Path $Moje 'nastroje')) {
    throw "Spúšťaj iba vlastnú kópiu skriptov z priečinka $(Join-Path $Moje 'nastroje')."
}

# Hardvérový kľúč. Názov patrí časti Windows, ktorá s ním pracuje.
$Karta = 'Microsoft Smart Card Key Storage Provider'

# Účel podpisu. Podpis na iný účel ZORA neprijme.
$Ucel = 'ZORA vydanie v1'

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

# Verejné kľúče podľa označenia riadka, napríklad „hlavny-p384“.
function CitajRiadky([string] $Text) {
    $riadky = @{}
    foreach ($riadok in $Text -split "\r?\n") {
        if ($riadok -cmatch '^((?:hlavny|zalozny)-p384):\s*(04[0-9a-f]{192})\s*$' -or $riadok -cmatch '^((?:hlavny|zalozny)-slhdsa):\s*([0-9a-f]{64})\s*$') {
            $riadky[$Matches[1]] = $Matches[2]
        }
    }
    $riadky
}

# Hlavná a záložná dvojica, oba kľúče pod sebou. Kým nie sú nastavené obe, ďalej sa nejde.
function CitajKluce([string] $Text) {
    $riadky = CitajRiadky $Text
    $kluce = [ordered]@{}
    foreach ($meno in 'hlavny', 'zalozny') {
        $p384, $slhdsa = $riadky["$meno-p384"], $riadky["$meno-slhdsa"]
        if (-not $p384 -or -not $slhdsa) { throw "Chýba dvojica kľúčov $meno." }
        $kluce[$meno] = "$p384`n$slhdsa"
    }
    $kluce
}

function CitajMojeKluce {
    if (-not (Test-Path -LiteralPath $MojeKluce)) { throw "Chýba $MojeKluce. Vytvorí ho skript vytvor-kluc.ps1." }
    CitajKluce ([IO.File]::ReadAllText($MojeKluce))
}

# Odtlačok dvojice po štvoriciach, aby sa dal porovnať s tým na papieri.
function OdtlacokDvojice([string] $Dvojica) { (Odtlacok ([Text.Encoding]::ASCII.GetBytes($Dvojica))) -replace '(.{4})(?=.)', '$1 ' }

# Zora-podpis.exe dostane tajný kľúč do rúk. Vlastník ho preto raz schváli podľa odtlačku z GitHubu
# a odvtedy sa spustí iba ten istý súbor.
function OverNastroj {
    if (-not (Test-Path -LiteralPath $Nastroj)) { throw "Chýba $Nastroj. Kde ho vziať, je v návode na vydanie." }
    $odtlacok = Odtlacok ([IO.File]::ReadAllBytes($Nastroj))
    if (Test-Path -LiteralPath $MojNastroj) {
        if ([IO.File]::ReadAllText($MojNastroj).Trim() -ceq $odtlacok) { return }
        throw "Zora-podpis.exe je iný než ten, ktorý si schválil. Ak si ho nemenil ty, nič nepodpisuj. Ak áno, zmaž $MojNastroj a schváľ nový."
    }
    'Zora-podpis.exe ešte nie je schválený. Jeho odtlačok nájdi na GitHube pri úlohe „Podpisový nástroj“.'
    $napisany = ((Read-Host 'Napíš alebo vlož aspoň prvých 16 znakov odtlačku') -replace '\s').ToLowerInvariant()
    if ($napisany.Length -lt 16 -or -not $odtlacok.StartsWith($napisany, [StringComparison]::Ordinal)) {
        throw 'Odtlačok nesedí. Nástroj nepoužívaj a stiahni ho znova.'
    }
    [IO.File]::WriteAllText($MojNastroj, $odtlacok)
    'Nástroj je schválený.'
}

# Spustí nástroj a vráti, čo vypísal. Dôvod chyby a otázku na heslo ukáže nástroj sám.
function SpustiNastroj([string[]] $Parametre) {
    $vypis = & $Nastroj @Parametre
    if ($LASTEXITCODE -ne 0) { throw 'Zora-podpis.exe skončil chybou, dôvod je nad touto správou.' }
    $vypis
}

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

# Nové vydanie smie veriť iba dvom dvojiciam vlastníka. Oba odtlačky ukáže, pri rozdiele sa zastaví.
function PorovnajKluce($Program, $Kluce) {
    'Zora.exe verí týmto dvojiciam kľúčov:'
    foreach ($meno in $Kluce.Keys) { "  $($meno.PadRight(8)) $(OdtlacokDvojice $Program.Kluce[$meno])" }
    foreach ($meno in $Kluce.Keys) {
        if ($Program.Kluce[$meno] -cne $Kluce[$meno]) {
            throw "Dvojica $meno v Zora.exe nie je tá tvoja z $MojeKluce. Ak si ju nemenil, niekto ju podstrčil do repozitára. Nepodpisuj a nezverejňuj to."
        }
    }
    'Obe sú tvoje.'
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

# Podpisované bajty: účel, koniec riadka a zoznam.
function Sprava([byte[]] $Bajty) {
    , [byte[]] ([Text.Encoding]::ASCII.GetBytes("$Ucel`n") + $Bajty)
}

# Verejný kľúč P-384 tak, ako je v súbore kľúčov. Kľúč inej krivky sa nepoužije.
function VerejnyKluc($Kluc) {
    $verejny = Hex ($Kluc.Export([Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob) | Select-Object -Skip 8)
    if ($verejny.Length -ne 192) { throw 'Nie je to kľúč P-384.' }
    # Hlavička pre Windows: ECDSA P-384 a dĺžka súradnice 48. Bod inej krivky tu neprejde.
    [Security.Cryptography.CngKey]::Import((Bajty "4543533330000000$verejny"), [Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob).Dispose()
    "04$verejny"
}

# Certifikát, ktorý v programe od výrobcu dostal názov ZORA-hlavny alebo ZORA-zalozny. Ostatné certifikáty
# v počítači sú súkromná vec vlastníka, skript ich nečíta ani nevypisuje.
function MojCertifikat([string] $Ktory) {
    $najdene = @(Get-ChildItem Cert:\CurrentUser\My | Where-Object { $_.Subject -ceq "CN=ZORA-$Ktory" })
    if (-not $najdene) { throw "Certifikát s názvom ZORA-$Ktory tu nie je. Zasuň kľúč a chvíľu počkaj." }
    if ($najdene.Count -gt 1) { throw "Certifikátov s názvom ZORA-$Ktory je tu viac. Staré zmaž v programe certmgr.msc, v časti Osobné." }
    $najdene[0]
}

# Otvorí kľúč P-384 v zariadení a vráti, čím sa podpisuje. PIN si vypýta Windows.
function OtvorKluc([string] $Ktory, [string] $Kde) {
    try {
        $kluc = if ($Kde -eq 'certifikat') {
            [Security.Cryptography.X509Certificates.ECDsaCertificateExtensions]::GetECDsaPrivateKey((MojCertifikat $Ktory))
        } else {
            $poskytovatel = [Security.Cryptography.CngProvider]::new($Karta)
            [Security.Cryptography.ECDsaCng]::new([Security.Cryptography.CngKey]::Open("ZORA-$Ktory", $poskytovatel))
        }
        if ($null -eq $kluc) { throw 'Certifikát nemá kľúč na podpis.' }
        $kluc
    } catch {
        throw "Kľúč $Ktory sa nedá otvoriť. Je zasunutý ten správny? $($_.Exception.Message)"
    }
}

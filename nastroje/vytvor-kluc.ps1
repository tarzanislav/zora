#Requires -Version 5.1
<#
Vytvorí podpisový kľúč ZORY a vypíše jeho verejnú časť. Súkromná časť vznikne v zariadení a nedá sa
z neho skopírovať, skript ju nevidí. Na PIN sa pýta Windows. Nič sa nesťahuje ani neposiela.

  vytvor-kluc.ps1 -Ktory hlavny                   v hardvérovom kľúči zasunutom do počítača
  vytvor-kluc.ps1 -Ktory hlavny -Kde certifikat   kľúč aj s certifikátom už vytvoril program od výrobcu
  vytvor-kluc.ps1 -Ktory hlavny -Kde pocitac      dočasne v čipe TPM tohto počítača

Druhé spustenie nič nevytvorí, iba znova ukáže ten istý verejný kľúč.
#>
param(
    [Parameter(Mandatory = $true)] [ValidateSet('hlavny', 'zalozny')] [string] $Ktory,
    [ValidateSet('kluc', 'certifikat', 'pocitac', 'skuska')] [string] $Kde = 'kluc'
)
. (Join-Path $PSScriptRoot 'spolocne.ps1')

function Ukaz([string] $Kluc) {
    ''
    'Verejný kľúč, tento celý riadok patrí do súboru verejne-kluce.txt. Tajný nie je:'
    "${Ktory}: $Kluc"
    "Odtlačok kľúča: $(Odtlacok (Bajty $Kluc))"
}

if ($Kde -eq 'certifikat') {
    $najdene = @(Certifikaty)
    if (-not $najdene) { throw 'V počítači nie je certifikát s kľúčom P-256. Zasuň kľúč a vytvor ho programom od výrobcu.' }
    foreach ($najdeny in $najdene) {
        $sukromny = SukromnyKluc $najdeny.Certifikat
        $miesto = $sukromny.Key.Provider.Provider
        $sukromny.Dispose()
        ''
        "Certifikát $($najdeny.Certifikat.Subject), uložený: $miesto"
        if ($miesto -ne $Uloziska.kluc) { Write-Warning 'Tento kľúč nie je v hardvérovom kľúči.' }
        Ukaz $najdeny.Kluc
    }
    return
}

if ($Kde -eq 'skuska' -and $env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') { throw 'Skúšobný kľúč vznikne iba na jednorazovom stroji.' }
$poskytovatel = [Security.Cryptography.CngProvider]::new($Uloziska[$Kde])
$opacny = @{ hlavny = 'zalozny'; zalozny = 'hlavny' }[$Ktory]
if ([Security.Cryptography.CngKey]::Exists("ZORA-$opacny", $poskytovatel)) {
    throw "Na tomto zariadení už je $opacny kľúč. Keby sa stratilo, prídeš o oba, preto použi druhé zariadenie."
}
if ([Security.Cryptography.CngKey]::Exists("ZORA-$Ktory", $poskytovatel)) {
    'Kľúč tu už je, nový nevytváram.'
    $kluc = [Security.Cryptography.CngKey]::Open("ZORA-$Ktory", $poskytovatel)
} else {
    'ZORA potrebuje dva kľúče na dvoch zariadeniach: hlavný maj pri sebe, záložný odlož na inom mieste.'
    'Kľúč sa nedá skopírovať. Keď sa zariadenie stratí alebo pokazí, podpíše sa ďalšie vydanie druhým.'
    $parametre = [Security.Cryptography.CngKeyCreationParameters]::new()
    $parametre.Provider = $poskytovatel
    if ($Kde -eq 'pocitac') {
        Write-Warning 'Kľúč bude iba v tomto počítači. Zanikne s preinštalovaním Windows, výmenou dosky alebo vymazaním TPM. Je to dočasné riešenie, čím skôr prejdi na hardvérový kľúč.'
        # Bez PIN-u by v tomto konte mohol podpisovať každý program.
        $parametre.UIPolicy = [Security.Cryptography.CngUIPolicy]::new('ForceHighProtection', 'ZORA', 'Podpis vydania ZORY')
    }
    $null = Read-Host "Vytvorím kľúč $Ktory. Pokračuj klávesom Enter, zrušíš to cez Ctrl+C"
    try {
        $kluc = [Security.Cryptography.CngKey]::Create([Security.Cryptography.CngAlgorithm]::ECDsaP256, "ZORA-$Ktory", $parametre)
    } catch {
        if ($Kde -eq 'kluc') { Write-Warning 'Windows v tomto zariadení kľúč nevytvoril. Vytvor ho programom od výrobcu, aj s certifikátom, a pridaj -Kde certifikat.' }
        throw
    }
}
# Z hardvérového kľúča sa kopírovať nedá nikdy, pri ostatných to treba overiť.
if ($Kde -ne 'kluc' -and $kluc.ExportPolicy -ne 'None') { throw 'Kľúč by sa dal skopírovať, nepoužívaj ho.' }
Ukaz (VerejnyKluc $kluc)

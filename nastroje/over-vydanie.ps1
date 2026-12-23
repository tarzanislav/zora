#Requires -Version 5.1
<#
Overí podpísané vydanie: Zora.exe, zora-vydanie.json a zora-vydanie.podpis v jednom priečinku.
Podpis overí dvakrát, cez Windows tak ako ZORA a vlastným výpočtom, ktorý od Windows nezávisí.
Nič nemení, nesťahuje ani neposiela a Zora.exe nespúšťa.

  over-vydanie.ps1 -Priecinok C:\Vydanie
#>
param(
    [Parameter(Mandatory = $true)] [string] $Priecinok,
    [string] $SuborKlucov
)
. (Join-Path $PSScriptRoot 'spolocne.ps1')

# ---- Vlastné overenie ECDSA (FIPS 186-5) na krivke P-256 (SP 800-186) ----

function Cislo([string] $Hex) { [bigint]::Parse("0$Hex", [Globalization.NumberStyles]::AllowHexSpecifier, [Globalization.CultureInfo]::InvariantCulture) }

$P = Cislo 'ffffffff00000001000000000000000000000000ffffffffffffffffffffffff'
$N = Cislo 'ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551'
$B = Cislo '5ac635d8aa3a93e7b3ebbd55769886bc651d06b0cc53b0f63bce3c3e27d2604b'
$G = (Cislo '6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296'), (Cislo '4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5')

function Zvysok($Cislo, $Modul) {
    $zvysok = [bigint]::Remainder($Cislo, $Modul)
    if ($zvysok.Sign -lt 0) { $zvysok + $Modul } else { $zvysok }
}

function Obratene($Cislo, $Modul) { [bigint]::ModPow((Zvysok $Cislo $Modul), $Modul - [bigint]2, $Modul) }

# Súčet dvoch bodov krivky; $null je bod v nekonečne.
function Sucet($A, $C) {
    if ($null -eq $A) { return $C }
    if ($null -eq $C) { return $A }
    if ($A[0] -ne $C[0]) {
        $sklon = ($C[1] - $A[1]) * (Obratene ($C[0] - $A[0]) $P)
    } elseif ($A[1] -eq $C[1] -and -not $A[1].IsZero) {
        $sklon = ([bigint]3 * $A[0] * $A[0] - [bigint]3) * (Obratene ([bigint]2 * $A[1]) $P)
    } else { return $null }
    $x = Zvysok ($sklon * $sklon - $A[0] - $C[0]) $P
    $x, (Zvysok ($sklon * ($A[0] - $x) - $A[1]) $P)
}

function Nasobok($Kolko, $Bod) {
    $vysledok = $null
    while (-not $Kolko.IsZero) {
        if (-not $Kolko.IsEven) { $vysledok = Sucet $vysledok $Bod }
        $Bod = Sucet $Bod $Bod
        $Kolko = [bigint]::Divide($Kolko, [bigint]2)
    }
    $vysledok
}

function PlatiPodlaVypoctu([string] $Kluc, [string] $Sprava, [string] $Podpis) {
    $bod = (Cislo $Kluc.Substring(0, 64)), (Cislo $Kluc.Substring(64))
    $r = Cislo $Podpis.Substring(0, 64)
    $s = Cislo $Podpis.Substring(64)
    if ($r.IsZero -or $s.IsZero -or $r -ge $N -or $s -ge $N) { return $false }
    if ($bod[0] -ge $P -or $bod[1] -ge $P) { return $false }
    # Bod musí ležať na krivke y^2 = x^3 - 3x + b.
    if (-not (Zvysok ($bod[1] * $bod[1] - $bod[0] * $bod[0] * $bod[0] + [bigint]3 * $bod[0] - $B) $P).IsZero) { return $false }
    $w = Obratene $s $N
    $prvy = Nasobok (Zvysok ((Cislo $Sprava) * $w) $N) $G
    $druhy = Nasobok (Zvysok ($r * $w) $N) $bod
    $spolu = Sucet $prvy $druhy
    $null -ne $spolu -and (Zvysok $spolu[0] $N) -eq $r
}

# ---- Overenie vydania ----

$Priecinok = (Resolve-Path -LiteralPath $Priecinok).ProviderPath
$verejne = CitajSuborKlucov $SuborKlucov
$program = CitajProgram $Priecinok $verejne
$sprava = Odtlacok (CitajZoznam $Priecinok $program)
$platne = foreach ($zaznam in CitajPodpisy $Priecinok $verejne) {
    $windows = PlatiPodlaWindows $verejne[$zaznam.Meno] $sprava $zaznam.Podpis
    if ($windows -ne (PlatiPodlaVypoctu $verejne[$zaznam.Meno] $sprava $zaznam.Podpis)) { throw 'Windows a vlastný výpočet sa nezhodli. Nezverejňuj to.' }
    if (-not $windows) { throw "Podpis kľúčom $($zaznam.Meno) neplatí. Nezverejňuj to." }
    $zaznam.Meno
}
if (-not $platne) { throw 'Chýba podpis známym kľúčom. Nezverejňuj to.' }

"V PORIADKU: ZORA $($program.Verzia), commit $($program.Commit)"
"SHA-256 Zora.exe: $($program.Odtlacok)"
"Podpísal kľúč: $($platne -join ', ')"

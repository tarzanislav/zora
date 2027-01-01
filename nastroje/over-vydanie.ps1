#Requires -Version 5.1
<#
Overí podpísané vydanie v priečinku ZORA-podpis\vydanie: Zora.exe, zora-vydanie.json a zora-vydanie.podpis.
Oba podpisy overí dvakrát: kódom, aký má ZORA (Zora-podpis.exe), a vlastným výpočtom v tomto skripte, ktorý
s ním nemá nič spoločné. Potom zistí, či by vydanie prijalo aj to posledné zverejnené, ktorého Zora.exe
máš v priečinku ZORA-podpis. Nič nemení, nesťahuje ani neposiela a Zora.exe nespúšťa.

  over-vydanie.ps1
  over-vydanie.ps1 -Prve    iba pri úplne prvom vydaní, keď ešte žiadne predošlé nie je
#>
param([switch] $Prve)
. (Join-Path $PSScriptRoot 'spolocne.ps1')

# ---- Vlastné overenie ECDSA (FIPS 186-5) na krivke P-384 (SP 800-186) ----

function Cislo([string] $Hex) { [bigint]::Parse("0$Hex", [Globalization.NumberStyles]::AllowHexSpecifier, [Globalization.CultureInfo]::InvariantCulture) }

$P = Cislo 'fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffeffffffff0000000000000000ffffffff'
$N = Cislo 'ffffffffffffffffffffffffffffffffffffffffffffffffc7634d81f4372ddf581a0db248b0a77aecec196accc52973'
$B = Cislo 'b3312fa7e23ee7e4988e056be3f82d19181d9c6efe8141120314088f5013875ac656398d8a2ed19d2a85c8edd3ec2aef'
$G = (Cislo 'aa87ca22be8b05378eb1c71ef320ad746e1d3b628ba79b9859f741e082542a385502f25dbf55296c3a545e3872760ab7'), (Cislo '3617de4a96262c6f5d9e98bf9292dc29f8f41dbd289a147ce9da3113b5f0b8c00a60b1ce1d7e819d7a431d7c90ea0e5f')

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

function PlatiP384([string] $Kluc, [byte[]] $Bajty, [string] $Podpis) {
    $sha = [Security.Cryptography.SHA384]::Create()
    $odtlacok = Cislo (Hex ($sha.ComputeHash($Bajty)))
    $bod = (Cislo $Kluc.Substring(2, 96)), (Cislo $Kluc.Substring(98))
    $r = Cislo $Podpis.Substring(0, 96)
    $s = Cislo $Podpis.Substring(96)
    if ($r.IsZero -or $s.IsZero -or $r -ge $N -or $s -ge $N) { return $false }
    if ($bod[0] -ge $P -or $bod[1] -ge $P) { return $false }
    # Bod musí ležať na krivke y^2 = x^3 - 3x + b.
    if (-not (Zvysok ($bod[1] * $bod[1] - $bod[0] * $bod[0] * $bod[0] + [bigint]3 * $bod[0] - $B) $P).IsZero) { return $false }
    $w = Obratene $s $N
    $prvy = Nasobok (Zvysok ($odtlacok * $w) $N) $G
    $druhy = Nasobok (Zvysok ($r * $w) $N) $bod
    $spolu = Sucet $prvy $druhy
    $null -ne $spolu -and (Zvysok $spolu[0] $N) -eq $r
}

# ---- Vlastné overenie SLH-DSA-SHA2-128s (FIPS 205) ----
# Podpis je náhoda (16 B), 14 listov s cestou k vrcholu (les FORS) a 7 vrstiev: 35 reťazí a cesta v strome
# s 512 listami. Overenie z nich stokrát po sebe počíta SHA-256 a na konci musí vyjsť verejný kľúč.

$Sha256 = [Security.Cryptography.SHA256]::Create()

function Spoj {
    $vsetko = New-Object IO.MemoryStream
    foreach ($cast in $args) { $vsetko.Write($cast, 0, $cast.Length) }
    , $vsetko.ToArray()
}

function Kus([byte[]] $Z, [int] $Od, [int] $Dlzka) {
    $kus = New-Object byte[] $Dlzka
    [Array]::Copy($Z, $Od, $kus, 0, $Dlzka)
    , $kus
}

# Adresa výpočtu: vrstva, strom, druh a tri čísla podľa druhu.
function Adresa([int] $Vrstva, [uint64] $Strom, [int] $Druh, [int] $Prve, [int] $Druhe, [int] $Tretie) {
    , (Bajty ('{0:x2}{1:x16}{2:x2}{3:x8}{4:x8}{5:x8}' -f $Vrstva, $Strom, $Druh, $Prve, $Druhe, $Tretie))
}

# Začiatok odtlačku zo semena doplneného nulami, adresy a údajov. Semeno nastaví PlatiSlhdsa.
function Uzol([byte[]] $Adresa, [byte[]] $Udaje) {
    $vstup = New-Object byte[] (86 + $Udaje.Length)
    [Array]::Copy($semeno, 0, $vstup, 0, 16)
    [Array]::Copy($Adresa, 0, $vstup, 64, 22)
    [Array]::Copy($Udaje, 0, $vstup, 86, $Udaje.Length)
    , (Kus $Sha256.ComputeHash($vstup) 0 16)
}

# Vrchol stromu z listu a susedov na ceste k nemu; susedia sú v podpise za sebou od miesta $Od.
function Vrchol([byte[]] $List, [int] $Index, [int] $Od, [int] $Vyska, [int] $Vrstva, [uint64] $Strom, [int] $Druh, [int] $Prve) {
    $uzol = $List
    for ($v = 1; $v -le $Vyska; $v++) {
        $sused = Kus $podpisane ($Od + 16 * ($v - 1)) 16
        if ($Index % 2) { $obaja = Spoj $sused $uzol } else { $obaja = Spoj $uzol $sused }
        $Index = $Index -shr 1
        $uzol = Uzol (Adresa $Vrstva $Strom $Druh $Prve $v $Index) $obaja
    }
    , $uzol
}

function PlatiSlhdsa([string] $Kluc, [byte[]] $Bajty, [byte[]] $podpisane) {
    $verejny = Bajty $Kluc
    $semeno = Kus $verejny 0 16
    $nahoda = Kus $podpisane 0 16
    $ucel = [Text.Encoding]::ASCII.GetBytes($Ucel)
    $vnutri = $Sha256.ComputeHash((Spoj $nahoda $verejny ([byte[]] (0, $ucel.Length)) $ucel $Bajty))
    # Číslice odtlačku: 42 na listy lesa, 14 na strom (54 bitov) a 4 na list (9 bitov).
    $cisla = Hex $Sha256.ComputeHash((Spoj $nahoda $semeno $vnutri ([byte[]] (0, 0, 0, 0))))
    $strom = [Convert]::ToUInt64($cisla.Substring(42, 14), 16) -band [uint64] 18014398509481983
    $list = [Convert]::ToInt32($cisla.Substring(56, 4), 16) -band 511

    $vrcholy = New-Object byte[] 224
    for ($i = 0; $i -lt 14; $i++) {
        $index = $i * 4096 + [Convert]::ToInt32($cisla.Substring(3 * $i, 3), 16)
        $od = 16 + 208 * $i
        $uzol = Uzol (Adresa 0 $strom 3 $list 0 $index) (Kus $podpisane $od 16)
        $uzol = Vrchol $uzol $index ($od + 16) 12 0 $strom 3 $list
        [Array]::Copy($uzol, 0, $vrcholy, 16 * $i, 16)
    }
    $uzol = Uzol (Adresa 0 $strom 4 $list 0 0) $vrcholy

    for ($vrstva = 0; $vrstva -lt 7; $vrstva++) {
        # Číslice podpisovaného uzla a ich kontrolný súčet hovoria, koľko krokov každej reťaze chýba.
        $cislice = @((Hex $uzol).ToCharArray() | ForEach-Object { [Convert]::ToInt32([string] $_, 16) })
        $sucet = 480 - ($cislice | Measure-Object -Sum).Sum
        $cislice += @(('{0:x3}' -f [int] $sucet).ToCharArray() | ForEach-Object { [Convert]::ToInt32([string] $_, 16) })
        $od = 2928 + 704 * $vrstva
        $konce = New-Object byte[] 560
        for ($i = 0; $i -lt 35; $i++) {
            $uzol = Kus $podpisane ($od + 16 * $i) 16
            $adresa = Adresa $vrstva $strom 0 $list $i 0
            for ($krok = $cislice[$i]; $krok -lt 15; $krok++) {
                $adresa[21] = $krok
                $uzol = Uzol $adresa $uzol
            }
            [Array]::Copy($uzol, 0, $konce, 16 * $i, 16)
        }
        $uzol = Uzol (Adresa $vrstva $strom 1 $list 0 0) $konce
        $uzol = Vrchol $uzol $list ($od + 560) 9 $vrstva $strom 2 0
        $list = [int] ($strom -band [uint64] 511)
        $strom = $strom -shr 9
    }
    (Hex $uzol) -ceq $Kluc.Substring(32)
}

# ---- Overenie vydania ----

OverNastroj
$kluce = CitajMojeKluce
$program = CitajProgram $Nove
PorovnajKluce $program $kluce
$sprava = Sprava (CitajZoznam $program)
# Najprv kód, aký má ZORA. Povie aj to, ktorá dvojica podpísala.
$podpisal = SpustiNastroj 'over', $MojeKluce, $Zoznam, $SuborPodpisu
$text = [IO.File]::ReadAllText($SuborPodpisu)
if (-not ($text -cmatch '\Aalg=ecdsa-p384-sha384\+slh-dsa-sha2-128s\np384=([0-9a-f]{192})\nslhdsa=([A-Za-z0-9+/]{10475}=)\n\z')) { throw "$SuborPodpisu je poškodený." }
$prvy, $druhy = $Matches[1], [Convert]::FromBase64String($Matches[2])
$p384, $slhdsa = $kluce[$podpisal] -split "`n"
if (-not (PlatiP384 $p384 $sprava $prvy) -or -not (PlatiSlhdsa $slhdsa $sprava $druhy)) { throw 'Zora-podpis.exe a vlastný výpočet sa nezhodli. Nezverejňuj to.' }

if ($Prve) {
    if (Test-Path -LiteralPath $Predosle) { throw "Toto nie je prvé vydanie, v priečinku $Moje už jedno je. Spusti to bez -Prve." }
} else {
    if (-not (Test-Path -LiteralPath $Predosle)) { throw "Zora.exe posledného zverejneného vydania daj do priečinka $Moje. Iba pri úplne prvom vydaní pridaj -Prve." }
    $stare = CitajProgram $Predosle
    if ([version] $stare.Verzia -ge [version] $program.Verzia) { throw "Posledné vydanie má verziu $($stare.Verzia), nové musí mať vyššiu než $($program.Verzia)." }
    if (@($stare.Kluce.Values) -cnotcontains $kluce[$podpisal]) { throw "ZORA $($stare.Verzia) by toto vydanie neprijala, dvojicu, ktorá ho podpísala, nepozná. Podpíš ho tou, ktorej verila. Nezverejňuj to." }
    "Prijme ho aj ZORA $($stare.Verzia)."
}

"V PORIADKU: ZORA $($program.Verzia), commit $($program.Commit)"
"SHA-256 Zora.exe: $($program.Odtlacok)"
"Oba podpisy platia, podpísala dvojica: $podpisal"

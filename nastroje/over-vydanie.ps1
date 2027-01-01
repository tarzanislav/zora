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
# s 512 listami. Overenie z nich dvetisíckrát počíta SHA-256 a na konci musí vyjsť verejný kľúč. V samotnom
# PowerShelli by to trvalo priveľmi dlho, preto je výpočet v C#, ktorý Windows preloží na mieste.
Add-Type -TypeDefinition @'
using System;
using System.Security.Cryptography;

public static class ZoraSlhDsa {
    static readonly SHA256 Sha = SHA256.Create();

    static byte[] Spoj(params byte[][] casti) {
        int dlzka = 0;
        foreach (byte[] cast in casti) dlzka += cast.Length;
        byte[] vsetko = new byte[dlzka];
        int od = 0;
        foreach (byte[] cast in casti) { cast.CopyTo(vsetko, od); od += cast.Length; }
        return vsetko;
    }

    static byte[] Kus(byte[] z, int od, int dlzka) {
        byte[] kus = new byte[dlzka];
        Array.Copy(z, od, kus, 0, dlzka);
        return kus;
    }

    static void Zapis(byte[] kam, int od, int dlzka, ulong cislo) {
        for (int i = od + dlzka - 1; i >= od; i--) { kam[i] = (byte)(cislo & 255); cislo >>= 8; }
    }

    static ulong Cislo(byte[] z, int od, int dlzka) {
        ulong cislo = 0;
        for (int i = od; i < od + dlzka; i++) cislo = cislo * 256 + z[i];
        return cislo;
    }

    // Adresa výpočtu: vrstva, strom, druh a tri čísla podľa druhu.
    static byte[] Adresa(int vrstva, ulong strom, int druh, ulong prve, int druhe, ulong tretie) {
        byte[] adresa = new byte[22];
        adresa[0] = (byte)vrstva;
        Zapis(adresa, 1, 8, strom);
        adresa[9] = (byte)druh;
        Zapis(adresa, 10, 4, prve);
        Zapis(adresa, 14, 4, (ulong)druhe);
        Zapis(adresa, 18, 4, tretie);
        return adresa;
    }

    static byte[] Uzol(byte[] semeno, byte[] adresa, byte[] udaje) {
        return Kus(Sha.ComputeHash(Spoj(semeno, new byte[48], adresa, udaje)), 0, 16);
    }

    // Vrchol stromu z listu a susedov na ceste k nemu; susedia sú v podpise za sebou.
    static byte[] Vrchol(byte[] semeno, byte[] uzol, ulong index, byte[] podpis, int od, int vyska, int vrstva, ulong strom, int druh, ulong prve) {
        for (int v = 1; v <= vyska; v++, od += 16) {
            byte[] sused = Kus(podpis, od, 16);
            byte[] obaja = index % 2 == 1 ? Spoj(sused, uzol) : Spoj(uzol, sused);
            index /= 2;
            uzol = Uzol(semeno, Adresa(vrstva, strom, druh, prve, v, index), obaja);
        }
        return uzol;
    }

    public static bool Plati(byte[] verejny, byte[] ucel, byte[] sprava, byte[] podpis) {
        if (verejny.Length != 32 || podpis.Length != 7856) return false;
        byte[] semeno = Kus(verejny, 0, 16), nahoda = Kus(podpis, 0, 16);
        byte[] vnutri = Sha.ComputeHash(Spoj(nahoda, verejny, new byte[] { 0, (byte)ucel.Length }, ucel, sprava));
        byte[] odtlacok = Sha.ComputeHash(Spoj(nahoda, semeno, vnutri, new byte[4]));
        ulong strom = Cislo(odtlacok, 21, 7) % (1UL << 54), list = Cislo(odtlacok, 28, 2) % 512;

        byte[] vrcholy = new byte[14 * 16];
        int od = 16;
        for (int i = 0; i < 14; i++, od += 208) {
            // Dvanásť bitov odtlačku od miesta 12 i.
            ulong index = Cislo(odtlacok, 12 * i / 8, 2);
            index = (ulong)i * 4096 + (i % 2 == 0 ? index / 16 : index % 4096);
            byte[] koren = Uzol(semeno, Adresa(0, strom, 3, list, 0, index), Kus(podpis, od, 16));
            Vrchol(semeno, koren, index, podpis, od + 16, 12, 0, strom, 3, list).CopyTo(vrcholy, 16 * i);
        }
        byte[] uzol = Uzol(semeno, Adresa(0, strom, 4, list, 0, 0), vrcholy);

        for (int vrstva = 0; vrstva < 7; vrstva++, od += 704) {
            // Číslice podpisovaného uzla a ich kontrolný súčet hovoria, koľko krokov každej reťaze chýba.
            int[] cislice = new int[35];
            int sucet = 0;
            for (int i = 0; i < 32; i++) {
                cislice[i] = i % 2 == 0 ? uzol[i / 2] / 16 : uzol[i / 2] % 16;
                sucet += 15 - cislice[i];
            }
            cislice[32] = sucet / 256;
            cislice[33] = sucet / 16 % 16;
            cislice[34] = sucet % 16;
            byte[] konce = new byte[35 * 16];
            for (int i = 0; i < 35; i++) {
                byte[] clanok = Kus(podpis, od + 16 * i, 16);
                for (int krok = cislice[i]; krok < 15; krok++)
                    clanok = Uzol(semeno, Adresa(vrstva, strom, 0, list, i, (ulong)krok), clanok);
                clanok.CopyTo(konce, 16 * i);
            }
            uzol = Uzol(semeno, Adresa(vrstva, strom, 1, list, 0, 0), konce);
            uzol = Vrchol(semeno, uzol, list, podpis, od + 560, 9, vrstva, strom, 2, 0);
            list = strom % 512;
            strom /= 512;
        }
        return BitConverter.ToString(uzol) == BitConverter.ToString(verejny, 16);
    }
}
'@

function PlatiSlhdsa([string] $Kluc, [byte[]] $Bajty, [byte[]] $Podpis) {
    [ZoraSlhDsa]::Plati((Bajty $Kluc), [Text.Encoding]::ASCII.GetBytes($Ucel), $Bajty, $Podpis)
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

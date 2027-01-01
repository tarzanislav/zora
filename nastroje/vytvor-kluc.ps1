#Requires -Version 5.1
<#
Vytvorí dvojicu podpisových kľúčov ZORY a jej verejnú časť zapíše do súboru moje-kluce.txt.

  Kľúč P-384 vznikne v hardvérovom kľúči a nedá sa z neho skopírovať, skript ho nevidí. Na PIN sa pýta
  Windows.
  Kľúč SLH-DSA hardvérové kľúče nepoznajú. Vytvorí ho Zora-podpis.exe v súbore v priečinku
  ZORA-podpis\kluce, zašifrovanom pre tvoje konto na tomto počítači. Záložná dvojica použije ten istý.

Nič sa nesťahuje ani neposiela.

  vytvor-kluc.ps1 -Ktory hlavny                   P-384 v hardvérovom kľúči zasunutom do počítača
  vytvor-kluc.ps1 -Ktory hlavny -Kde certifikat   P-384 aj s certifikátom ZORA-hlavny už vytvoril program od výrobcu
  vytvor-kluc.ps1 -Ktory hlavny -Kde subor        aj P-384 iba v súbore, kým nemáš hardvérový kľúč
  vytvor-kluc.ps1 -Ktory hlavny -NovySlhdsa       k dvojici vytvorí nový kľúč SLH-DSA

Druhé spustenie nič nevytvorí, iba znova ukáže odtlačok tej istej dvojice.
#>
param(
    [Parameter(Mandatory = $true)] [ValidateSet('hlavny', 'zalozny')] [string] $Ktory,
    [ValidateSet('kluc', 'certifikat', 'subor')] [string] $Kde = 'kluc',
    [switch] $NovySlhdsa
)
. (Join-Path $PSScriptRoot 'spolocne.ps1')

$opacny = @{ hlavny = 'zalozny'; zalozny = 'hlavny' }[$Ktory]

function VytvorVZariadeni {
    $poskytovatel = [Security.Cryptography.CngProvider]::new($Karta)
    try {
        $jeTu, $jeOpacny = $Ktory, $opacny | ForEach-Object { [Security.Cryptography.CngKey]::Exists("ZORA-$_", $poskytovatel) }
    } catch {
        throw "Zariadenie na kľúč neodpovedá. Zasuň ho a skús to znova. $($_.Exception.Message)"
    }
    if ($jeOpacny) { throw "Na tomto zariadení už je $opacny kľúč. Keby sa stratilo, prídeš o oba, preto použi druhé zariadenie." }
    if ($jeTu) { return 'Kľúč P-384 tu už je, nový nevytváram.' }
    $parametre = [Security.Cryptography.CngKeyCreationParameters]::new()
    $parametre.Provider = $poskytovatel
    $null = Read-Host "Vytvorím $Ktory kľúč P-384. Pokračuj klávesom Enter, zrušíš to cez Ctrl+C"
    try {
        $null = [Security.Cryptography.CngKey]::Create([Security.Cryptography.CngAlgorithm]::ECDsaP384, "ZORA-$Ktory", $parametre)
    } catch {
        Write-Warning "Windows v tomto zariadení kľúč nevytvoril. Vytvor ho programom od výrobcu, aj s certifikátom ZORA-$Ktory, a pridaj -Kde certifikat."
        throw
    }
}

function KlucZoZariadenia {
    $kluc = (OtvorKluc $Ktory $Kde).Key
    if ($kluc.Provider.Provider -ne $Karta) {
        Write-Warning "Tento kľúč nie je v hardvérovom kľúči. Uložený je tu: $($kluc.Provider.Provider)"
        # Z hardvérového kľúča sa kopírovať nedá nikdy, pri ostatných to treba overiť.
        if ($kluc.ExportPolicy -ne 'None') { throw 'Kľúč by sa dal skopírovať, nepoužívaj ho.' }
    }
    VerejnyKluc $kluc
}

function KlucVSubore {
    $verejny = $stare["$Ktory-p384"]
    if ($verejny -and (Test-Path -LiteralPath (Join-Path $Tajne "p384-$($verejny.Substring(178)).kluc"))) { return $verejny }
    Write-Warning 'Kľúč P-384 bude iba v súbore. Kto ovládne tento počítač, vie vydanie podpísať. Je to náhradné riešenie, čím skôr prejdi na hardvérový kľúč.'
    $null = Read-Host "Vytvorím $Ktory kľúč P-384 v súbore. Pokračuj klávesom Enter, zrušíš to cez Ctrl+C"
    SpustiNastroj 'kluc', 'p384', $Tajne
}

function KlucSlhdsa {
    if (-not $NovySlhdsa) {
        foreach ($meno in $Ktory, $opacny) { if ($stare["$meno-slhdsa"]) { return $stare["$meno-slhdsa"] } }
    }
    SpustiNastroj 'kluc', 'slhdsa', $Tajne
}

OverNastroj
# Vlastníkova kópia mimo repozitára. Podľa nej skripty spoznajú kľúč, ktorý do programu podstrčil niekto iný.
$stare = if (Test-Path -LiteralPath $MojeKluce) { CitajRiadky ([IO.File]::ReadAllText($MojeKluce)) } else { @{} }

if ($Kde -eq 'kluc') { VytvorVZariadeni }
$p384 = if ($Kde -eq 'subor') { KlucVSubore } else { KlucZoZariadenia }
if ($stare["$opacny-p384"] -ceq $p384) { throw 'Hlavný a záložný kľúč P-384 musia byť dva rôzne.' }
if (($stare["$Ktory-p384"] -and $stare["$Ktory-p384"] -cne $p384) -or ($stare["$Ktory-slhdsa"] -and $NovySlhdsa)) {
    Write-Warning "V súbore $MojeKluce je iná $Ktory dvojica. Nahraď ju, iba keď sa starý kľúč stratil, pokazil alebo ho má niekto cudzí."
    if ((Read-Host "Ak ju chceš nahradiť, napíš $Ktory") -cne $Ktory) { throw 'Nič sa nenahradilo.' }
}
$slhdsa = KlucSlhdsa
$stare["$Ktory-p384"] = $p384
$stare["$Ktory-slhdsa"] = $slhdsa
$riadky = @($stare.Keys | Sort-Object | ForEach-Object { "${_}: $($stare[$_])" })
[IO.File]::WriteAllLines($MojeKluce, [string[]] $riadky)

''
"Odtlačok dvojice $Ktory, opíš si ho na papier:"
OdtlacokDvojice "$p384`n$slhdsa"
"Verejné kľúče sú zapísané v súbore $MojeKluce. Tajné nie sú."
if ($riadky.Count -eq 4) { 'Máš obe dvojice. Všetky štyri riadky z tohto súboru patria do súboru nastroje/verejne-kluce.txt v repozitári.' }
'Tajné kľúče v súboroch teraz hneď zazálohuj skriptom zaloha-klucov.ps1.'

#Requires -Version 5.1
<#
Pripraví dvojicu podpisových kľúčov ZORY a jej verejnú časť zapíše do súboru moje-kluce.txt.

  Kľúč P-384 aj s certifikátom ZORA-hlavny alebo ZORA-zalozny už vytvoril program od výrobcu priamo
  v hardvérovom kľúči. Skript ho nájde a skúšobne ním podpíše; kým to nejde, nič nezapíše. Na PIN sa pýta
  Windows.
  Kľúč SLH-DSA hardvérové kľúče nepoznajú. Vytvorí ho Zora-podpis.exe v súbore v priečinku
  ZORA-podpis\kluce, zašifrovanom pre tvoje konto na tomto počítači. Záložná dvojica použije ten istý.

Nič sa nesťahuje ani neposiela.

  vytvor-kluc.ps1 -Ktory hlavny               P-384 v hardvérovom kľúči zasunutom do počítača
  vytvor-kluc.ps1 -Ktory hlavny -Kde subor    aj P-384 iba v súbore, kým nemáš hardvérový kľúč
  vytvor-kluc.ps1 -Ktory hlavny -NovySlhdsa   k dvojici vytvorí nový kľúč SLH-DSA

Druhé spustenie nič nevytvorí, iba znova vyskúša hardvérový kľúč a ukáže odtlačok tej istej dvojice.
#>
param(
    [Parameter(Mandatory = $true)] [ValidateSet('hlavny', 'zalozny')] [string] $Ktory,
    [ValidateSet('kluc', 'subor')] [string] $Kde = 'kluc',
    [switch] $NovySlhdsa
)
. (Join-Path $PSScriptRoot 'spolocne.ps1')

$opacny = @{ hlavny = 'zalozny'; zalozny = 'hlavny' }[$Ktory]

function KlucZoZariadenia {
    $podpisovac = OtvorKluc $Ktory
    $kluc = $podpisovac.Key
    if ($kluc.Provider.Provider -ne $Karta) {
        Write-Warning "Tento kľúč nie je v hardvérovom kľúči. Uložený je tu: $($kluc.Provider.Provider)"
        # Z hardvérového kľúča sa kopírovať nedá nikdy, pri ostatných to treba overiť.
        if ($kluc.ExportPolicy -ne 'None') { throw 'Kľúč by sa dal skopírovať, nepoužívaj ho.' }
    }
    # Skúšobný podpis má vlastný účel, podpisom vydania byť nemôže.
    $nahoda = New-Object byte[] 32
    [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($nahoda)
    $null = PodpisZariadenia $podpisovac (Sprava $nahoda 'ZORA skuska v1')
    VerejnyKluc $kluc
}

function MenoSuboru([string] $Druh, [string] $Verejny) { "$Druh-$($Verejny.Substring($Verejny.Length - 16)).kluc" }

function NovyVSubore([string] $Druh) {
    $zname = @($stare.Values | ForEach-Object { MenoSuboru $Druh $_ })
    $nezname = @(if (Test-Path -LiteralPath $Tajne) { Get-ChildItem -LiteralPath $Tajne -Filter "$Druh-*.kluc" | Where-Object { $zname -cnotcontains $_.Name } })
    if ($nezname) {
        throw "V priečinku $Tajne je $($nezname[0].Name), o ktorom moje-kluce.txt nevie. Ďalší kľúč nevytváram. Ak moje-kluce.txt chýba alebo v ňom chýba riadok, najprv ho oprav podľa návodu. Ak je to zvyšok po prerušenom vytváraní alebo starý vymenený kľúč, presuň ho do iného priečinka a spusti to znova."
    }
    SpustiNastroj 'kluc', $Druh, $Tajne
}

OverNastroj
# Vlastníkova kópia mimo repozitára. Podľa nej skripty spoznajú kľúč, ktorý do programu podstrčil niekto iný.
$text = if (Test-Path -LiteralPath $MojeKluce) { [IO.File]::ReadAllText($MojeKluce) } else { '' }
$stare = CitajRiadky $text
$podpisuje = KtoPodpisuje $text

$p384 = $stare["$Ktory-p384"]
$mal = [bool] $p384
if ($Kde -eq 'kluc') {
    $p384 = KlucZoZariadenia
} elseif ($mal -and -not (Test-Path -LiteralPath (Join-Path $Tajne (MenoSuboru 'p384' $p384)))) {
    $p384 = $null
}
if ($p384 -and $stare["$opacny-p384"] -ceq $p384) { throw 'Hlavný a záložný kľúč P-384 musia byť dva rôzne.' }
if ($mal -and ($NovySlhdsa -or $stare["$Ktory-p384"] -cne $p384)) {
    Write-Warning "V súbore $MojeKluce je iná $Ktory dvojica. Nahraď ju, iba keď sa starý kľúč stratil, pokazil alebo ho má niekto cudzí."
    if ((Read-Host "Ak ju chceš nahradiť, napíš $Ktory") -cne $Ktory) { throw 'Nič sa nenahradilo.' }
    # Vydané ZORY poznajú iba dvojicu, ktorá ostala. Kým nič nevyšlo, je to jedno.
    if ($podpisuje -or (Test-Path -LiteralPath $Predosle)) { $podpisuje = $opacny }
}
if (-not $p384) {
    Write-Warning 'Kľúč P-384 bude iba v súbore. Kto ovládne tento počítač, vie vydanie podpísať. Je to náhradné riešenie, čím skôr prejdi na hardvérový kľúč.'
    $null = Read-Host "Vytvorím $Ktory kľúč P-384 v súbore. Pokračuj klávesom Enter, zrušíš to cez Ctrl+C"
    $p384 = NovyVSubore 'p384'
}
$slhdsa = if (-not $NovySlhdsa) { @($stare["$Ktory-slhdsa"], $stare["$opacny-slhdsa"]) -ne $null | Select-Object -First 1 }
if (-not $slhdsa) { $slhdsa = NovyVSubore 'slhdsa' }
$stare["$Ktory-p384"] = $p384
$stare["$Ktory-slhdsa"] = $slhdsa
$riadky = @($stare.Keys | Sort-Object | ForEach-Object { "${_}: $($stare[$_])" })
if ($podpisuje) { $riadky += "# Odteraz podpisuje dvojica: $podpisuje" }
[IO.File]::WriteAllLines($MojeKluce, [string[]] $riadky)

''
"Odtlačok dvojice $Ktory, opíš si ho na papier:"
OdtlacokDvojice "$p384`n$slhdsa"
"Verejné kľúče sú zapísané v súbore $MojeKluce. Tajné nie sú."
if ($stare.Count -eq 4) { 'Máš obe dvojice. Všetky štyri riadky s kľúčmi z tohto súboru patria do súboru nastroje/verejne-kluce.txt v repozitári.' }
if ($podpisuje) { "Vydania odteraz podpisuj iba dvojicou $podpisuje, druhú staršie ZORY nepoznajú." }
'Tajné kľúče v súboroch teraz hneď zazálohuj skriptom zaloha-klucov.ps1.'

#Requires -Version 5.1
<#
Vytvorí podpisový kľúč ZORY a jeho verejnú časť zapíše do súboru moje-kluce.txt. Súkromná časť vznikne
v zariadení a nedá sa z neho skopírovať, skript ju nevidí. Na PIN sa pýta Windows. Nič sa nesťahuje ani
neposiela.

  vytvor-kluc.ps1 -Ktory hlavny                   v hardvérovom kľúči zasunutom do počítača
  vytvor-kluc.ps1 -Ktory hlavny -Kde certifikat   kľúč aj s certifikátom ZORA-hlavny už vytvoril program od výrobcu
  vytvor-kluc.ps1 -Ktory hlavny -Kde pocitac      dočasne v čipe TPM tohto počítača

Druhé spustenie nič nevytvorí, iba znova ukáže odtlačok toho istého kľúča.
#>
param(
    [Parameter(Mandatory = $true)] [ValidateSet('hlavny', 'zalozny')] [string] $Ktory,
    [ValidateSet('kluc', 'certifikat', 'pocitac')] [string] $Kde = 'kluc'
)
. (Join-Path $PSScriptRoot 'spolocne.ps1')

function Vytvor {
    $poskytovatel = [Security.Cryptography.CngProvider]::new($Uloziska[$Kde])
    $opacny = @{ hlavny = 'zalozny'; zalozny = 'hlavny' }[$Ktory]
    try {
        $jeTu, $jeOpacny = $Ktory, $opacny | ForEach-Object { [Security.Cryptography.CngKey]::Exists("ZORA-$_", $poskytovatel) }
    } catch {
        throw "Zariadenie na kľúč neodpovedá. Zasuň ho a skús to znova. $($_.Exception.Message)"
    }
    if ($jeOpacny) { throw "Na tomto zariadení už je $opacny kľúč. Keby sa stratilo, prídeš o oba, preto použi druhé zariadenie." }
    if ($jeTu) { return 'Kľúč tu už je, nový nevytváram.' }
    $parametre = [Security.Cryptography.CngKeyCreationParameters]::new()
    $parametre.Provider = $poskytovatel
    if ($Kde -eq 'pocitac') {
        Write-Warning 'Kľúč bude iba v tomto počítači. Zanikne s preinštalovaním Windows, výmenou dosky alebo vymazaním TPM. Je to dočasné riešenie, čím skôr prejdi na hardvérový kľúč.'
        # Bez PIN-u by v tomto konte mohol podpisovať každý program.
        $parametre.UIPolicy = [Security.Cryptography.CngUIPolicy]::new('ForceHighProtection', 'ZORA', 'Podpis vydania ZORY')
    }
    $null = Read-Host "Vytvorím $Ktory kľúč. Pokračuj klávesom Enter, zrušíš to cez Ctrl+C"
    try {
        $null = [Security.Cryptography.CngKey]::Create([Security.Cryptography.CngAlgorithm]::ECDsaP256, "ZORA-$Ktory", $parametre)
    } catch {
        if ($Kde -eq 'kluc') { Write-Warning "Windows v tomto zariadení kľúč nevytvoril. Vytvor ho programom od výrobcu, aj s certifikátom ZORA-$Ktory, a pridaj -Kde certifikat." }
        throw
    }
}

if ($Kde -ne 'certifikat') { Vytvor }
$kluc = (OtvorKluc $Ktory $Kde).Key
if ($Kde -eq 'certifikat' -and $kluc.Provider.Provider -ne $Uloziska.kluc) {
    Write-Warning "Tento kľúč nie je v hardvérovom kľúči. Uložený je tu: $($kluc.Provider.Provider)"
}
# Z hardvérového kľúča sa kopírovať nedá nikdy, pri ostatných to treba overiť.
if ($kluc.Provider.Provider -ne $Uloziska.kluc -and $kluc.ExportPolicy -ne 'None') { throw 'Kľúč by sa dal skopírovať, nepoužívaj ho.' }

# Vlastníkova kópia mimo repozitára. Podľa nej skripty spoznajú kľúč, ktorý do programu podstrčil niekto iný.
$verejny = VerejnyKluc $kluc
$riadky = @(if (Test-Path -LiteralPath $MojeKluce) { [IO.File]::ReadAllLines($MojeKluce) })
$stary = @($riadky | Where-Object { $_ -clike "${Ktory}: *" })
if ($stary -and $stary[0] -cne "${Ktory}: $verejny") {
    Write-Warning "V súbore $MojeKluce je iný $Ktory kľúč. Nahraď ho, iba keď sa starý stratil, pokazil alebo ho má niekto cudzí."
    if ((Read-Host "Ak ho chceš nahradiť, napíš $Ktory") -cne $Ktory) { throw 'Nič sa nenahradilo.' }
}
$riadky = @(@($riadky | Where-Object { $_ -cnotlike "${Ktory}: *" }) + "${Ktory}: $verejny" | Sort-Object)
[IO.File]::WriteAllLines($MojeKluce, [string[]] $riadky)

''
"Odtlačok kľúča $Ktory, opíš si ho na papier:"
OdtlacokKluca $verejny
"Verejný kľúč je zapísaný v súbore $MojeKluce. Tajný nie je."
if ($riadky.Count -eq 2) { 'Máš oba kľúče. Obidva riadky z tohto súboru patria do súboru nastroje/verejne-kluce.txt v repozitári.' }

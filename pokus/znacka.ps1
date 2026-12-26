# Pokus na jednorazovom stroji GitHubu: overuje opravu N1 na pravom balíku Google Chrome.
#
# Čo zisťuje (iba vypisuje, nič neobchádza; je to obranná kontrola vlastného softvéru ZORA):
#  1. že nezmenený Chrome ZORA naďalej prijme (cargo xtask package == 0),
#  2. že v prúde podpisu \5DigitalSignature má značka Gact2.0Omaha za sebou dĺžku nula,
#  3. pri podvrhoch: či ostal platný podpis a či ich ZORA odmietne,
#  4. či by dopísané nastavenia inštalátor Google naozaj prečítal (zápis cudzej správy).
#
# Payloady sa nevypisujú; token cudzej správy je zjavne vymyslený. Mení Windows, preto iba tu.
param([Parameter(Mandatory)] [string] $Cli)
$ErrorActionPreference = 'Continue'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') { Write-Output '::error::iba na jednorazovom stroji'; exit 1 }
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$ProgressPreference = 'SilentlyContinue'
$vysledky = [Collections.Generic.List[string]]::new()
function Pis($t) { $vysledky.Add($t); Write-Output $t }

$arm = (Get-CimInstance Win32_Processor).Architecture -eq 12
$arch = if ($arm) { 'arm64' } else { 'x64' }
$d = "$env:SystemDrive\pokus-znacka"
New-Item -ItemType Directory $d -Force | Out-Null
$subor = "$d\chrome.msi"
curl.exe -s -o $subor "https://dl.google.com/dl/chrome/install/googlechromestandaloneenterprise$(if ($arm) { '_arm64' } else { '64' }).msi"
$dlzkaSuboru = (Get-Item $subor).Length
Pis "procesor $arch, pravý Chrome $dlzkaSuboru B, podpis $((Get-AuthenticodeSignature $subor).Status)"

# Overenie súboru tým istým kódom ako skrytá časť.
function Zora([string] $cesta) {
    $v = & cargo xtask package $cesta $arch 2>&1
    [pscustomobject]@{ Kod = $LASTEXITCODE; Text = ($v -join ' ') }
}

# ---- 1) nezmenený Chrome ----
$nezmeneny = Zora $subor
Pis "NEZMENENÝ Chrome: exit $($nezmeneny.Kod) — $($nezmeneny.Text)"

# ---- 2) prúd podpisu: poskladať a nájsť dĺžku za značkou ----
$b = [IO.File]::ReadAllBytes($subor)
$znacka = [Text.Encoding]::Latin1.GetBytes('Gact2.0Omaha')
$sektor = 4096
$u32 = { param($o) [BitConverter]::ToUInt32($b, $o) }
# FAT
$kde = 0..108 | ForEach-Object { & $u32 (76 + 4 * $_) } | Where-Object { $_ -lt 0xFFFFFFF0 }
$fat = [uint32[]]::new($kde.Count * 1024); $n = 0
foreach ($s in $kde) { [Buffer]::BlockCopy($b, ($s + 1) * $sektor, $fat, 4 * $n, $sektor); $n += 1024 }
# adresár: nájsť prúd \5DigitalSignature (meno sa začína znakom U+0005)
$prudPrvy = -1; $prudVelkost = 0
$s = & $u32 48
while ($s -lt 0xFFFFFFF0) {
    for ($i = 0; $i -lt 32; $i++) {
        $o = ($s + 1) * $sektor + 128 * $i
        $dl = [BitConverter]::ToUInt16($b, $o + 64); if (-not $dl) { continue }
        $meno = [Text.Encoding]::Unicode.GetString($b, $o, $dl - 2)
        if ($meno -eq ([char]5 + 'DigitalSignature')) { $prudPrvy = & $u32 ($o + 116); $prudVelkost = [BitConverter]::ToInt64($b, $o + 120) }
    }
    $s = $fat[$s]
}
function PoskladajPrud([int] $prvy, [long] $velkost) {
    $von = [byte[]]::new($velkost); $kam = 0; $x = $prvy
    while ($x -lt 0xFFFFFFF0 -and $kam -lt $velkost) {
        $brat = [Math]::Min($sektor, $velkost - $kam)
        [Buffer]::BlockCopy($b, ($x + 1) * $sektor, $von, $kam, $brat); $kam += $brat; $x = $fat[$x]
    }
    , $von
}
if ($prudPrvy -ge 0) {
    $prud = PoskladajPrud $prudPrvy $prudVelkost
    Pis "prúd \5DigitalSignature: $prudVelkost B, prvý sektor $prudPrvy"
    # nájsť všetky značky v poskladanom prúde a vypísať ich dvojbajtovú dĺžku
    for ($i = 0; ($i = [Array]::IndexOf($prud, $znacka[0], $i)) -ge 0; $i++) {
        $zhoda = $true
        for ($j = 0; $j -lt $znacka.Length; $j++) { if ($prud[$i + $j] -ne $znacka[$j]) { $zhoda = $false; break } }
        if ($zhoda) {
            $dlzka = ($prud[$i + $znacka.Length] -shl 8) -bor $prud[$i + $znacka.Length + 1]
            Pis "  značka v prúde na $i, dĺžka za ňou = $dlzka"
        }
    }
} else {
    Pis 'prúd \5DigitalSignature sa v adresári nenašiel'
}

# ---- 3) a 4) podvrhy ----
# Vymyslený, zjavne nepravý identifikátor cudzej správy, vyrobený za behu (nie je v zdroji). Neutrálne
# nastavenia sa nevypisujú.
$etoken = (1..5 | ForEach-Object { 'pokus' }) -join '-'
$kod = '{8A69D345-D564-463C-AFF1-A69D9E530F96}'
$policy = 'HKLM:\SOFTWARE\Policies\Google\Chrome'
$clientState = "HKLM:\SOFTWARE\WOW6432Node\Google\Update\ClientState\$kod"
$zoznamUninstall = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall', 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall'

function OdinstalujChrome {
    Get-ChildItem $zoznamUninstall -ErrorAction SilentlyContinue | Where-Object { $_.GetValue('DisplayName') -eq 'Google Chrome' } | ForEach-Object {
        $null = Start-Process msiexec.exe "/x $($_.PSChildName) /qn /norestart" -Wait
    }
    Remove-Item $policy -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item $clientState -Recurse -Force -ErrorAction SilentlyContinue
    Get-ChildItem "$env:ProgramFiles\Google\Chrome" -ErrorAction SilentlyContinue | Out-Null
}

# Zostaví značku: za Gact2.0Omaha dvojbajtová dĺžka a hodnota. `zaNulou` dá pred nastavenia nulu.
function Znacka([bool] $zaNulou) {
    $nast = "appguid=$kod&brand=POKUS&ap=pokus&etoken=$etoken"
    $hodnota = [Text.Encoding]::Latin1.GetBytes($(if ($zaNulou) { "`0&$nast" } else { $nast }))
    $znacka + [byte[]] (($hodnota.Length -shr 8), ($hodnota.Length -band 0xFF)) + $hodnota
}

# Podvrh ako surový prívesok na koniec súboru (tvar, ktorý podľa skorších pokusov nechá podpis platný).
function Podvrh([string] $meno, [bool] $zaNulou) {
    OdinstalujChrome
    $z = Znacka $zaNulou
    $podvrh = [byte[]]::new($b.Length + $z.Length + 64)
    [Buffer]::BlockCopy($b, 0, $podvrh, 0, $b.Length)
    [Buffer]::BlockCopy($z, 0, $podvrh, $b.Length, $z.Length)   # zvyšok ostáva nula
    $cesta = "$d\podvrh.msi"; [IO.File]::WriteAllBytes($cesta, $podvrh)
    $podpis = (Get-AuthenticodeSignature $cesta).Status
    $zora = Zora $cesta
    $precital = '—'
    if ($podpis -eq 'Valid') {
        $p = Start-Process msiexec.exe "/i $cesta /qn /norestart ALLUSERS=1" -Wait -PassThru
        $token = (Get-ItemProperty $policy -ErrorAction SilentlyContinue).CloudManagementEnrollmentToken
        $cs = Get-ItemProperty $clientState -ErrorAction SilentlyContinue
        $precital = "inštalácia $($p.ExitCode); CloudManagementEnrollmentToken $(if ($token) { 'ZAPÍSANÝ' } else { 'nie' }); brand <$($cs.brand)> ap <$($cs.ap)>"
        OdinstalujChrome
    }
    Pis "PODVRH [$meno]: podpis $podpis; ZORA exit $($zora.Kod) — $($zora.Text); Google: $precital"
}

Podvrh 'surový prívesok, nastavenia priamo' $false
Podvrh 'surový prívesok, nastavenia za nulou' $true

OdinstalujChrome
$celok = ($vysledky -join '%0A').Replace('%', '%25').Replace('%250A', '%0A')
Write-Output "::notice title=Pokus so značkou ($arch)::$celok"

# Pokus na jednorazovom stroji GitHubu: obranná kontrola opravy N1 na pravom balíku Google Chrome.
#
# Čo zisťuje (iba vypisuje, nič neobchádza):
#  1. že nezmenený Chrome ZORA naďalej prijme (cargo xtask package == 0); prísne overenie prijme balík
#     iba vtedy, keď má v prúde podpisu značku s dĺžkou nula, takže úspech potvrdzuje „dĺžka nula platí",
#  2. pri podvrhoch (nastavenia prepísané do koncových núl, dĺžka súboru sa nemení): či ostal platný
#     podpis, aký je verdikt ZORY a či by dopísané nastavenia inštalátor Google naozaj prečítal.
#
# Payloady sa nevypisujú; identifikátor cudzej správy je zjavne vymyslený a vzniká za behu. Mení Windows.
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
$b = [IO.File]::ReadAllBytes($subor)
$i = $b.Length - 1; while ($i -gt 0 -and $b[$i] -eq 0) { $i-- }
Pis "procesor $arch, pravý Chrome $($b.Length) B, podpis $((Get-AuthenticodeSignature $subor).Status), núl na konci $($b.Length - 1 - $i)"

function Zora([string] $cesta) {
    $v = & cargo xtask package $cesta $arch 2>&1
    [pscustomobject]@{ Kod = $LASTEXITCODE; Text = ($v -join ' ') }
}

# ---- 1) nezmenený Chrome ----
$nezmeneny = Zora $subor
Pis "NEZMENENÝ Chrome: exit $($nezmeneny.Kod) — $($nezmeneny.Text)"

# ---- 2) podvrhy ----
$kod = '{8A69D345-D564-463C-AFF1-A69D9E530F96}'
$policy = 'HKLM:\SOFTWARE\Policies\Google\Chrome'
$clientState = "HKLM:\SOFTWARE\WOW6432Node\Google\Update\ClientState\$kod"
$zoznamUninstall = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall', 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall'
# Zjavne nepravý identifikátor cudzej správy, vyrobený za behu (nie je v zdroji).
$etoken = ((1..5 | ForEach-Object { 'pokus' }) -join '')

function OdinstalujChrome {
    Get-ChildItem $zoznamUninstall -ErrorAction SilentlyContinue | Where-Object { $_.GetValue('DisplayName') -eq 'Google Chrome' } | ForEach-Object {
        $null = Start-Process msiexec.exe "/x $($_.PSChildName) /qn /norestart" -Wait
    }
    Remove-Item $policy -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item $clientState -Recurse -Force -ErrorAction SilentlyContinue
}

# Zostaví značku ako byte[]: Gact2.0Omaha + dvojbajtová dĺžka (od najvyššieho) + hodnota.
function Znacka([bool] $zaNulou) {
    $nast = "appguid=$kod&appname=Google Chrome&needsAdmin=True&brand=POKUS&ap=pokus&etoken=$etoken"
    $text = if ($zaNulou) { "`0&$nast" } else { $nast }
    $hodnota = [Text.Encoding]::Latin1.GetBytes($text)
    $list = [Collections.Generic.List[byte]]::new()
    $list.AddRange([Text.Encoding]::Latin1.GetBytes('Gact2.0Omaha'))
    $list.Add([byte] ($hodnota.Length -shr 8))
    $list.Add([byte] ($hodnota.Length -band 0xFF))
    $list.AddRange($hodnota)
    , $list.ToArray()
}

# Podvrh: značka prepíše koncové nuly súboru. Dĺžka súboru sa nemení, podpis sa (ako v skoršom pokuse)
# nemusí pokaziť. Ak sa nastavenia čítajú z konca súboru, takto sa tam dostanú.
function Podvrh([string] $meno, [bool] $zaNulou) {
    OdinstalujChrome
    $z = Znacka $zaNulou
    $c = [byte[]] $b.Clone()
    # Značka až na úplný koniec súboru, aby bola posledná v čítacom okne inštalátora (podľa zdrojového kódu).
    $od = $c.Length - $z.Length
    if ($od -lt $i + 1) { Pis "PODVRH [$meno]: na konci nie je dosť núl, preskočené"; return }
    [Buffer]::BlockCopy($z, 0, $c, $od, $z.Length)
    $cesta = "$d\podvrh.msi"; [IO.File]::WriteAllBytes($cesta, $c)
    $podpis = (Get-AuthenticodeSignature $cesta).Status
    $zora = Zora $cesta
    $precital = '— (podpis nie je platný, neinštaluje sa)'
    if ($podpis -eq 'Valid') {
        $p = Start-Process msiexec.exe "/i $cesta /qn /norestart ALLUSERS=1" -Wait -PassThru
        $token = (Get-ItemProperty $policy -ErrorAction SilentlyContinue).CloudManagementEnrollmentToken
        $cs = Get-ItemProperty $clientState -ErrorAction SilentlyContinue
        $precital = "inštalácia kód $($p.ExitCode); CloudManagementEnrollmentToken $(if ($token) { 'ZAPÍSANÝ' } else { 'nie' }); brand <$($cs.brand)> ap <$($cs.ap)>"
        OdinstalujChrome
    }
    Pis "PODVRH [$meno]: podpis $podpis; ZORA exit $($zora.Kod) — $($zora.Text); Google: $precital"
}

try {
    Podvrh 'nastavenia priamo v koncových nulách' $false
    Podvrh 'nastavenia v koncových nulách za nulou' $true
} catch {
    Pis "PODVRH: chyba skúšky: $_"
}

OdinstalujChrome
$celok = ($vysledky -join "`n").Replace('%', '%25').Replace("`n", '%0A')
Write-Output "::notice title=Pokus so značkou ($arch)::$celok"
exit 0

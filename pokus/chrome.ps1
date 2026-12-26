# Tretí pokus na jednorazovom stroji: dá sa k podpísanému balíku Chrome niečo pridať tak, aby podpis ostal
# platný a inštalácia sa zmenila? Iba vypisuje.
$ErrorActionPreference = 'Continue'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') { exit 1 }
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$ProgressPreference = 'SilentlyContinue'
$d = 'C:\pokus'; New-Item -ItemType Directory $d | Out-Null
function Nadpis($t) { "`n######## $t" }
$zoznam = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall'
$arm = (Get-CimInstance Win32_Processor).Architecture -eq 12
$latin = [Text.Encoding]::Latin1
$znacka = 'Gact2.0Omaha'

Nadpis 'ROZLOŽENIE SÚBORU'
foreach ($m in @('x64', '64'), @('arm64', '_arm64')) {
    curl.exe -s -o "$d\$($m[0]).msi" "https://dl.google.com/dl/chrome/install/googlechromestandaloneenterprise$($m[1]).msi"
    $b = [IO.File]::ReadAllBytes("$d\$($m[0]).msi"); $t = $latin.GetString($b)
    $u32 = { param($o) [BitConverter]::ToUInt32($b, $o) }
    $sektor = 1 -shl [BitConverter]::ToUInt16($b, 30)
    "$($m[0]): $($b.Length) bajtov, sektor $sektor, zvyšok $($b.Length % $sektor), sektorov $($b.Length / $sektor - 1), sektorov FAT $(& $u32 44), prvý adresár $(& $u32 48), DIFAT $(& $u32 68) $(& $u32 72)"
    # celá FAT: ktorý sektor je posledný použitý
    $fat = [Collections.Generic.List[uint32]]::new(); $kde = [Collections.Generic.List[uint32]]::new()
    for ($i = 0; $i -lt 109; $i++) { $x = & $u32 (76 + 4 * $i); if ($x -lt 0xFFFFFFF0) { $kde.Add($x) } }
    $dalsi = & $u32 68; while ($dalsi -lt 0xFFFFFFF0) { $o = ($dalsi + 1) * $sektor; for ($i = 0; $i -lt $sektor / 4 - 1; $i++) { $x = & $u32 ($o + 4 * $i); if ($x -lt 0xFFFFFFF0) { $kde.Add($x) } }; $dalsi = & $u32 ($o + $sektor - 4) }
    foreach ($s in $kde) { $o = ([long] $s + 1) * $sektor; for ($i = 0; $i -lt $sektor / 4; $i++) { $fat.Add([BitConverter]::ToUInt32($b, $o + 4 * $i)) } }
    $posledny = -1; $volne = 0; for ($i = 0; $i -lt $b.Length / $sektor - 1; $i++) { if ($fat[$i] -eq [uint32]::MaxValue) { $volne++ } else { $posledny = $i } }
    "   posledný použitý sektor $posledny, voľných v súbore $volne"
    for ($i = $t.IndexOf($znacka, [StringComparison]::Ordinal); $i -ge 0; $i = $t.IndexOf($znacka, $i + 1, [StringComparison]::Ordinal)) { "   značka na $i, od konca $($b.Length - $i): $($t.Substring($i, 60) -replace '[^ -~]', '.')" }
    "   koniec: $([Convert]::ToHexString($b, $b.Length - 64, 64))"
    $t = $null
}
$subor = "$d\$(if ($arm) { 'arm64' } else { 'x64' }).msi"
$kod = '{8A69D345-D564-463C-AFF1-A69D9E530F96}'
function Znacka([string] $text) { $n = $latin.GetBytes($text); $latin.GetBytes($znacka) + [byte[]] (($n.Length -shr 8), ($n.Length -band 255)) + $n }
function Pridaj([string] $meno, [byte[]] $co) { Copy-Item $subor "$d\$meno.msi"; $p = [IO.File]::Open("$d\$meno.msi", 'Append'); $p.Write($co, 0, $co.Length); $p.Dispose(); "$d\$meno.msi" }
function Odober { Get-ChildItem $zoznam | Where-Object { $_.GetValue('DisplayName') -eq 'Google Chrome' } | ForEach-Object { $null = Start-Process msiexec.exe "/x $($_.PSChildName) /qn /norestart" -Wait } }
function Skus([string] $meno, [string] $cesta) {
    "$meno $((Get-Item $cesta).Length): podpis $((Get-AuthenticodeSignature $cesta).Status)"
    Odober; Remove-Item 'HKLM:\SOFTWARE\WOW6432Node\Google\Update\ClientState' -Recurse -Force -ErrorAction SilentlyContinue
    $p = Start-Process msiexec.exe "/i $cesta /qn /norestart ALLUSERS=1 /l*v $d\t.txt" -Wait -PassThru
    $r = Get-ItemProperty "HKLM:\SOFTWARE\WOW6432Node\Google\Update\ClientState\$kod" -ErrorAction SilentlyContinue
    "   kód $($p.ExitCode), brand <$($r.brand)> ap <$($r.ap)>"
    Get-Content "$d\t.txt" | Where-Object { $_ -match 'TAGSTRING|Modifying ProductTag|ExtractTag' } | Select-Object -First 8 | ForEach-Object { "     $($_.Substring(0, [Math]::Min(420, $_.Length)))" }
}
Nadpis 'PRIDANÁ ZNAČKA'
$text = "appguid=$kod&appname=Google Chrome&needsAdmin=True&brand=ZORA&ap=podvrh"
Skus 'bez zmeny' $subor
Skus 'jeden bajt navyše' (Pridaj 'bajt' ([byte[]] 0))
Skus 'značka na konci' (Pridaj 'znacka' (Znacka $text))
foreach ($za in 1000, 66000, 300000, 3000000) { Skus "značka a za ňou $za bajtov" (Pridaj "za$za" ((Znacka $text) + [byte[]]::new($za))) }
Nadpis 'TOKEN'
$guid = [Guid]::NewGuid().ToString()
Skus 'značka s tokenom správy' (Pridaj 'token' (Znacka ($text + '&e' + 'token=' + $guid)))
foreach ($k in 'HKLM:\SOFTWARE\Google', 'HKLM:\SOFTWARE\WOW6432Node\Google', 'HKLM:\SOFTWARE\Policies') { reg query ($k -replace ':') /s /f $guid 2>&1 | Select-Object -First 8 }
exit 0

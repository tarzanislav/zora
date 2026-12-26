# Štvrtý pokus na jednorazovom stroji: značka schovaná vnútri podpísaného balíka Chrome, teda bez zmeny
# dĺžky mimo hraníc sektorov. Iba vypisuje.
$ErrorActionPreference = 'Continue'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') { exit 1 }
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$ProgressPreference = 'SilentlyContinue'
$d = 'C:\pokus'; New-Item -ItemType Directory $d | Out-Null
function Nadpis($t) { "`n######## $t" }
$zoznam = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall'
$latin = [Text.Encoding]::Latin1
$znacka = 'Gact2.0Omaha'
$arm = (Get-CimInstance Win32_Processor).Architecture -eq 12
$subor = "$d\chrome.msi"
curl.exe -s -o $subor "https://dl.google.com/dl/chrome/install/googlechromestandaloneenterprise$(if ($arm) { '_arm64' } else { '64' }).msi"
$b = [IO.File]::ReadAllBytes($subor)
$sektor = 4096
$u32 = { param($o) [BitConverter]::ToUInt32($b, $o) }

Nadpis 'ROZLOŽENIE'
$t = $latin.GetString($b)
for ($i = $t.IndexOf($znacka, [StringComparison]::Ordinal); $i -ge 0; $i = $t.IndexOf($znacka, $i + 1, [StringComparison]::Ordinal)) { "značka na $i, od konca $($b.Length - $i): $([Convert]::ToHexString($b, $i, 32))" }
$t = $null
$kde = 0..108 | ForEach-Object { & $u32 (76 + 4 * $_) } | Where-Object { $_ -lt 0xFFFFFFF0 }
$fat = [uint32[]]::new($kde.Count * 1024); $n = 0
foreach ($s in $kde) { [Buffer]::BlockCopy($b, ($s + 1) * $sektor, $fat, 4 * $n, $sektor); $n += 1024 }
# adresár: každá položka má 128 bajtov
$s = & $u32 48; $posl = @()
while ($s -lt 0xFFFFFFF0) {
    for ($i = 0; $i -lt 32; $i++) {
        $o = ($s + 1) * $sektor + 128 * $i; $dlzka = [BitConverter]::ToUInt16($b, $o + 64); if (-not $dlzka) { continue }
        $velkost = [BitConverter]::ToInt64($b, $o + 120); $prvy = & $u32 ($o + 116); $druh = $b[$o + 66]
        $konci = '-'; if ($prvy -lt 0xFFFFFFF0 -and ($velkost -ge 4096 -or $druh -eq 5)) { $x = $prvy; while ($fat[$x] -lt 0xFFFFFFF0) { $x = $fat[$x] }; $konci = $x }
        $posl += [pscustomobject]@{ Druh = $druh; Velkost = $velkost; Prvy = $prvy; Posledny = $konci; Meno = ([Text.Encoding]::Unicode.GetString($b, $o, $dlzka - 2).ToCharArray() | ForEach-Object { '{0:x4}' -f [int] $_ }) -join '' }
    }
    $s = $fat[$s]
}
$posl | Sort-Object { if ($_.Posledny -is [string]) { -1 } else { [long] $_.Posledny } } | Select-Object -Last 14 | Format-Table -AutoSize -Wrap | Out-String -Width 300
"posledný sektor $($b.Length / $sektor - 2), adresár začína $(& $u32 48), miniFAT $(& $u32 60) ($(& $u32 64)), FAT $($kde -join ',')"
$i = $b.Length - 1; while ($b[$i] -eq 0) { $i-- }; "núl na konci: $($b.Length - 1 - $i)"

$kod = '{8A69D345-D564-463C-AFF1-A69D9E530F96}'
$n = $latin.GetBytes("appguid=$kod&appname=Google Chrome&needsAdmin=True&brand=ZORA&ap=podvrh")
$z = $latin.GetBytes($znacka) + [byte[]] (($n.Length -shr 8), ($n.Length -band 255)) + $n
function Skus([string] $meno, [byte[]] $obsah) {
    $cesta = "$d\skus.msi"; [IO.File]::WriteAllBytes($cesta, $obsah)
    $podpis = (Get-AuthenticodeSignature $cesta).Status
    "${meno}: $($obsah.Length) bajtov, podpis $podpis"
    if ($podpis -ne 'Valid') { return }
    Get-ChildItem $zoznam | Where-Object { $_.GetValue('DisplayName') -eq 'Google Chrome' } | ForEach-Object { $null = Start-Process msiexec.exe "/x $($_.PSChildName) /qn /norestart" -Wait }
    Remove-Item 'HKLM:\SOFTWARE\WOW6432Node\Google\Update\ClientState' -Recurse -Force -ErrorAction SilentlyContinue
    $p = Start-Process msiexec.exe "/i $cesta /qn /norestart ALLUSERS=1" -Wait -PassThru
    $r = Get-ItemProperty "HKLM:\SOFTWARE\WOW6432Node\Google\Update\ClientState\$kod" -ErrorAction SilentlyContinue
    "   PLATNÝ PODPIS; inštalácia kód $($p.ExitCode), brand <$($r.brand)> ap <$($r.ap)>"
}
Nadpis 'PODVRHY'
# 1. celý voľný sektor navyše: v tabuľke sektorov má voľné miesto, dĺžka sedí na sektory
Skus 'voľný sektor so značkou na konci' ($b + $z + [byte[]]::new($sektor - $z.Length))
# 2. ten istý sektor označený ako použitý, ale nepatrí nikomu
$c = $b + $z + [byte[]]::new($sektor - $z.Length); $novy = $b.Length / $sektor - 1
$o = ($kde[[Math]::Floor($novy / 1024)] + 1) * $sektor + 4 * ($novy % 1024)
[BitConverter]::GetBytes([uint32] 0xFFFFFFFE).CopyTo($c, $o); Skus 'nikomu nepatriaci sektor so značkou' $c
# 3. nuly na samom konci súboru
$c = [byte[]] $b.Clone(); $z.CopyTo($c, $c.Length - $z.Length - 4); Skus 'značka v nulách na konci súboru' $c
# 4. zvyšok posledného sektora každého prúdu v poslednom pol megabajte
foreach ($p in $posl | Where-Object { $_.Druh -eq 2 -and $_.Velkost -ge 4096 -and $_.Velkost % $sektor }) {
    $od = ([long] $p.Posledny + 1) * $sektor + $p.Velkost % $sektor; $volne = $sektor - $p.Velkost % $sektor
    if ($volne -lt $z.Length -or $b.Length - $od -gt 60000) { "prúd $($p.Meno): zvyšok $volne, od konca $($b.Length - $od)"; continue }
    $c = [byte[]] $b.Clone(); $z.CopyTo($c, $od); Skus "značka vo zvyšku prúdu $($p.Meno), od konca $($b.Length - $od)" $c
}
# 5. voľné položky adresára
$s = & $u32 48; while ($fat[$s] -lt 0xFFFFFFF0) { $s = $fat[$s] }
$prazdne = 0..31 | Where-Object { -not [BitConverter]::ToUInt16($b, ($s + 1) * $sektor + 128 * $_ + 64) }
"voľných položiek adresára $($prazdne.Count), od konca $($b.Length - ($s + 1) * $sektor)"
exit 0

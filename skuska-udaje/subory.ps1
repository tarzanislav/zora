# Každý súbor stiahne od vydavateľa najviac raz (potom je v medzipamäti behov), overí a opíše ho.
. $PSScriptRoot/spolocne.ps1
Add-Type -Path $PSScriptRoot/pomocnik.cs -IgnoreWarnings

function Klient {
    $h = [Net.Http.HttpClientHandler]::new(); $h.AllowAutoRedirect = $false
    $c = [Net.Http.HttpClient]::new($h); $c.Timeout = [TimeSpan]::FromMinutes(15)
    $c.DefaultRequestHeaders.UserAgent.ParseAdd('installer-check/1.0'); $c
}
$klient = Klient
# Presmerovanie iba na https; vráti odpoveď a servery, cez ktoré sa išlo.
function Otvor([string] $url) {
    $cesta = @()
    foreach ($i in 1..8) {
        $u = [Uri] $url
        if ($u.Scheme -ne 'https') { throw "presmerované na $($u.Scheme)://$($u.Host) ($($cesta -join ' > '))" }
        $cesta += $u.Host
        $o = $klient.GetAsync($u, [Net.Http.HttpCompletionOption]::ResponseHeadersRead).Result
        $kod = [int] $o.StatusCode
        if ($kod -in 301, 302, 303, 307, 308) { $url = [Uri]::new($u, $o.Headers.Location).AbsoluteUri; $o.Dispose(); continue }
        if ($kod -ne 200) { throw "kód $kod ($($cesta -join ' > '))" }
        return @{ odpoved = $o; cesta = $cesta -join ' > ' }
    }
    throw 'priveľa presmerovaní'
}
function Text([string] $url) { try { (Otvor $url).odpoved.Content.ReadAsStringAsync().Result } catch { "CHYBA: $_" } }

Pis '# NAJNOVŠIE VERZIE PODĽA VYDAVATEĽOV'
$ff = Text 'https://product-details.mozilla.org/1.0/firefox_versions.json'
Pis "firefox: $(if ($ff -match '"LATEST_FIREFOX_VERSION":\s*"([^"]+)"') { $Matches[1] } else { Kratko $ff })"
Pis "vlc: $(([regex]::Matches((Text 'https://download.videolan.org/pub/videolan/vlc/last/win64/'), 'vlc-[\d.]+-win64\.msi') | ForEach-Object Value | Sort-Object -Unique) -join ' ')"
Pis "libreoffice: $(([regex]::Matches((Text 'https://download.documentfoundation.org/libreoffice/stable/'), 'href="(\d[\d.]+)/"') | ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique) -join ' ')"
Pis "kdenlive: $(([regex]::Matches((Text 'https://download.kde.org/stable/kdenlive/'), 'href="(\d[\d.]+)/"') | ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique | Select-Object -Last 3) -join ' ')"
$mkv = Text 'https://mkvtoolnix.download/latest-release.xml'
Pis "mkvtoolnix: $(Kratko (([regex]::Matches($mkv, '<(version|date)>[^<]+') | ForEach-Object Value) -join ' ') 300) $(if ($mkv -like 'CHYBA*') { $mkv })"
Pis "sumatrapdf: $(Kratko ((Text 'https://www.sumatrapdfreader.org/update-check-rel.txt') -replace '\s+', ' ') 400)"
foreach ($p in $programy | Where-Object github) {
    $v = Text "https://api.github.com/repos/$($p.github)/releases/latest"
    try {
        $v = $v | ConvertFrom-Json; $nazov = [IO.Path]::GetFileName(([Uri] $p.url).LocalPath)
        $a = $v.assets | Where-Object name -EQ $nazov
        Pis "$($p.id): najnovšie $($v.tag_name) z $($v.published_at); $(if ($a) { "náš súbor v ňom je, $($a.size) bajtov, $($a.digest)" } else { 'náš súbor v ňom nie je' })"
    } catch { Pis "$($p.id): $(Kratko "$v" 160)" }
}

foreach ($p in $programy) {
    Pis "# SÚBOR $($p.id)"
    try {
        if (Test-Path $p.subor) { Pis 'z medzipamäte' }
        else {
            $o = Otvor $p.url
            Pis "servery: $($o.cesta); typ $($o.odpoved.Content.Headers.ContentType); dĺžka $($o.odpoved.Content.Headers.ContentLength); zmenené $($o.odpoved.Content.Headers.LastModified)"
            $s = [IO.File]::Create("$($p.subor).cast"); $o.odpoved.Content.CopyToAsync($s).Wait(); $s.Dispose()
            Move-Item "$($p.subor).cast" $p.subor
        }
        $hash = (Get-FileHash $p.subor).Hash.ToLower()
        Pis "veľkosť $((Get-Item $p.subor).Length); sha256 $hash; $(if (-not $p.sha) { 'winget túto verziu nemá' } elseif ($p.sha -eq $hash) { 'ZHODA s wingetom' } else { 'INÝ AKO WINGET' })"
        if ($p.sumy) { $t = Text $p.sumy; Pis "súčet od vydavateľa: $(if ($t -like 'CHYBA*') { Kratko $t } elseif ($t -match $hash) { 'ZHODA' } else { "nenašiel sa: $(Kratko $t 200)" })" }
        $g = Get-AuthenticodeSignature $p.subor
        $c = $g.SignerCertificate
        Pis "podpis: $($g.Status); meno <$(if ($c) { $c.GetNameInfo('SimpleName', $false) })>; vydal <$(if ($c) { $c.GetNameInfo('SimpleName', $true) })>; časová pečiatka $([bool] $g.TimeStamperCertificate)"
        if ($p.druh -ne 'msi') { $v = (Get-Item $p.subor).VersionInfo; Pis "druh $([Skuska.Foto]::Stroj($p.subor)); popis <$($v.FileDescription)> verzia <$($v.FileVersion)> výrobok <$($v.ProductName)>"; continue }
        $msi = $p.subor
        function Tabulka([string] $sql, [int] $n) { foreach ($r in [Skuska.Msi]::Riadky($msi, $sql, $n)) { , $r } }
        Pis "MSI: $([Skuska.Msi]::Suhrn($msi))"
        $v = @(Tabulka 'SELECT `Property`,`Value` FROM `Property`' 2)
        PisNajviac 'vlastnosti' ($v | Where-Object { $_[0] -match '^[A-Z0-9_]+$' -or $_[0] -in 'ProductCode', 'UpgradeCode', 'ProductVersion', 'ProductName', 'Manufacturer', 'SecureCustomProperties' } | ForEach-Object { "$($_[0]) = $(Kratko $_[1] 160)" }) 70
        PisNajviac 'súčasti (Feature)' (Tabulka 'SELECT `Feature`,`Feature_Parent`,`Title`,`Level` FROM `Feature`' 4 | ForEach-Object { $_ -join ' | ' } | Where-Object { $_ -notmatch '^gm_(p_|r_)' }) 45 120
        $poradie = @{}
        foreach ($r in Tabulka 'SELECT `Action`,`Condition`,`Sequence` FROM `InstallExecuteSequence`' 3) { $poradie[$r[0]] = "$($r[2]) ak <$($r[1])>" }
        PisNajviac 'vlastné akcie v tichej inštalácii (typ: +1024 odložená, +2048 ako SYSTEM)' (Tabulka 'SELECT `Action`,`Type`,`Source`,`Target` FROM `CustomAction`' 4 | Where-Object { $poradie[$_[0]] } | ForEach-Object {
                $t = [int] $_[1]; "$($_[0]) | $t = $($t -band 63)$(if ($t -band 1024) { ' odložená' })$(if ($t -band 2048) { ' SYSTEM' }) | $($_[2]) | $(Kratko $_[3] 170) | $($poradie[$_[0]])" }) 60 420
        PisNajviac 'služby' (Tabulka 'SELECT `Name`,`DisplayName`,`StartType` FROM `ServiceInstall`' 3 | ForEach-Object { $_ -join ' | ' })
        PisNajviac 'premenné prostredia' (Tabulka 'SELECT `Name`,`Value`,`Component_` FROM `Environment`' 3 | ForEach-Object { $_ -join ' | ' })
        PisNajviac 'hľadanie v registri (koreň: 0 HKCR, 1 HKCU, 2 HKLM)' (Tabulka 'SELECT `AppSearch`.`Property`,`RegLocator`.`Root`,`RegLocator`.`Key`,`RegLocator`.`Name` FROM `AppSearch`,`RegLocator` WHERE `AppSearch`.`Signature_`=`RegLocator`.`Signature_`' 4 | ForEach-Object { $_ -join ' | ' }) 20
        PisNajviac 'mazanie priečinkov' (@(Tabulka 'SELECT `Property`,`InstallMode`,`Component_` FROM `Wix4RemoveFolderEx`' 3) + @(Tabulka 'SELECT `Property`,`InstallMode`,`Component_` FROM `WixRemoveFolderEx`' 3) | ForEach-Object { $_ -join ' | ' })
        PisNajviac 'zmenené práva' (@(Tabulka 'SELECT `LockObject`,`Table` FROM `LockPermissions`' 2) + @(Tabulka 'SELECT `LockObject`,`Table` FROM `MsiLockPermissionsEx`' 2) | ForEach-Object { $_ -join ' | ' })
        PisNajviac 'zápisy do HKCU' (Tabulka 'SELECT `Root`,`Key`,`Name` FROM `Registry` WHERE `Root`=1' 3 | ForEach-Object { "$($_[1]) [$($_[2])]" }) 15
        PisNajviac 'staršie verzie (Upgrade)' (Tabulka 'SELECT `UpgradeCode`,`VersionMin`,`VersionMax`,`ActionProperty` FROM `Upgrade`' 4 | ForEach-Object { $_ -join ' | ' }) 8
    } catch { Pis "ZLYHALO: $_ [riadok $($_.InvocationInfo.ScriptLineNumber)]" }
}
exit 0

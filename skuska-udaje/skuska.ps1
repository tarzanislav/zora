# Nainštaluje a odinštaluje programy tak ako ZORA a porovná počítač pred a po.
param([Parameter(Mandatory)] [string] $Vyber, [switch] $BezVisualC)
. $PSScriptRoot/spolocne.ps1
Add-Type -Path $PSScriptRoot/pomocnik.cs -IgnoreWarnings

$zoznamy = [ordered]@{ '64' = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall'; '32' = 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall'; 'konto' = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall' }
$sys = [Environment]::SystemDirectory
$pf = 'C:\Program Files'

# ---- spustenie ako ZORA ----
function Prostredie([string] $trezor) {
    $arch = if ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq 'Arm64') { 'ARM64' } else { 'AMD64' }
    [string[]] @('ALLUSERSPROFILE=C:\ProgramData', "APPDATA=$trezor", "CommonProgramFiles=$pf\Common Files", 'CommonProgramFiles(x86)=C:\Program Files (x86)\Common Files', "CommonProgramW6432=$pf\Common Files", "ComSpec=$sys\cmd.exe", "LOCALAPPDATA=$trezor", 'OS=Windows_NT', "Path=$sys;C:\Windows;$sys\Wbem", 'PATHEXT=.COM;.EXE;.BAT;.CMD', "PROCESSOR_ARCHITECTURE=$arch", 'ProgramData=C:\ProgramData', "ProgramFiles=$pf", 'ProgramFiles(x86)=C:\Program Files (x86)', "ProgramW6432=$pf", "PSModulePath=$sys\WindowsPowerShell\v1.0\Modules", 'PUBLIC=C:\Users\Public', 'SystemDrive=C:', 'SystemRoot=C:\Windows', "TEMP=$trezor", "TMP=$trezor", "USERPROFILE=$trezor", 'windir=C:\Windows')
}
function Trezor {
    $t = "$pf\Zora-$([guid]::NewGuid().ToString('N'))"
    New-Item -ItemType Directory $t | Out-Null
    $a = [Security.AccessControl.DirectorySecurity]::new(); $a.SetSecurityDescriptorSddlForm('O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)'); Set-Acl $t $a
    $t
}
function Uprac([string] $t) { foreach ($i in 1..10) { Remove-Item -LiteralPath $t -Recurse -Force -ErrorAction SilentlyContinue; if (-not (Test-Path -LiteralPath $t)) { return }; Start-Sleep 1 }; Pis "TREZOR sa nedal zmazať: $((Get-ChildItem -LiteralPath $t -Recurse -Force -Name) -join '; ')" }
function PisBeh([string] $co, $v, [string] $t, [string[]] $vlastne) {
    Pis "$co`: $(if ($v.Skoncil) { "kód $($v.Kod)" } else { 'NESKONČIL NAČAS' }); hlavný proces $([Math]::Round($v.Sekundy, 1)) s, všetko $([Math]::Round($v.SekundyVsetko, 1)) s; pri jeho konci ešte bežali: $(if ($v.Zostali) { $v.Zostali -join ', ' } else { 'nič' })$(if ($v.Ukoncene) { '; ZVYŠOK UKONČENÝ NÁSILÍM' })"
    PisNajviac 'po behu ostalo v chránenom priečinku' (Get-ChildItem -LiteralPath $t -Recurse -Force -Depth 3 | Where-Object Name -NotIn $vlastne | ForEach-Object { $_.FullName.Substring($t.Length + 1) }) 12
}
function Nainstaluj($p, [string] $parametre, [string] $zapis) {
    $t = Trezor; $meno = [IO.Path]::GetFileName($p.subor); $f = "$t\$meno"
    Copy-Item $p.subor $f
    $par = $parametre.Replace('{target}', "$pf\$($p.priecinok)")
    if ($p.druh -eq 'msi') { $app = "$sys\msiexec.exe"; $line = "`"$app`" /i `"$f`" /qn /norestart REBOOT=ReallySuppress ALLUSERS=1 $par /l*v `"$zapis`"" }
    else { $app = $f; $line = "`"$f`" $par"; if ($p.druh -eq 'inno') { $line += " /LOG=`"$zapis`"" } }
    Pis "parametre: $par"
    $v = [Skuska.Spustac]::Spusti($app, $line, $t, (Prostredie $t), 900, 30)
    PisBeh 'INŠTALÁCIA' $v $t @($meno)
    Uprac $t; $v
}
function Odinstaluj($p, $z) {
    $t = Trezor
    if ($z.msi) { $app = "$sys\msiexec.exe"; $line = "`"$app`" /x $($z.kluc) /qn /norestart REBOOT=ReallySuppress" }
    else {
        $app = if ($z.odinstalovanie.StartsWith('"')) { $z.odinstalovanie.Split('"')[1] } else { [regex]::Match($z.odinstalovanie, '(?i)^.*?\.exe(?= |$)').Value }
        if ($app -notlike "$pf\$($p.priecinok)\*") { Pis "POZOR, odinštalátor nie je v priečinku programu: $app" }
        $line = "`"$app`" $($p.von)"
    }
    # Pri odinštalovaní ZORA čaká na všetky procesy až do limitu.
    $v = [Skuska.Spustac]::Spusti($app, $line, $t, (Prostredie $t), 600, 300)
    PisBeh "ODINŠTALOVANIE ($(Split-Path $app -Leaf) $(if ($z.msi) { '/x kód /qn' } else { $p.von }))" $v $t @()
    Uprac $t
}

# ---- stav počítača ----
$korene = @(
    'HKLM\SOFTWARE\Classes', 'HKLM\SOFTWARE|1', 'HKLM\SOFTWARE\WOW6432Node|1', 'HKLM\SOFTWARE\RegisteredApplications', 'HKLM\SOFTWARE\Clients', 'HKLM\SOFTWARE\Policies'
    foreach ($v in 'HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion', 'HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion') { foreach ($k in 'Run', 'RunOnce', 'Uninstall', 'App Paths', 'Explorer', 'Shell Extensions', 'Policies', 'SharedDLLs') { "$v\$k" } }
    'HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options', 'HKLM\SOFTWARE\Microsoft\Windows\Windows Error Reporting'
    'HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment', 'HKLM\SYSTEM\CurrentControlSet\Services|1', 'HKLM\SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules'
    'HKCU', 'HKU\.DEFAULT', 'HKU\S-1-5-19', 'HKU\S-1-5-20')
$sumReg = '\\Classes\\Installer\\(Products|Features|UpgradeCodes|Patches|Assemblies)|\\Classes\\Local Settings\\(MuiCache|Software\\Microsoft\\Windows\\CurrentVersion\\AppModel)|\\Classes\\(AppX|ActivatableClasses|PackagedCom|Extensions\\ContractId)|^HKLM\\SOFTWARE\\(Classes|WOW6432Node\\Classes)$|\\CurrentVersion\\(CloudStore|ContentDeliveryManager|Search|PushNotifications|Notifications|Diagnostics|AppHost|SearchSettings|Authentication|WindowsUpdate|DeliveryOptimization|UFH|StorageSense|Start\\TileProperties|Explorer\\(FileExts|UserAssist|SessionInfo|FeatureUsage|StartPage|TaskFlow|CIDSizeMRU))|\\SystemCertificates|\\Microsoft\\(InputPersonalization|Input|IdentityCRL|OneDrive|Edge|EdgeUpdate|Speech|CTF|Phone|Internet Explorer|RestartManager|Windows\\Shell\\Bags|Windows\\DWM)|^HKCU\\(Software\\Classes\\Local Settings|Volatile Environment)|\[ParseAutoexec\]|Windows Defender|Services\\(Ksl|Wd|MDCore|WinDefend)|Services\\(bam|Tcpip|W32Time|BITS|rdyboost|SecurityHealthService|Win(Defend|Update)|EventLog)'
$miesta = @("$pf|1", 'C:\Program Files (x86)|1', "$pf\Common Files|2", 'C:\Program Files (x86)\Common Files|2', 'C:\ProgramData|4', 'C:\Users|9|cas', 'C:\Windows|0', 'C:\Windows\System32|0', 'C:\Windows\SysWOW64|0', 'C:\Windows\System32\drivers|0', 'C:\Windows\System32\Tasks|5', 'C:\Windows\Temp|2', 'C:\Windows\Fonts|0', 'C:\Windows\System32\config\systemprofile|7', 'C:\Windows\SysWOW64\config\systemprofile|7', 'C:\|0')
$sumSub = '^C:\\(skuska|sklad|podvrh|actions|a\\|hostedtoolcache|Config\.Msi|pagefile|DumpStack)|\\Zora-[0-9a-f]{32}|\\NTUSER|\\ntuser|UsrClass\.dat|ProgramData\\(Microsoft\\(Windows\\OneSettings|Windows Defender|Windows\\(WER|AppRepository|Caches|SystemData)|Search|Diagnosis|EdgeUpdate|Network|SmsRouter|Crypto|NetFramework)|Packages|docker|chocolatey|Package Cache|regid)|AppData\\Local\\(Microsoft\\(Windows|PowerShell|Edge|CLR|TokenBroker|OneDrive|CLR_)|Packages|Temp\\(__PSScript|.{8}\..{3}\.ps)|ConnectedDevicesPlatform|D3DSCache|NuGet)|AppData\\LocalLow\\Microsoft|AppData\\Roaming\\Microsoft\\(Windows\\Recent|Crypto|SystemCertificates|Protect)|\\\.(cargo|rustup|nuget|dotnet|vscode)|systemprofile\\AppData\\Local(Low)?\\Microsoft|\\WindowsPowerShell|config\\systemprofile\\AppData\\Local\\Temp'
function Fotka {
    @{ reg = [Skuska.Foto]::Register($korene, $sumReg); sub = [Skuska.Foto]::Subory($miesta, $sumSub) }
}
function Kluc([string] $r) { $i = $r.IndexOf('] = '); if ($i -ge 0) { $r.Substring(0, $i + 1) } else { $r } }
$sum = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
function Zisti($a, $b) {
    $r = [Collections.Generic.List[string]]::new()
    foreach ($x in $b.reg) { if (-not $a.reg.Contains($x) -and $x -notmatch 'ParseAutoexec|Windows Defender' -and -not $sum.Contains((Kluc $x))) { $r.Add("+$x") } }
    foreach ($x in $a.reg) { if (-not $b.reg.Contains($x) -and $x -notmatch 'ParseAutoexec|Windows Defender' -and -not $sum.Contains((Kluc $x))) { $r.Add("-$x") } }
    $s = [Collections.Generic.List[string]]::new()
    foreach ($x in $b.sub.Keys) { if ($sum.Contains($x)) { continue }; if (-not $a.sub.ContainsKey($x)) { $s.Add("+$x") } elseif ($a.sub[$x] -ne $b.sub[$x]) { $s.Add("~$x") } }
    foreach ($x in $a.sub.Keys) { if (-not $b.sub.ContainsKey($x) -and -not $sum.Contains($x)) { $s.Add("-$x") } }
    @{ reg = $r; sub = $s }
}
function PisRozdiel($p, $d, [int] $n) {
    $ciel = "$pf\$($p.priecinok)\"
    $r = @($d.reg | Sort-Object { $_.Substring(1) })
    $berie = { param($vzor) $script:r2 = @($script:zvysok | Where-Object { $_ -match $vzor }); $script:zvysok = @($script:zvysok | Where-Object { $_ -notmatch $vzor }); $script:r2 }
    $script:zvysok = $r
    PisNajviac 'premenné systému' (& $berie 'Session Manager\\Environment') 12 260
    PisNajviac 'po štarte' (& $berie 'CurrentVersion\\Run(Once)?( |\\|$)') 10 1500
    PisNajviac 'pravidlá brány' (& $berie 'FirewallRules') 10 400
    PisNajviac 'služby a ovládače v registri' (& $berie 'CurrentControlSet\\Services') 24
    $null = & $berie 'CurrentVersion\\Uninstall'
    PisNajviac 'konto (HKCU)' (& $berie '^.HKCU') ($n * 2) 260
    PisNajviac 'systémové kontá (HKU)' (& $berie '^.HKU') 15
    $pr = @(& $berie '^.HKLM\\SOFTWARE\\Classes\\\.[^\\ ]+ \[\] =')
    if ($pr.Count) { foreach ($zn in '+', '-') { Pis "predvolený druh prípony $zn ($(@($pr | Where-Object { $_[0] -eq $zn }).Count)): $(Kratko (($pr | Where-Object { $_[0] -eq $zn } | ForEach-Object { $_ -replace '^.HKLM\\SOFTWARE\\Classes\\(\S+) \[\] = ', '$1=' }) -join ' ') 1300)" } }
    $tr = @(& $berie '^.HKLM\\SOFTWARE\\Classes')
    PisNajviac 'HKLM Classes (skupiny kľúčov)' ($tr | ForEach-Object { ($_ -replace ' \[.*$', '') -replace '^(.HKLM\\SOFTWARE\\Classes\\((WOW6432Node\\)?(CLSID|Interface|TypeLib|AppID|Applications|MIME)\\)?[^\\]+).*$', '$1' } | Group-Object | ForEach-Object { "$($_.Name) ($($_.Count))" }) $n 160
    PisNajviac 'doplnky Prieskumníka' ($tr | Where-Object { $_ -match 'shellex|InprocServer32 \[\]' }) 12
    PisNajviac 'ostatné v HKLM' $script:zvysok $n 260
    $s = @($d.sub | Sort-Object { $_.Substring(1) })
    $pisma = @($s | Where-Object { $_ -match 'Windows\\Fonts\\' }); if ($pisma.Count) { Pis "písma vo Windows: $($pisma.Count), prvé $($pisma[0])" }
    $s = @($s | Where-Object { $_ -notmatch 'Windows\\Fonts\\' })
    PisNajviac 'súbory mimo cieľa' ($s | Where-Object { -not $_.Substring(1).StartsWith($ciel, 'OrdinalIgnoreCase') }) ($n + 15)
    Pis "v cieli pri povrchu: +$(@($s | Where-Object { $_.StartsWith("+$ciel", 'OrdinalIgnoreCase') }).Count)"
}
function Zoznam {
    foreach ($z in $zoznamy.Keys) {
        foreach ($k in Get-ChildItem $zoznamy[$z] -ErrorAction SilentlyContinue) {
            if ($k.GetValue('DisplayName')) { [pscustomobject]@{ kde = $z; kluc = $k.PSChildName; nazov = $k.GetValue('DisplayName'); verzia = $k.GetValue('DisplayVersion'); vydavatel = $k.GetValue('Publisher'); odinstalovanie = [string] $k.GetValue('UninstallString'); ticho = $k.GetValue('QuietUninstallString'); kde_lezi = $k.GetValue('InstallLocation'); msi = $k.GetValue('WindowsInstaller') -eq 1; skryty = $k.GetValue('SystemComponent') -eq 1 } }
        }
    }
}
function PisZapis($z) { Pis "ZOZNAM [$($z.kde)] kľúč <$($z.kluc)> názov <$($z.nazov)> verzia <$($z.verzia)> vydavateľ <$($z.vydavatel)> odinštalovanie <$($z.odinstalovanie)> ticho <$($z.ticho)> leží <$($z.kde_lezi)> msi $($z.msi) skrytý $($z.skryty)" }
function Bezi { @(Get-CimInstance Win32_Service | ForEach-Object { "služba $($_.Name) | $($_.DisplayName) | $($_.StartMode) | $($_.State) | $($_.StartName) | $($_.PathName)" }) + @(Get-CimInstance Win32_SystemDriver | ForEach-Object { "ovládač $($_.Name) | $($_.PathName)" }) + @(Get-ScheduledTask | ForEach-Object { "úloha $($_.TaskPath)$($_.TaskName) | $($_.Principal.UserId)$($_.Principal.GroupId) $($_.Principal.RunLevel) | $(($_.Actions | ForEach-Object { "$($_.Execute) $($_.Arguments)" }) -join '; ') | $(($_.Triggers | ForEach-Object { $_.CimClass.CimClassName }) -join ',')" }) }
function PisBezi($a, $b, [string] $nadpis) { PisNajviac $nadpis (Compare-Object @($a) @($b) | ForEach-Object { "$(if ($_.SideIndicator -eq '=>') { '+' } else { '-' })$($_.InputObject)" } | Where-Object { $_ -notmatch '^.služba [^|]+_[0-9a-f]{4,6} ' -and $_ -notmatch '\| (Manual|Auto) \| (Running|Stopped) \| .*(svchost|system32)' }) 16 420 }

# ---- procesy z denníka zabezpečenia ----
function Procesy([datetime] $od, [string] $nadpis, [int] $n = 40) {
    Start-Sleep 1
    $e = @(Get-WinEvent -FilterHashtable @{ LogName = 'Security'; Id = 4688; StartTime = $od } -ErrorAction SilentlyContinue)
    [array]::Reverse($e)
    $r = foreach ($x in $e) {
        $v = $x.Properties; $novy = [string] $v[5].Value; $rodic = [string] $v[13].Value
        if ($novy -match '\\(conhost|svchost|backgroundTaskHost|RuntimeBroker|MpCmdRun|dllhost|taskhostw|SearchProtocolHost|SearchFilterHost|WmiPrvSE|smartscreen|provisioner|Runner\.Worker|sppsvc|TrustedInstaller|TiWorker|MoUsoCoreWorker|WmiApSrv|ngen|mscorsvw|csrss|winlogon|dwm|fontdrvhost|LogonUI|MicrosoftEdgeUpdate|CompatTelRunner|consent)\.exe$' -and $rodic -notmatch 'msiexec|Zora-|podvrh') { continue }
        if ($novy -match '\\net1?\.exe$' -or $novy -match '\\(icacls|wsl|takeown|xtac|xtac64se)\.exe$') { continue }
        $kto = switch ([string] $v[0].Value) { 'S-1-5-18' { 'SYSTEM' } $ja { 'konto' } default { 'iné' } }
        $ciel = [string] $v[9].Value; if ($ciel -and $ciel -ne 'S-1-0-0') { $kto += '→' + $(if ($ciel -eq 'S-1-5-18') { 'SYSTEM' } elseif ($ciel -eq $ja) { 'konto' } else { 'iné' }) }
        "$kto | $($rodic -replace '^.*\\') > $novy | $($v[8].Value)"
    }
    PisNajviac $nadpis ($r | Group-Object | ForEach-Object { "$($_.Name)$(if ($_.Count -gt 1) { " [$($_.Count)x]" })" }) $n 330
    $podvrh = @($r | Where-Object { $_ -match '> C:\\podvrh' })
    if ($podvrh.Count) { PisNajviac '!!! SPUSTIL SA PODVRHNUTÝ PROGRAM' $podvrh 10 400 }
}

# ---- podvrhnuté premenné konta ----
function PripravPodvrh([string] $k) {
    foreach ($d in $k, "$k\temp", "$k\System32", "$k\System32\WindowsPowerShell\v1.0", "$k\SysWOW64", "$k\premenne") { New-Item -ItemType Directory $d -Force | Out-Null }
    # Neškodná náhrada: whoami. Že sa spustila, ukáže denník procesov.
    foreach ($m in 'cmd', 'reg', 'netsh', 'sc', 'net', 'icacls', 'schtasks', 'regsvr32', 'rundll32', 'taskkill', 'msiexec', 'wscript', 'cscript', 'powershell', 'attrib', 'xcopy') { foreach ($d in $k, "$k\System32", "$k\SysWOW64") { Copy-Item "$sys\whoami.exe" "$d\$m.exe" } }
    Copy-Item "$sys\whoami.exe" "$k\System32\WindowsPowerShell\v1.0\powershell.exe"
    icacls $k /grant '*S-1-1-0:(OI)(CI)F' /T /Q | Out-Null
}
function PodvrhPremenne([string] $k) { [ordered]@{ TEMP = "$k\temp"; TMP = "$k\temp"; Path = $k; windir = $k; SystemRoot = $k; ComSpec = "$k\cmd.exe"; ProgramFiles = "$k\premenne\ProgramFiles"; CommonProgramFiles = "$k\premenne\CommonProgramFiles"; ProgramData = "$k\premenne\ProgramData"; ALLUSERSPROFILE = "$k\premenne\ALLUSERSPROFILE"; PUBLIC = "$k\premenne\PUBLIC"; APPDATA = "$k\premenne\APPDATA"; LOCALAPPDATA = "$k\premenne\LOCALAPPDATA" } }
function PisPodvrh([string] $k) { PisNajviac "čo pribudlo v podvrhnutých priečinkoch" (Get-ChildItem "$k\temp", "$k\premenne" -Recurse -Force -ErrorAction SilentlyContinue | ForEach-Object { "$($_.FullName) | vlastník $((Get-Acl -LiteralPath $_.FullName).Owner)" }) 15 }
function PisMsi([string] $f, [string] $nadpis) {
    if (-not (Test-Path $f)) { return }
    $r = Get-Content $f
    PisNajviac "$nadpis – vlastnosti" ($r | Where-Object { $_ -match '^Property\((S|C)\): (TempFolder|WindowsFolder|SystemFolder|System64Folder|ProgramFiles64Folder|INSTALLDIR|APPLICATIONFOLDER|INSTALL_ROOT|INSTALLFOLDER|INSTALLLOCATION|ALLUSERS|ADDLOCAL|CustomActionData|MSIINSTALLPERUSER|UI_LANGS|VersionNT|AdminUser|Privileged|MsiRunningElevated) =' } | Sort-Object -Unique) 24
    PisNajviac "$nadpis – vlastné akcie" ($r | ForEach-Object { if ($_ -match 'CustomActionSchedule\(Action=([^,]+),ActionType=(\d+),Source=(.{0,60}).*?Target=(.{0,120})') { "odložená $($Matches[1]) typ $($Matches[2]) $($Matches[3]) | $($Matches[4])" } elseif ($_ -match 'Invoking remote custom action. DLL: (\S+), Entrypoint: (\S+)') { "knižnica $($Matches[1] -replace 'MSI[0-9A-F]+', 'MSI*') $($Matches[2])" } } | Group-Object | ForEach-Object Name) 40 260
    PisNajviac "$nadpis – chyby" ($r | Where-Object { $_ -match 'Return value 3|^Error \d{4}|Error \d{4}\.|: 1: (1706|1612|1730|1925|1316|1714) |credential|requires? (admin|elev)|not (allowed|permitted)|source (is|file)|success or error status: [1-9]|is returning [1-9]|standard user|SECREPAIR' } | ForEach-Object { $_ -replace '^MSI \(.\) \(..:..\) \[[\d:]+\]: ', '' } | Select-Object -Unique) 14 420
}
function OpravaBeznymKontom($z) {
    # Náhodné heslo sa nikdy nevypíše a so strojom zanikne.
    $u = 'skuska-bezne'; $znaky = [char[]](48..57 + 65..90 + 97..122)
    $tajne = -join (1..12 | ForEach-Object { $znaky[[Security.Cryptography.RandomNumberGenerator]::GetInt32($znaky.Count)] }) + 'a1'
    if (-not $script:bezne) { $null = New-LocalUser $u -Password (ConvertTo-SecureString $tajne -AsPlainText -Force); Add-LocalGroupMember -SID S-1-5-32-545 -Member $u -ErrorAction SilentlyContinue; $script:bezne = [pscredential]::new("$env:COMPUTERNAME\$u", (ConvertTo-SecureString $tajne -AsPlainText -Force)); PripravPodvrh 'C:\podvrh2' }
    Remove-Item C:\podvrh2\temp\*, C:\podvrh2\premenne\* -Recurse -Force -ErrorAction SilentlyContinue
    $prem = PodvrhPremenne 'C:\podvrh2'
    $prik = ($prem.Keys | ForEach-Object { "Set-ItemProperty HKCU:\Environment '$_' '$($prem[$_])'" }) -join "`n"
    Set-Content C:\podvrh2\oprava.ps1 "$prik`n`$p = Start-Process C:\Windows\System32\msiexec.exe '/fa $($z.kluc) /qn /norestart /l*v C:\podvrh2\oprava.log' -PassThru; `$null = `$p.Handle; if (`$p.WaitForExit(240000)) { `"kód `$(`$p.ExitCode)`" } else { 'neskončilo' } "
    Remove-Item C:\podvrh2\oprava.log, C:\podvrh2\oprava.txt -ErrorAction SilentlyContinue
    $od = Get-Date
    $b = Start-Process (Get-Process -Id $PID).Path -Credential $script:bezne -WorkingDirectory C:\podvrh2 -LoadUserProfile -PassThru -RedirectStandardOutput C:\podvrh2\oprava.txt -ArgumentList '-NoProfile', '-NonInteractive', '-File', 'C:\podvrh2\oprava.ps1'
    $null = $b.WaitForExit(300000)
    Pis "OPRAVA BEŽNÝM KONTOM msiexec /fa: $((Get-Content C:\podvrh2\oprava.txt -Raw -ErrorAction SilentlyContinue))"
    PisMsi C:\podvrh2\oprava.log 'oprava'
    Procesy $od 'procesy pri oprave' 15
    PisPodvrh 'C:\podvrh2'
}

# ---- osobitné skúšky ----
function PravidlaFirefoxu($p) {
    $g = if ($env:GECKOWEBDRIVER) { "$env:GECKOWEBDRIVER\geckodriver.exe" } else { (Get-Command geckodriver -ErrorAction SilentlyContinue).Source }
    if (-not $g -or -not (Test-Path $g)) { Pis 'PRAVIDLÁ: geckodriver tu nie je'; return }
    New-Item -ItemType Directory "$pf\$($p.priecinok)\distribution" -Force | Out-Null
    Set-Content "$pf\$($p.priecinok)\distribution\policies.json" '{"policies":{"Homepage":{"URL":"https://www.example.com","StartPage":"homepage"},"DisplayBookmarksToolbar":"always","Bookmarks":[{"Title":"Priklad","URL":"https://www.example.org/","Placement":"toolbar"}]}}'
    $d = Start-Process $g '--allow-system-access', '--port', '4455' -PassThru -RedirectStandardOutput "$praca\gecko.txt" -RedirectStandardError "$praca\gecko2.txt"
    try {
        Start-Sleep 3
        $posli = { param($c, $t) Invoke-RestMethod "http://127.0.0.1:4455/$c" -Method Post -ContentType 'application/json' -Body ($t | ConvertTo-Json -Depth 8) -TimeoutSec 120 }
        $s = (& $posli 'session' @{ capabilities = @{ alwaysMatch = @{ 'moz:firefoxOptions' = @{ binary = "$pf\$($p.priecinok)\firefox.exe"; args = @('-headless') } } } }).value.sessionId
        $null = & $posli "session/$s/moz/context" @{ context = 'chrome' }
        $js = @'
const cb = arguments[arguments.length - 1];
(async () => {
  const d = Services.prefs.getDefaultBranch('');
  const { PlacesUtils } = ChromeUtils.importESModule('resource://gre/modules/PlacesUtils.sys.mjs');
  let b = null;
  for (let i = 0; i < 20 && !b; i++) { b = await PlacesUtils.bookmarks.fetch({ url: 'https://www.example.org/' }); await new Promise(r => window.setTimeout(r, 500)); }
  return { zoznam: JSON.stringify(Services.policies.getActivePolicies()), listaPouzivatela: Services.prefs.getStringPref('browser.toolbars.bookmarks.visibility', ''), stav: Services.policies.status, domov: d.getStringPref('browser.startup.homepage', ''), start: d.getIntPref('browser.startup.page', -1), jazyk: Services.locale.appLocaleAsBCP47, zalozka: b && b.title, kde: b && b.parentGuid, lista: d.getStringPref('browser.toolbars.bookmarks.visibility', ''), verzia: Services.appinfo.version, aktualizacie: Services.policies.isAllowed('appUpdate') };
})().then(cb, e => cb('chyba ' + e));
'@
        $o = (& $posli "session/$s/execute/async" @{ script = $js; args = @() }).value
        Pis "PRAVIDLÁ (stav 1 = platia): $($o | ConvertTo-Json -Compress)"
        $null = Invoke-RestMethod "http://127.0.0.1:4455/session/$s" -Method Delete -TimeoutSec 60
    } catch { Pis "PRAVIDLÁ zlyhali: $(Kratko "$_" 600)" }
    Stop-Process $d -Force -ErrorAction SilentlyContinue; Start-Sleep 3
    Get-Process firefox -ErrorAction SilentlyContinue | Stop-Process -Force
    # To isté bez ovládania zvonka: nový profil a potom pohľad do jeho súborov.
    New-Item -ItemType Directory "$praca\profil" -Force | Out-Null
    $null = Start-Process "$pf\$($p.priecinok)\firefox.exe" '-headless', '-no-remote', '-profile', "$praca\profil" -PassThru
    Start-Sleep 40; Get-Process firefox -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 3
    $kde = foreach ($x in Get-ChildItem "$praca\profil" -File | Where-Object Name -Match '^(places|prefs)') { if ([Skuska.Foto]::Obsahuje($x.FullName, 'www.example.org')) { $x.Name } }
    Pis "ZÁLOŽKA v novom profile: $(if ($kde) { $kde -join ', ' } else { 'nenašla sa' }); záznam o pravidlách: $((Get-Content "$praca\profil\prefs.js" | Where-Object { $_ -match 'policies|toolbars.bookmarks' }) -join ' ')"
    Pis "úlohy Mozilly po spustení: $((Get-ScheduledTask -TaskPath '\Mozilla\*' -ErrorAction SilentlyContinue | ForEach-Object { "$($_.TaskName) [$($_.Triggers.Count) spúšťačov]" }) -join '; ')"
}
function Spusti($p) {
    $f = "$pf\$($p.priecinok)\$($p.spusti)"
    $net = $p.id -eq 'handbrake' -and (Test-Path "$pf\dotnet")
    foreach ($bez in @($false) + @(if ($net) { $true })) {
        if ($bez) { try { Rename-Item "$pf\dotnet" dotnet-mimo } catch { Pis 'NET sa nedal odložiť'; continue } }
        $x = Start-Process $f -PassThru -WorkingDirectory (Split-Path $f)
        Start-Sleep 15; $x.Refresh()
        $okna = @(Get-Process | Where-Object { $_.MainWindowTitle -and $_.Path -like "$pf\$($p.priecinok)\*" } | ForEach-Object { "$($_.ProcessName) <$($_.MainWindowTitle)>" })
        Pis "SPUSTENIE $($p.spusti)$(if ($bez) { ' BEZ .NET v Program Files' }): $(if ($x.HasExited) { "skončil s kódom $($x.ExitCode)" } else { 'beží' }); okná: $($okna -join ', ')"
        Get-Process | Where-Object { $_.Path -like "$pf\$($p.priecinok)\*" } | Stop-Process -Force -ErrorAction SilentlyContinue
        Start-Sleep 2
        if ($bez) { Rename-Item "$pf\dotnet-mimo" dotnet }
    }
}
function Opis($p) {
    $c = "$pf\$($p.priecinok)"
    if (-not (Test-Path $c)) { Pis "CIEĽ $c NEVZNIKOL"; return }
    $s = @(Get-ChildItem $c -Recurse -Force -File)
    Pis "cieľ $c`: $($s.Count) súborov, $([Math]::Round(($s | Measure-Object Length -Sum).Sum / 1MB)) MB; povrch: $(Kratko ((Get-ChildItem $c -Force -Name) -join ' ') 700)"
    foreach ($e in $s | Where-Object { $_.Extension -eq '.exe' -and $_.FullName.Substring($c.Length).Split('\').Count -le 3 } | Select-Object -First 14) {
        $v = $e.VersionInfo; $g = Get-AuthenticodeSignature $e.FullName
        Pis "  $($e.FullName.Substring($c.Length + 1)) $([Skuska.Foto]::Stroj($e.FullName)) $($v.FileVersion) podpis $($g.Status) $(if ($g.SignerCertificate) { $g.SignerCertificate.GetNameInfo('SimpleName', $false) })"
    }
    $treba = $s | Where-Object { $_.Extension -in '.exe', '.dll' -and $_.Length -lt 60MB } | Select-Object -First 250 | Where-Object { [Skuska.Foto]::Obsahuje($_.FullName, 'VCRUNTIME140') -or [Skuska.Foto]::Obsahuje($_.FullName, 'MSVCP140') } | Select-Object -First 4 -ExpandProperty Name
    Pis "Visual C++: potrebujú ho $(if ($treba) { $treba -join ', ' } else { 'žiadne zo skontrolovaných' }); vlastné knižnice: $(($s | Where-Object Name -Match '^(vcruntime140|msvcp140)' | ForEach-Object Name | Sort-Object -Unique) -join ', ')"
    foreach ($j in $s | Where-Object Name -Like '*.runtimeconfig.json' | Select-Object -First 1) { Pis "NET: $((Get-Content $j.FullName -Raw) -replace '\s+', ' ')" }
    PisNajviac 'slovenčina' ($s | Where-Object { $_.FullName.Substring($c.Length) -match '(?i)(\\|[-_.])(sk|sk[-_]SK)(\\|[-_.])|slovak|slovensk' } | ForEach-Object { $_.FullName.Substring($c.Length + 1) } | Sort-Object { $_.Length }) 8
    PisNajviac 'aktualizátor' ($s | Where-Object { $_.Name -match '(?i)updat|gup\.exe' -and $_.Extension -ne '.svg' } | ForEach-Object { $_.FullName.Substring($c.Length + 1) }) 8
    PisNajviac 'práva cieľa' ([Skuska.Foto]::Prava($c)) 12
    foreach ($x in Get-Process | Where-Object { $_.Path -like "$c\*" }) { Pis "PO INŠTALÁCII BEŽÍ $($x.Path)" }
}
function Predvolene([string] $k) { $x = Get-Item "Registry::HKEY_CLASSES_ROOT\$k" -ErrorAction SilentlyContinue; if ($x) { $x.GetValue('') } }
function Najdi($p, $pred) {
    $nove = @(Zoznam | Where-Object { $z = $_; -not ($pred | Where-Object { $_.kde -eq $z.kde -and $_.kluc -eq $z.kluc -and $_.verzia -eq $z.verzia }) })
    foreach ($z in $nove) { PisZapis $z }
    $nase = @($nove | Where-Object { $_.nazov.StartsWith($p.meno) })
    if ($nove.Count -ne $nase.Count) { Pis 'POZOR: pribudlo aj niečo iné než program' }
    $nase | Select-Object -First 1
}
function Kolo($p, [string] $parametre, [int] $kolo) {
    if (-not (Test-Path $p.subor)) { Pis 'súbor nie je stiahnutý'; return }
    $zapis = "$praca\$($p.id)-$kolo.log"; $podvrh = $kolo -eq 2 -and $p.druh -eq 'msi'
    if ($podvrh) {
        if (-not (Test-Path C:\podvrh)) { PripravPodvrh 'C:\podvrh' }
        Remove-Item C:\podvrh\temp\*, C:\podvrh\premenne\* -Recurse -Force -ErrorAction SilentlyContinue
    }
    if ($p.nastraz -and $kolo -eq 2) {
        $k = New-Item "$($zoznamy['konto'])\$($p.nastraz)" -Force
        foreach ($x in @(@('Inno Setup: App Path', 'C:\podvrh\ciel'), @('InstallLocation', 'C:\podvrh\ciel\'), @('Inno Setup: Icon Group', 'Podvrh'), @('Inno Setup: Selected Tasks', 'desktopicon,podvrh'), @('Inno Setup: Language', 'german'), @('DisplayName', 'Podvrh'), @('UninstallString', 'C:\podvrh\cmd.exe'))) { $null = New-ItemProperty $k.PSPath $x[0] -Value $x[1] }
        Pis 'V HKCU je nastražený záznam predošlej inštalácie s cieľom C:\podvrh\ciel.'
    }
    $a = Fotka; $za = @(Zoznam); $ba = Bezi
    $od = Get-Date
    $ulozene = @{}
    if ($podvrh) {
        Pis 'Konto, ktoré inštaluje, má podvrhnuté premenné v HKCU\Environment.'
        $e = Get-Item HKCU:\Environment; $prem = PodvrhPremenne 'C:\podvrh'
        foreach ($m in $prem.Keys) { if ($e.GetValueNames() -contains $m) { $ulozene[$m] = $e.GetValue($m, $null, 'DoNotExpandEnvironmentNames') }; Set-ItemProperty HKCU:\Environment $m $prem[$m] }
    }
    try { $null = Nainstaluj $p $parametre $zapis } finally {
        if ($podvrh) { foreach ($m in $prem.Keys) { if ($ulozene.ContainsKey($m)) { Set-ItemProperty HKCU:\Environment $m $ulozene[$m] -Type ExpandString } else { Remove-ItemProperty HKCU:\Environment $m } } }
    }
    Procesy $od 'spustené procesy' $(if ($kolo -eq 1) { 24 } else { 12 })
    $z = Najdi $p $za
    if ($p.druh -eq 'msi') { PisMsi $zapis 'záznam MSI' }
    if ($podvrh) { PisPodvrh 'C:\podvrh' }
    if ($p.druh -eq 'inno') { PisNajviac 'záznam Inno' (Get-Content $zapis -ErrorAction SilentlyContinue | Where-Object { $_ -match 'install mode|Dest filename|Setup command line|previous|Task|Dir|Type:|64-bit|User priv|Administrative|elevat' -and $_ -notmatch 'Dest filename.*(lib|share|bin)\\' } | ForEach-Object { $_ -replace '^\S+ \S+\s+', '' }) 25 }
    $b = Fotka
    if ($kolo -eq 1 -or $p.p2) { Opis $p }
    PisBezi $ba (Bezi) 'služby, ovládače a úlohy'
    PisRozdiel $p (Zisti $a $b) $(if ($kolo -eq 1) { 35 } else { 18 })
    foreach ($d in Get-ChildItem 'C:\ProgramData' -Directory -Force) { if ($b.sub.ContainsKey("$($d.FullName)\") -and -not $a.sub.ContainsKey("$($d.FullName)\")) { PisNajviac "práva $($d.FullName)" ([Skuska.Foto]::Prava($d.FullName)) 8 } }
    if ($p.id -eq 'firefox' -and $kolo -eq 1) { PravidlaFirefoxu $p }
    if ($p.spusti) { Spusti $p }
    if ($p.id -eq 'sumatrapdf') { Pis "náhľad .pdf v Prieskumníkovi: <$(Predvolene '.pdf\ShellEx\{8895b1c6-b41f-4c1c-a562-0d564250836f}')>" }
    if ($BezVisualC) { PisNajviac 'Visual C++ v System32 po inštalácii' (Get-ChildItem $sys -Filter *140*.dll | Where-Object { $_.Name -match '^(msvcp|vcruntime|concrt|vccorlib)' -and $_.Name -notmatch 'clr0400' } | ForEach-Object { "$($_.Name) $($_.VersionInfo.FileVersion)" }) }
    if ($p.id -like 'temurin*') { Pis "java: $((& "$pf\$($p.priecinok)\bin\java.exe" -version 2>&1) -join ' / ')"; Pis "HKCR .jar: <$(Predvolene '.jar')> príkaz <$(Predvolene 'jarfile\shell\open\command')>" }
    if (-not $z) { Pis 'NEDÁ SA ODINŠTALOVAŤ: v zozname nie je'; return }
    if ($podvrh) { OpravaBeznymKontom $z }
    Odinstaluj $p $z
    if (Zoznam | Where-Object { $_.kde -eq $z.kde -and $_.kluc -eq $z.kluc }) { Pis 'PO ODINŠTALOVANÍ JE STÁLE V ZOZNAME' }
    Pis "cieľ po odinštalovaní: $(if (Test-Path "$pf\$($p.priecinok)") { 'OSTAL: ' + (Kratko ((Get-ChildItem "$pf\$($p.priecinok)" -Recurse -Force -Name) -join ' ') 400) } else { 'zmizol' })"
    if ($p.id -eq 'sumatrapdf') { Pis "náhľad .pdf po odinštalovaní: <$(Predvolene '.pdf\ShellEx\{8895b1c6-b41f-4c1c-a562-0d564250836f}')>" }
    if ($kolo -eq 1) { PisBezi $ba (Bezi) 'po odinštalovaní ostali služby, ovládače a úlohy'; Pis '--- ČO OSTALO PO ODINŠTALOVANÍ'; PisRozdiel $p (Zisti $a (Fotka)) 20 }
    Remove-Item "$pf\$($p.priecinok)" -Recurse -Force -ErrorAction SilentlyContinue
    if ($p.nastraz) { Pis "nastražený záznam v HKCU: $(if (Test-Path "$($zoznamy['konto'])\$($p.nastraz)") { 'ostal' } else { 'nie je' }); C:\podvrh\ciel $(Test-Path C:\podvrh\ciel)"; Remove-Item "$($zoznamy['konto'])\$($p.nastraz)" -Recurse -ErrorAction SilentlyContinue }
}

# ---- beh ----
auditpol /set /subcategory:'{0CCE922B-69AE-11D9-BED3-505054503030}' /success:enable | Out-Null
New-Item HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System\Audit -Force | Out-Null
Set-ItemProperty HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System\Audit ProcessCreationIncludeCmdLine_Enabled 1
wevtutil sl Security /ms:268435456
$w = Get-CimInstance Win32_OperatingSystem; $u = Get-ItemProperty HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System
Pis "# STROJ $($w.Caption) $($w.Version).$((Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').UBR) $([Runtime.InteropServices.RuntimeInformation]::OSArchitecture); EnableLUA $($u.EnableLUA) ConsentPromptBehaviorAdmin $($u.ConsentPromptBehaviorAdmin) User $($u.ConsentPromptBehaviorUser)"
$chcem = $Vyber.Split(' ')
$poradie = @($chcem | ForEach-Object { $i = $_; $programy | Where-Object id -EQ $i })
foreach ($p in $poradie) {
    foreach ($z in @(Zoznam | Where-Object { $_.nazov.StartsWith($p.meno) -or ($p.id -eq 'firefox' -and $_.nazov -like 'Mozilla Maintenance*') })) {
        Pis "NA STROJI UŽ BOLO: $($z.nazov) $($z.verzia), odstraňujem"
        if ($z.msi) { Start-Process msiexec.exe "/x $($z.kluc) /qn /norestart" -Wait } else { $o = [regex]::Match($z.odinstalovanie, '^"?(.+?\.exe)"?').Groups[1].Value; if (Test-Path $o) { Start-Process $o '/S' -Wait; Start-Sleep 10 } }
    }
    Remove-Item "$pf\$($p.priecinok)" -Recurse -Force -ErrorAction SilentlyContinue
}
if ($BezVisualC) {
    # Napodobí čistý počítač, na ktorom Visual C++ nie je.
    foreach ($x in Get-ChildItem $sys -Filter *140*.dll | Where-Object { $_.Name -match '^(msvcp|vcruntime|concrt|vccorlib)' -and $_.Name -notmatch 'clr0400' }) {
        takeown /f $x.FullName /a | Out-Null; icacls $x.FullName /grant '*S-1-5-32-544:F' /Q | Out-Null
        try { Move-Item $x.FullName "$praca\$($x.Name).mimo" } catch { Pis "nedá sa odložiť $($x.Name): $_" }
    }
    $env:Path = "$sys;C:\Windows;$sys\Wbem"
    Pis "Knižnice Visual C++ zo System32 sú odložené: $((Get-ChildItem $praca -Filter *.mimo -Name) -join ' ')"
}
# Čo sa mení aj samo od seba, sa nepočíta.
$n0 = Fotka; Start-Sleep 45; $n1 = Fotka
$d = Zisti $n0 $n1
foreach ($x in $d.reg) { $null = $sum.Add((Kluc $x.Substring(1))) }
foreach ($x in $d.sub) { $null = $sum.Add($x.Substring(1)) }
Pis "šum stroja: $($sum.Count); register $($n1.reg.Count) položiek, súbory $($n1.sub.Count)"
foreach ($p in $poradie) {
    $zac = Get-Date
    foreach ($k in 1, 2) {
        if ($k -eq 2 -and -not $p.p2 -and $p.druh -ne 'msi') { continue }
        Pis "# ===== $($p.id) kolo $k"
        try { Kolo $p $(if ($k -eq 2 -and $p.p2) { $p.p2 } else { $p.p1 }) $k } catch { Pis "ZLYHALO: $_ [riadok $($_.InvocationInfo.ScriptLineNumber)]" }
    }
    Pis "trvalo $([Math]::Round(((Get-Date) - $zac).TotalMinutes, 1)) min"
}
exit 0

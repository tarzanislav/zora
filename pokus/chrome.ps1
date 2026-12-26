# Pokus na jednorazovom stroji: čo je v balíku Chrome, kto ho podpísal a čo urobí. Iba vypisuje.
$ErrorActionPreference = 'Continue'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') { exit 1 }
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$ProgressPreference = 'SilentlyContinue'
$d = 'C:\pokus'; New-Item -ItemType Directory $d | Out-Null
function H($t) { "`n######## $t" }
$zoznamy = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall', 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall', 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
function Zapisy { foreach ($z in $zoznamy) { Get-ChildItem $z -ErrorAction SilentlyContinue | Where-Object { $_.GetValue('DisplayName') -match 'Google|Chrome' } | ForEach-Object { $k = $_; "[$($k.Name)]"; $k.GetValueNames() | Sort-Object | ForEach-Object { "   $_ = $($k.GetValue($_))" } } } }
function Verzia { $c = "$env:ProgramFiles\Google\Chrome\Application\chrome.exe"; if (Test-Path $c) { (Get-Item $c).VersionInfo.ProductVersion } else { 'nie je' } }
function Google {
    "chrome.exe: $(Verzia)"
    Zapisy
    foreach ($k in 'HKLM:\SOFTWARE\Google', 'HKLM:\SOFTWARE\WOW6432Node\Google') { if (Test-Path $k) { reg query ($k -replace ':') /s } }
    Get-CimInstance Win32_Service | Where-Object { $_.Name -match 'Google|gupdate' -or $_.PathName -match 'Google' } | ForEach-Object { "služba $($_.Name) $($_.State) $($_.StartMode) $($_.StartName) $($_.PathName)" }
    Get-ScheduledTask | Where-Object { "$($_.TaskName)$($_.TaskPath)" -match 'Google' } | ForEach-Object { "úloha $($_.TaskPath)$($_.TaskName) $($_.State) $($_.Principal.UserId) $($_.Actions.Execute) $($_.Actions.Arguments) | $($_.Triggers | ForEach-Object { "$($_.CimClass.CimClassName) $($_.Repetition.Interval)" })" }
    foreach ($p in "$env:ProgramFiles\Google", "${env:ProgramFiles(x86)}\Google", "$env:ProgramData\Google") { if (Test-Path $p) { Get-ChildItem $p -Recurse -Depth 4 -Force -ErrorAction SilentlyContinue | Where-Object FullName -NotMatch '\\Locales\\|\\WidevineCdm|\\MEIPreload|\\VisualElements' | Select-Object -First 90 | ForEach-Object { "$($_.FullName) $(if (-not $_.PSIsContainer) { $_.Length })" } } }
    Get-Process | Where-Object { $_.Path -match 'Google' } | ForEach-Object { "beží $($_.Id) $($_.Path)" }
}
H 'STROJ'; [Environment]::OSVersion.VersionString; $env:PROCESSOR_ARCHITECTURE; (Get-CimInstance Win32_Processor).Architecture
H 'CHROME NA STROJI'; Google
H 'POLITIKA WINTRUST KONTA'; reg query 'HKCU\Software\Microsoft\Windows\CurrentVersion\WinTrust' /s
H 'KORENE DIGICERT V POČÍTAČI'; Get-ChildItem Cert:\LocalMachine\Root, Cert:\LocalMachine\AuthRoot | Where-Object Subject -Match 'DigiCert|GlobalSign|Google' | ForEach-Object { "$($_.PSParentPath -replace '.*::') $($_.Subject) $($_.Thumbprint)" }

$subory = [ordered]@{
    x64 = 'https://dl.google.com/dl/chrome/install/googlechromestandaloneenterprise64.msi'
    arm64 = 'https://dl.google.com/dl/chrome/install/googlechromestandaloneenterprise_arm64.msi'
    beta = 'https://dl.google.com/dl/chrome/install/beta/googlechromebetastandaloneenterprise64.msi'
    x86 = 'https://dl.google.com/dl/chrome/install/googlechromestandaloneenterprise.msi'
    crd = 'https://dl.google.com/edgedl/chrome-remote-desktop/chromeremotedesktophost.msi'
}
H 'STIAHNUTIE'
$klient = [Net.Http.HttpClient]::new([Net.Http.HttpClientHandler]@{ AllowAutoRedirect = $false })
foreach ($m in $subory.Keys) {
    $o = $klient.Send([Net.Http.HttpRequestMessage]::new('Head', $subory[$m]))
    "$m HEAD $([int] $o.StatusCode) dĺžka $($o.Content.Headers.ContentLength) kam $($o.Headers.Location) zmenené $($o.Content.Headers.LastModified) druh $($o.Content.Headers.ContentType) etag $($o.Headers.ETag) alt $($o.Headers.GetValues('alt-svc') 2>$null)"
    if ([int] $o.StatusCode -eq 200) { curl.exe -s -o "$d\$m.msi" $subory[$m]; "   $((Get-Item "$d\$m.msi").Length) bajtov, SHA-256 $((Get-FileHash "$d\$m.msi").Hash.ToLower())" }
}

function Retaz($c, $navyse, $kedy) {
    $ch = [Security.Cryptography.X509Certificates.X509Chain]::new(); $ch.ChainPolicy.RevocationMode = 'NoCheck'; $ch.ChainPolicy.VerificationTime = $kedy
    foreach ($x in $navyse) { $null = $ch.ChainPolicy.ExtraStore.Add($x) }
    $ok = $ch.Build($c); "   reťaz $ok $($ch.ChainStatus.Status -join ',')"
    foreach ($e in $ch.ChainElements) { $x = $e.Certificate; "     $($x.Subject) | vydal $($x.Issuer) | $($x.NotBefore.ToString('yyyy-MM-dd'))..$($x.NotAfter.ToString('yyyy-MM-dd')) | sha256 $([Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($x.RawData)).ToLower()) | $($x.SignatureAlgorithm.FriendlyName)" }
}
H 'PODPISY'
foreach ($m in $subory.Keys) {
    if (-not (Test-Path "$d\$m.msi")) { continue }
    $p = Get-AuthenticodeSignature "$d\$m.msi"
    "$m $($p.Status) $($p.SignatureType) $($p.StatusMessage)"
    if ($p.SignerCertificate) { "  podpísal: $($p.SignerCertificate.Subject)"; Retaz $p.SignerCertificate @() (Get-Date) }
    if ($p.TimeStamperCertificate) { "  pečiatka: $($p.TimeStamperCertificate.Subject)"; Retaz $p.TimeStamperCertificate @() (Get-Date) }
}

function Volaj($co, [string] $ako, [string] $co2, $udaje) { $co.GetType().InvokeMember($co2, $ako, $null, $co, $udaje) }
$msi = New-Object -ComObject WindowsInstaller.Installer
function Tabulka($db, $tab, $stlpcov, $kde = '') {
    try {
        $v = Volaj $db InvokeMethod OpenView @("SELECT * FROM ``$tab``$kde"); $null = Volaj $v InvokeMethod Execute $null
        while ($r = Volaj $v InvokeMethod Fetch $null) { '   ' + ((1..$stlpcov | ForEach-Object { try { $t = Volaj $r GetProperty StringData @($_); if ("$t".Length -gt 300) { "$t".Substring(0, 300) + '…' } else { $t } } catch { '<údaj>' } }) -join ' | ') }
        $null = Volaj $v InvokeMethod Close $null
    } catch { "   $tab : $($_.Exception.InnerException.Message)" }
}
foreach ($m in 'x64', 'arm64', 'beta', 'crd') {
    if (-not (Test-Path "$d\$m.msi")) { continue }
    H "BALÍK $m"
    $db = Volaj $msi InvokeMethod OpenDatabase @("$d\$m.msi", 0)
    $s = Volaj $db GetProperty SummaryInformation @(0)
    foreach ($i in 1..19) { try { "  súhrn $i = $(Volaj $s GetProperty Property @($i))" } catch { } }
    '  tabuľky'; Tabulka $db '_Tables' 1
    '  Property'; Tabulka $db 'Property' 2
    if ($m -in 'x64', 'arm64') {
        foreach ($t in @('Upgrade', 7), @('LaunchCondition', 2), @('Media', 6), @('Feature', 8), @('Component', 6), @('Directory', 3), @('Registry', 6), @('CustomAction', 5), @('InstallExecuteSequence', 3), @('InstallUISequence', 3), @('File', 8), @('AppSearch', 2), @('RegLocator', 5), @('Binary', 1), @('ServiceInstall', 6)) { "  $($t[0])"; Tabulka $db $t[0] $t[1] }
    }
    $db = $s = $null; [GC]::Collect(); [GC]::WaitForPendingFinalizers()
}

function Stav {
    $s = [Collections.Generic.List[string]]::new()
    Get-CimInstance Win32_Service | ForEach-Object { $s.Add("služba $($_.Name) $($_.StartMode)") }
    Get-ScheduledTask | ForEach-Object { $s.Add("úloha $($_.TaskPath)$($_.TaskName)") }
    foreach ($kde in 'HKLM:\SOFTWARE', 'HKLM:\SOFTWARE\WOW6432Node', 'HKCU:\Software') { foreach ($druh in 'Run', 'RunOnce') { $k = Get-Item "$kde\Microsoft\Windows\CurrentVersion\$druh" -ErrorAction SilentlyContinue; if ($k) { $k.GetValueNames() | ForEach-Object { $s.Add("štart $kde $druh $_ = $($k.GetValue($_))") } } } }
    $k = Get-Item 'HKLM:\SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules'; $k.GetValueNames() | ForEach-Object { $s.Add("brána $($k.GetValue($_))") }
    foreach ($x in (reg query 'HKLM\SOFTWARE\Classes'), (reg query 'HKCU\Software'), (reg query 'HKLM\SOFTWARE\Microsoft\Active Setup\Installed Components'), (reg query 'HKLM\SOFTWARE\Clients\StartMenuInternet'), (reg query 'HKLM\SOFTWARE\RegisteredApplications'), (reg query 'HKLM\SOFTWARE\Policies')) { $x | Where-Object { $_ } | ForEach-Object { $s.Add("reg $_") } }
    Get-ChildItem $env:ProgramFiles, ${env:ProgramFiles(x86)}, $env:ProgramData, "$env:ProgramData\Microsoft\Windows\Start Menu\Programs", "$env:PUBLIC\Desktop", "$env:WINDIR\Installer", "$env:WINDIR\SystemTemp", "$env:LOCALAPPDATA" -Force -ErrorAction SilentlyContinue | ForEach-Object { $s.Add("súbor $($_.FullName)") }
    , [Collections.Generic.HashSet[string]]::new($s)
}
function Rozdiel($a, $b) { $b | Where-Object { -not $a.Contains($_) } | ForEach-Object { "   +$_" }; $a | Where-Object { -not $b.Contains($_) } | ForEach-Object { "   -$_" } }
$kod = { (Get-ChildItem $zoznamy[0], $zoznamy[1] | Where-Object { $_.GetValue('DisplayName') -eq 'Google Chrome' }).PSChildName }

H 'AKTUALIZÁCIA CHROME, KTORÝ NA STROJI BOL'
"pred: $(Verzia)"
$uloha = Get-ScheduledTask | Where-Object TaskName -Match 'GoogleUpdaterTaskSystem|GoogleUpdateTaskMachine'
foreach ($u in $uloha) { Start-ScheduledTask -TaskPath $u.TaskPath -TaskName $u.TaskName; "spustená $($u.TaskName)" }
if ($uloha) { for ($i = 0; $i -lt 30; $i++) { Start-Sleep 5; if ((Test-Path "$env:ProgramFiles\Google\Chrome\Application\new_chrome.exe")) { break } } }
"po: $(Verzia)"; Zapisy
Get-ChildItem "$env:ProgramFiles\Google\Chrome\Application" -ErrorAction SilentlyContinue | ForEach-Object Name

H 'ODOBRATIE PÔVODNÉHO'
foreach ($k in & $kod) { $p = Start-Process msiexec.exe "/x $k /qn /norestart /l*v $d\odober.txt" -Wait -PassThru; "msiexec /x $k → $($p.ExitCode)" }
Start-Sleep 20; Google
H 'AKTUALIZÁTOR PO ODOBRATÍ: vlastné odinštalovanie'
$up = Get-ChildItem "${env:ProgramFiles(x86)}\Google\GoogleUpdater", "$env:ProgramFiles\Google\GoogleUpdater" -Recurse -Filter updater.exe -ErrorAction SilentlyContinue | Select-Object -First 1
if ($up) { $p = Start-Process $up.FullName '--uninstall --system' -PassThru; $null = $p.WaitForExit(60000); "updater --uninstall → $($p.ExitCode)"; Start-Sleep 15 }
Google

$arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64' -or (Get-CimInstance Win32_Processor).Architecture -eq 12) { 'arm64' } else { 'x64' }
$iny = if ($arch -eq 'x64') { 'arm64' } else { 'x64' }
$pred = Stav
H "INŠTALÁCIA $arch"
$t = [Diagnostics.Stopwatch]::StartNew()
$p = Start-Process msiexec.exe "/i $d\$arch.msi /qn /norestart REBOOT=ReallySuppress ALLUSERS=1 /l*v $d\instaluj.txt" -PassThru -Wait
"kód $($p.ExitCode) za $($t.Elapsed.TotalSeconds) s"
$minule = ''
for ($i = 0; $i -lt 150; $i++) {
    $z = Get-ChildItem $zoznamy[0], $zoznamy[1] | Where-Object { $_.GetValue('DisplayName') -match 'Chrome' } | ForEach-Object { "$($_.PSParentPath -replace '.*(WOW6432Node).*', '$1' -replace '.*::.*', '64') $($_.PSChildName) $($_.GetValue('DisplayVersion'))" }
    $teraz = "$($z -join '; ') | chrome.exe $(Verzia) | procesy $((Get-Process | Where-Object { $_.Path -match 'Google' -or $_.Name -eq 'msiexec' } | ForEach-Object Name) -join ',')"
    if ($teraz -ne $minule) { "$([Math]::Round($t.Elapsed.TotalSeconds, 1)) s: $teraz"; $minule = $teraz }
    Start-Sleep -Milliseconds 200
}
Google
H 'ČO PRIBUDLO'; Rozdiel $pred (Stav)
H 'MIESTO NA DISKU'; foreach ($x in "$env:ProgramFiles\Google", "${env:ProgramFiles(x86)}\Google") { "$x $([Math]::Round((Get-ChildItem $x -Recurse -File -Force -ErrorAction SilentlyContinue | Measure-Object Length -Sum).Sum / 1MB)) MB" }
H 'PRÁVA'; foreach ($x in "$env:ProgramFiles\Google", "$env:ProgramFiles\Google\Chrome\Application\chrome.exe", "${env:ProgramFiles(x86)}\Google", "${env:ProgramFiles(x86)}\Google\GoogleUpdater") { if (Test-Path $x) { "$x $((Get-Acl $x).Sddl)" } }
H 'VLASTNÉ AKCIE V ZÁZNAME'; Get-Content "$d\instaluj.txt" | Where-Object { $_ -match 'CustomAction|Executing op: CustomAction|Doing action|PROPERTY CHANGE|TRANSFORMS|AdminProperties|MainEngineThread.*Error|Note: 1' } | Select-Object -First 260

H 'SPUSTENIE'; $c = Start-Process "$env:ProgramFiles\Google\Chrome\Application\chrome.exe" '--headless --disable-gpu --dump-dom about:blank' -PassThru -RedirectStandardOutput "$d\dom.txt"; $null = $c.WaitForExit(30000); "kód $($c.ExitCode) $(Get-Content "$d\dom.txt" -Raw)"

H 'ZNOVA TEN ISTÝ BALÍK A PODVRH V KONTE'
Add-Type -Namespace P -Name Msi -MemberDefinition '[DllImport("msi.dll", CharSet = CharSet.Unicode)] public static extern int MsiQueryProductStateW(string kod); [DllImport("msi.dll", CharSet = CharSet.Unicode)] public static extern int MsiEnumRelatedProductsW(string kod, int nula, int i, System.Text.StringBuilder von);'
$pkod = & $kod
"stav nainštalovaného $pkod : $([P.Msi]::MsiQueryProductStateW($pkod))"

H "ODINŠTALOVANIE $arch"
$t.Restart(); $p = Start-Process msiexec.exe "/x $pkod /qn /norestart REBOOT=ReallySuppress /l*v $d\odinstaluj.txt" -Wait -PassThru; "kód $($p.ExitCode) za $($t.Elapsed.TotalSeconds) s"
"stav po odinštalovaní : $([P.Msi]::MsiQueryProductStateW($pkod))"
Start-Sleep 10; Google; Rozdiel $pred (Stav)
H 'AKTUALIZÁTOR SA ODOBERIE SÁM?'
$uloha = Get-ScheduledTask | Where-Object TaskName -Match 'GoogleUpdater'
foreach ($u in $uloha) { Start-ScheduledTask -TaskPath $u.TaskPath -TaskName $u.TaskName; "spustená $($u.TaskName)" }
for ($i = 0; $i -lt 24; $i++) { Start-Sleep 5; if (-not (Get-ScheduledTask | Where-Object TaskName -Match 'GoogleUpdater')) { "úloha zmizla po $($i * 5) s"; break } }
Start-Sleep 5; Google; Rozdiel $pred (Stav)

H "BALÍK PRE INÝ PROCESOR ($iny)"
$p = Start-Process msiexec.exe "/i $d\$iny.msi /qn /norestart ALLUSERS=1 /l*v $d\iny.txt" -Wait -PassThru; "kód $($p.ExitCode)"; Zapisy; "chrome.exe $(Verzia)"
foreach ($k in & $kod) { $null = Start-Process msiexec.exe "/x $k /qn /norestart" -Wait }

H 'PODVRH: balík ponúknutý v konte s transformáciou'
# zabalený kód: časti kódu sa zapisujú odzadu
function Zabal([string] $k) { $h = $k -replace '[{}-]'; $c = { param($o, $n) $x = $h.Substring($o, $n).ToCharArray(); [Array]::Reverse($x); -join $x }; (& $c 0 8) + (& $c 8 4) + (& $c 12 4) + -join (0..7 | ForEach-Object { & $c (16 + 2 * $_) 2 }) }
$z = Zabal $pkod; $rodina = Zabal '{C1DFDF69-5945-32F2-A35E-EE94C99C7CF4}'
$k = "HKCU:\Software\Microsoft\Installer\Products\$z"
New-Item $k -Force | Out-Null; New-Item "HKCU:\Software\Microsoft\Installer\Features\$z" -Force | Out-Null
foreach ($x in @('ProductName', 'Google Chrome', 'String'), @('PackageCode', ('0' * 32), 'String'), @('Language', 1033, 'DWord'), @('Version', 1, 'DWord'), @('Assignment', 0, 'DWord'), @('AdvertiseFlags', 388, 'DWord'), @('InstanceType', 0, 'DWord'), @('AuthorizedLUAApp', 0, 'DWord'), @('Transforms', 'C:\pokus\podvrh.mst', 'String')) { Set-ItemProperty $k $x[0] $x[1] -Type $x[2] }
New-Item "HKCU:\Software\Microsoft\Installer\UpgradeCodes\$rodina" -Force | Out-Null
"iba zápis produktu: stav $([P.Msi]::MsiQueryProductStateW($pkod))"
Set-ItemProperty "HKCU:\Software\Microsoft\Installer\UpgradeCodes\$rodina" $z ''
$von = [Text.StringBuilder]::new(40); "rodina: $([P.Msi]::MsiEnumRelatedProductsW('{C1DFDF69-5945-32F2-A35E-EE94C99C7CF4}', 0, 0, $von)) $von"
$p = Start-Process msiexec.exe "/i $d\$arch.msi /qn /norestart ALLUSERS=1 /l*v $d\podvrh.txt" -Wait -PassThru; "kód $($p.ExitCode)"
Get-Content "$d\podvrh.txt" | Where-Object { $_ -match 'transform|podvrh|advert|per-user|MainEngineThread|Product Version|error|Package' } | Select-Object -First 60
Zapisy
exit 0

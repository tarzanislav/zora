# Druhý pokus na jednorazovom stroji: tabuľky balíka, skutočná aktualizácia staršieho Chrome a podvrhnutá
# transformácia v registri konta. Iba vypisuje.
$ErrorActionPreference = 'Continue'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') { exit 1 }
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$ProgressPreference = 'SilentlyContinue'
$d = 'C:\pokus'; New-Item -ItemType Directory $d | Out-Null
function Nadpis($t) { "`n######## $t" }
$zoznam = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall'
function Verzia { $c = "$env:ProgramFiles\Google\Chrome\Application\chrome.exe"; if (Test-Path $c) { (Get-Item $c).VersionInfo.ProductVersion } else { 'nie je' } }
function Zapis { Get-ChildItem $zoznam | Where-Object { $_.GetValue('DisplayName') -eq 'Google Chrome' } | ForEach-Object { "$($_.PSChildName) $($_.GetValue('DisplayVersion')) inštalované $($_.GetValue('InstallDate'))" } }
function Google {
    "chrome.exe $(Verzia); zoznam $(Zapis)"
    Get-CimInstance Win32_Service | Where-Object Name -Match 'Google' | ForEach-Object { "služba $($_.Name) $($_.State) $($_.StartMode)" }
    Get-ScheduledTask | Where-Object TaskPath -Match 'Google' | ForEach-Object { "úloha $($_.TaskName) $($_.State)" }
    foreach ($p in "$env:ProgramFiles\Google", "${env:ProgramFiles(x86)}\Google") { if (Test-Path $p) { Get-ChildItem $p -Recurse -Depth 3 -Force -ErrorAction SilentlyContinue | Where-Object PSIsContainer | ForEach-Object FullName } else { "$p nie je" } }
}

Nadpis 'SKUTOČNÁ AKTUALIZÁCIA'
Google
Get-CimInstance Win32_Service | Where-Object Name -Match 'GoogleUpdater' | ForEach-Object { Set-Service $_.Name -StartupType Automatic }
$uloha = Get-ScheduledTask | Where-Object TaskName -Match 'GoogleUpdaterTaskSystem'
$pred = Verzia; $kod = (Zapis).Split(' ')[0]
for ($pokus = 0; $pokus -lt 3 -and (Verzia) -eq $pred; $pokus++) {
    foreach ($u in $uloha) { Start-ScheduledTask -TaskPath $u.TaskPath -TaskName $u.TaskName }
    for ($i = 0; $i -lt 24; $i++) { Start-Sleep 5; if ((Verzia) -ne $pred) { "nová verzia $(Verzia), pokus $pokus, $($i * 5) s"; break } }
}
Start-Sleep 10; Google
Get-Content "${env:ProgramFiles(x86)}\Google\GoogleUpdater\updater.log" -ErrorAction SilentlyContinue | Select-String 'error|update|policy' | Select-Object -Last 25 | ForEach-Object { "$_".Substring(0, [Math]::Min(300, "$_".Length)) }
Nadpis 'ODINŠTALOVANIE PO AKTUALIZÁCII PODĽA PÔVODNÉHO KÓDU'
$p = Start-Process msiexec.exe "/x $kod /qn /norestart REBOOT=ReallySuppress" -Wait -PassThru; "msiexec /x $kod → $($p.ExitCode)"
foreach ($s in 0, 5, 10, 20, 40) { Start-Sleep $s; "po ďalších $s s:"; Google }

Nadpis 'TABUĽKY BALÍKOV'
foreach ($m in @('x64', '64'), @('arm64', '_arm64')) { curl.exe -s -o "$d\$($m[0]).msi" "https://dl.google.com/dl/chrome/install/googlechromestandaloneenterprise$($m[1]).msi" }
curl.exe -s -o "$d\beta.msi" 'https://dl.google.com/dl/chrome/install/beta/googlechromebetastandaloneenterprise64.msi'
curl.exe -s -o "$d\crd.msi" 'https://dl.google.com/edgedl/chrome-remote-desktop/chromeremotedesktophost.msi'
function Volaj($co, [string] $ako, [string] $co2, [object[]] $udaje) { $co.GetType().InvokeMember($co2, $ako, $null, $co, $udaje) }
$msi = New-Object -ComObject WindowsInstaller.Installer
function Tabulka($db, [string] $tab, [int] $stlpcov) {
    try {
        $v = Volaj $db InvokeMethod OpenView @("SELECT * FROM ``$tab``"); $null = Volaj $v InvokeMethod Execute $null
        while ($r = Volaj $v InvokeMethod Fetch $null) { $c = for ([int] $i = 1; $i -le $stlpcov; $i++) { try { $t = [string] (Volaj $r GetProperty StringData @([int] $i)); if ($t.Length -gt 400) { $t.Substring(0, 400) + '…' } else { $t } } catch { "<$($_.Exception.InnerException.Message)>" } }; '   ' + ($c -join ' | ') }
        $null = Volaj $v InvokeMethod Close $null
    } catch { "   $tab : $($_.Exception.InnerException.Message)" }
}
foreach ($m in 'x64', 'arm64', 'beta', 'crd') {
    "== $m"
    $db = Volaj $msi InvokeMethod OpenDatabase @("$d\$m.msi", 0)
    '  Property'; Tabulka $db 'Property' 2
    if ($m -eq 'x64') { foreach ($t in @('_Tables', 1), @('Upgrade', 7), @('Media', 6), @('Feature', 8), @('Component', 6), @('Directory', 3), @('Registry', 6), @('CustomAction', 5), @('InstallExecuteSequence', 3), @('AppSearch', 2), @('RegLocator', 5), @('Binary', 1)) { "  $($t[0])"; Tabulka $db $t[0] $t[1] } }
    $db = $null; [GC]::Collect(); [GC]::WaitForPendingFinalizers()
}

Nadpis 'PODVRHNUTÁ TRANSFORMÁCIA'
$kod = '{5A2D3F60-7C1B-4E52-9A44-0C6D1E2F3A41}'
Copy-Item crates/zora-cli/tests/balik.ps1 $d
& (Get-Command pwsh).Source -NoProfile -File "$d\balik.ps1" "$d\balik.msi" $kod
Copy-Item "$d\balik.msi" "$d\zmeneny.msi"
@'
$msi = New-Object -ComObject WindowsInstaller.Installer
function Volaj($co, [string] $ako, [string] $co2, [object[]] $udaje) { $co.GetType().InvokeMember($co2, $ako, $null, $co, $udaje) }
$z = Volaj $msi InvokeMethod OpenDatabase @('C:\pokus\zmeneny.msi', 1)
foreach ($q in "INSERT INTO ``Registry`` (``Registry``, ``Root``, ``Key``, ``Name``, ``Value``, ``Component_``) VALUES ('Podvrh', 2, 'SOFTWARE\ZoraSkuskaMsi', 'Podvrh', 'prešiel', 'Jeden')") { $v = Volaj $z InvokeMethod OpenView @($q); $null = Volaj $v InvokeMethod Execute $null; $null = Volaj $v InvokeMethod Close $null }
$null = Volaj $z InvokeMethod Commit $null
$p = Volaj $msi InvokeMethod OpenDatabase @('C:\pokus\balik.msi', 0)
"transformácia: $(Volaj $z InvokeMethod GenerateTransform @($p, 'C:\pokus\podvrh.mst'))"
$null = Volaj $z InvokeMethod CreateTransformSummaryInfo @($p, 'C:\pokus\podvrh.mst', 0, 0)
'@ | Set-Content "$d\transformuj.ps1"
& (Get-Command pwsh).Source -NoProfile -File "$d\transformuj.ps1"
Get-Item "$d\podvrh.mst" | ForEach-Object { "$($_.Name) $($_.Length)" }
Add-Type -Namespace P -Name Msi -MemberDefinition '[DllImport("msi.dll", CharSet = CharSet.Unicode)] public static extern int MsiQueryProductStateW(string kod);'
function Zabal([string] $k) { $h = $k -replace '[{}-]'; $c = { param($o, $n) $x = $h.Substring($o, $n).ToCharArray(); [Array]::Reverse($x); -join $x }; (& $c 0 8) + (& $c 8 4) + (& $c 12 4) + -join (0..7 | ForEach-Object { & $c (16 + 2 * $_) 2 }) }
$z = Zabal $kod
function Podvrh { $k = "HKCU:\Software\Microsoft\Installer\Products\$z"; New-Item $k -Force | Out-Null; New-Item "HKCU:\Software\Microsoft\Installer\Features\$z" -Force | Out-Null
    foreach ($x in @('ProductName', 'Skuska balika', 'String'), @('PackageCode', (Zabal '{5A2D3F60-7C1B-4E52-9A44-0C6D1E2F3A44}'), 'String'), @('Language', 1033, 'DWord'), @('Version', 16777216, 'DWord'), @('Assignment', 0, 'DWord'), @('AdvertiseFlags', 388, 'DWord'), @('InstanceType', 0, 'DWord'), @('AuthorizedLUAApp', 0, 'DWord'), @('Transforms', 'C:\pokus\podvrh.mst', 'String')) { Set-ItemProperty $k $x[0] $x[1] -Type $x[2] } }
function Skus([string] $nazov, [string] $navyse) {
    $p = Start-Process msiexec.exe "/i $d\balik.msi /qn /norestart ALLUSERS=1 $navyse /l*v $d\t.txt" -Wait -PassThru
    $r = Get-ItemProperty HKLM:\SOFTWARE\ZoraSkuskaMsi -ErrorAction SilentlyContinue
    "${nazov}: kód $($p.ExitCode), balík $([bool] $r), PODVRH <$($r.Podvrh)>, stav $([P.Msi]::MsiQueryProductStateW($kod)), HKLM $(Test-Path "$zoznam\$kod"), HKCU $(Test-Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$kod")"
    Get-Content "$d\t.txt" | Where-Object { $_ -match 'transform|advert|policy|per-user' } | Select-Object -First 14 | ForEach-Object { "     $_" }
    $null = Start-Process msiexec.exe "/x $kod /qn /norestart" -Wait -PassThru
    Remove-Item "HKCU:\Software\Microsoft\Installer\Products\$z", "HKCU:\Software\Microsoft\Installer\Features\$z", HKLM:\SOFTWARE\ZoraSkuskaMsi -Recurse -Force -ErrorAction SilentlyContinue
}
Skus 'bez podvrhu' ''
Podvrh; Skus 's podvrhom' ''
Podvrh; Skus 's podvrhom a prázdnym TRANSFORMS' 'TRANSFORMS=""'
Podvrh; Skus 's podvrhom a TRANSFORMSSECURE' 'TRANSFORMSSECURE=1'
$politika = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Installer'; New-Item $politika -Force | Out-Null
foreach ($hodnota in 1, 2) {
    Set-ItemProperty $politika DisableUserInstalls $hodnota -Type DWord
    Podvrh; Skus "s podvrhom a politikou DisableUserInstalls=$hodnota" ''
    Skus "bez podvrhu a s politikou DisableUserInstalls=$hodnota" ''
}
exit 0

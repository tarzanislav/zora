. $PSScriptRoot/spolocne.ps1
"== Windows"; $v = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'; "$($v.EditionID) $($v.CurrentBuild).$($v.UBR) $($v.DisplayVersion)"
dsregcmd /status | Select-String 'AzureAdJoined|DomainJoined|EnterpriseJoined'
"== ADMX"
$hodnoty = 'EnableDynamicContentInWSB','ConnectedSearchUseWeb','ConnectedSearchUseWebOverMeteredConnections','DisableWebSearch','AllowCortana','SearchOnTaskbarMode','DisableSearchBoxSuggestions','Disabled','DontShowUI','DontSendAdditionalData','DisablePrivacyExperience','EnableFirstLogonAnimation','AllowTelemetry','AllowNewsAndInterests','DisableThirdPartySuggestions','DisableTailoredExperiencesWithDiagnosticData','DisableWindowsConsumerFeatures','DisableSoftLanding','DisableWindowsSpotlightFeatures','DisableWindowsSpotlightOnSettings','DisableWindowsSpotlightWindowsWelcomeExperience','DisableConsumerAccountStateContent','DisableCloudOptimizedContent','DisabledByGroupPolicy','HideTaskViewButton','HideRecommendedSection','HideRecommendedPersonalizedSites','ShowOrHideMostUsedApps','HideRecentlyAddedApps','TurnOffWindowsCopilot','DisableAIDataAnalysis','NoUseStoreOpenWith','DoNotShowFeedbackNotifications','LimitDiagnosticLogCollection','DisableOneSettingsDownloads','AllowClipboardHistory','DisableSettingsAgent','HideSCAMeetNow','TaskbarAl'
$subory = 'Search','WindowsExplorer','ErrorReporting','OOBE','Logon','CloudContent','StartMenu','Taskbar','DataCollection','NewsAndInterests','UserProfiles','WindowsCopilot','AllowBuildPreview','Explorer','FeedbackNotifications'
Get-ChildItem C:\Windows\PolicyDefinitions\*.admx | ForEach-Object {
    $s = $_.BaseName; [xml] $x = Get-Content $_.FullName -Raw
    foreach ($p in $x.policyDefinitions.policies.policy) {
        $e = @($p.elements.ChildNodes | Where-Object { $_.NodeType -eq 'Element' })
        $mena = @($p.valueName) + @($e | ForEach-Object { $_.valueName })
        $zhoda = $mena | Where-Object { $_ -in $hodnoty }
        if (-not $zhoda) { continue }
        $d = { param($u) if ($u) { $u.InnerXml -replace ' xmlns="[^"]*"' } else { '-' } }
        "ADMX $s | $($p.name) | $($p.class) | $($p.key) | $($p.valueName) | on $(& $d $p.enabledValue) | off $(& $d $p.disabledValue) | $($p.supportedOn.ref)"
        foreach ($q in $e) { "     prvok $($q.LocalName) $($q.key) $($q.valueName): $(($q.item | ForEach-Object { $_.value.InnerXml -replace ' xmlns="[^"]*"' }) -join ', ')" }
        if ($p.enabledList) { "     enabledList $($p.enabledList.InnerXml -replace ' xmlns="[^"]*"')" }
    }
}
"== Sluzby"
foreach ($n in 'MapsBroker','RetailDemo','WalletService','Fax','AJRouter','SmsRouter','PhoneSvc','icssvc','XblAuthManager','XblGameSave','XboxNetApiSvc','XboxGipSvc','WerSvc','DiagTrack','RemoteRegistry','dmwappushservice','lfsvc','WMPNetworkSvc','TrkWks','WbioSrvc') {
    $s = Get-CimInstance Win32_Service -Filter "Name='$n'"
    if (-not $s) { "SLUZBA $n nie je"; continue }
    $zav = (Get-Service $n).DependentServices.Name -join ','
    $spust = (sc.exe qtriggerinfo $n | Select-String 'START SERVICE|:' | Select-Object -First 3) -join ';'
    "SLUZBA $n | $($s.DisplayName) | $($s.StartMode) oneskor=$($s.DelayedAutoStart) | $($s.State) | zavisle: $zav | $spust"
}
"== zapis do politik konta bez prav spravcu"
$t = 'Zz' + [guid]::NewGuid().ToString('N').Substring(0, 12) + '1a'; net user pokus $t /add | Out-Null
$k = [pscredential]::new("$env:COMPUTERNAME\pokus", (ConvertTo-SecureString $t -AsPlainText -Force))
New-Item -ItemType Directory C:\pokus -Force | Out-Null
icacls C:\pokus /grant '*S-1-5-32-545:(OI)(CI)F' | Out-Null
$disk = @'
Add-Type -Namespace P -Name D -MemberDefinition '[DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)] public static extern bool SetVolumeLabelW(string c,string n);[StructLayout(LayoutKind.Sequential)] public struct SK{public uint cb;public uint f;} [DllImport("user32.dll",SetLastError=true)] public static extern bool SystemParametersInfoW(uint a,uint b,ref SK c,uint d);'
function Nazov { (Get-CimInstance Win32_LogicalDisk -Filter "DeviceID='C:'").VolumeName }
function Skus($n) { $ok=[P.D]::SetVolumeLabelW('C:\',$n); $k=[Runtime.InteropServices.Marshal]::GetLastWin32Error(); $t=Nazov; "  DISK <$n> dlzka $($n.Length): ok=$ok chyba=$(if(!$ok){$k}) potom=<$t> rovnaky=$($t -ceq $n)" }
function Lep { $s=New-Object P.D+SK; $s.cb=8; $o=[P.D]::SystemParametersInfoW(0x3A,8,[ref]$s,0); "  LEPKAVE ok=$o priznaky=0x$('{0:x}' -f $s.f) register=$((Get-ItemProperty 'HKCU:\Control Panel\Accessibility\StickyKeys' -ErrorAction SilentlyContinue).Flags)" }
function LepZapis($f,$ako) { $s=New-Object P.D+SK; $s.cb=8; $s.f=$f; $o=[P.D]::SystemParametersInfoW(0x3B,8,[ref]$s,$ako); "  LEPKAVE zapis 0x$('{0:x}' -f $f) ok=$o"; Lep }
'@
Set-Content C:\pokus\disk.ps1 $disk -Encoding utf8BOM
Set-Content C:\pokus\bezny.ps1 -Encoding utf8BOM @'
. C:\pokus\disk.ps1
foreach ($c in 'Software\Policies','Software\Policies\Microsoft\Windows\Explorer','Software\Microsoft\Windows\CurrentVersion\Policies','Software\Microsoft\Windows\CurrentVersion\Policies\Explorer','Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager') {
  try { $q=[Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($c); $q.SetValue('PokusZora',1,'DWord'); "  ZAPIS HKCU\$c ide"; $q.DeleteValue('PokusZora') } catch { "  ZAPIS HKCU\$c NEJDE: $($_.Exception.InnerException.Message)" }
}
Skus 'POKUS'
Lep; LepZapis 0x1f2 3; LepZapis 0x1fe 3
'@
$p = Start-Process (Get-Command pwsh).Source -Credential $k -LoadUserProfile -WorkingDirectory C:\pokus -PassThru -ArgumentList '-NoProfile','-Command','C:\pokus\bezny.ps1 *> C:\pokus\bezny.txt'
$null = $p.WaitForExit(90000); Get-Content C:\pokus\bezny.txt
"== nazov disku a lepkave klavesy ako spravca"
. C:\pokus\disk.ps1
$povodny = Nazov; "  povodny <$povodny>, $((Get-Volume C).FileSystem)"
foreach ($n in 'WIN11', ('a' * 32), ('a' * 33), 'Žltý kôň', 'win11', ' x', 'x ', 'a b', 'a/b', 'a\b', 'a:b', 'a*b', 'a?b', 'a"b', 'a<b', 'a>b', 'a|b', 'a.b', 'a,b;c', 'a+b=c[d]', "a`tb", "a`nb", ('a' + [char]1), ([string][char]0xD83D + [char]0xDE00), ([string][char]0xD83D), ('a' + [char]0x202E + 'b'), '...', '.') { Skus $n }
Skus ''
$null = [P.D]::SetVolumeLabelW('C:\', [NullString]::Value); "  po NULL <$(Nazov)>"
Skus $povodny
Lep; LepZapis 0x1f2 3; LepZapis 0x1fe 3
"== pad programu"
foreach ($c in 'HKLM:\SOFTWARE\Microsoft\Windows\Windows Error Reporting','HKCU:\Software\Microsoft\Windows\Windows Error Reporting','HKLM:\SOFTWARE\Policies\Microsoft\Windows\Windows Error Reporting') { "  $c : $((Get-ItemProperty $c -ErrorAction SilentlyContinue | Select-Object * -ExcludeProperty PS* | ConvertTo-Json -Compress -Depth 1))" }
Set-Content C:\pokus\pad.ps1 'Add-Type -OutputAssembly C:\pokus\pad.exe -OutputType WindowsApplication -TypeDefinition ''using System.Runtime.InteropServices; class P { [DllImport("kernel32.dll")] static extern void RaiseException(uint a,uint b,uint c,System.IntPtr d); [DllImport("kernel32.dll")] static extern uint SetErrorMode(uint m); static void Main(){ SetErrorMode(0); RaiseException(0xC0000005,1,0,System.IntPtr.Zero);} }'''
powershell -NoProfile -File C:\pokus\pad.ps1
function Pad($kedy) {
    $od = Get-Date; Start-Process C:\pokus\pad.exe; Start-Sleep 12
    $w = Get-Process WerFault -ErrorAction SilentlyContinue
    $u = (Get-WinEvent -FilterHashtable @{ LogName = 'Application'; StartTime = $od } -ErrorAction SilentlyContinue | Where-Object { $_.Message -match 'pad.exe' } | ForEach-Object { "$($_.ProviderName) $($_.Id)" }) -join ', '
    "  PAD $kedy | WerFault bezi: $([bool] $w), okno <$($w.MainWindowTitle -join ';')> | udalosti: $u | hlaseni: $(@(Get-ChildItem C:\ProgramData\Microsoft\Windows\WER\ReportArchive, C:\ProgramData\Microsoft\Windows\WER\ReportQueue, $env:LOCALAPPDATA\Microsoft\Windows\WER\ReportArchive, $env:LOCALAPPDATA\Microsoft\Windows\WER\ReportQueue -ErrorAction SilentlyContinue | Where-Object Name -match 'pad').Count)"
    if ($w) { Snimka "pad-$kedy" 700 }
    Stop-Process -Name WerFault, pad -Force -ErrorAction SilentlyContinue
}
Pad 'dnes'
Remove-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\Windows Error Reporting' DontShowUI, Disabled -ErrorAction SilentlyContinue
Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\Windows Error Reporting' DontShowUI, Disabled -ErrorAction SilentlyContinue
Pad 'predvolene'
$w = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Windows Error Reporting'; New-Item $w -Force | Out-Null
Set-ItemProperty $w DontShowUI 1 -Type DWord; Pad 'iba-DontShowUI'
Remove-ItemProperty $w DontShowUI; Set-ItemProperty $w Disabled 1 -Type DWord; Pad 'iba-Disabled'
Set-ItemProperty $w DontShowUI 1 -Type DWord; Pad 'oboje'

# Odčíta stav, ktorý menia voľby katalógu, nástrojmi Windows a bez ZORY. Iba číta.
# Každý riadok má tvar „názov = hodnota“; výstup je bez diakritiky, aby nezávisel od kódovania.
param(
    [switch] $Nazvy, # iba názvy počítača a skupinu
    [switch] $Ciel # namiesto stavu riadky, ktoré majú platiť po nastavení celého katalógu
)
$ErrorActionPreference = 'Stop'

function Hodnota($nazov, $kluc, $hodnota) {
    $k = Get-Item -LiteralPath $kluc -ErrorAction SilentlyContinue
    if ($k -and $k.GetValueNames() -contains $hodnota) {
        "$nazov = $($k.GetValueKind($hodnota)) $($k.GetValue($hodnota))"
    } else {
        "$nazov = nie je"
    }
}

# Názov počítača má Windows v registri štyrikrát: ako NetBIOS a DNS, ten po reštarte a dnešný.
# NetBIOS zapisuje Windows vždy veľkými písmenami; tieto stroje ho pred prvou zmenou majú malými.
$pocitac = 'HKLM:\SYSTEM\CurrentControlSet\Control\ComputerName'
$tcpip = 'HKLM:\SYSTEM\CurrentControlSet\Services\Tcpip\Parameters'
"nazov novy netbios = String $((Get-ItemPropertyValue "$pocitac\ComputerName" ComputerName).ToUpperInvariant())"
Hodnota 'nazov novy dns' $tcpip 'NV Hostname'
"nazov teraz netbios = String $((Get-ItemPropertyValue "$pocitac\ActiveComputerName" ComputerName).ToUpperInvariant())"
Hodnota 'nazov teraz dns' $tcpip 'Hostname'
"skupina = $((Get-CimInstance Win32_ComputerSystem).Workgroup)"
if ($Nazvy) { exit 0 }

# Hodnoty registra a služby priamo z katalógu, aby sa nová voľba porovnávala sama.
$katalog = 'pocitac', 'konto' | ForEach-Object { (Get-Content "$PSScriptRoot/../../../../catalog/$_.json" -Raw | ConvertFrom-Json).settings.operations }
$register = $katalog | ForEach-Object { $_.registry; $_.policy } | Where-Object { $_ }
$sluzby = $katalog | ForEach-Object { $_.service } | Where-Object { $_ }
# Aplikácie zo Store na tomto konte. Get-AppxPackage povie to isté, ale trvá pol minúty; zhodu skúša
# skúška v Ruste. Priečinok v profile ani register konta nestačia, vznikajú až neskôr.
Add-Type -Namespace Zora -Name Balik -MemberDefinition '[DllImport("kernel32.dll", CharSet = CharSet.Unicode)] public static extern int GetPackagesByPackageFamily(string rodina, ref uint pocet, IntPtr mena, ref uint dlzka, IntPtr text);'
function MaAplikaciu([string] $rodina) {
    [uint32] $pocet = 0
    [uint32] $dlzka = 0
    $null = [Zora.Balik]::GetPackagesByPackageFamily($rodina, [ref] $pocet, [IntPtr]::Zero, [ref] $dlzka, [IntPtr]::Zero)
    $pocet -gt 0
}
$pozadie = $katalog | ForEach-Object { $_.'background-app'.package } | Where-Object { $_ -and (MaAplikaciu $_) }
# Odkazy a domovská stránka z príkladov v katalógu: kam ich čaká prehliadač, je tu napísané nezávisle od ZORY.
$odkazy = '[{"toplevel_name":"Moje odkazy"},{"name":"Example","url":"https://example.com/"}]'
$domov = 'https://www.google.sk'
$prehliadace = @(
    , ('HKLM:\SOFTWARE\Policies\Google\Chrome', 'ManagedBookmarks', $odkazy)
    , ('HKLM:\SOFTWARE\Policies\Microsoft\Edge', 'ManagedFavorites', $odkazy)
    , ('HKLM:\SOFTWARE\Policies\Mozilla\Firefox', 'ManagedBookmarks', $odkazy)
    , ('HKLM:\SOFTWARE\Policies\Mozilla\Firefox\Homepage', 'URL', $domov)
)
$subory = "$env:ProgramFiles\Google\Chrome\Application\chrome.exe", "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe" | Where-Object { Test-Path $_ } | ForEach-Object { "$(Split-Path $_)\initial_preferences" }
if ($Ciel) {
    foreach ($p in $prehliadace) { "katalog $($p[0])\$($p[1]) = String $($p[2])" }
    foreach ($s in $subory) { "katalog $s = $domov False True 4 $domov" }
    foreach ($r in $register) { "katalog $($r.hive)\$($r.key)\$($r.value) = $(if ($null -ne $r.data.string) { "String $($r.data.string)" } else { "DWord $($r.data.dword)" })" }
    foreach ($s in $sluzby) { "katalog sluzba $($s.name) = Disabled Stopped" }
    foreach ($b in $pozadie) { "pozadie $b = 1 1 1 0 0" }
    exit 0
}

"pasmo = $((Get-TimeZone).Id)"
$pasmo = Get-Item 'HKLM:\SYSTEM\CurrentControlSet\Control\TimeZoneInformation'
foreach ($n in $pasmo.GetValueNames() | Sort-Object) { "pasmo $n = $($pasmo.GetValue($n))" }

$nastavenia = @(
    '7516b95f-f776-4464-8c53-06167f40cc99', '3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e'
    '238c9fa8-0aad-41ed-83f4-97be242c8f20', '29f6c1db-86da-48c5-9fdb-f2b67b1f44da'
    '238c9fa8-0aad-41ed-83f4-97be242c8f20', '7bc4a2f9-d8fc-4469-b07b-33eb785aaca0'
    '4f971e89-eebd-4455-a8de-9e59040e7347', '5ca83367-6e45-459f-a27b-476b1d01c936'
    '4f971e89-eebd-4455-a8de-9e59040e7347', '7648efa3-dd9c-4e3e-b566-50f929386280'
    '19cbb8fa-5279-450e-9fac-8a3d5fedd0c1', '12bbebe6-58d6-4636-95bb-3217ef867c1a'
    '2a737441-1930-4402-8d77-b2bebba308a3', '48e6b7a6-50f5-4782-a5d4-53bb8f07e226'
    '501a4d13-42af-4429-9fd1-a8218c268e20', 'ee12f906-d277-404b-b6da-e5fa1a576df5'
)
$guid = '[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}'
"aktivny plan = $([regex]::Match((powercfg /getactivescheme), $guid).Value)"
foreach ($plan in [regex]::Matches((powercfg /list), $guid).Value) {
    for ($i = 0; $i -lt $nastavenia.Count; $i += 2) {
        # /qh ukáže aj skryté nastavenia; posledné dve čísla sú hodnoty v sieti a na batérii
        $vypis = (powercfg /qh $plan $nastavenia[$i] $nastavenia[$i + 1]) -join "`n"
        $cisla = [regex]::Matches($vypis, '0x[0-9a-f]{8}').Value
        $kratko = $nastavenia[$i + 1].Substring(0, 8)
        "siet $kratko $plan = $([Convert]::ToUInt32($cisla[-2], 16))"
        "bateria $kratko $plan = $([Convert]::ToUInt32($cisla[-1], 16))"
    }
}

$sluzba = Get-CimInstance Win32_Service -Filter "Name='RemoteRegistry'"
"sluzba = $($sluzba.StartMode) $($sluzba.State) $($sluzba.DelayedAutoStart)"

$politiky = 'HKLM:\SOFTWARE\Policies\Microsoft'
Hodnota 'edge pozadie' "$politiky\Edge" 'BackgroundModeEnabled'
Hodnota 'edge start' "$politiky\Edge" 'StartupBoostEnabled'
Hodnota 'pomoc' "$politiky\Windows NT\Terminal Services" 'fAllowToGetHelp'
$prehravanie = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer'
Hodnota 'prehravanie' $prehravanie 'NoDriveTypeAutoRun'
$susedia = Get-Item $prehravanie -ErrorAction SilentlyContinue | ForEach-Object { $_.GetValueNames() }
"prehravanie susedia = $(@($susedia) -ne 'NoDriveTypeAutoRun' -join ',')"

$okna = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion'
Hodnota 'zvuk pri spusteni' "$okna\Authentication\LogonUI\BootAnimation" 'DisableStartupSound'
Hodnota 'zvuk pri spusteni v okne' "$okna\EditionOverrides" 'UserSetting_DisableStartupSound'

foreach ($p in $prehliadace) { Hodnota "katalog $($p[0])\$($p[1])" $p[0] $p[1] }
foreach ($s in $subory) {
    $obsah = if (Test-Path $s) { Get-Content $s -Raw | ConvertFrom-Json }
    "katalog $s = $($obsah.homepage) $($obsah.homepage_is_newtabpage) $($obsah.browser.show_home_button) $($obsah.session.restore_on_startup) $($obsah.session.startup_urls -join ' ')"
    "subor $s = $(if ($obsah) { (Get-FileHash $s).Hash } else { 'nie je' })"
}
foreach ($r in $register) { Hodnota "katalog $($r.hive)\$($r.key)\$($r.value)" "$($r.hive):\$($r.key)" $r.value }
# Všetko, čo je v dotknutých kľúčoch politík; zápis vedľa by sa tu ukázal.
foreach ($kluc in $register | Where-Object { $_.hive -eq 'HKLM' -and $_.key -like 'SOFTWARE\Policies\*' } | ForEach-Object key | Sort-Object -Unique) {
    $k = Get-Item -LiteralPath "HKLM:\$kluc" -ErrorAction SilentlyContinue
    if ($k) { foreach ($h in $k.GetValueNames() | Sort-Object) { "politiky $kluc [$h] = $($k.GetValueKind($h)) $($k.GetValue($h))" } }
}
foreach ($s in $sluzby) {
    $je = Get-CimInstance Win32_Service -Filter "Name='$($s.name)'"
    "katalog sluzba $($s.name) = $(if ($je) { "$($je.StartMode) $($je.State)$(if ($je.DelayedAutoStart) { ' oneskorene' })" } else { 'nie je' })"
}
foreach ($b in $pozadie) {
    $k = Get-Item -LiteralPath "HKCU:\Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications\$b" -ErrorAction SilentlyContinue
    "pozadie $b = $(if ($k) { ('DisabledByUser', 'Disabled', 'SleepDisabled', 'IgnoreBatterySaver', 'SleepIgnoreBatterySaver' | ForEach-Object { $k.GetValue($_, '-') }) -join ' ' } else { 'nie je' })"
}
"disk = $((Get-CimInstance Win32_LogicalDisk -Filter "DeviceID='$env:SystemDrive'").VolumeName)"
Hodnota 'lepkave' 'HKCU:\Control Panel\Accessibility\StickyKeys' 'Flags'

# Celá vetva registra konta: každý kľúč aj každá hodnota, tak ako sú uložené.
function Vetva($nazov, $kluc) {
    $koren = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($kluc)
    if (-not $koren) { return "$nazov = nie je" }
    "$nazov = kluc"
    foreach ($h in $koren.GetValueNames() | Sort-Object) { "$nazov [$h] = $($koren.GetValueKind($h)) $($koren.GetValue($h, $null, 'DoNotExpandEnvironmentNames'))" }
    foreach ($p in $koren.GetSubKeyNames() | Sort-Object) { Vetva "$nazov\$p" "$kluc\$p" }
}
Vetva 'ikony' 'Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons'
Vetva 'zvuky' 'AppEvents'

Hodnota 'pripony skryte' 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' 'HideFileExt'
$plocha = 'HKCU:\Control Panel\Desktop'
Hodnota 'obsah pri tahani' $plocha 'DragFullWindows'
Hodnota 'minimalizacia' "$plocha\WindowMetrics" 'MinAnimate'
$maska = (Get-Item $plocha).GetValue('UserPreferencesMask')
"maska = $($maska -join ' ')"
# Bity efektov, ktoré voľba vypína (poradie bitu je polovica čísla SPI_GET… bez 0x1000).
"efekty = $($maska[0] -band 0x0E) $($maska[1] -band 0x2E) $($maska[4] -band 0x02)"
exit 0

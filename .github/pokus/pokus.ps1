# Dočasné pokusy na jednorazovom stroji. Do main nepatrí.
param([string] $Cast, [int] $Od = 0)
$ErrorActionPreference = 'Continue'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$zlozka = 'C:\pokus'
$null = New-Item $zlozka -ItemType Directory -Force
if ($Cast -like 'bezne*') { $env:TEMP = $env:TMP = "$zlozka\docasne"; $null = New-Item $env:TEMP -ItemType Directory -Force }
$vystup = "$zlozka\vystup-hlavny.txt"

if ($Cast -eq 'vystup') {
    $t = if (Test-Path $vystup) { [IO.File]::ReadAllText($vystup) } else { '(bez výstupu)' }
    # Nič, čo by označovalo účet alebo stroj.
    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    $t = $t.Replace($sid, '<SID>') -replace [regex]::Escape($env:COMPUTERNAME), '<PC>' -replace [regex]::Escape($env:USERNAME), '<konto>' -replace "`r", ''
    $dlzka = 3300
    for ($i = $Od; $i -lt $Od + 10 -and $i * $dlzka -lt $t.Length; $i++) {
        $kus = $t.Substring($i * $dlzka, [Math]::Min($dlzka, $t.Length - $i * $dlzka)).Replace('%', '%25').Replace("`n", '%0A')
        '::notice title={0:d2}::|{1}|' -f $i, $kus
    }
    exit 0
}

function P($t) { foreach ($r in $t) { [IO.File]::AppendAllText($vystup, "$r`n"); Write-Host $r } }
function Skus([string] $nazov, [scriptblock] $co) {
    P "== $nazov"
    try { & $co | ForEach-Object { if ($_ -is [string]) { if ($_.Trim()) { P $_.TrimEnd() } } else { P (($_ | Out-String -Width 200).Trim()) } } } catch { P "CHYBA: $_ (riadok $($_.InvocationInfo.ScriptLineNumber))" }
}
function Bajty([int] $prvy, [byte[]] $zvysok = [byte[]]::new(11)) { , [byte[]] (@([byte] $prvy) + $zvysok) }
function Ps5([string] $kod) { powershell.exe -NoProfile -EncodedCommand ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes("`$ProgressPreference = 'SilentlyContinue'; [Console]::OutputEncoding = [Text.Encoding]::UTF8; $kod"))) 2>$null }

Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using Microsoft.Win32; using System.Runtime.InteropServices;
public static class Reg {
    static readonly string[] Preskoc = { "UserAssist", "FeatureUsage", "RecentDocs", @"\BagMRU", @"\Bags", "SessionInfo", "ActivityDataModel", @"\Notifications\Data", "MuiCache", "TypedPaths", "RunMRU", "StreamMRU", "CloudStore", @"\Appx\", @"\AppModel\StateRepository", @"\Component Based Servicing", @"\Installer\", @"\WinSxS", @"\SideBySide" };
    static void Zober(RegistryKey k, string cesta, Dictionary<string,string> von) {
        if (cesta.Equals(@"HKCU\Software\Classes", StringComparison.OrdinalIgnoreCase)) return;
        foreach (var p in Preskoc) if (cesta.IndexOf(p, StringComparison.OrdinalIgnoreCase) >= 0) return;
        foreach (var h in k.GetValueNames()) {
            try { var d = k.GetValue(h, null, RegistryValueOptions.DoNotExpandEnvironmentNames); var druh = k.GetValueKind(h);
                string t = d is byte[] ? ((byte[])d).Length + "B " + BitConverter.ToString((byte[])d) : d is string[] ? string.Join("|", (string[])d) : Convert.ToString(d);
                von[cesta + " [" + h + "]"] = druh + " " + (t.Length > 160 ? t.Substring(0, 160) + "#" + t.GetHashCode() : t); } catch {}
        }
        foreach (var p in k.GetSubKeyNames()) { try { using (var s = k.OpenSubKey(p)) if (s != null) { von[cesta + "\\" + p] = "kluc"; Zober(s, cesta + "\\" + p, von); } } catch {} }
    }
    public static Dictionary<string,string> Snimka(params string[] vetvy) {
        var v = new Dictionary<string,string>();
        foreach (var c in vetvy) {
            var hive = c.StartsWith("HKCU") ? RegistryHive.CurrentUser : RegistryHive.LocalMachine;
            using (var b = RegistryKey.OpenBaseKey(hive, RegistryView.Registry64)) {
                if (c.Length == 4) { Zober(b, c, v); continue; }
                using (var k = b.OpenSubKey(c.Substring(5))) if (k != null) Zober(k, c, v);
            }
        }
        return v;
    }
    public static string[] Rozdiel(Dictionary<string,string> a, Dictionary<string,string> b) {
        var von = new List<string>(); string x;
        foreach (var p in b) if (!a.TryGetValue(p.Key, out x)) von.Add("+ " + p.Key + " = " + p.Value); else if (x != p.Value) von.Add("~ " + p.Key + ": " + x + " -> " + p.Value);
        foreach (var p in a) if (!b.ContainsKey(p.Key)) von.Add("- " + p.Key + " = " + p.Value);
        return von.ToArray();
    }
    [DllImport("powrprof.dll")] public static extern uint PowerReadACValueIndex(IntPtr k, ref Guid plan, ref Guid skupina, ref Guid co, out uint hodnota);
    [DllImport("kernel32.dll")] public static extern bool GetSystemTimes(out long pokoj, out long jadro, out long program);
    [DllImport("powrprof.dll")] public static extern uint PowerReadDCValueIndex(IntPtr k, ref Guid plan, ref Guid skupina, ref Guid co, out uint hodnota);
    [DllImport("powrprof.dll")] public static extern uint PowerWriteACValueIndex(IntPtr k, ref Guid plan, ref Guid skupina, ref Guid co, uint hodnota);
    [DllImport("powrprof.dll")] public static extern uint PowerSetActiveScheme(IntPtr k, ref Guid plan);
    [DllImport("powrprof.dll")] public static extern uint PowerGetActiveScheme(IntPtr k, out IntPtr plan);
    [DllImport("powrprof.dll")] [return: MarshalAs(UnmanagedType.I1)] static extern bool GetPwrCapabilities(byte[] von);
    public static string Schopnosti() { var b = new byte[256]; bool ok = GetPwrCapabilities(b); return string.Format("GetPwrCapabilities {0}: S3 {1}, S4 {2}, HiberFilePresent {3}, FastSystemS4 {4}, Hiberboot {5}, AoAc {6}", ok, b[5], b[6], b[8], b[17], b[18], b[20]); }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode, Pack = 1)] struct Bod { public int Udalost, Druh; public long Cislo; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string Popis; }
    [StructLayout(LayoutKind.Sequential, Pack = 1)] struct Stav { public uint Kod; public long Cislo; }
    [DllImport("SrClient.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool SRSetRestorePointW(ref Bod b, out Stav s);
    public static string Obnova(int udalost, long cislo) { var b = new Bod { Udalost = udalost, Druh = 12, Cislo = cislo, Popis = "ZoraPokus API" }; Stav s; bool ok = SRSetRestorePointW(ref b, out s); return string.Format("SRSetRestorePointW({0}): {1}, nStatus {2}, cislo {3}", udalost, ok, s.Kod, s.Cislo); }
    public static Guid Plan() { IntPtr p; PowerGetActiveScheme(IntPtr.Zero, out p); return (Guid)Marshal.PtrToStructure(p, typeof(Guid)); }
    [DllImport("dismapi.dll", CharSet = CharSet.Unicode)] static extern int DismInitialize(int uroven, string zaznam, string docasne);
    [DllImport("dismapi.dll", CharSet = CharSet.Unicode)] static extern int DismOpenSession(string obraz, string windows, string disk, out uint relacia);
    [DllImport("dismapi.dll", CharSet = CharSet.Unicode)] static extern int DismGetFeatureInfo(uint relacia, string nazov, string balik, int druh, out IntPtr von);
    [DllImport("dismapi.dll")] static extern int DismCloseSession(uint relacia);
    [DllImport("dismapi.dll")] static extern int DismShutdown();
    public static string Sucast(params string[] nazvy) {
        uint r; int a = DismInitialize(2, null, null); int b = DismOpenSession("DISM_{53BFAE52-B167-4E2F-A258-0A37B57FF845}", null, null, out r);
        string von = string.Format("init {0:X8}, relacia {1:X8}", a, b);
        if (b == 0) { foreach (var n in nazvy) { IntPtr p; int c = DismGetFeatureInfo(r, n, null, 0, out p); von += string.Format("; {0}: {1:X8} stav {2}", n, c, c == 0 ? Marshal.ReadInt32(p, IntPtr.Size).ToString() : "-"); } DismCloseSession(r); }
        DismShutdown(); return von;
    }
}
'@

$verzia = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
$nadpis = "$Cast | $((Get-CimInstance Win32_OperatingSystem).Caption) $($verzia.EditionID) $($verzia.DisplayVersion) $($verzia.CurrentBuild).$($verzia.UBR) $env:PROCESSOR_ARCHITECTURE | správca $(([Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrators')) | EnableLUA $((Get-ItemProperty HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System).EnableLUA)"

$sr = 'HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore', 'HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SPP\Clients', 'HKLM\SOFTWARE\Policies\Microsoft\Windows NT\SystemRestore'
function Vypis([string[]] $vetvy) { $s = [Reg]::Snimka($vetvy); if ($s.Count) { $s.GetEnumerator() | ForEach-Object { "  $($_.Key) = $($_.Value)" } } else { '  (nič)' } }

# Časti, ktoré sa skúšajú rovnako s právami správcu aj pod bežným kontom.
function Smb {
    Skus 'SMB1: WMI Win32_OptionalFeature (1 zapnutá, 2 vypnutá, 3 chýba)' { Get-CimInstance Win32_OptionalFeature -Filter "Name LIKE 'SMB1%'" -ErrorAction Stop | ForEach-Object { "$($_.Name) = $($_.InstallState)" } }
    Skus 'SMB1: Get-WindowsOptionalFeature' { Get-WindowsOptionalFeature -Online -FeatureName 'SMB1*' -ErrorAction Stop | ForEach-Object { "$($_.FeatureName) = $($_.State)" } }
    Skus 'SMB1: DISM API (0 nie je, 2 pripravená, 3 odobratá, 4 nainštalovaná)' { [Reg]::Sucast('SMB1Protocol', 'SMB1Protocol-Client', 'SMB1Protocol-Server', 'SMB1Protocol-Deprecation', 'ZoraNeexistuje') }
    Skus 'SMB1: služby a súbory' {
        foreach ($s in 'mrxsmb10', 'mrxsmb20', 'srv', 'srv2') { $k = Get-ItemProperty "HKLM:\SYSTEM\CurrentControlSet\Services\$s" -ErrorAction SilentlyContinue; "$s kľúč $([bool] $k) Start $($k.Start) súbor $(Test-Path "$env:windir\System32\drivers\$s.sys")" }
        "LanmanServer\Parameters SMB1 = '$((Get-ItemProperty HKLM:\SYSTEM\CurrentControlSet\Services\LanmanServer\Parameters).SMB1)'; LanmanWorkstation DependOnService = $((Get-ItemProperty HKLM:\SYSTEM\CurrentControlSet\Services\LanmanWorkstation).DependOnService -join ',')"
        "Get-SmbServerConfiguration: $((Get-SmbServerConfiguration -ErrorAction Stop).EnableSMB1Protocol)"
    }
}
function Obnova([string] $kedy) {
    foreach ($vetva in $sr) { Skus "OCHRANA ($kedy): $($vetva -replace '.*CurrentVersion.')" { Vypis $vetva } }
    Skus "OCHRANA ($kedy): WMI" {
        foreach ($t in 'SystemRestoreConfig', 'SystemRestore') { try { "$t`: $((Get-CimInstance -Namespace root/default $t -ErrorAction Stop | Select-Object * -ExcludeProperty Cim*, PS* | ConvertTo-Json -Compress -Depth 2))" } catch { "$t`: $_" } }
        foreach ($t in 'Win32_ShadowStorage', 'Win32_ShadowCopy') { try { "$t`: $(@(Get-CimInstance $t -ErrorAction Stop).Count)" } catch { "$t`: $_" } }
    }
}
function Zmeraj([int] $sekund = 60) {
    $a0 = $b0 = $c0 = $a1 = $b1 = $c1 = [long] 0
    $cas = @{}; Get-Process | ForEach-Object { try { $cas[$_.Id] = $_.TotalProcessorTime.TotalMilliseconds } catch {} }
    $null = [Reg]::GetSystemTimes([ref] $a0, [ref] $b0, [ref] $c0); Start-Sleep $sekund; $null = [Reg]::GetSystemTimes([ref] $a1, [ref] $b1, [ref] $c1)
    $spolu = ($b1 - $b0) + ($c1 - $c0); $cpu = 100 * ($spolu - ($a1 - $a0)) / $spolu
    $najviac = Get-Process | ForEach-Object { try { if ($cas.ContainsKey($_.Id)) { [pscustomobject]@{ N = $_.Name; T = $_.TotalProcessorTime.TotalMilliseconds - $cas[$_.Id] } } } catch {} } | Sort-Object T -Descending | Select-Object -First 5
    $m = Get-CimInstance Win32_PerfFormattedData_PerfOS_Memory; $s = Get-CimInstance Win32_PerfFormattedData_PerfOS_System; $o = Get-CimInstance Win32_OperatingSystem; $mb = 1MB
    'procesor {0:n2} % za {1} s | procesy {2} | vlákna {3} | bežiace služby {4} | obsadená {5:n0} MB z {6:n0} | prednačítaná {7:n0} MB | voľná a prednačítaná spolu {8:n0} MB | commit {9:n0} MB | voľné na C: {10:n0} MB' -f $cpu, $sekund, $s.Processes, $s.Threads, @(Get-Service | Where-Object Status -eq Running).Count, (($o.TotalVisibleMemorySize - $m.AvailableBytes / 1KB) / 1KB), ($o.TotalVisibleMemorySize / 1KB), (($m.StandbyCacheCoreBytes + $m.StandbyCacheNormalPriorityBytes + $m.StandbyCacheReserveBytes) / $mb), ($m.AvailableBytes / $mb), ($m.CommittedBytes / $mb), ((Get-CimInstance Win32_LogicalDisk -Filter "DeviceID='C:'").FreeSpace / $mb)
    "   najviac procesora: $(($najviac | ForEach-Object { '{0} {1:n0} ms' -f $_.N, $_.T }) -join ', ')"
}
function DennikStartu {
    $log = 'Microsoft-Windows-Diagnostics-Performance/Operational'
    (wevtutil gl $log 2>&1 | Where-Object { $_ -match 'enabled|channelAccess|denied|fail' }) -join ' | '
    try { $u = @(Get-WinEvent -FilterHashtable @{ LogName = $log; Id = 100 } -ErrorAction Stop); "udalostí 100: $($u.Count)"; $u | Select-Object -First 3 | ForEach-Object { $h = @{}; ([xml] $_.ToXml()).Event.EventData.Data | ForEach-Object { $h[$_.Name] = $_.'#text' }; "   BootTime $($h.BootTime) ms, MainPathBootTime $($h.MainPathBootTime), BootPostBootTime $($h.BootPostBootTime)" } } catch { "čítanie: $($_.Exception.GetType().Name) $($_.FullyQualifiedErrorId)" }
    try { "všetkých udalostí v denníku: $(@(Get-WinEvent -LogName $log -ErrorAction Stop).Count)" } catch { "denník: $($_.FullyQualifiedErrorId)" }
}
$nastavenia = [ordered]@{
    'Wi-Fi'    = '19cbb8fa-5279-450e-9fac-8a3d5fedd0c1', '12bbebe6-58d6-4636-95bb-3217ef867c1a'
    'PCIe'     = '501a4d13-42af-4429-9fd1-a8218c268e20', 'ee12f906-d277-404b-b6da-e5fa1a576df5'
    'USB'      = '2a737441-1930-4402-8d77-b2bebba308a3', '48e6b7a6-50f5-4782-a5d4-53bb8f07e226'
    'neznáme'  = '2a737441-1930-4402-8d77-b2bebba308a3', '48e6b7a6-50f5-4782-a5d4-000000000001'
}
function Napajanie {
    $plan = [Reg]::Plan(); "plán $plan"; [Reg]::Schopnosti()
    foreach ($n in $nastavenia.Keys) {
        $g = [guid] $nastavenia[$n][0]; $c = [guid] $nastavenia[$n][1]; $ac = [uint32] 0; $dc = [uint32] 0
        $ka = [Reg]::PowerReadACValueIndex([IntPtr]::Zero, [ref] $plan, [ref] $g, [ref] $c, [ref] $ac); $kd = [Reg]::PowerReadDCValueIndex([IntPtr]::Zero, [ref] $plan, [ref] $g, [ref] $c, [ref] $dc)
        "$n`: sieť kód $ka = $ac, batéria kód $kd = $dc"
        if ($ka) { continue }
        $nova = [uint32] $(if ($ac) { 0 } else { 1 }); $x = [uint32] 0
        $kz = [Reg]::PowerWriteACValueIndex([IntPtr]::Zero, [ref] $plan, [ref] $g, [ref] $c, $nova); $kp = [Reg]::PowerSetActiveScheme([IntPtr]::Zero, [ref] $plan)
        $null = [Reg]::PowerReadACValueIndex([IntPtr]::Zero, [ref] $plan, [ref] $g, [ref] $c, [ref] $x)
        $cez = (powercfg /qh SCHEME_CURRENT $g $c | Select-String '0x' | Select-Object -Last 2 | ForEach-Object { $_.Line.Trim() }) -join '; '
        "   zápis $nova`: kód $kz, použitie kód $kp, API potom $x, powercfg: $cez"
        $null = [Reg]::PowerWriteACValueIndex([IntPtr]::Zero, [ref] $plan, [ref] $g, [ref] $c, $ac); $null = [Reg]::PowerSetActiveScheme([IntPtr]::Zero, [ref] $plan)
    }
}

function PolozkyKonta {
    if (-not (Test-Path "HKCU:\$run")) { $null = New-Item "HKCU:\$run" -Force }
    foreach ($p in 'A', 'B', 'C', 'D', 'E', 'F', 'G') { Set-ItemProperty "HKCU:\$run" "Polozka$p" "`"C:\pokus\program$p.exe`"" }
    foreach ($x in 'L', 'M') { $d = [Environment]::GetFolderPath('Startup', 'Create'); $l = (New-Object -ComObject WScript.Shell).CreateShortcut("$d\Odkaz$x.lnk"); $l.TargetPath = "C:\pokus\program$x.exe"; $l.Save() }
}
function StavyKonta {
    Remove-ItemProperty "HKCU:\$run" OneDriveSetup -ErrorAction SilentlyContinue
    foreach ($k in 'Run', 'StartupFolder') { if (-not (Test-Path "HKCU:\$sch\$k")) { $null = New-Item "HKCU:\$sch\$k" -Force } }
    $cas = [BitConverter]::GetBytes([DateTime]::UtcNow.ToFileTimeUtc())
    Zapis "HKCU:\$sch\Run" PolozkaB (Bajty 3 ([byte[]] (0, 0, 0) + $cas)); Zapis "HKCU:\$sch\Run" PolozkaC (Bajty 1 ([byte[]] (0, 0, 0) + $cas)); Zapis "HKCU:\$sch\Run" PolozkaD (Bajty 2)
    Zapis "HKCU:\$sch\Run" PolozkaE (Bajty 0); Zapis "HKCU:\$sch\Run" PolozkaF (Bajty 7); Zapis "HKCU:\$sch\Run" PolozkaG (Bajty 6)
    Zapis "HKCU:\$sch\StartupFolder" OdkazM.lnk (Bajty 3 ([byte[]] (0, 0, 0) + $cas))
}
function Zapis($kde, $n, [byte[]] $b) { Set-ItemProperty $kde $n $b -Type Binary }
$run = 'Software\Microsoft\Windows\CurrentVersion\Run'; $sch = 'Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved'
if ($Cast -eq 'bezne-spustenie') {
    $vystup = "$zlozka\vystup-bezne.txt"
    Skus 'druhé konto: vlastné položky' { PolozkyKonta; StavyKonta; $k = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize'; if (-not (Test-Path $k)) { $null = New-Item $k -Force }; Set-ItemProperty $k StartupDelayInMSec 0 -Type DWord; Set-ItemProperty $k WaitForIdleState 0 -Type DWord; Vypis "HKCU\$run", "HKCU\$sch" }
    'hotovo' | Set-Content "$zlozka\bezne-hotovo.txt"; exit 0
}
if ($Cast -eq 'bezne-meranie') {
    $vystup = "$zlozka\vystup-bezne.txt"
    Skus 'meranie pod bežným kontom' { Zmeraj 30 }; Skus 'denník štartu pod bežným kontom' { DennikStartu }
    Skus 'balíky a súčasti pod bežným kontom' {
        try { "Get-AppxPackage: $(@(Get-AppxPackage).Count)" } catch { "$_" }; foreach ($x in 'Get-AppxPackage -AllUsers', 'Get-AppxProvisionedPackage -Online', 'Get-WindowsCapability -Online -LimitAccess') { try { "$x`: $(@(Invoke-Expression "$x -ErrorAction Stop").Count)" } catch { "$x`: $($_.Exception.Message.Trim())" } }
        "Win32_OptionalFeature zapnuté: $(@(Get-CimInstance Win32_OptionalFeature -Filter 'InstallState=1').Count)"
    }
    'hotovo' | Set-Content "$zlozka\bezne-hotovo.txt"; exit 0
}
# ---------------- bežné konto (powershell.exe 5.1) ----------------
if ($Cast -eq 'bezne') {
    $vystup = "$zlozka\vystup-bezne.txt"
    P "== POD BEŽNÝM KONTOM: $nadpis"
    Smb; Obnova 'bežné konto'; Skus 'NAPÁJANIE' { Napajanie }
    Skus 'RÝCHLE SPUSTENIE: čítanie a zápis' {
        $k = 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Power'; "HiberbootEnabled = $((Get-ItemProperty $k).HiberbootEnabled)"
        try { Set-ItemProperty $k HiberbootEnabled 0 -ErrorAction Stop; 'zápis prešiel' } catch { "zápis: $($_.Exception.GetType().Name)" }
        "powercfg /a kód: $(powercfg /a | Out-Null; $LASTEXITCODE)"
    }
    Skus 'STARTUPAPPROVED: zápis' {
        foreach ($h in 'HKCU', 'HKLM') { foreach ($p in 'Run', 'Run32', 'StartupFolder') {
            $k = "$h`:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\$p"
            try { if (-not (Test-Path $k)) { "$h $p kľúč chýba"; $null = New-Item $k -Force -ErrorAction Stop }; Set-ItemProperty $k ZoraPokus ([byte[]] (3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)) -Type Binary -ErrorAction Stop; "$h $p zápis prešiel" } catch { "$h $p $($_.Exception.GetType().Name)" }
        } }
        'nové konto, Run:'; Vypis 'HKCU\Software\Microsoft\Windows\CurrentVersion\Run', 'HKCU\Software\Microsoft\Windows\CurrentVersion\RunOnce'
    }
    Skus 'BALÍKY: PackageManager z programu bez balíka' {
        $null = [Windows.Management.Deployment.PackageManager, Windows.Management.Deployment, ContentType = WindowsRuntime]
        $b = @([Windows.Management.Deployment.PackageManager]::new().FindPackagesForUser('')); "počet $($b.Count), prvý $($b[0].Id.FamilyName)"
    }
    'hotovo' | Set-Content "$zlozka\bezne-hotovo.txt"; exit 0
}

Remove-Item $vystup -ErrorAction SilentlyContinue
P $nadpis

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
$Aut = [Windows.Automation.AutomationElement]; $koren = $Aut::RootElement
$deti = [Windows.Automation.TreeScope]::Children; $vsade = [Windows.Automation.TreeScope]::Descendants
$vsetko = [Windows.Automation.Condition]::TrueCondition
function Pod($v, $h) { [Windows.Automation.PropertyCondition]::new($v, $h) }
function Texty($prvok, [int] $max = 120) { if (-not $prvok) { return '(okno nie je)' }; ($prvok.FindAll($vsade, $vsetko) | ForEach-Object { $_.Current.Name } | Where-Object { $_ -and $_.Trim() } | Select-Object -Unique -First $max | ForEach-Object { $_.Substring(0, [Math]::Min(90, $_.Length)) }) -join ' | ' }
function Snimka([string] $nazov, [int] $sirka = 640) {
    try {
        $o = [Windows.Forms.SystemInformation]::VirtualScreen; $b = [Drawing.Bitmap]::new($o.Width, $o.Height); $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($o.Location, [Drawing.Point]::Empty, $o.Size)
        $m = [Drawing.Bitmap]::new($b, $sirka, [int] ($o.Height * $sirka / $o.Width)); $s = [IO.MemoryStream]::new()
        $k = [Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object MimeType -eq 'image/jpeg'; $p = [Drawing.Imaging.EncoderParameters]::new(1); $p.Param[0] = [Drawing.Imaging.EncoderParameter]::new([Drawing.Imaging.Encoder]::Quality, [long] 35)
        $m.Save($s, $k, $p); P "SNIMKA $nazov <<$([Convert]::ToBase64String($s.ToArray()))>>"
    } catch { P "snímka $nazov sa nepodarila: $_" }
}
function ZavriNastavenia { Stop-Process -Name SystemSettings -Force -ErrorAction SilentlyContinue; Start-Sleep 2 }
function Nastavenia([string] $strana, [int] $cakaj = 6) {
    Start-Process "ms-settings:$strana"; Start-Sleep $cakaj
    foreach ($i in 1..20) { $o = $koren.FindAll($deti, (Pod $Aut::ClassNameProperty 'ApplicationFrameWindow')) | Where-Object { $_.Current.Name -eq 'Settings' } | Select-Object -First 1; if ($o) { return $o }; Start-Sleep 1 }
}
$tog = [Windows.Automation.TogglePattern]::Pattern
function Prepinace($okno) { $okno.FindAll($vsade, (Pod $Aut::IsTogglePatternAvailableProperty $true)) }
function Stavy($okno) { (Prepinace $okno | ForEach-Object { "$($_.Current.Name) <$($_.Current.AutomationId)>=$($_.GetCurrentPattern($tog).Current.ToggleState)" }) -join "`n   " }
function Prepni($okno, [string] $vzor) {
    $p = Prepinace $okno | Where-Object { "$($_.Current.Name) $($_.Current.AutomationId)" -match $vzor } | Select-Object -First 1
    if (-not $p) { return "prepínač $vzor nie je" }
    $pred = $p.GetCurrentPattern($tog).Current.ToggleState; $p.GetCurrentPattern($tog).Toggle(); Start-Sleep 2; "$vzor`: $pred -> $($p.GetCurrentPattern($tog).Current.ToggleState)"
}
function Rozdiel($a, $b, [int] $max = 30) { $r = @([Reg]::Rozdiel($a, $b)); $r | Select-Object -First $max | ForEach-Object { "      $_" }; if ($r.Count -gt $max) { "      ... spolu $($r.Count)" }; if (-not $r.Count) { '      (bez zmeny)' } }
$run = 'Software\Microsoft\Windows\CurrentVersion\Run'; $sch = 'Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved'
$sclas = 'HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData'

function Bezne([string] $co = 'bezne') {
    Remove-Item "$zlozka\bezne-hotovo.txt", "$zlozka\vystup-bezne.txt" -ErrorAction SilentlyContinue
    $null = icacls $zlozka /grant '*S-1-5-32-545:(OI)(CI)M'
    Copy-Item $PSCommandPath "$zlozka\pokus.ps1" -Force
    $z = [char[]](48..57 + 65..90 + 97..122); $tajne = (-join (1..14 | ForEach-Object { $z[[Security.Cryptography.RandomNumberGenerator]::GetInt32($z.Count)] })) + 'a1A'
    $s = ConvertTo-SecureString $tajne -AsPlainText -Force; Remove-LocalUser zorapokus -ErrorAction SilentlyContinue; $null = New-LocalUser zorapokus -Password $s; $script:druhe = [pscredential]::new("$env:COMPUTERNAME\zorapokus", $s); Add-LocalGroupMember -SID S-1-5-32-545 -Member zorapokus -ErrorAction SilentlyContinue
    $ps = "$env:windir\System32\WindowsPowerShell\v1.0\powershell.exe"
    $null = Start-Process $ps "-NoProfile -ExecutionPolicy Bypass -File $zlozka\pokus.ps1 -Cast $co" -Credential ([pscredential]::new("$env:COMPUTERNAME\zorapokus", $s)) -WorkingDirectory $zlozka -LoadUserProfile -PassThru
    foreach ($i in 1..240) { if (Test-Path "$zlozka\bezne-hotovo.txt") { break }; Start-Sleep 1 }
    P (Get-Content "$zlozka\vystup-bezne.txt" -Encoding utf8)
}

$zostav = @'
foreach ($p in 'ABCDEFGHIJKLMNO'.ToCharArray()) {
  Add-Type -OutputAssembly "C:\pokus\program$p.exe" -OutputType WindowsApplication -TypeDefinition ('using System.Reflection; [assembly: AssemblyTitle("ZoraPokus#")] [assembly: AssemblyProduct("ZoraPokus#")] public class P# { static void Main() { System.IO.File.WriteAllText(@"C:\pokus\bezalo\#", "x"); } }'.Replace('#', "$p"))
}
'@

# Obrazovka súkromia po prvom prihlásení drží plochu; zdokumentovaná politika ju vynechá.
function OdkryPlochu {
    foreach ($h in @('HKLM:\SOFTWARE\Policies\Microsoft\Windows\OOBE', 'DisablePrivacyExperience', 1), @('HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System', 'EnableFirstLogonAnimation', 0)) { if (-not (Test-Path $h[0])) { $null = New-Item $h[0] -Force }; Set-ItemProperty $h[0] $h[1] $h[2] -Type DWord }
    Get-Process WWAHost -ErrorAction SilentlyContinue | Stop-Process -Force; Get-Process SystemPropertiesPerformance -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 5
}
Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class Okno { [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr o); [DllImport("user32.dll")] static extern void keybd_event(byte k, byte s, uint f, UIntPtr x); public static void Klaves(byte k) { keybd_event(k, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(60); keybd_event(k, 0, 2, UIntPtr.Zero); } }'

switch ($Cast) {
    'ochrana' {
        OdkryPlochu; [Okno]::Klaves(27); Start-Sleep 1
        function OknoOchrany([string] $kedy) {
            Skus "OCHRANA: okno ($kedy)" {
                $p = Start-Process SystemPropertiesProtection.exe -PassThru; Start-Sleep 7; $o = $koren.FindAll($deti, (Pod $Aut::ClassNameProperty '#32770')) | Where-Object { (Texty $_ 60) -match 'System Restore' } | Select-Object -First 1
                Texty $o 40; [void] [Okno]::SetForegroundWindow([IntPtr] $o.Current.NativeWindowHandle); Start-Sleep 1; Snimka "ochrana-$($kedy -replace '[^A-Za-z0-9]')" 720
                Get-Process SystemPropertiesProtection -ErrorAction SilentlyContinue | Stop-Process -Force
            }
        }
        $ks = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore'
        function Sr([string] $m, $arg) { "$m vrátil $((Invoke-CimMethod -Namespace root/default -ClassName SystemRestore -MethodName $m -Arguments $arg -ErrorAction Stop).ReturnValue)" }
        function Stav { "   RPSessionInterval $((Get-ItemProperty $ks).RPSessionInterval), LastIndex $((Get-ItemProperty $ks).LastIndex), zväzkov v SPP: $(@((Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SPP\Clients' -ErrorAction SilentlyContinue).'{09F7EDC5-294E-4180-AF6A-FB0E6A0E9513}' | Where-Object { $_ }).Count)"
            "   body: $((Get-CimInstance -Namespace root/default SystemRestore -ErrorAction Stop | ForEach-Object { "$($_.SequenceNumber) '$($_.Description)'" }) -join '; '), tieňové kópie $(@(Get-CimInstance Win32_ShadowCopy).Count)" }
        $bod = @{ Description = 'ZoraPokus WMI'; RestorePointType = [uint32] 12; EventType = [uint32] 100 }
        Skus '1. výslovne vypnutá: Enable, Disable' { Stav; Sr Enable @{ Drive = 'C:\' }; Start-Sleep 3; Stav; Sr Disable @{ Drive = 'C:\' }; Start-Sleep 3; Stav }; OknoOchrany '1 vypnuta'
        Skus '2. API po výslovnom vypnutí' { [Reg]::Obnova(100, 0); Start-Sleep 8; Stav }; OknoOchrany '2 po API'
        Skus '3. Disable s existujúcim bodom, bez limitu 24 h, potom WMI' { Set-ItemProperty $ks SystemRestorePointCreationFrequency 0 -Type DWord; Sr Disable @{ Drive = 'C:\' }; Start-Sleep 60; 'po minúte:'; Stav; Sr CreateRestorePoint $bod; Start-Sleep 15; Stav }; OknoOchrany '3 po WMI'
        Skus '4. zapnutá, bez limitu, API dvakrát' { Sr Enable @{ Drive = 'C:\' }; foreach ($i in 1, 2) { [Reg]::Obnova(100, 0); Start-Sleep 8; Stav } }
        Skus '5. politika DisableSR' { $k = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows NT\SystemRestore'; $null = New-Item $k -Force; Set-ItemProperty $k DisableSR 1 -Type DWord; [Reg]::Obnova(100, 0); Start-Sleep 5; Stav; try { Sr CreateRestorePoint $bod } catch { "WMI: $_" }; Remove-Item $k -Recurse }
    }
    'meranie' {
        OdkryPlochu; [Okno]::Klaves(27); Start-Sleep 240
        Skus 'stroj' { $c = Get-CimInstance Win32_ComputerSystem; "logických procesorov $($c.NumberOfLogicalProcessors), pamäť $([int] ($c.TotalPhysicalMemory / 1MB)) MB, od štartu $([int] ((Get-Date) - (Get-CimInstance Win32_OperatingSystem).LastBootUpTime).TotalMinutes) min" }
        foreach ($i in 1..3) { Skus "meranie $i" { Zmeraj 60 }; if ($i -lt 3) { Start-Sleep 180 } }
        Skus 'denník štartu, správca' { DennikStartu }
        Skus 'BEŽNÉ KONTO' { Bezne 'bezne-meranie' }
        foreach ($i in 1, 2) { Skus "WinSxS $i" { $z = Get-Date; dism.exe /English /Online /Cleanup-Image /AnalyzeComponentStore | Where-Object { $_ -match ':' -and $_ -notmatch 'Version' }; "trvanie $([int] ((Get-Date) - $z).TotalSeconds) s" } }
    }
    'odlahcenie' {
        Skus 'A. balíky: meno | rodinné meno | názov | MB | NonRemovable | druh | pripravený pre nové kontá' {
            Ps5 '$n = @{}; $null = [Windows.Management.Deployment.PackageManager, Windows.Management.Deployment, ContentType = WindowsRuntime]; [Windows.Management.Deployment.PackageManager]::new().FindPackages() | ForEach-Object { try { $n[$_.Id.FamilyName] = $_.DisplayName } catch {} }
                $pr = @(Get-AppxProvisionedPackage -Online | ForEach-Object DisplayName)
                "pripravených $($pr.Count)"
                Get-AppxPackage -AllUsers | Sort-Object Name, Version | ForEach-Object { $v = if ($_.InstallLocation -and (Test-Path -LiteralPath $_.InstallLocation)) { [math]::Round((Get-ChildItem -LiteralPath $_.InstallLocation -Recurse -File -Force -ErrorAction SilentlyContinue | Measure-Object Length -Sum).Sum / 1MB, 1) } else { "?" }; "$($_.Name) | $($_.PackageFamilyName) | $($n[$_.PackageFamilyName]) | $v | $($_.NonRemovable) | $(if ($_.IsFramework) { "rámec" } else { $_.SignatureKind }) | $(if ($pr -contains $_.Name) { "áno" } else { "nie" })" }'
        }
        Skus 'B. schopnosti: nainštalované | stav | MB inštalácia | MB stiahnutie' {
            Ps5 '$v = Get-WindowsCapability -Online -LimitAccess; "spolu $(@($v).Count), nainštalovaných $(@($v | Where-Object State -eq Installed).Count)"; $v | Where-Object State -eq Installed | ForEach-Object { $x = Get-WindowsCapability -Online -LimitAccess -Name $_.Name; "$($x.Name) | $($x.State) | $([math]::Round($x.InstallSize / 1MB, 1)) | $([math]::Round($x.DownloadSize / 1MB, 1)) | $($x.DisplayName)" }'
        }
        Skus 'B. súčasti systému zapnuté' { Ps5 '$v = Get-WindowsOptionalFeature -Online; "spolu $(@($v).Count)"; $v | Where-Object State -eq Enabled | ForEach-Object { $x = Get-WindowsOptionalFeature -Online -FeatureName $_.FeatureName; "$($x.FeatureName) | $($x.State) | reštart $($x.RestartRequired) | $($x.DisplayName)" }; "vypnuté: $((@($v | Where-Object State -ne Enabled) | ForEach-Object { "$($_.FeatureName)=$($_.State)" }) -join ", ")"' }
        $rod = 'Microsoft.MicrosoftSolitaireCollection_8wekyb3d8bbwe'; $meno = 'Microsoft.MicrosoftSolitaireCollection'
        $kde = Ps5 "(Get-AppxPackage $meno).InstallLocation"
        $vs = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Appx\AppxAllUserStore'
        function StavBalika { $x = Ps5 "`$p = Get-AppxPackage $meno; `$v = Get-AppxPackage -AllUsers $meno; `$r = Get-AppxProvisionedPackage -Online | Where-Object DisplayName -eq $meno; `"konto `$([bool] `$p) | všetky kontá `$([bool] `$v) (stavy: `$((`$v.PackageUserInformation | ForEach-Object { `$_.InstallState }) -join ',')) | pripravený `$([bool] `$r) | v Štarte `$([bool] (Get-StartApps | Where-Object AppID -like '$meno*'))`""
            "   $x | priečinok balíka $(Test-Path -LiteralPath $kde) | údaje konta $(Test-Path "$env:LOCALAPPDATA\Packages\$rod") | Deprovisioned $(Test-Path "$vs\Deprovisioned\$rod") | voľné na C: $([int] ((Get-PSDrive C).Free / 1MB)) MB" }
        function Prikaz([string] $co) { $z = Get-Date; $v = Ps5 "try { $co -ErrorAction Stop | Out-Null; 'v poriadku' } catch { 'chyba 0x{0:X8}: {1}' -f `$_.Exception.HResult, (`$_.Exception.Message -replace '\s+', ' ') }"; "$co -> $((($v -join ' ')[0..260]) -join '') ($([int] ((Get-Date) - $z).TotalSeconds) s)"; Start-Sleep 4; StavBalika }
        Skus 'D. odinštalovanie Solitaire' {
            "priečinok $(Split-Path $kde -Leaf)"; StavBalika
            Prikaz "Get-AppxPackage $meno | Remove-AppxPackage"
            Prikaz "Add-AppxPackage -RegisterByFamilyName -MainPackage $rod"
            Prikaz "Get-AppxPackage $meno | Remove-AppxPackage"
            Prikaz "Add-AppxPackage -Register '$kde\AppxManifest.xml' -DisableDevelopmentMode"
            'odstránenie z prípravy pre nové kontá, konto ju ešte má:'
            Prikaz "Get-AppxProvisionedPackage -Online | Where-Object DisplayName -eq $meno | Remove-AppxProvisionedPackage -Online"
            Prikaz "Get-AppxPackage $meno | Remove-AppxPackage"
            Start-Sleep 30; 'po pol minúte:'; StavBalika
            Prikaz "Add-AppxPackage -RegisterByFamilyName -MainPackage $rod"
            Prikaz "Add-AppxPackage -Register '$kde\AppxManifest.xml' -DisableDevelopmentMode"
        }
    }
    'store' {
        OdkryPlochu
        $sclasP = "HKCU:\$($sclas.Substring(5))"; $cop = "$sclasP\Microsoft.MicrosoftOfficeHub_8wekyb3d8bbwe\WebViewHostStartupId"; $term = "$sclasP\Microsoft.WindowsTerminal_8wekyb3d8bbwe\StartTerminalOnLoginTask"
        function Ukaz([string] $co) {
            $o = Nastavenia 'startupapps' 9; $n = ((Stavy $o) -split "`n" | Where-Object { $_ -match 'Copilot|Terminal' } | ForEach-Object { $_.Trim() -replace ' <.*>' }) -join ', '; ZavriNastavenia
            Start-Process taskmgr.exe '/7 /startup'; Start-Sleep 9; $t = $koren.FindAll($deti, $vsetko) | Where-Object { $_.Current.ClassName -eq 'TaskManagerWindow' } | Select-Object -First 1; $ch = [Windows.Automation.TreeWalker]::ControlViewWalker
            $u = foreach ($m in 'Copilot', 'Terminal') { $e = $t.FindFirst($vsade, (Pod $Aut::NameProperty $m)); while ($e -and -not $e.GetCurrentPropertyValue($Aut::IsSelectionItemPatternAvailableProperty)) { $e = $ch.GetParent($e) }; "$m=$(if ((Texty $e 8) -match 'Enabled|Disabled') { $Matches[0] })" }
            Stop-Process -Name Taskmgr -Force -ErrorAction SilentlyContinue; Start-Sleep 1
            "$co | Nastavenia: $n | Správca úloh: $($u -join ', ')"
        }
        function Nova($k, $h) { if (Test-Path $k) { Remove-Item $k -Recurse -Force }; $null = New-Item $k -Force; foreach ($x in $h.Keys) { Set-ItemProperty $k $x $h[$x] -Type $(if ($x -match 'Time') { 'QWord' } else { 'DWord' }) } }
        Skus 'Store: čo musí v kľúči byť' {
            Ukaz 'nič zapísané'; "vlastník kľúča nadradeného balíka existuje: $(Test-Path (Split-Path $cop)) $(Test-Path (Split-Path $term))"
            foreach ($h in @{ State = 2 }, @{ State = 2; UserEnabledStartupOnce = 1 }, @{ State = 1; UserEnabledStartupOnce = 1 }, @{ State = 1 }, @{ State = 0; UserEnabledStartupOnce = 1 }) { Nova $cop $h; Nova $term $h; Ukaz (($h.Keys | Sort-Object | ForEach-Object { "$_=$($h[$_])" }) -join ' '); $z = (Get-Item $term -ErrorAction SilentlyContinue); "   Terminal potom: $(($z.GetValueNames() | ForEach-Object { "$_=$($z.GetValue($_))" }) -join ' ')" }
        }
    }
    'spustenie' {
        Skus 'príprava' {
            $null = New-Item "$zlozka\bezalo" -ItemType Directory -Force
            [IO.File]::WriteAllText("$zlozka\zostav.ps1", $zostav)
            powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$zlozka\zostav.ps1" 2>&1; "programov $(@(Get-ChildItem $zlozka\program*.exe).Count)"
            Vypis "HKCU\$run", "HKLM\$run", 'HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run', "HKCU\$sch", "HKLM\$sch"
            foreach ($p in 'ABCDEFG'.ToCharArray()) { Set-ItemProperty "HKCU:\$run" "Polozka$p" "`"C:\pokus\program$p.exe`"" }
            foreach ($p in 'H', 'I') { Set-ItemProperty "HKLM:\$run" "Polozka$p" "`"C:\pokus\program$p.exe`"" }
            $w = 'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run'; if (-not (Test-Path $w)) { $null = New-Item $w -Force }
            foreach ($p in 'J', 'K') { Set-ItemProperty $w "Polozka$p" "`"C:\pokus\program$p.exe`"" }
            $sh = New-Object -ComObject WScript.Shell
            foreach ($x in @('L', 'Startup'), @('M', 'Startup'), @('N', 'CommonStartup'), @('O', 'CommonStartup')) { $d = [Environment]::GetFolderPath($x[1]); $null = New-Item $d -ItemType Directory -Force; $l = $sh.CreateShortcut("$d\Odkaz$($x[0]).lnk"); $l.TargetPath = "C:\pokus\program$($x[0]).exe"; $l.Save() }
        }
        [string[]] $vetvy = "HKCU\$sch", "HKLM\$sch", $sclas
        Skus 'aplikácie zo Store s úlohou pri spustení (z manifestov)' {
            Ps5 'Get-AppxPackage | ForEach-Object { $b = $_; try { $m = [xml] (Get-Content -Raw -LiteralPath "$($b.InstallLocation)\AppxManifest.xml"); $m.SelectNodes("//*[local-name()=''StartupTask'']") | ForEach-Object { "$($b.PackageFamilyName) TaskId=$($_.TaskId) Enabled=$($_.Enabled) $($_.DisplayName)" } } catch {} }'
            'stavy v registri:'; Vypis $sclas | Where-Object { $_ -match 'State\]|UserEnabled|LastDisabled' }
        }
        Skus 'Nastavenia: zoznam' { $script:o = Nastavenia 'startupapps' 12; Stavy $o; Snimka 'spustenie' }
        foreach ($p in 'A', 'H', 'J', 'L', 'N') {
            Skus "Nastavenia: ZoraPokus$p vypnúť, zapnúť" {
                foreach ($i in 1, 2) { $a = if ($p -eq 'A') { [Reg]::Snimka('HKCU', "HKLM\$sch") } else { [Reg]::Snimka($vetvy) }; $t0 = [DateTime]::UtcNow; Prepni $o "ZoraPokus$p"; $b = if ($p -eq 'A') { [Reg]::Snimka('HKCU', "HKLM\$sch") } else { [Reg]::Snimka($vetvy) }; Rozdiel $a $b; if ($i -eq 1) { "      FILETIME pred kliknutím $([BitConverter]::ToString([BitConverter]::GetBytes($t0.ToFileTimeUtc())))" } }
                if ($p -in 'A', 'L') { Prepni $o "ZoraPokus$p" }
            }
        }
        Skus 'Nastavenia: ostatné položky (Store)' {
            $ine = Prepinace $o | Where-Object { $_.Current.Name -notmatch 'ZoraPokus' } | ForEach-Object { $_.Current.Name }
            foreach ($n in $ine | Select-Object -First 6) { foreach ($i in 1, 2) { $a = [Reg]::Snimka($vetvy); Prepni $o "^$([regex]::Escape($n)) "; Rozdiel $a ([Reg]::Snimka($vetvy)) } }
        }
        ZavriNastavenia
        $sclasP = "HKCU:\$($sclas.Substring(5))"; $uloha = "$sclasP\Microsoft.MicrosoftOfficeHub_8wekyb3d8bbwe\WebViewHostStartupId"; $term = "$sclasP\Microsoft.WindowsTerminal_8wekyb3d8bbwe\StartTerminalOnLoginTask"
        function Ukaz([string] $co) { $script:o = Nastavenia 'startupapps' 8; "$co`: $(((Stavy $o) -split "`n" | Where-Object { $_ -match 'Copilot|Terminal' } | ForEach-Object { $_.Trim() -replace ' <.*>' }) -join ', ')"; ZavriNastavenia }
        Skus 'Store: úplný stav po prepínaní' { Vypis $sclas | Where-Object { $_ -match 'WebViewHostStartupId|StartTerminalOnLoginTask' } }
        Skus 'Store: vlastný zápis' {
            foreach ($k in $uloha, $term) { if (-not (Test-Path $k)) { "chýbal $k"; $null = New-Item $k -Force } }
            Set-ItemProperty $uloha State 2 -Type DWord; Set-ItemProperty $term State 2 -Type DWord; Ukaz 'obe State 2'
            Set-ItemProperty $uloha State 1 -Type DWord; Set-ItemProperty $term State 1 -Type DWord; Ukaz 'obe State 1'
            Set-ItemProperty $uloha State 2 -Type DWord; Set-ItemProperty $term State 0 -Type DWord; Ukaz 'Copilot 2, Terminal 0'
            Remove-Item $uloha, $term -Recurse; Ukaz 'kľúče zmazané'; "po zobrazení existujú: $(Test-Path $uloha) $(Test-Path $term)"
            $null = New-Item $uloha, $term -Force; Set-ItemProperty $uloha State 2 -Type DWord; Set-ItemProperty $term State 1 -Type DWord; Ukaz 'znova Copilot 2, Terminal 1 iba so State'
        }
        Skus 'Správca úloh: riadky, vypnutie a zapnutie' {
            $s0 = [Reg]::Snimka($vetvy); Start-Process taskmgr.exe '/7 /startup'; Start-Sleep 12; $s1 = [Reg]::Snimka($vetvy); 'samotné otvorenie zmenilo:'; Rozdiel $s0 $s1 40
            $t = $koren.FindAll($deti, $vsetko) | Where-Object { $_.Current.ClassName -eq 'TaskManagerWindow' } | Select-Object -First 1; $chodec = [Windows.Automation.TreeWalker]::ControlViewWalker
            function Riadok([string] $n) { $e = $t.FindFirst($vsade, (Pod $Aut::NameProperty $n)); while ($e -and -not $e.GetCurrentPropertyValue($Aut::IsSelectionItemPatternAvailableProperty)) { $e = $chodec.GetParent($e) }; $e }
            foreach ($n in 'programA', 'programH', 'programE', 'Terminal', 'Copilot') { $x = Riadok $n; "  $n <$($x.Current.ControlType.ProgrammaticName)>: $(Texty $x 8)" }
            foreach ($n in 'programE', 'programN', 'Terminal') { foreach ($tl in 'Disable', 'Enable') {
                $s1 = [Reg]::Snimka($vetvy); (Riadok $n).GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Select(); Start-Sleep 1
                $b = $t.FindAll($vsade, (Pod $Aut::NameProperty $tl)) | Where-Object { $_.GetCurrentPropertyValue($Aut::IsInvokePatternAvailableProperty) } | Select-Object -First 1
                if (-not $b.Current.IsEnabled) { "$n $tl`: tlačidlo je neaktívne"; continue }
                $b.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke(); Start-Sleep 3; "$n $tl`:"; Rozdiel $s1 ([Reg]::Snimka($vetvy))
            } }
            Stop-Process -Name Taskmgr -Force -ErrorAction SilentlyContinue
        }
    }
    'prihlasenie' {
        Skus 'príprava' {
            $null = New-Item "$zlozka\bezalo" -ItemType Directory -Force; $null = icacls $zlozka /grant '*S-1-5-32-545:(OI)(CI)M'
            [IO.File]::WriteAllText("$zlozka\zostav.ps1", $zostav); powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$zlozka\zostav.ps1" 2>&1; "programov $(@(Get-ChildItem $zlozka\program*.exe).Count)"
            PolozkyKonta; StavyKonta
            foreach ($p in 'H', 'I') { Set-ItemProperty "HKLM:\$run" "Polozka$p" "`"C:\pokus\program$p.exe`"" }
            $w = 'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run'; if (-not (Test-Path $w)) { $null = New-Item $w -Force }
            foreach ($p in 'J', 'K') { Set-ItemProperty $w "Polozka$p" "`"C:\pokus\program$p.exe`"" }
            $sh = New-Object -ComObject WScript.Shell; foreach ($x in 'N', 'O') { $l = $sh.CreateShortcut("$([Environment]::GetFolderPath('CommonStartup'))\Odkaz$x.lnk"); $l.TargetPath = "C:\pokus\program$x.exe"; $l.Save() }
            foreach ($k in 'Run', 'Run32', 'StartupFolder') { if (-not (Test-Path "HKLM:\$sch\$k")) { $null = New-Item "HKLM:\$sch\$k" -Force } }
            Zapis "HKLM:\$sch\Run" PolozkaI (Bajty 3); Zapis "HKLM:\$sch\Run32" PolozkaK (Bajty 3); Zapis "HKLM:\$sch\StartupFolder" OdkazO.lnk (Bajty 3)
            Start-Process "$zlozka\programA.exe"; Start-Sleep 3; "priame spustenie A: $((Get-ChildItem "$zlozka\bezalo").Name)"; Get-ChildItem "$zlozka\bezalo" | Remove-Item
            foreach ($x in @('StartupDelayInMSec', 0), @('WaitForIdleState', 0)) { $k = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize'; if (-not (Test-Path $k)) { $null = New-Item $k -Force }; Set-ItemProperty $k $x[0] $x[1] -Type DWord }
        }
        $caka = 'čaká sa A D E G H J L N; nie B C F I K M O'
        function Bezalo { (Get-ChildItem "$zlozka\bezalo").Name -join ' ' }
        function Cakaj([int] $krat) { foreach ($i in 1..$krat) { Start-Sleep 15; if ($i % 4 -eq 0) { "po $($i * 15) s: $(Bezalo)" } } }
        # Čo o spúšťaní zapísal sám Windows.
        function Dennik($odkedy) { Get-WinEvent -FilterHashtable @{ LogName = 'Microsoft-Windows-Shell-Core/Operational'; StartTime = $odkedy } -ErrorAction SilentlyContinue | Where-Object { $_.Id -in 9705, 9706, 9707, 9708 } | Sort-Object TimeCreated | ForEach-Object { "   $($_.TimeCreated.ToString('HH:mm:ss')) $($_.Id) $($_.Message -replace '\s+', ' ')" } | Select-Object -First 45 }
        Skus 'denník pred pokusom' { Dennik (Get-Date).AddHours(-3) }
        # Prvé prihlásenie stojí na obrazovke súkromia; po nej Prieskumník spustí položky sám, ako po každom prihlásení.
        Skus "A1: dokončené prvé prihlásenie ($caka)" { $t0 = Get-Date; OdkryPlochu; Cakaj 12; Dennik $t0 }
        Skus 'A2: opačné hodnoty a nový Prieskumník (čaká sa B C I K M O; nie D E H J L N)' {
            Get-ChildItem "$zlozka\bezalo" | Remove-Item; $t0 = Get-Date
            Remove-ItemProperty "HKCU:\$sch\Run" PolozkaB; Zapis "HKCU:\$sch\Run" PolozkaC (Bajty 0); Zapis "HKCU:\$sch\Run" PolozkaD (Bajty 3); Zapis "HKCU:\$sch\Run" PolozkaE (Bajty 1)
            Zapis "HKLM:\$sch\Run" PolozkaH (Bajty 3); Zapis "HKLM:\$sch\Run" PolozkaI (Bajty 2); Zapis "HKLM:\$sch\Run32" PolozkaJ (Bajty 3); Zapis "HKLM:\$sch\Run32" PolozkaK (Bajty 2)
            Zapis "HKCU:\$sch\StartupFolder" OdkazL.lnk (Bajty 3); Remove-ItemProperty "HKCU:\$sch\StartupFolder" OdkazM.lnk; Zapis "HKLM:\$sch\StartupFolder" OdkazN.lnk (Bajty 3); Zapis "HKLM:\$sch\StartupFolder" OdkazO.lnk (Bajty 2)
            $si = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\$((Get-Process -Id $PID).SessionId)"
            foreach ($x in 'StartupHasBeenRun', 'RunStuffHasBeenRun') { "$x bol: $(Test-Path "$si\$x")"; Remove-Item "$si\$x" -Recurse -Force -ErrorAction SilentlyContinue }
            Stop-Process -Name explorer -Force; Start-Sleep 5; if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { Start-Process explorer.exe; 'Prieskumník som spustil sám' }
            Cakaj 8; Dennik $t0
            # Späť, aby druhé konto videlo pôvodné hodnoty počítača.
            foreach ($x in @('Run', 'PolozkaH'), @('Run32', 'PolozkaJ'), @('StartupFolder', 'OdkazN.lnk')) { Remove-ItemProperty "HKLM:\$sch\$($x[0])" $x[1] }
            Zapis "HKLM:\$sch\Run" PolozkaI (Bajty 3); Zapis "HKLM:\$sch\Run32" PolozkaK (Bajty 3); Zapis "HKLM:\$sch\StartupFolder" OdkazO.lnk (Bajty 3)
        }
        $k = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon'
        function Relacie { "relácie: $((query session 2>&1 | Select-Object -Skip 1 | ForEach-Object { ($_ -replace '\s+', ' ').Trim() }) -join ' ¦ ')" }
        Skus 'B: druhé konto, príprava' {
            Bezne 'bezne-spustenie'; Get-ChildItem "$zlozka\bezalo" | Remove-Item; Add-LocalGroupMember -SID S-1-5-32-555 -Member zorapokus
            Set-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Terminal Server' fDenyTSConnections 0; Start-Service TermService, iphlpsvc -ErrorAction SilentlyContinue
            $null = netsh interface portproxy add v4tov4 listenport=3390 listenaddress=127.0.0.1 connectport=3389 connectaddress=127.0.0.1
            $kt = 'HKCU:\Software\Microsoft\Terminal Server Client'; if (-not (Test-Path $kt)) { $null = New-Item $kt -Force }; Set-ItemProperty $kt AuthenticationLevelOverride 0 -Type DWord
            $null = cmdkey /generic:TERMSRV/127.0.0.1 /user:$($druhe.UserName) /pass:$($druhe.GetNetworkCredential().Password)
        }
        $script:t0 = Get-Date
        function JeDruhe { [bool] ((query session 2>&1) -match 'zorapokus') }
        Skus 'B1: vzdialená plocha, potvrdenie klávesom' {
            Start-Process mstsc.exe '/v:127.0.0.1:3390 /w:800 /h:600'
            foreach ($i in 1..8) { Start-Sleep 6; if (JeDruhe) { break }; $w = $koren.FindAll($deti, (Pod $Aut::ClassNameProperty 'TscShellContainerClass')) | Select-Object -First 1
                if ($w) { [void] [Okno]::SetForegroundWindow([IntPtr] $w.Current.NativeWindowHandle); Start-Sleep 1; if ($i -in 2, 4) { Snimka "B1-$i" 420 }; if ($i -ge 2) { [Okno]::Klaves(13) } } }
            Relacie; "druhé konto je prihlásené: $(JeDruhe)"
        }
        if (-not (JeDruhe)) {
            Skus 'B2: odpojená konzola a vzdialená plocha' {
                Stop-Process -Name mstsc -Force -ErrorAction SilentlyContinue; tsdiscon (Get-Process -Id $PID).SessionId 2>&1; Start-Sleep 6; Relacie
                Start-Process mstsc.exe '/v:127.0.0.1:3390 /w:800 /h:600'; foreach ($i in 1..10) { Start-Sleep 6; if (JeDruhe) { break } }; Relacie; "druhé konto je prihlásené: $(JeDruhe)"
            }
        }
        if (-not (JeDruhe)) {
            Skus 'B3: samočinné prihlásenie na konzole' {
                Stop-Process -Name mstsc -Force -ErrorAction SilentlyContinue
                foreach ($x in @('AutoAdminLogon', '1'), @('ForceAutoLogon', '1'), @('DefaultUserName', 'zorapokus'), @('DefaultDomainName', $env:COMPUTERNAME), @('DefaultPassword', $druhe.GetNetworkCredential().Password)) { Set-ItemProperty $k $x[0] $x[1] -Type String }
                tscon (Get-Process -Id $PID).SessionId /dest:console 2>&1; Start-Sleep 4; tsdiscon (Get-Process -Id $PID).SessionId 2>&1; foreach ($i in 1..10) { Start-Sleep 6; if (JeDruhe) { break } }; Relacie; "druhé konto je prihlásené: $(JeDruhe)"
                Remove-ItemProperty $k DefaultPassword -ErrorAction SilentlyContinue
            }
        }
        Skus "B: čo sa po prihlásení druhého konta spustilo ($caka)" { Cakaj 12; Relacie; Dennik $t0; $null = cmdkey /delete:TERMSRV/127.0.0.1 }
    }
    'pozadie' {
        OdkryPlochu
        $ba = 'HKCU\Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications'; $bp = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications'
        $cb = [Windows.Automation.ControlType]::ComboBox; $exp = [Windows.Automation.ExpandCollapsePattern]::Pattern; $inv = [Windows.Automation.InvokePattern]::Pattern; $druhy = [Windows.Automation.ControlType]
        function Klik($e) { if ($e.GetCurrentPropertyValue($Aut::IsInvokePatternAvailableProperty)) { $e.GetCurrentPattern($inv).Invoke() } elseif ($e.GetCurrentPropertyValue($Aut::IsExpandCollapsePatternAvailableProperty)) { $e.GetCurrentPattern($exp).Expand() } }
        function Hodnoty($rod, $h) { $k = "$bp\$rod"; if (Test-Path $k) { Remove-Item $k -Recurse -Force }; if ($h) { $null = New-Item $k -Force; foreach ($x in $h.Keys) { Set-ItemProperty $k $x $h[$x] -Type DWord } } }
        $nikdy = @{ DisabledByUser = 1; Disabled = 1; IgnoreBatterySaver = 0; SleepDisabled = 1; SleepIgnoreBatterySaver = 0 }
        # Program spustený v mene balíka sa opýta Windows, či smie bežať na pozadí.
        "`$ErrorActionPreference = 'Stop'; try { `$null = [Windows.ApplicationModel.Background.BackgroundExecutionManager, Windows.ApplicationModel.Background, ContentType = WindowsRuntime]; `$null = [Windows.ApplicationModel.Package, Windows.ApplicationModel, ContentType = WindowsRuntime]; `$t = `"`$([Windows.ApplicationModel.Package]::Current.Id.Name) `$([Windows.ApplicationModel.Background.BackgroundExecutionManager]::GetAccessStatus())`" } catch { `$t = `"chyba `$(`$_.Exception.Message)`" }; [IO.File]::WriteAllText('$zlozka\pristup.txt', `$t)" | Set-Content "$zlozka\pristup.ps1"
        function Pristup([string] $rod, [string] $app) {
            Remove-Item "$zlozka\pristup.txt" -ErrorAction SilentlyContinue
            $v = powershell.exe -NoProfile -Command "Invoke-CommandInDesktopPackage -PackageFamilyName '$rod' -AppId '$app' -Command powershell.exe -Args '-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File $zlozka\pristup.ps1' -PreventBreakaway" 2>&1 | Out-String
            foreach ($i in 1..20) { Start-Sleep -Milliseconds 700; if (Test-Path "$zlozka\pristup.txt") { Start-Sleep -Milliseconds 300; return (Get-Content "$zlozka\pristup.txt" -Raw).Trim() } }
            "bez odpovede: $(($v -replace '\s+', ' ').Substring(0, [Math]::Min(200, ($v -replace '\s+', ' ').Length)))"
        }
        foreach ($x in @('Microsoft.BingWeather_8wekyb3d8bbwe', 'App'), @('Microsoft.WindowsFeedbackHub_8wekyb3d8bbwe', 'App'), @('Microsoft.WindowsTerminal_8wekyb3d8bbwe', 'App'), @('Microsoft.YourPhone_8wekyb3d8bbwe', 'App'), @('Microsoft.Todos_8wekyb3d8bbwe', 'App')) {
            Skus "účinok očami balíka: $($x[0])" {
                $k = "$bp\$($x[0])"; "kľúč na začiatku: $(Test-Path $k)"
                "bez hodnôt: $(Pristup $x[0] $x[1])"
                Hodnoty $x[0] $nikdy; "všetkých päť: $(Pristup $x[0] $x[1])"
                Hodnoty $x[0] @{ DisabledByUser = 1 }; "iba DisabledByUser: $(Pristup $x[0] $x[1])"
                Hodnoty $x[0] @{ Disabled = 1 }; "iba Disabled: $(Pristup $x[0] $x[1])"
                Hodnoty $x[0] @{ DisabledByUser = 1; Disabled = 1 }; "DisabledByUser a Disabled: $(Pristup $x[0] $x[1])"
                Hodnoty $x[0] @{ IgnoreBatterySaver = 1; Disabled = 0; DisabledByUser = 0 }; "Vždy: $(Pristup $x[0] $x[1])"
                Hodnoty $x[0] $null; "po zmazaní: $(Pristup $x[0] $x[1])"; Vypis "$ba\$($x[0])"
            }
        }
        Skus 'systémové súčasti v okne: Get Help, Phone Link, Game Bar' {
            foreach ($r in 'Microsoft.GetHelp', 'Microsoft.YourPhone', 'Microsoft.XboxGamingOverlay') { Hodnoty "$($r)_8wekyb3d8bbwe" $nikdy }
            $prva = $true
            foreach ($m in 'Get Help', 'Phone Link', 'Game Bar') {
                try {
                    ZavriNastavenia; $o = Nastavenia 'appsfeatures' 5
                    $s = $o.FindAll($vsade, (Pod $Aut::NameProperty 'System components')) | Where-Object { $_.GetCurrentPropertyValue($Aut::IsInvokePatternAvailableProperty) } | Select-Object -First 1
                    if (-not $s) { $s = $o.FindAll($vsade, $vsetko) | Where-Object { $_.Current.Name -match '^System components' -and $_.GetCurrentPropertyValue($Aut::IsInvokePatternAvailableProperty) } | Select-Object -First 1 }
                    if (-not $s) { "$m`: nenašiel som System components"; continue }
                    Klik $s; Start-Sleep 4; if ($prva) { "strana: $(Texty $o 110)"; $prva = $false }
                    $riadok = $o.FindAll($vsade, (Pod $Aut::ControlTypeProperty $druhy::ListItem)) | Where-Object { $_.Current.Name -match "^$m" } | Select-Object -First 1
                    $viac = $riadok.FindAll($vsade, (Pod $Aut::ControlTypeProperty $druhy::Button)) | Select-Object -First 1; Klik $viac; Start-Sleep 2
                    $p = $o.FindFirst($vsade, (Pod $Aut::NameProperty 'Advanced options')); if (-not $p) { "$m`: bez Advanced options"; continue }; Klik $p; Start-Sleep 4
                    $c = $o.FindAll($vsade, (Pod $Aut::ControlTypeProperty $cb)) | Where-Object { $_.Current.AutomationId -match 'Background' } | Select-Object -First 1
                    "$m`: $(if ($c) { ($c.GetCurrentPattern([Windows.Automation.SelectionPattern]::Pattern).Current.GetSelection() | ForEach-Object { $_.Current.Name }) -join ',' } else { 'voľba nie je' })"
                } catch { "$m`: $_" }
            }
        }
    }
    'edge' {
        $edge = 'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'; [string[]] $r3 = "HKCU\$run", "HKLM\$run", 'HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run', "HKCU\$sch", "HKLM\$sch"
        Skus 'položky na stroji' { "Edge $((Get-Item $edge).VersionInfo.ProductVersion)"; Vypis $r3; 'priečinky:'; foreach ($d in 'Startup', 'CommonStartup') { "$d`: $((Get-ChildItem ([Environment]::GetFolderPath($d)) -Force -ErrorAction SilentlyContinue).Name -join ', ')" }
            Get-ScheduledTask | Where-Object { "$($_.TaskName)$($_.TaskPath)" -match 'Edge|OneDrive' } | ForEach-Object { "úloha $($_.TaskName) $($_.State): $(($_.Triggers | ForEach-Object { $_.CimClass.CimClassName }) -join ',') -> $($_.Actions.Execute) $($_.Actions.Arguments)" }
            Get-Service *edge*, *onedrive* | ForEach-Object { "služba $($_.Name) $($_.StartType) $($_.Status)" }
            'inštalátor OneDrive: ' + (@('C:\Windows\System32\OneDriveSetup.exe', 'C:\Program Files\Microsoft OneDrive\OneDrive.exe') | Where-Object { Test-Path $_ }) }
        Skus 'Run v predvolenom profile' { reg load HKU\ZoraPredvoleny C:\Users\Default\NTUSER.DAT 2>&1; reg query 'HKU\ZoraPredvoleny\Software\Microsoft\Windows\CurrentVersion\Run' 2>&1; reg query 'HKU\ZoraPredvoleny\Software\Microsoft\Windows\CurrentVersion\RunOnce' 2>&1; reg unload HKU\ZoraPredvoleny 2>&1 }
        Skus 'sledovanie zápisov do Run' {
            auditpol /set /subcategory:'{0CCE921E-69AE-11D9-BED3-505054503030}' /success:enable
            foreach ($k in "HKCU:\$run", "HKCU:\$sch\Run") { if (-not (Test-Path $k)) { $null = New-Item $k -Force }; $x = Get-Acl $k -Audit; $x.AddAuditRule([Security.AccessControl.RegistryAuditRule]::new([Security.Principal.SecurityIdentifier]::new('S-1-1-0'), 'SetValue,Delete', 'ContainerInherit', 'None', 'Success')); Set-Acl $k $x }
        }
        function Kto { Get-WinEvent -FilterHashtable @{ LogName = 'Security'; Id = 4657; StartTime = $script:odkedy } -ErrorAction SilentlyContinue | ForEach-Object { $d = ([xml] $_.ToXml()).Event.EventData.Data; $h = @{}; $d | ForEach-Object { $h[$_.Name] = $_.'#text' }; if ($h.ObjectName -notmatch 'CurrentVersion.*\\Run') { return }; "   $($_.TimeCreated.ToString('HH:mm:ss.fff')) zapísal $($h.ProcessName): $($h.ObjectName -replace '.*CurrentVersion') [$($h.ObjectValueName)] $($h.OperationType) $($h.NewValue)" } | Select-Object -First 12 }
        function Spustenie([string] $kedy, [string] $parametre = 'about:blank') {
            Skus "Edge: $kedy" {
                $a = [Reg]::Snimka($r3); $script:odkedy = Get-Date; Start-Process $edge "--no-first-run $parametre"; Start-Sleep 35
                'počas behu:'; Rozdiel $a ([Reg]::Snimka($r3)); Get-Process msedge -ErrorAction SilentlyContinue | Where-Object MainWindowHandle -ne 0 | ForEach-Object { $null = $_.CloseMainWindow() }; Start-Sleep 12
                "po zatvorení (procesov $(@(Get-Process msedge -ErrorAction SilentlyContinue).Count)):"; Rozdiel $a ([Reg]::Snimka($r3)); Kto
                Stop-Process -Name msedge -Force -ErrorAction SilentlyContinue; Start-Sleep 3
            }
        }
        Spustenie 'prvé spustenie'; Spustenie 'druhé spustenie'
        $polozka = (Get-Item "HKCU:\$run").GetValueNames() | Where-Object { $_ -match 'Edge' } | Select-Object -First 1
        if ($polozka) {
            Set-ItemProperty "HKCU:\$sch\Run" $polozka ([byte[]] (3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)) -Type Binary; Spustenie 'po vypnutí cez StartupApproved'
            Skus 'stav' { Vypis "HKCU\$run", "HKCU\$sch" }
            Remove-ItemProperty "HKCU:\$run" $polozka; Remove-ItemProperty "HKCU:\$sch\Run" $polozka; Spustenie 'po zmazaní položky z Run'
        }
        $pk = 'HKLM:\SOFTWARE\Policies\Microsoft\Edge'; if (-not (Test-Path $pk)) { $null = New-Item $pk -Force }
        Set-ItemProperty $pk StartupBoostEnabled 0 -Type DWord; Spustenie 'politika StartupBoostEnabled = 0'; Skus 'Run' { Vypis "HKCU\$run" }
        Remove-ItemProperty $pk StartupBoostEnabled; Spustenie 'bez politiky'; Skus 'Run' { Vypis "HKCU\$run" }
        Skus 'nastavenia Edge v profile' { $l = "$env:LOCALAPPDATA\Microsoft\Edge\User Data\Local State"; $j = Get-Content $l -Raw | ConvertFrom-Json; "startup_boost: $($j.startup_boost | ConvertTo-Json -Compress -Depth 4); background_mode: $($j.background_mode | ConvertTo-Json -Compress)" }
    }
}
exit 0

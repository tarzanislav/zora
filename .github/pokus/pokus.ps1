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
    [DllImport("powrprof.dll")] public static extern uint PowerReadDCValueIndex(IntPtr k, ref Guid plan, ref Guid skupina, ref Guid co, out uint hodnota);
    [DllImport("powrprof.dll")] public static extern uint PowerWriteACValueIndex(IntPtr k, ref Guid plan, ref Guid skupina, ref Guid co, uint hodnota);
    [DllImport("powrprof.dll")] public static extern uint PowerSetActiveScheme(IntPtr k, ref Guid plan);
    [DllImport("powrprof.dll")] public static extern uint PowerGetActiveScheme(IntPtr k, out IntPtr plan);
    [DllImport("powrprof.dll")] [return: MarshalAs(UnmanagedType.I1)] static extern bool GetPwrCapabilities(byte[] von);
    public static string Schopnosti() { var b = new byte[256]; bool ok = GetPwrCapabilities(b); return string.Format("GetPwrCapabilities {0}: S3 {1}, S4 {2}, HiberFilePresent {3}, FastSystemS4 {4}, Hiberboot {5}, AoAc {6}", ok, b[5], b[6], b[8], b[17], b[18], b[20]); }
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
    Skus "OCHRANA ($kedy): register" { Vypis $sr }
    Skus "OCHRANA ($kedy): WMI" {
        foreach ($t in 'SystemRestoreConfig', 'SystemRestore') { try { "$t`: $((Get-CimInstance -Namespace root/default $t -ErrorAction Stop | Select-Object * -ExcludeProperty Cim*, PS* | ConvertTo-Json -Compress -Depth 2))" } catch { "$t`: $_" } }
        foreach ($t in 'Win32_ShadowStorage', 'Win32_ShadowCopy') { try { "$t`: $(@(Get-CimInstance $t -ErrorAction Stop).Count)" } catch { "$t`: $_" } }
    }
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
    foreach ($x in 'L', 'M') { $d = [Environment]::GetFolderPath('Startup'); if (-not $d) { $d = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Startup" }; $null = New-Item $d -ItemType Directory -Force; $l = (New-Object -ComObject WScript.Shell).CreateShortcut("$d\Odkaz$x.lnk"); $l.TargetPath = "C:\pokus\program$x.exe"; $l.Save() }
}
function StavyKonta {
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
    foreach ($i in 1..120) { if (Test-Path "$zlozka\bezne-hotovo.txt") { break }; Start-Sleep 1 }
    P (Get-Content "$zlozka\vystup-bezne.txt" -Encoding utf8)
}

$zostav = @'
foreach ($p in 'ABCDEFGHIJKLMNO'.ToCharArray()) {
  Add-Type -OutputAssembly "C:\pokus\program$p.exe" -OutputType WindowsApplication -TypeDefinition ('using System.Reflection; [assembly: AssemblyTitle("ZoraPokus#")] [assembly: AssemblyProduct("ZoraPokus#")] public class P# { static void Main() { System.IO.File.WriteAllText(@"C:\pokus\bezalo\#", "x"); } }'.Replace('#', "$p"))
}
'@

switch ($Cast) {
    'udaje' {
        function OknoOchrany([string] $kedy) {
            Skus "OCHRANA: okno ($kedy)" {
                $p = Start-Process SystemPropertiesProtection.exe -PassThru; Start-Sleep 8; $o = $koren.FindAll($deti, (Pod $Aut::ClassNameProperty '#32770')) | Where-Object { $_.Current.Name -match 'System Prop|System Prot' } | Select-Object -First 1
                "okno '$($o.Current.Name)'"; $o.FindAll($vsade, $vsetko) | Where-Object { $_.Current.ControlType.ProgrammaticName -match 'List|DataItem|Header|Button' } | ForEach-Object { "   $($_.Current.ControlType.ProgrammaticName) '$($_.Current.Name)' povolené $($_.Current.IsEnabled): $(Texty $_ 6)" }
                [void] [Okno]::SetForegroundWindow([IntPtr] $o.Current.NativeWindowHandle); Start-Sleep 1; Snimka "ochrana-$($kedy -replace '\W')" 800
                Get-Process SystemProperties* | Stop-Process -Force
            }
        }
        Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class Okno { [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr o); }'
        function Sr([string] $m, $arg) { "$m vrátil $((Invoke-CimMethod -Namespace root/default -ClassName SystemRestore -MethodName $m -Arguments $arg -ErrorAction Stop).ReturnValue)" }
        function Body { "body: $((Get-CimInstance -Namespace root/default SystemRestore -ErrorAction Stop | ForEach-Object { "$($_.SequenceNumber) '$($_.Description)' typ $($_.RestorePointType)" }) -join '; '), tieňové kópie $(@(Get-CimInstance Win32_ShadowCopy).Count)" }
        $bod = @{ Description = 'ZoraPokus'; RestorePointType = [uint32] 12; EventType = [uint32] 100 }
        Skus 'NAPÁJANIE (správca)' { Napajanie }
        OknoOchrany 'vypnutá'
        Skus 'OCHRANA vypnutá: bod' { Sr CreateRestorePoint $bod; Body }
        Skus 'BEŽNÉ KONTO, ochrana vypnutá' { Bezne }
        Skus 'OCHRANA: zapnúť, vypnúť, zapnúť (ešte bez bodov)' { foreach ($m in 'Enable', 'Disable', 'Enable') { Sr $m @{ Drive = 'C:\' }; Start-Sleep 3; Vypis $sr | Where-Object { $_ -match 'RPSession|Clients|DisableSR' } } }
        OknoOchrany 'zapnutá'
        Skus 'OCHRANA zapnutá: dva body za sebou' { foreach ($i in 1, 2) { Sr CreateRestorePoint $bod; Start-Sleep 5; Body }; Vypis $sr }
        Skus 'BEŽNÉ KONTO, ochrana zapnutá' { Bezne }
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
            Start-Process "$zlozka\programA.exe"; Start-Sleep 3; "priame spustenie A: $((Get-ChildItem "$zlozka\bezalo").Name)"
            'SessionInfo:'; Get-ChildItem 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo' -Recurse | ForEach-Object { $_.Name -replace '.*SessionInfo' }
            # Obrazovka súkromia po prvom prihlásení drží plochu; zdokumentovaná politika ju vynechá.
            $k = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\OOBE'; if (-not (Test-Path $k)) { $null = New-Item $k -Force }; Set-ItemProperty $k DisablePrivacyExperience 1 -Type DWord
            "procesy: $((Get-Process | Where-Object { $_.SessionId -eq (Get-Process -Id $PID).SessionId } | ForEach-Object Name | Sort-Object -Unique) -join ', ')"
        }
        $caka = 'čaká sa A D E G H J L N; nie B C F I K M O'
        function Cakaj { foreach ($i in 1..12) { Start-Sleep 10; $m = (Get-ChildItem "$zlozka\bezalo").Name -join ' '; if ($i -in 3, 6, 9, 12) { "po $($i * 10) s: $m" } } }
        function Rychlo($hk) { $k = "$hk\Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize"; if (-not (Test-Path $k)) { $null = New-Item $k -Force }; Set-ItemProperty $k StartupDelayInMSec 0 -Type DWord; Set-ItemProperty $k WaitForIdleState 0 -Type DWord }
        Skus "A: nový Prieskumník toho istého konta ($caka)" {
            Rychlo 'HKCU:'; Get-ChildItem "$zlozka\bezalo" | Remove-Item
            Get-Process CloudExperienceHost*, WWAHost, UserOOBEBroker -ErrorAction SilentlyContinue | ForEach-Object { "končím $($_.Name)"; Stop-Process $_ -Force }
            Get-ChildItem 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo' -Recurse | Where-Object PSChildName -eq StartupHasBeenRun | Remove-Item -Recurse
            Start-Sleep 3; Stop-Process -Name explorer -Force; Start-Sleep 5; if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { Start-Process explorer.exe }
            Cakaj; Snimka 'A' 480
            'SessionInfo:'; Get-ChildItem 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo' -Recurse | ForEach-Object { $_.Name -replace '.*SessionInfo' }
        }
        Skus "B: prihlásenie druhého konta cez vzdialenú plochu na ten istý stroj ($caka)" {
            Bezne 'bezne-spustenie'; Get-ChildItem "$zlozka\bezalo" | Remove-Item
            Add-LocalGroupMember -SID S-1-5-32-555 -Member zorapokus
            Set-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Terminal Server' fDenyTSConnections 0; Start-Service TermService, iphlpsvc -ErrorAction SilentlyContinue
            $null = netsh interface portproxy add v4tov4 listenport=3390 listenaddress=127.0.0.1 connectport=3389 connectaddress=127.0.0.1
            $k = 'HKCU:\Software\Microsoft\Terminal Server Client'; if (-not (Test-Path $k)) { $null = New-Item $k -Force }; Set-ItemProperty $k AuthenticationLevelOverride 0 -Type DWord
            $null = cmdkey /generic:TERMSRV/127.0.0.1 /user:$($druhe.UserName) /pass:$($druhe.GetNetworkCredential().Password)
            Start-Process mstsc.exe '/v:127.0.0.1:3390 /w:1024 /h:768'
            foreach ($i in 1..4) { Start-Sleep 12
                "relácie: $((query session 2>&1 | ForEach-Object { ($_ -replace '\s+', ' ').Trim() }) -join ' ¦ ')"
                $okna = $koren.FindAll($deti, $vsetko) | Where-Object { $_.Current.ClassName -match '32770|TscShell|Credential' -or $_.Current.Name -match 'Remote Desktop' }; foreach ($w in $okna) { "  okno '$($w.Current.Name)' $($w.Current.ClassName): $(Texty $w 20)"; $b = $w.FindAll($vsade, (Pod $Aut::ControlTypeProperty ([Windows.Automation.ControlType]::Button))) | Where-Object { $_.Current.Name -match '^(Yes|Connect|OK)$' } | Select-Object -First 1; if ($b) { "  tlačidlo $($b.Current.Name)"; try { $b.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() } catch { "  $_" } } } }
            Snimka 'B1' 560; Cakaj; Snimka 'B2' 480
            "relácie: $((query session 2>&1 | ForEach-Object { ($_ -replace '\s+', ' ').Trim() }) -join ' ¦ ')"
            "procesy druhého konta: $((Get-CimInstance Win32_Process -Filter "Name='explorer.exe' OR Name='userinit.exe'" | ForEach-Object { "$($_.Name) relácia $($_.SessionId)" }) -join ', ')"
            $null = cmdkey /delete:TERMSRV/127.0.0.1
        }
    }
    'pozadie' {
        $ba = 'HKCU\Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications'
        [string[]] $siroko = 'HKCU', 'HKLM\SYSTEM\CurrentControlSet\Services\bam', 'HKLM\SYSTEM\CurrentControlSet\Control\Power', 'HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\BackgroundModel', 'HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\BackgroundModel'
        $cb = [Windows.Automation.ControlType]::ComboBox; $sel = [Windows.Automation.SelectionItemPattern]::Pattern; $exp = [Windows.Automation.ExpandCollapsePattern]::Pattern
        function Vyber($okno) { $okno.FindAll($vsade, (Pod $Aut::ControlTypeProperty $cb)) | Where-Object { "$($_.Current.Name) $($_.Current.AutomationId)" -match 'background' } | Select-Object -First 1 }
        function Polozky($c) { $c.GetCurrentPattern($exp).Expand(); Start-Sleep 1; $c.FindAll($vsade, (Pod $Aut::ControlTypeProperty ([Windows.Automation.ControlType]::ListItem))) }
        function Vybrane($c) { try { ($c.GetCurrentPattern([Windows.Automation.SelectionPattern]::Pattern).Current.GetSelection() | ForEach-Object { $_.Current.Name }) -join ',' } catch { "($_)" } }
        $inv = [Windows.Automation.InvokePattern]::Pattern; $druhy = [Windows.Automation.ControlType]
        function Klik($e) { if ($e.GetCurrentPropertyValue($Aut::IsInvokePatternAvailableProperty)) { $e.GetCurrentPattern($inv).Invoke() } elseif ($e.GetCurrentPropertyValue($Aut::IsExpandCollapsePatternAvailableProperty)) { $e.GetCurrentPattern($exp).Expand() } }
        # Zoznam aplikácií > hľadať > Ďalšie možnosti > Rozšírené možnosti.
        function Strana([string] $meno, [switch] $podrobne) {
            ZavriNastavenia; $o = Nastavenia 'appsfeatures' 5
            $polia = $o.FindAll($vsade, (Pod $Aut::ControlTypeProperty $druhy::Edit)); if ($podrobne) { P "polia: $(($polia | ForEach-Object { "'$($_.Current.Name)' <$($_.Current.AutomationId)>" }) -join ', ')" }
            $pole = $polia | Where-Object { $_.Current.Name -notmatch 'Find a setting' } | Select-Object -Last 1
            $pole.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($meno); Start-Sleep 3
            if ($podrobne) { P "po hľadaní: $(Texty $o 70)" }
            $viac = $o.FindAll($vsade, (Pod $Aut::ControlTypeProperty $druhy::Button)) | Where-Object { $_.Current.Name -match 'More options' } | Select-Object -First 1
            if (-not $viac) { P "$meno`: chýba More options"; return }
            Klik $viac; Start-Sleep 2
            $ponuka = $o.FindAll($vsade, (Pod $Aut::NameProperty 'Advanced options')) | Select-Object -First 1; if (-not $ponuka) { $ponuka = $koren.FindFirst($vsade, (Pod $Aut::NameProperty 'Advanced options')) }
            if ($podrobne) { P "ponuka: $((@($o.FindAll($vsade, (Pod $Aut::ControlTypeProperty $druhy::MenuItem))) | ForEach-Object { $_.Current.Name }) -join ', ')" }
            if (-not $ponuka) { P "$meno`: bez Advanced options"; return }
            Klik $ponuka; Start-Sleep 4; if ($podrobne) { P "strana: $(Texty $o 90)"; P "výbery: $(($o.FindAll($vsade, (Pod $Aut::ControlTypeProperty $cb)) | ForEach-Object { "'$($_.Current.Name)' <$($_.Current.AutomationId)>" }) -join ', ')" }
            $o
        }
        Skus 'BackgroundAccessApplications na začiatku' { Vypis $ba }
        $appky = Ps5 'Get-StartApps | Where-Object AppID -Match "^[^\\ ]+_[a-z0-9]{13}!" | ForEach-Object { "$($_.AppID)`t$($_.Name)" }'
        P "aplikácie: $($appky -replace "`t", ' = ' -join '; ')"
        $maju = @()
        $mena = [ordered]@{ 'Weather' = 'Microsoft.BingWeather'; 'Get Help' = 'Microsoft.GetHelp'; 'Feedback Hub' = 'Microsoft.WindowsFeedbackHub'; 'Media Player' = 'Microsoft.ZuneMusic'; 'Microsoft To Do' = 'Microsoft.Todos'; 'Phone Link' = 'Microsoft.YourPhone'; 'Solitaire' = 'Microsoft.MicrosoftSolitaireCollection'; 'Clipchamp' = 'Clipchamp.Clipchamp'; 'Copilot' = 'Microsoft.MicrosoftOfficeHub'; 'Outlook' = 'Microsoft.OutlookForWindows'; 'Microsoft Teams' = 'MSTeams'; 'News' = 'Microsoft.BingNews'; 'Sticky Notes' = 'Microsoft.MicrosoftStickyNotes'; 'Clock' = 'Microsoft.WindowsAlarms'; 'Game Bar' = 'Microsoft.XboxGamingOverlay'; 'Calculator' = 'Microsoft.WindowsCalculator' }
        $rody = @{}
        Skus 'ktoré aplikácie majú voľbu' {
            $prva = $true
            foreach ($m in $mena.Keys) {
                $rod = "$($mena[$m])_$(if ($m -eq 'Clipchamp') { 'yxz26nhyzhsrt' } else { '8wekyb3d8bbwe' })"; $rody[$m] = $rod
                try { $o = Strana $m -podrobne:$prva; if ($prva) { Snimka 'aplikacia' 560 }; $prva = $false; $c = if ($o) { Vyber $o }; "$m | $rod | $(if ($c) { "voľba: $(Vybrane $c)" } else { 'voľba nie je' })"; if ($c) { $script:maju += $m } } catch { "$m`: $_"; $prva = $false }
            }
        }
        if ($maju.Count) {
            $prva = $maju[0]
            Skus "prepínanie v okne: $prva" {
                $o = Strana $prva; $c = Vyber $o; "prvok <$($c.Current.AutomationId)> '$($c.Current.Name)'"; $n = @(Polozky $c | ForEach-Object { $_.Current.Name }); "voľby: $($n -join ' | ')"; $c.GetCurrentPattern($exp).Collapse()
                foreach ($m in @($n | Where-Object { $_ -match 'Never' }) + @($n | Where-Object { $_ -match 'Power' }) + @($n | Where-Object { $_ -match 'Always' }) + @($n | Where-Object { $_ -match 'Never' })) {
                    $s1 = [Reg]::Snimka($siroko); (Polozky $c | Where-Object { $_.Current.Name -eq $m }).GetCurrentPattern($sel).Select(); Start-Sleep 1; try { $c.GetCurrentPattern($exp).Collapse() } catch {}; Start-Sleep 2
                    "$m (okno: $(Vybrane $c))"; Rozdiel $s1 ([Reg]::Snimka($siroko)); "   celý kľúč:"; Vypis "$ba\$($rody[$prva])"
                }
                $script:nikdy = Get-Item "HKCU:\$($ba.Substring(5))\$($rody[$prva])"
            }
            if ($maju.Count -gt 1) {
                $druha = $maju[1]; $kk = "HKCU:\$($ba.Substring(5))\$($rody[$druha])"
                Skus "vlastný zápis: $druha" {
                    'pred:'; Vypis "$ba\$($rody[$druha])"
                    if (-not (Test-Path $kk)) { $null = New-Item $kk -Force }
                    foreach ($h in $nikdy.GetValueNames()) { Set-ItemProperty $kk $h $nikdy.GetValue($h) -Type $nikdy.GetValueKind($h) }
                    'po:'; Vypis "$ba\$($rody[$druha])"; $o = Strana $druha; "okno ukazuje: $(Vybrane (Vyber $o))"; Snimka 'nikdy'
                    Remove-Item $kk -Recurse; $o = Strana $druha; "po zmazaní kľúča okno ukazuje: $(Vybrane (Vyber $o))"
                    foreach ($h in 'Disabled', 'DisabledByUser') { $null = New-Item $kk -Force; Set-ItemProperty $kk $h 1 -Type DWord; $o = Strana $druha; "iba $h = 1: okno $(Vybrane (Vyber $o))" }
                }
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

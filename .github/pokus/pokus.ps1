# Dočasné pokusy na jednorazovom stroji. Do main nepatrí.
param([string] $Cast, [int] $Od = 0)
$ErrorActionPreference = 'Continue'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$zlozka = 'C:\pokus'
$null = New-Item $zlozka -ItemType Directory -Force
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
    $plan = [Reg]::Plan(); "plán $plan"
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

function Bezne {
    $null = icacls $zlozka /grant '*S-1-5-32-545:(OI)(CI)M'
    Copy-Item $PSCommandPath "$zlozka\pokus.ps1" -Force
    $z = [char[]](48..57 + 65..90 + 97..122); $tajne = (-join (1..14 | ForEach-Object { $z[[Security.Cryptography.RandomNumberGenerator]::GetInt32($z.Count)] })) + 'a1A'
    $s = ConvertTo-SecureString $tajne -AsPlainText -Force; $null = New-LocalUser zorapokus -Password $s; Add-LocalGroupMember -SID S-1-5-32-545 -Member zorapokus -ErrorAction SilentlyContinue
    $ps = "$env:windir\System32\WindowsPowerShell\v1.0\powershell.exe"
    $null = Start-Process $ps "-NoProfile -ExecutionPolicy Bypass -File $zlozka\pokus.ps1 -Cast bezne" -Credential ([pscredential]::new("$env:COMPUTERNAME\zorapokus", $s)) -WorkingDirectory $zlozka -LoadUserProfile -PassThru
    foreach ($i in 1..120) { if (Test-Path "$zlozka\bezne-hotovo.txt") { break }; Start-Sleep 1 }
    P (Get-Content "$zlozka\vystup-bezne.txt" -Encoding utf8)
}

switch ($Cast) {
    'udaje' {
        Smb; Obnova 'pred'
        Skus 'OCHRANA: okno pred' { $p = Start-Process SystemPropertiesProtection.exe -PassThru; Start-Sleep 6; $o = $koren.FindAll($deti, (Pod $Aut::ClassNameProperty '#32770')) | Select-Object -First 1; Texty $o 60; Get-Process SystemProperties* | Stop-Process -Force }
        Skus 'NAPÁJANIE: powercfg /a, /l' { powercfg /a; powercfg /l }
        Skus 'NAPÁJANIE: podskupiny' { powercfg /qh SCHEME_CURRENT | Select-String 'Subgroup GUID' | ForEach-Object { $_.Line.Trim() } }
        Skus 'NAPÁJANIE: Wi-Fi, PCIe, USB' { foreach ($n in 'Wi-Fi', 'PCIe', 'USB') { "-- $n"; powercfg /qh SCHEME_CURRENT $nastavenia[$n][0] } }
        Skus 'NAPÁJANIE: zápis' { Napajanie }
        $sm = 'HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Power', 'HKLM\SYSTEM\CurrentControlSet\Control\Power'
        function OknoTlacidiel([string] $kedy) {
            Skus "RÝCHLE SPUSTENIE: okno ($kedy)" {
                Vypis $sm[0]; "HibernateEnabled = $((Get-ItemProperty HKLM:\SYSTEM\CurrentControlSet\Control\Power).HibernateEnabled), hiberfil.sys $(Test-Path C:\hiberfil.sys -ErrorAction SilentlyContinue)"
                Start-Process control.exe '/name Microsoft.PowerOptions /page pageGlobalSettings'; Start-Sleep 8
                $o = $koren.FindAll($deti, (Pod $Aut::ClassNameProperty 'CabinetWClass')) | Where-Object { $_.Current.Name -match 'System Settings|Power|Control' } | Select-Object -First 1
                "okno: $($o.Current.Name)"; Texty $o 90; Snimka "tlacidla-$($kedy -replace '\W')"
                $o.FindAll($vsade, $vsetko) | Where-Object { $_.Current.ControlType.ProgrammaticName -match 'CheckBox|Button|Hyperlink' } | ForEach-Object { "   $($_.Current.ControlType.ProgrammaticName) '$($_.Current.Name)' <$($_.Current.AutomationId)> povolené $($_.Current.IsEnabled)" }
                try { $o.GetCurrentPattern([Windows.Automation.WindowPattern]::Pattern).Close() } catch {}
            }
        }
        OknoTlacidiel 'pred'
        Skus 'HIBERNÁCIA: zapnutie' { $a = [Reg]::Snimka($sm); powercfg /h on 2>&1; "kód $LASTEXITCODE"; Rozdiel $a ([Reg]::Snimka($sm)); powercfg /a }
        if (((powercfg /a) -join "`n") -match '(?s)are available.*Hibernate.*not available') { OknoTlacidiel 'po zapnutí hibernácie' }
        Skus 'BEŽNÉ KONTO' { Bezne }
        Skus 'OCHRANA: zapnutie' { $w = [Reg]::Snimka('HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion'); $r = Invoke-CimMethod -Namespace root/default -ClassName SystemRestore -MethodName Enable -Arguments @{ Drive = 'C:\' } -ErrorAction Stop; "Enable vrátil $($r.ReturnValue)"; Start-Sleep 3; Rozdiel $w ([Reg]::Snimka('HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion')) }
        Obnova 'po zapnutí'
        Skus 'OCHRANA: okno po' { $p = Start-Process SystemPropertiesProtection.exe -PassThru; Start-Sleep 6; $o = $koren.FindAll($deti, (Pod $Aut::ClassNameProperty '#32770')) | Select-Object -First 1; Texty $o 60; Get-Process SystemProperties* | Stop-Process -Force }
        Remove-Item "$zlozka\bezne-hotovo.txt", "$zlozka\vystup-bezne.txt" -ErrorAction SilentlyContinue
        Remove-LocalUser zorapokus -ErrorAction SilentlyContinue
        Skus 'BEŽNÉ KONTO po zapnutí ochrany' { Bezne }
        Skus 'BALÍKY konta: rodinné meno | názov v Štarte' {
            $start = Ps5 'Get-StartApps | ForEach-Object { "$($_.AppID)`t$($_.Name)" }'
            Ps5 'Get-AppxPackage | Where-Object { -not $_.IsFramework } | ForEach-Object { "$($_.PackageFamilyName)`t$($_.SignatureKind)" }' | Sort-Object -Unique | ForEach-Object { $f, $d = $_ -split "`t"; "$f | $d | $((($start | Where-Object { $_.StartsWith("$f!") } | ForEach-Object { ($_ -split "`t")[1] }) -join ', '))" }
        }
        Skus 'BALÍKY pripravené pre nové kontá' { (Ps5 'Get-AppxProvisionedPackage -Online | ForEach-Object DisplayName') -join ', ' }
    }
    'spustenie' {
        Skus 'príprava' {
            $null = New-Item "$zlozka\bezalo" -ItemType Directory -Force
            @'
foreach ($p in 'ABCDEFGHIJKLMNO'.ToCharArray()) {
  Add-Type -OutputAssembly "C:\pokus\program$p.exe" -OutputType WindowsApplication -TypeDefinition ('using System.Reflection; [assembly: AssemblyTitle("ZoraPokus#")] [assembly: AssemblyProduct("ZoraPokus#")] public class P# { static void Main() { System.IO.File.WriteAllText(@"C:\pokus\bezalo\#", "x"); } }'.Replace('#', "$p"))
}
'@ | Set-Content "$zlozka\zostav.ps1"
            powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$zlozka\zostav.ps1" 2>&1; "programov $(@(Get-ChildItem $zlozka\program*.exe).Count)"
            Vypis "HKCU\$run", "HKLM\$run", 'HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run', "HKCU\$sch", "HKLM\$sch"
            foreach ($p in 'ABCDEFG'.ToCharArray()) { Set-ItemProperty "HKCU:\$run" "Polozka$p" "`"C:\pokus\program$p.exe`"" }
            foreach ($p in 'H', 'I') { Set-ItemProperty "HKLM:\$run" "Polozka$p" "`"C:\pokus\program$p.exe`"" }
            $w = 'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run'; if (-not (Test-Path $w)) { $null = New-Item $w -Force }
            foreach ($p in 'J', 'K') { Set-ItemProperty $w "Polozka$p" "`"C:\pokus\program$p.exe`"" }
            $sh = New-Object -ComObject WScript.Shell
            foreach ($x in @('L', 'Startup'), @('M', 'Startup'), @('N', 'CommonStartup'), @('O', 'CommonStartup')) { $d = [Environment]::GetFolderPath($x[1]); $null = New-Item $d -ItemType Directory -Force; $l = $sh.CreateShortcut("$d\Odkaz$($x[0]).lnk"); $l.TargetPath = "C:\pokus\program$($x[0]).exe"; $l.Save() }
        }
        $vetvy = "HKCU\$sch", "HKLM\$sch", $sclas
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
        Skus 'vlastný zápis' {
            foreach ($h in 'HKCU', 'HKLM') { foreach ($k in 'Run', 'Run32', 'StartupFolder') { if (-not (Test-Path "$h`:\$sch\$k")) { "kľúč $h $k chýbal"; $null = New-Item "$h`:\$sch\$k" -Force } } }
            $cas = [BitConverter]::GetBytes([DateTime]::UtcNow.ToFileTimeUtc())
            function Z($kde, $n, [byte[]] $b) { Set-ItemProperty $kde $n $b -Type Binary }
            Z "HKCU:\$sch\Run" PolozkaB ([byte[]] (3, 0, 0, 0) + $cas); Z "HKCU:\$sch\Run" PolozkaC (Bajty 3); Z "HKCU:\$sch\Run" PolozkaD (Bajty 2)
            Z "HKCU:\$sch\Run" PolozkaF (Bajty 7); Z "HKCU:\$sch\Run" PolozkaG (Bajty 6)
            Z "HKLM:\$sch\Run" PolozkaI ([byte[]] (3, 0, 0, 0) + $cas); Z "HKLM:\$sch\Run32" PolozkaK ([byte[]] (3, 0, 0, 0) + $cas)
            Z "HKCU:\$sch\StartupFolder" 'OdkazM.lnk' ([byte[]] (3, 0, 0, 0) + $cas); Z "HKLM:\$sch\StartupFolder" 'OdkazO.lnk' ([byte[]] (3, 0, 0, 0) + $cas)
            Vypis "HKCU\$sch", "HKLM\$sch"
        }
        Skus 'Nastavenia po vlastnom zápise (čaká sa vypnuté B C F I K M O; E nemá hodnotu)' { $script:o = Nastavenia 'startupapps' 10; Stavy $o }
        ZavriNastavenia
        Skus 'Správca úloh po vlastnom zápise' {
            Start-Process taskmgr.exe '/7 /startup'; Start-Sleep 12
            $t = $koren.FindAll($deti, $vsetko) | Where-Object { $_.Current.ClassName -match 'TaskManager' -or $_.Current.Name -eq 'Task Manager' } | Select-Object -First 1
            "okno $($t.Current.Name) $($t.Current.ClassName)"; $t.FindAll($vsade, (Pod $Aut::ControlTypeProperty ([Windows.Automation.ControlType]::DataItem))) | ForEach-Object { "  $($_.Current.Name): $(Texty $_ 12)" }
            Texty $t 150; Snimka 'spravca'; Stop-Process -Name Taskmgr -Force -ErrorAction SilentlyContinue
        }
        function Prihlasenie([string] $kedy) {
            Skus "nové spustenie položiek Prieskumníkom ($kedy)" {
                Get-ChildItem "$zlozka\bezalo" | Remove-Item
                $rel = (Get-Process -Id $PID).SessionId; $k = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\$rel"
                "relácia $rel, StartupHasBeenRun je $(Test-Path "$k\StartupHasBeenRun"), Prieskumník $((Get-Process explorer -ErrorAction SilentlyContinue).Count)"
                Remove-Item "$k\StartupHasBeenRun" -Recurse -Force -ErrorAction SilentlyContinue
                Stop-Process -Name explorer -Force -ErrorAction SilentlyContinue; Start-Sleep 5
                if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { Start-Process explorer.exe; 'Prieskumník som spustil sám' }
                foreach ($i in 1..9) { Start-Sleep 10; if ($i -in 3, 6, 9) { "po $($i * 10) s bežali: $((Get-ChildItem "$zlozka\bezalo").Name -join ' ')" } }
                "kľúč znova je $(Test-Path "$k\StartupHasBeenRun")"
            }
        }
        Prihlasenie 'čaká sa D E G H J N; nie A B C F I K L M O'
        Skus 'opačný zápis: B zmazať, C I K O = 02, D = 03, M zmazať' {
            Remove-ItemProperty "HKCU:\$sch\Run" PolozkaB; Remove-ItemProperty "HKCU:\$sch\StartupFolder" OdkazM.lnk
            Set-ItemProperty "HKCU:\$sch\Run" PolozkaC (Bajty 2); Set-ItemProperty "HKLM:\$sch\Run" PolozkaI (Bajty 2); Set-ItemProperty "HKLM:\$sch\Run32" PolozkaK (Bajty 2); Set-ItemProperty "HKLM:\$sch\StartupFolder" OdkazO.lnk (Bajty 2); Set-ItemProperty "HKCU:\$sch\Run" PolozkaD (Bajty 3)
            Vypis "HKCU\$sch", "HKLM\$sch"
        }
        Prihlasenie 'čaká sa B C E G H I J K M N O; nie A D F L'
    }
    'pozadie' {
        $ba = 'HKCU\Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications'
        $siroko = 'HKCU', 'HKLM\SYSTEM\CurrentControlSet\Services\bam', 'HKLM\SYSTEM\CurrentControlSet\Control\Power', 'HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\BackgroundModel', 'HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\BackgroundModel'
        $cb = [Windows.Automation.ControlType]::ComboBox; $sel = [Windows.Automation.SelectionItemPattern]::Pattern; $exp = [Windows.Automation.ExpandCollapsePattern]::Pattern
        function Vyber($okno) { $okno.FindAll($vsade, (Pod $Aut::ControlTypeProperty $cb)) | Where-Object { "$($_.Current.Name) $($_.Current.AutomationId)" -match 'background' } | Select-Object -First 1 }
        function Polozky($c) { $c.GetCurrentPattern($exp).Expand(); Start-Sleep 1; $c.FindAll($vsade, (Pod $Aut::ControlTypeProperty ([Windows.Automation.ControlType]::ListItem))) }
        function Vybrane($c) { try { ($c.GetCurrentPattern([Windows.Automation.SelectionPattern]::Pattern).Current.GetSelection() | ForEach-Object { $_.Current.Name }) -join ',' } catch { "($_)" } }
        function Strana([string] $rod) { ZavriNastavenia; Nastavenia "appsfeatures-app?$rod" 6 }
        Skus 'BackgroundAccessApplications na začiatku' { Vypis $ba }
        $appky = Ps5 'Get-StartApps | Where-Object AppID -Match "^[^\\ ]+_[a-z0-9]{13}!" | ForEach-Object { "$($_.AppID)`t$($_.Name)" }'
        P "aplikácie: $($appky -replace "`t", ' = ' -join '; ')"
        $maju = @()
        Skus 'ktoré aplikácie majú voľbu' {
            $prva = $true
            foreach ($a in $appky | Select-Object -First 30) {
                $id, $meno = $a -split "`t"; $rod = ($id -split '!')[0]
                if ($prva) { foreach ($tvar in $rod, $id, "PackageFamilyName=$rod") { $o = Strana $tvar; "tvar $tvar`: $(Texty $o 60)" }; Snimka 'aplikacia'; $prva = $false }
                $o = Strana $rod; $c = Vyber $o
                "$meno | $rod | voľba $(if ($c) { Vybrane $c } else { 'nie je' })"; if ($c) { $script:maju += $rod }
            }
        }
        if ($maju.Count) {
            $prva = $maju[0]
            Skus "prepínanie v okne: $prva" {
                $o = Strana $prva; $c = Vyber $o; "prvok <$($c.Current.AutomationId)> '$($c.Current.Name)'"; $n = @(Polozky $c | ForEach-Object { $_.Current.Name }); "voľby: $($n -join ' | ')"; $c.GetCurrentPattern($exp).Collapse()
                foreach ($m in @($n | Where-Object { $_ -match 'Never' }) + @($n | Where-Object { $_ -match 'Power' }) + @($n | Where-Object { $_ -match 'Always' }) + @($n | Where-Object { $_ -match 'Never' })) {
                    $s1 = [Reg]::Snimka($siroko); (Polozky $c | Where-Object { $_.Current.Name -eq $m }).GetCurrentPattern($sel).Select(); Start-Sleep 1; try { $c.GetCurrentPattern($exp).Collapse() } catch {}; Start-Sleep 2
                    "$m (okno: $(Vybrane $c))"; Rozdiel $s1 ([Reg]::Snimka($siroko)); "   celý kľúč:"; Vypis "$ba\$prva"
                }
                $script:nikdy = Get-Item "HKCU:\$($ba.Substring(5))\$prva"
            }
            if ($maju.Count -gt 1) {
                $druha = $maju[1]; $kk = "HKCU:\$($ba.Substring(5))\$druha"
                Skus "vlastný zápis: $druha" {
                    'pred:'; Vypis "$ba\$druha"
                    if (-not (Test-Path $kk)) { $null = New-Item $kk -Force }
                    foreach ($h in $nikdy.GetValueNames()) { Set-ItemProperty $kk $h $nikdy.GetValue($h) -Type $nikdy.GetValueKind($h) }
                    'po:'; Vypis "$ba\$druha"; $o = Strana $druha; "okno ukazuje: $(Vybrane (Vyber $o))"; Snimka 'nikdy'
                    Remove-Item $kk -Recurse; $o = Strana $druha; "po zmazaní kľúča okno ukazuje: $(Vybrane (Vyber $o))"
                    foreach ($h in 'Disabled', 'DisabledByUser') { $null = New-Item $kk -Force; Set-ItemProperty $kk $h 1 -Type DWord; $o = Strana $druha; "iba $h = 1: okno $(Vybrane (Vyber $o))" }
                }
            }
        }
    }
    'edge' {
        $edge = 'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'; $r3 = "HKCU\$run", "HKLM\$run", 'HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run', "HKCU\$sch", "HKLM\$sch"
        Skus 'položky na stroji' { "Edge $((Get-Item $edge).VersionInfo.ProductVersion)"; Vypis $r3; 'priečinky:'; foreach ($d in 'Startup', 'CommonStartup') { "$d`: $((Get-ChildItem ([Environment]::GetFolderPath($d)) -Force -ErrorAction SilentlyContinue).Name -join ', ')" }
            Get-ScheduledTask | Where-Object { "$($_.TaskName)$($_.TaskPath)" -match 'Edge|OneDrive' } | ForEach-Object { "úloha $($_.TaskName) $($_.State): $(($_.Triggers | ForEach-Object { $_.CimClass.CimClassName }) -join ',') -> $($_.Actions.Execute) $($_.Actions.Arguments)" }
            Get-Service *edge*, *onedrive* | ForEach-Object { "služba $($_.Name) $($_.StartType) $($_.Status)" }
            'inštalátor OneDrive: ' + (@('C:\Windows\System32\OneDriveSetup.exe', 'C:\Program Files\Microsoft OneDrive\OneDrive.exe') | Where-Object { Test-Path $_ }) }
        Skus 'Run v predvolenom profile' { reg load HKU\ZoraPredvoleny C:\Users\Default\NTUSER.DAT 2>&1; reg query 'HKU\ZoraPredvoleny\Software\Microsoft\Windows\CurrentVersion\Run' 2>&1; reg query 'HKU\ZoraPredvoleny\Software\Microsoft\Windows\CurrentVersion\RunOnce' 2>&1; reg unload HKU\ZoraPredvoleny 2>&1 }
        Skus 'sledovanie zápisov do Run' {
            auditpol /set /subcategory:'{0CCE921E-69AE-11D9-BED3-505054503030}' /success:enable
            foreach ($k in "HKCU:\$run", "HKCU:\$sch\Run") { if (-not (Test-Path $k)) { $null = New-Item $k -Force }; $x = Get-Acl $k -Audit; $x.AddAuditRule([Security.AccessControl.RegistryAuditRule]::new([Security.Principal.SecurityIdentifier]::new('S-1-1-0'), 'SetValue,Delete', 'ContainerInherit', 'None', 'Success')); Set-Acl $k $x }
        }
        function Kto { Get-WinEvent -FilterHashtable @{ LogName = 'Security'; Id = 4657; StartTime = $script:odkedy } -ErrorAction SilentlyContinue | ForEach-Object { $d = ([xml] $_.ToXml()).Event.EventData.Data; $h = @{}; $d | ForEach-Object { $h[$_.Name] = $_.'#text' }; "   zapísal $($h.ProcessName): $($h.ObjectName -replace '.*CurrentVersion') [$($h.ObjectValueName)] $($h.OperationType) $($h.NewValue)" } | Select-Object -Unique -First 12 }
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
        Skus 'nastavenia Edge v profile' { $l = "$env:LOCALAPPDATA\Microsoft\Edge\User Data\Local State"; $j = Get-Content $l -Raw | ConvertFrom-Json; "startup_boost: $($j.startup_boost | ConvertTo-Json -Compress -Depth 4); background_mode: $($j.background_mode | ConvertTo-Json -Compress)" }
    }
}
exit 0

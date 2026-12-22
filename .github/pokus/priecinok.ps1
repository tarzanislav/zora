. $PSScriptRoot/spolocne.ps1
Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class Strom {
    delegate bool Kazde(IntPtr okno, IntPtr nic);
    [DllImport("user32.dll")] static extern bool EnumWindows(Kazde k, IntPtr n);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr o, Kazde k, IntPtr n);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr o, out int p);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr o);
    [DllImport("user32.dll")] public static extern int GetDlgCtrlID(IntPtr o);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr o, StringBuilder t, int d);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr o, StringBuilder t, int d);
    [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr o, uint s, IntPtr a, IntPtr b);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr o, uint s, IntPtr a, IntPtr b);
    [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr o);
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint r, bool d, int p);
    [DllImport("kernel32.dll")] static extern IntPtr VirtualAllocEx(IntPtr p, IntPtr k, IntPtr d, uint a, uint r);
    [DllImport("kernel32.dll")] static extern bool WriteProcessMemory(IntPtr p, IntPtr k, byte[] c, IntPtr d, IntPtr n);
    [DllImport("kernel32.dll")] static extern bool ReadProcessMemory(IntPtr p, IntPtr k, byte[] c, IntPtr d, IntPtr n);
    static string D(IntPtr o) { var t = new StringBuilder(256); GetClassNameW(o, t, 256); return t.ToString(); }
    public static string T(IntPtr o) { var t = new StringBuilder(256); GetWindowTextW(o, t, 256); return t.ToString(); }
    public static IntPtr Dialog() { var v = IntPtr.Zero; EnumWindows((o, n) => { if (IsWindowVisible(o) && D(o) == "#32770") { bool ma = false; EnumChildWindows(o, (x, y) => { if (D(x) == "SysTabControl32") ma = true; return true; }, IntPtr.Zero); if (ma) { v = o; return false; } } return true; }, IntPtr.Zero); return v; }
    public static IntPtr Dieta(IntPtr okno, string druh, int cislo) { var v = IntPtr.Zero; EnumChildWindows(okno, (o, n) => { if (D(o) == druh && (cislo < 0 || GetDlgCtrlID(o) == cislo)) { v = o; return false; } return true; }, IntPtr.Zero); return v; }
    static IntPtr pr, pam;
    public static string Polozka(IntPtr strom, IntPtr h) {
        if (pr == IntPtr.Zero) { int c; GetWindowThreadProcessId(strom, out c); pr = OpenProcess(0x38, false, c); pam = VirtualAllocEx(pr, IntPtr.Zero, (IntPtr)4096, 0x3000, 4); }
        var p = new byte[64]; BitConverter.GetBytes(0x1B).CopyTo(p, 0); BitConverter.GetBytes((long)h).CopyTo(p, 8); BitConverter.GetBytes(0xF000).CopyTo(p, 20); BitConverter.GetBytes((long)pam + 1024).CopyTo(p, 24); BitConverter.GetBytes(500).CopyTo(p, 32);
        WriteProcessMemory(pr, pam, p, (IntPtr)64, IntPtr.Zero); SendMessageW(strom, 0x113E, IntPtr.Zero, pam);
        var t = new byte[1000]; ReadProcessMemory(pr, pam + 1024, t, (IntPtr)1000, IntPtr.Zero); ReadProcessMemory(pr, pam, p, (IntPtr)64, IntPtr.Zero);
        return Encoding.Unicode.GetString(t).Split('\0')[0] + " <obrazok " + BitConverter.ToInt32(p, 36) + ">";
    }
    public static List<IntPtr> Vsetky(IntPtr strom, IntPtr od, uint ako) { var v = new List<IntPtr>(); for (var h = SendMessageW(strom, 0x110A, (IntPtr)ako, od); h != IntPtr.Zero; h = SendMessageW(strom, 0x110A, (IntPtr)1, h)) { v.Add(h); v.AddRange(Vsetky(strom, h, 4)); } return v; }
}
'@
"== pred otvorenim"; $prazdne = [Reg]::Snimka()
Get-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced | Select-Object * -ExcludeProperty PS* | ConvertTo-Json -Compress
$r = Start-Process "$env:windir\System32\rundll32.exe" 'shell32.dll,Options_RunDLL 7' -PassThru
Start-Sleep 8
$d = [Strom]::Dialog(); "okno $d <$([Strom]::T($d))>"
$strom = [Strom]::Dieta($d, 'SysTreeView32', -1)
if ($strom -eq [IntPtr]::Zero) { $karty = [Strom]::Dieta($d, 'SysTabControl32', -1); $null = [Strom]::SendMessageW($d, 0x465, [IntPtr] 1, [IntPtr]::Zero); Start-Sleep 2; $strom = [Strom]::Dieta($d, 'SysTreeView32', -1) }
"strom $strom"; Snimka 'priecinok'
Rozdiel $prazdne
$pouzit = [Strom]::Dieta($d, 'Button', 12321)
function Prepni($h) {
    $null = [Strom]::SendMessageW($strom, 0x110B, [IntPtr] 9, $h); Start-Sleep -Milliseconds 200
    $null = [Strom]::PostMessageW($strom, 0x100, [IntPtr] 32, [IntPtr] 1); $null = [Strom]::PostMessageW($strom, 0x101, [IntPtr] 32, [IntPtr] 1); Start-Sleep -Milliseconds 600
    $z = [Strom]::IsWindowEnabled($pouzit)
    $null = [Strom]::PostMessageW($pouzit, 0xF5, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep 2
    if ([Strom]::IsWindowEnabled($pouzit)) { $null = [Strom]::SendMessageW($d, 0x471, [IntPtr] 4, [IntPtr]::Zero); Start-Sleep 2 }
    "      pouzit islo stlacit: $z"
}
$polozky = [Strom]::Vsetky($strom, [IntPtr]::Zero, 0)
"poloziek $($polozky.Count)"; $polozky | ForEach-Object { "   $([Strom]::Polozka($strom, $_))" }
foreach ($h in $polozky | Select-Object -Skip 13) {
    foreach ($k in 1..2) { $a = [Reg]::Snimka(); $pred = [Strom]::Polozka($strom, $h); $x = Prepni $h; "   POLOZKA $pred -> $([Strom]::Polozka($strom, $h))"; $x; Rozdiel $a }
}
Stop-Process -Id $r.Id -Force -ErrorAction SilentlyContinue
"== po vsetkom"; Rozdiel $prazdne

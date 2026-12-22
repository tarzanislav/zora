$ErrorActionPreference = 'Continue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.Text; using Microsoft.Win32; using System.Runtime.InteropServices;
public static class Reg {
    static readonly string[] Preskoc = { @"Software\Classes", "UserAssist", "FeatureUsage", "RecentDocs", @"\BagMRU", @"\Bags", "SessionInfo", "ActivityDataModel", @"\Notifications\Data", "MuiCache", "TypedPaths", "RunMRU", "StreamMRU", "CloudStore" };
    static void Zober(RegistryKey k, string cesta, Dictionary<string,string> von) {
        foreach (var p in Preskoc) if (cesta.IndexOf(p, StringComparison.OrdinalIgnoreCase) >= 0) return;
        foreach (var h in k.GetValueNames()) {
            try { var d = k.GetValue(h, null, RegistryValueOptions.DoNotExpandEnvironmentNames); var druh = k.GetValueKind(h);
                string t = d is byte[] ? BitConverter.ToString((byte[])d) : d is string[] ? string.Join("|", (string[])d) : Convert.ToString(d);
                von[cesta + " [" + h + "]"] = druh + " " + (t.Length > 160 ? t.Substring(0, 160) + "#" + t.GetHashCode() : t); } catch {}
        }
        foreach (var p in k.GetSubKeyNames()) { try { using (var s = k.OpenSubKey(p)) if (s != null) { von[cesta + "\\" + p] = "kluc"; Zober(s, cesta + "\\" + p, von); } } catch {} }
    }
    public static Dictionary<string,string> Snimka() { var v = new Dictionary<string,string>(); Zober(Registry.CurrentUser, "HKCU", v); return v; }
    public static string[] Rozdiel(Dictionary<string,string> a, Dictionary<string,string> b) {
        var von = new List<string>(); string x;
        foreach (var p in b) if (!a.TryGetValue(p.Key, out x)) von.Add("+ " + p.Key + " = " + p.Value); else if (x != p.Value) von.Add("~ " + p.Key + ": " + x + " -> " + p.Value);
        foreach (var p in a) if (!b.ContainsKey(p.Key)) von.Add("- " + p.Key + " = " + p.Value);
        return von.ToArray();
    }
    [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr x);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr o);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    public static void Klaves(byte k) { keybd_event(k, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(60); keybd_event(k, 0, 2, UIntPtr.Zero); }
}
'@
$Aut = [Windows.Automation.AutomationElement]
$koren = $Aut::RootElement
$vsetko = [Windows.Automation.Condition]::TrueCondition
function Rozdiel($a) {
    $r = [Reg]::Rozdiel($a, [Reg]::Snimka())
    $r | Select-Object -First 25 | ForEach-Object { "      $_" }
    if ($r.Count -gt 25) { "      ... spolu $($r.Count)" }
    if (-not $r) { '      (bez zmeny registra)' }
}
function Snimka([string] $nazov, [int] $sirka = 900) {
    try {
        $o = [Windows.Forms.SystemInformation]::VirtualScreen
        $b = [Drawing.Bitmap]::new($o.Width, $o.Height); $g = [Drawing.Graphics]::FromImage($b)
        $g.CopyFromScreen($o.Location, [Drawing.Point]::Empty, $o.Size)
        $m = [Drawing.Bitmap]::new($b, $sirka, [int]($o.Height * $sirka / $o.Width))
        $s = [IO.MemoryStream]::new()
        $k = [Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object MimeType -eq 'image/jpeg'
        $p = [Drawing.Imaging.EncoderParameters]::new(1); $p.Param[0] = [Drawing.Imaging.EncoderParameter]::new([Drawing.Imaging.Encoder]::Quality, [long] 40)
        $m.Save($s, $k, $p)
        $t = [Convert]::ToBase64String($s.ToArray())
        "SNIMKA-ZACIATOK $nazov"
        for ($i = 0; $i -lt $t.Length; $i += 2000) { 'SNIMKA:' + $t.Substring($i, [Math]::Min(2000, $t.Length - $i)) }
        "SNIMKA-KONIEC $nazov"
    } catch { "snimka $nazov sa nepodarila: $_" }
}
function Nazvy($prvok, [int] $max = 80) {
    if (-not $prvok) { return '(okno nie je)' }
    ($prvok.FindAll([Windows.Automation.TreeScope]::Descendants, $vsetko) | ForEach-Object { $_.Current.Name } | Where-Object { $_ -and $_.Trim() } | Select-Object -Unique -First $max | ForEach-Object { $_.Substring(0, [Math]::Min(70, $_.Length)) }) -join ' | '
}

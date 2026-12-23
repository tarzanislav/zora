// Pomocník dočasnej skúšky: spustí inštalátor tak ako ZORA a odfotí register a súbory.
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using Microsoft.Win32;

namespace Skuska {
public class Vysledok {
    public bool Skoncil; public uint Kod; public double Sekundy; public double SekundyVsetko;
    public string[] Zostali = new string[0]; public bool Ukoncene;
}

public static class Spustac {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct SI { public int cb; public string r; public string desktop; public string title; public int x, y, xs, ys, xc, yc, fill, flags; public short show, r2; public IntPtr r3, i, o, e; }
    [StructLayout(LayoutKind.Sequential)] struct PI { public IntPtr p, t; public int pid, tid; }
    [StructLayout(LayoutKind.Sequential)] struct SA { public int len; public IntPtr sd; public int inherit; }
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool CreateProcessW(string app, StringBuilder line, IntPtr a, IntPtr b, bool inherit, uint flags, IntPtr env, string dir, ref SI si, out PI pi);
    [DllImport("kernel32", SetLastError = true)] static extern IntPtr CreateJobObjectW(IntPtr a, IntPtr n);
    [DllImport("kernel32", SetLastError = true)] static extern bool AssignProcessToJobObject(IntPtr j, IntPtr p);
    [DllImport("kernel32", SetLastError = true)] static extern bool QueryInformationJobObject(IntPtr j, int c, IntPtr b, int l, IntPtr r);
    [DllImport("kernel32")] static extern bool TerminateJobObject(IntPtr j, uint c);
    [DllImport("kernel32")] static extern uint ResumeThread(IntPtr t);
    [DllImport("kernel32")] static extern uint WaitForSingleObject(IntPtr h, uint ms);
    [DllImport("kernel32")] static extern bool GetExitCodeProcess(IntPtr p, out uint c);
    [DllImport("kernel32")] static extern bool CloseHandle(IntPtr h);
    [DllImport("user32", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr CreateDesktopW(string n, IntPtr a, IntPtr b, int f, uint acc, ref SA sa);
    [DllImport("user32")] static extern bool CloseDesktop(IntPtr d);
    [DllImport("advapi32", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool ConvertStringSecurityDescriptorToSecurityDescriptorW(string s, int v, out IntPtr sd, IntPtr l);

    static int[] Pids(IntPtr job) {
        int size = 8 + 8 * 512; IntPtr b = Marshal.AllocHGlobal(size);
        try {
            if (!QueryInformationJobObject(job, 3, b, size, IntPtr.Zero)) return new int[0];
            int n = Marshal.ReadInt32(b, 4); var r = new int[n];
            for (int i = 0; i < n; i++) r[i] = (int)Marshal.ReadInt64(b, 8 + 8 * i);
            return r;
        } finally { Marshal.FreeHGlobal(b); }
    }

    public static Vysledok Spusti(string app, string line, string dir, string[] env, int limitSekund, int dobeh) {
        IntPtr sd; if (!ConvertStringSecurityDescriptorToSecurityDescriptorW("D:P(A;;GA;;;SY)(A;;GA;;;BA)", 1, out sd, IntPtr.Zero)) throw new Win32Exception();
        var sa = new SA { len = Marshal.SizeOf<SA>(), sd = sd };
        string name = "Skuska-" + Guid.NewGuid().ToString("N");
        IntPtr desk = CreateDesktopW(name, IntPtr.Zero, IntPtr.Zero, 0, 0x10000000, ref sa);
        if (desk == IntPtr.Zero) throw new Win32Exception();
        IntPtr job = CreateJobObjectW(IntPtr.Zero, IntPtr.Zero);
        Array.Sort(env, StringComparer.OrdinalIgnoreCase);
        IntPtr block = Marshal.StringToHGlobalUni(string.Join("\0", env) + "\0\0");
        var si = new SI { cb = Marshal.SizeOf<SI>(), desktop = name }; PI pi;
        var r = new Vysledok();
        if (!CreateProcessW(app, new StringBuilder(line, 32768), IntPtr.Zero, IntPtr.Zero, false, 0x4 | 0x400 | 0x08000000 | 0x04000000, block, dir, ref si, out pi)) throw new Win32Exception();
        if (!AssignProcessToJobObject(job, pi.p)) throw new Win32Exception();
        var start = DateTime.UtcNow; ResumeThread(pi.t);
        r.Skoncil = WaitForSingleObject(pi.p, (uint)limitSekund * 1000) == 0;
        r.Sekundy = (DateTime.UtcNow - start).TotalSeconds;
        var names = new List<string>();
        foreach (int pid in Pids(job)) if (pid != pi.pid) try { names.Add(System.Diagnostics.Process.GetProcessById(pid).ProcessName); } catch { }
        r.Zostali = names.ToArray();
        if (r.Skoncil) {
            uint c; GetExitCodeProcess(pi.p, out c); r.Kod = c;
            var end = DateTime.UtcNow.AddSeconds(dobeh);
            while (Pids(job).Length > 0 && DateTime.UtcNow < end) Thread.Sleep(100);
            r.Ukoncene = Pids(job).Length > 0;
        } else r.Ukoncene = true;
        r.SekundyVsetko = (DateTime.UtcNow - start).TotalSeconds;
        if (r.Ukoncene) TerminateJobObject(job, 1);
        CloseHandle(pi.p); CloseHandle(pi.t); CloseHandle(job); CloseDesktop(desk); Marshal.FreeHGlobal(block);
        return r;
    }
}

public static class Foto {
    static string Text(object v, RegistryValueKind k) {
        if (v == null) return "";
        if (v is byte[] b) return "hex(" + b.Length + ")" + Convert.ToHexString(b, 0, Math.Min(b.Length, 24));
        if (v is string[] m) return string.Join("|", m);
        string s = v.ToString().Replace("\r", " ").Replace("\n", " ");
        return s.Length > 1500 ? s.Substring(0, 1500) + "…" : s;
    }
    static void Kluc(RegistryKey k, string path, int depth, HashSet<string> o, Regex no) {
        o.Add(path);
        foreach (string n in k.GetValueNames()) {
            try {
                var kind = k.GetValueKind(n);
                o.Add(path + " [" + n + "] = " + Text(k.GetValue(n, null, RegistryValueOptions.DoNotExpandEnvironmentNames), kind));
            } catch { }
        }
        if (depth == 0) return;
        foreach (string s in k.GetSubKeyNames()) {
            string p = path + "\\" + s;
            if (no.IsMatch(p)) continue;
            try { using (var c = k.OpenSubKey(s)) if (c != null) Kluc(c, p, depth - 1, o, no); } catch { }
        }
    }
    // Koreň: "HKLM\cesta" alebo "HKLM\cesta|hĺbka".
    public static HashSet<string> Register(string[] roots, string except) {
        var o = new HashSet<string>(StringComparer.Ordinal); var no = new Regex(except, RegexOptions.IgnoreCase | RegexOptions.Compiled);
        foreach (string r in roots) {
            var a = r.Split('|'); int d = a.Length > 1 ? int.Parse(a[1]) : 60;
            int i = a[0].IndexOf('\\'); string h = i < 0 ? a[0] : a[0].Substring(0, i), p = i < 0 ? "" : a[0].Substring(i + 1);
            var hive = h == "HKLM" ? RegistryHive.LocalMachine : h == "HKCU" ? RegistryHive.CurrentUser : RegistryHive.Users;
            try { using (var b = RegistryKey.OpenBaseKey(hive, RegistryView.Registry64)) using (var k = p == "" ? b : b.OpenSubKey(p)) if (k != null) Kluc(k, a[0], d, o, no); } catch { }
        }
        return o;
    }
    static void Priecinok(string p, int depth, bool cas, Dictionary<string, string> o, Regex no) {
        IEnumerable<FileSystemInfo> all;
        try { all = new DirectoryInfo(p).EnumerateFileSystemInfos(); } catch { return; }
        try {
            foreach (var f in all) {
                if (no.IsMatch(f.FullName)) continue;
                bool dir = (f.Attributes & FileAttributes.Directory) != 0;
                o[f.FullName + (dir ? "\\" : "")] = dir ? "" : ((FileInfo)f).Length + (cas ? "/" + f.LastWriteTimeUtc.Ticks : "");
                if (dir && depth > 0 && (f.Attributes & FileAttributes.ReparsePoint) == 0) Priecinok(f.FullName, depth - 1, cas, o, no);
            }
        } catch { }
    }
    public static Dictionary<string, string> Subory(string[] roots, string except) {
        var o = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase); var no = new Regex(except, RegexOptions.IgnoreCase | RegexOptions.Compiled);
        foreach (string r in roots) { var a = r.Split('|'); Priecinok(a[0], int.Parse(a[1]), a.Length > 2, o, no); }
        return o;
    }
    // Kto okrem správcov a systému smie v strome zapisovať a komu súbory patria.
    public static string[] Prava(string root) {
        var o = new SortedDictionary<string, int>(); var first = new Dictionary<string, string>();
        var ok = new HashSet<string> { "S-1-5-18", "S-1-5-32-544", "S-1-3-0", "S-1-3-1", "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464" };
        const FileSystemRights w = FileSystemRights.WriteData | FileSystemRights.AppendData | FileSystemRights.Delete | FileSystemRights.DeleteSubdirectoriesAndFiles | FileSystemRights.ChangePermissions | FileSystemRights.TakeOwnership | FileSystemRights.WriteAttributes | FileSystemRights.WriteExtendedAttributes;
        var all = new List<string> { root };
        try { all.AddRange(Directory.EnumerateFileSystemEntries(root, "*", SearchOption.AllDirectories)); } catch { }
        foreach (string p in all) {
            try {
                FileSystemSecurity s = Directory.Exists(p) ? new DirectoryInfo(p).GetAccessControl() : new FileInfo(p).GetAccessControl();
                string own = s.GetOwner(typeof(SecurityIdentifier)).Value;
                Pridaj(o, first, "vlastník " + own, p);
                foreach (FileSystemAccessRule a in s.GetAccessRules(true, true, typeof(SecurityIdentifier))) {
                    string sid = a.IdentityReference.Value;
                    if (a.AccessControlType == AccessControlType.Allow && !ok.Contains(sid) && ((a.FileSystemRights & w) != 0 || ((int)a.FileSystemRights & 0x50000000) != 0))
                        Pridaj(o, first, "ZÁPIS MÁ " + sid + " " + a.FileSystemRights + (a.IsInherited ? " (dedené)" : ""), p);
                }
            } catch (Exception e) { Pridaj(o, first, "nečitateľné " + e.GetType().Name, p); }
        }
        var r = new List<string> { all.Count + " položiek" };
        foreach (var x in o) r.Add(x.Key + ": " + x.Value + "x, prvá " + first[x.Key]);
        return r.ToArray();
    }
    static void Pridaj(SortedDictionary<string, int> o, Dictionary<string, string> f, string k, string p) { int n; o.TryGetValue(k, out n); o[k] = n + 1; if (n == 0) f[k] = p; }
    public static bool Obsahuje(string file, string ascii) {
        byte[] d = File.ReadAllBytes(file);
        return d.AsSpan().IndexOf(Encoding.ASCII.GetBytes(ascii)) >= 0 || d.AsSpan().IndexOf(Encoding.ASCII.GetBytes(ascii.ToLowerInvariant())) >= 0;
    }
    public static string Stroj(string file) {
        using (var f = File.OpenRead(file)) using (var r = new BinaryReader(f)) {
            f.Position = 0x3c; f.Position = r.ReadInt32() + 4; ushort m = r.ReadUInt16();
            return m == 0x8664 ? "x64" : m == 0x14c ? "x86" : m == 0xaa64 ? "arm64" : m.ToString("x");
        }
    }
}

public static class Msi {
    [DllImport("msi", CharSet = CharSet.Unicode)] static extern uint MsiOpenDatabaseW(string p, IntPtr persist, out uint h);
    [DllImport("msi", CharSet = CharSet.Unicode)] static extern uint MsiDatabaseOpenViewW(uint d, string q, out uint v);
    [DllImport("msi")] static extern uint MsiViewExecute(uint v, uint r);
    [DllImport("msi")] static extern uint MsiViewFetch(uint v, out uint r);
    [DllImport("msi", CharSet = CharSet.Unicode)] static extern uint MsiRecordGetStringW(uint r, uint f, StringBuilder b, ref int n);
    [DllImport("msi")] static extern uint MsiCloseHandle(uint h);
    [DllImport("msi", CharSet = CharSet.Unicode)] static extern uint MsiGetSummaryInformationW(uint d, string p, uint n, out uint h);
    [DllImport("msi", CharSet = CharSet.Unicode)] static extern uint MsiSummaryInfoGetPropertyW(uint h, uint id, out uint t, out int i, IntPtr ft, StringBuilder b, ref int n);
    // Riadky tabuľky; prázdne, keď tabuľka nie je.
    public static string[][] Riadky(string file, string sql, int cols) {
        var o = new List<string[]>(); uint d, v, r;
        if (MsiOpenDatabaseW(file, IntPtr.Zero, out d) != 0) throw new Exception("MSI sa nedá otvoriť");
        if (MsiDatabaseOpenViewW(d, sql, out v) == 0) {
            if (MsiViewExecute(v, 0) == 0) while (MsiViewFetch(v, out r) == 0) {
                var a = new string[cols];
                for (uint c = 1; c <= cols; c++) { var b = new StringBuilder(8192); int n = 8191; MsiRecordGetStringW(r, c, b, ref n); a[c - 1] = b.ToString(); }
                o.Add(a); MsiCloseHandle(r);
            }
            MsiCloseHandle(v);
        }
        MsiCloseHandle(d); return o.ToArray();
    }
    public static string Suhrn(string file) {
        uint d, h, t; int i; var s = "";
        if (MsiOpenDatabaseW(file, IntPtr.Zero, out d) != 0) return "?";
        if (MsiGetSummaryInformationW(d, null, 0, out h) == 0) {
            foreach (uint id in new uint[] { 7, 18, 15 }) { var b = new StringBuilder(1024); int n = 1023; MsiSummaryInfoGetPropertyW(h, id, out t, out i, IntPtr.Zero, b, ref n); s += (id == 15 ? "word count " + i : b.ToString()) + "; "; }
            MsiCloseHandle(h);
        }
        MsiCloseHandle(d); return s;
    }
}
}

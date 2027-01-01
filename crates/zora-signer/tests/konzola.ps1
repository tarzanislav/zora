# Napíše heslo zálohy do skutočného okna konzoly a pozrie sa, čo v ňom vidno. Volá to windows.rs.
param([string] $Nastroj, [string] $Kluce, [string] $Kam)
$ErrorActionPreference = 'Stop'

Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Konzola {
    // Jedna udalosť klávesnice (INPUT_RECORD s KEY_EVENT_RECORD).
    [StructLayout(LayoutKind.Explicit, Size = 20, CharSet = CharSet.Unicode)]
    public struct Udalost {
        [FieldOffset(0)] public ushort Druh;
        [FieldOffset(4)] public int Dole;
        [FieldOffset(8)] public ushort Opakovanie;
        [FieldOffset(10)] public ushort Klaves;
        [FieldOffset(12)] public ushort Kod;
        [FieldOffset(14)] public char Znak;
        [FieldOffset(16)] public uint Stav;
    }
    [DllImport("kernel32", SetLastError = true)] public static extern bool FreeConsole();
    [DllImport("kernel32", SetLastError = true)] public static extern bool AttachConsole(uint proces);
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr CreateFileW(string meno, uint pristup, uint zdielanie, IntPtr prava, uint otvorenie, uint priznaky, IntPtr vzor);
    [DllImport("kernel32", SetLastError = true)] static extern bool CloseHandle(IntPtr konzola);
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern bool WriteConsoleInputW(IntPtr konzola, Udalost[] udalosti, uint pocet, out uint zapisane);
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern bool ReadConsoleOutputCharacterW(IntPtr konzola, [Out] char[] text, uint pocet, uint miesto, out uint precitane);

    static IntPtr Otvor(string meno) {
        IntPtr konzola = CreateFileW(meno, 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero);
        if (konzola == new IntPtr(-1)) throw new System.ComponentModel.Win32Exception();
        return konzola;
    }
    public static void Napis(string text) {
        IntPtr vstup = Otvor("CONIN$");
        foreach (char znak in text) {
            var udalosti = new Udalost[2];
            for (int i = 0; i < 2; i++) {
                udalosti[i].Druh = 1; udalosti[i].Dole = 1 - i; udalosti[i].Opakovanie = 1; udalosti[i].Znak = znak;
                udalosti[i].Klaves = (ushort)(znak == '\r' ? 13 : 0);
            }
            uint zapisane;
            if (!WriteConsoleInputW(vstup, udalosti, 2, out zapisane)) throw new System.ComponentModel.Win32Exception();
        }
        CloseHandle(vstup);
    }
    public static string Vidno() {
        IntPtr vystup = Otvor("CONOUT$");
        var text = new char[16000];
        uint precitane;
        bool ok = ReadConsoleOutputCharacterW(vystup, text, (uint)text.Length, 0, out precitane);
        CloseHandle(vystup);
        if (!ok) throw new System.ComponentModel.Win32Exception();
        return new string(text, 0, (int)precitane);
    }
}
'@

function Pockaj([string] $Slovo) {
    for ($i = 0; $i -lt 100; $i++) {
        $vidno = [Konzola]::Vidno()
        if ($vidno.Contains($Slovo)) { return $vidno }
        Start-Sleep -Milliseconds 200
    }
    throw "v okne nie je slovo $Slovo, je tam: $($vidno -replace '\s+', ' ')"
}

$pisane = "Skuska $(Get-Random -Minimum 100000 -Maximum 999999) pismen"
$okno = Start-Process $Nastroj -PassThru -ArgumentList 'zaloha', "`"$Kluce`"", "`"$Kam`""
try {
    $null = [Konzola]::FreeConsole()
    for ($i = 0; -not [Konzola]::AttachConsole($okno.Id); $i++) {
        if ($i -eq 50) { throw 'k oknu nástroja sa nedá pripojiť' }
        Start-Sleep -Milliseconds 100
    }
    $null = Pockaj 'heslo'
    [Konzola]::Napis("$pisane`r")
    $null = Pockaj 'raz: '
    [Konzola]::Napis("$pisane`r")
    $vidno = Pockaj 'zora-kluce-1.zaloha'
    if ($vidno.Contains($pisane) -or $vidno.Contains('Skuska')) { throw 'heslo v okne vidno' }
} finally {
    $null = [Konzola]::FreeConsole()
    if (-not $okno.WaitForExit(10000)) { Stop-Process -Id $okno.Id -Force }
}
"V PORIADKU, v okne bolo: $(($vidno -replace '\s+', ' ').Trim())"

# Pre skryta-cast.ps1: spustí program na ploche relácie $Relacia pod kontom, pod ktorým beží táto
# skúška. Pod SYSTEM je to program so stálymi právami správcu na ploche iného konta.
param([Parameter(Mandatory)] [string] $Program, [Parameter(Mandatory)] [int] $Relacia)
$ErrorActionPreference = 'Stop'
Add-Type -Namespace Zora -Name Plocha -MemberDefinition @'
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct Start {
        public int cb; public string a, plocha, b;
        public int x, y, sirka, vyska, stlpce, riadky, farba, priznaky;
        public short ukaz, c; public IntPtr d, vstup, vystup, chyby;
    }
    [StructLayout(LayoutKind.Sequential)]
    public struct Proces { public IntPtr proces, vlakno; public int cislo, cisloVlakna; }
    [DllImport("kernel32.dll")] public static extern IntPtr GetCurrentProcess();
    [DllImport("advapi32.dll", SetLastError = true)] public static extern bool OpenProcessToken(IntPtr proces, uint prava, out IntPtr token);
    [DllImport("advapi32.dll", SetLastError = true)] public static extern bool DuplicateTokenEx(IntPtr token, uint prava, IntPtr a, int uroven, int druh, out IntPtr kopia);
    [DllImport("advapi32.dll", SetLastError = true)] public static extern bool SetTokenInformation(IntPtr token, int druh, ref int udaj, int dlzka);
    [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode)] public static extern bool CreateProcessAsUserW(IntPtr token, string program, string prikaz, IntPtr a, IntPtr b, bool dedi, uint priznaky, IntPtr prostredie, string priecinok, ref Start start, out Proces proces);
'@
function Over([string] $co, [bool] $plati) {
    if (-not $plati) { throw "${co}: chyba $([Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
}
$token = $kopia = $nic = [IntPtr]::Zero
$vsetkyPrava = 0xF01FF
Over 'OpenProcessToken' ([Zora.Plocha]::OpenProcessToken([Zora.Plocha]::GetCurrentProcess(), $vsetkyPrava, [ref] $token))
Over 'DuplicateTokenEx' ([Zora.Plocha]::DuplicateTokenEx($token, $vsetkyPrava, $nic, 2, 1, [ref] $kopia))
Over 'SetTokenInformation' ([Zora.Plocha]::SetTokenInformation($kopia, 12, [ref] $Relacia, 4)) # TokenSessionId
$start = [Zora.Plocha+Start]::new()
$start.cb = [Runtime.InteropServices.Marshal]::SizeOf($start)
$start.plocha = 'winsta0\default'
$proces = [Zora.Plocha+Proces]::new()
Over 'CreateProcessAsUserW' ([Zora.Plocha]::CreateProcessAsUserW($kopia, $Program, "`"$Program`"", $nic, $nic, $false, 0, $nic, (Split-Path $Program), [ref] $start, [ref] $proces))

# Inštalácia programov na skutočnom Windows 11, aj očami útočníka: okno bez práv správcu → prenos →
# chránený priečinok → okienko → inštalátor → záznam → odinštalovanie. Inštalátor je vlastný malý
# program z repozitára a zoznam programov si skúška napíše sama a zabuduje do zora-cli, takže v ZORE
# na to nie sú žiadne zadné dvierka.
#
# Mení Windows, zakladá konto a dôveru vlastnému certifikátu, preto patrí iba na jednorazový stroj.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') {
    Write-Output '::error::táto skúška mení Windows, spúšťaj ju iba na jednorazovom stroji'
    exit 1
}
$koren = (Resolve-Path "$PSScriptRoot/../../..").Path
$praca = "$env:SystemDrive\zora-programy"
$program = "$praca\program"
$vedla = "$program\Zora-programy"
$odlozene = "$praca\odlozene"
$pf = $env:ProgramFiles
$zoznam = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall'
$zaznamy = 'HKLM:\SOFTWARE\Zora\Programy'
. $PSScriptRoot/spolocne.ps1
New-Item -ItemType Directory $praca, $program, $vedla, $odlozene | Out-Null

# ---- inštalátor a zoznam ----

rustc --edition 2024 -O -C target-feature=+crt-static -o "$praca\instalator.exe" "$koren\crates\zora-win\src\tests\instalator.rs"
Over ($LASTEXITCODE -eq 0) 'skúšobný inštalátor sa nezostavil'
$velkost = (Get-Item "$praca\instalator.exe").Length
$odtlacok = (Get-FileHash "$praca\instalator.exe").Hash.ToLower()

$balik = "$praca\balik.msi"
$kodBalika = '{5A2D3F60-7C1B-4E52-9A44-0C6D1E2F3A41}'
# Novšia verzia toho istého balíka: iný kód aj názov, spoločný je iba kód rodiny.
$novsi = "$praca\novsi.msi"
$kodNovsieho = '{5A2D3F60-7C1B-4E52-9A44-0C6D1E2F3A51}'
foreach ($udaje in @($balik, $kodBalika), @($novsi, $kodNovsieho, 'Ten isty program inak', '2.0.0')) {
    & (Get-Command pwsh).Source -NoProfile -NonInteractive -File "$PSScriptRoot\balik.ps1" @udaje
    Over ($LASTEXITCODE -eq 0) 'balík MSI sa nevyrobil'
}

# Veľký súbor: ten istý inštalátor, za ktorým je 400 MB, ktoré Windows pri spustení nečíta.
$velky = "$praca\velky.exe"
Copy-Item "$praca\instalator.exe" $velky
$prud = [IO.File]::OpenWrite($velky); $prud.SetLength(400MB); $prud.Dispose()

# Označenie, priečinok, čo má inštalátor navyše urobiť a limit v minútach.
$programy = @(
    @('dobry', 'Skuska dobra', '/POTOMOK ', 5), @('dlhy', 'Skuska dlha', '/CAKAJ=12 ', 5),
    @('chybny', 'Skuska chybna', '/NEHLAS /KOD=5 ', 5), @('zaseknuty', 'Skuska zaseknuta', '/CAKAJ=100 ', 1),
    @('presmerovany', 'Skuska presmerovana', '', 5), @('http', 'Skuska http', '', 5), @('iny', 'Skuska ina', '', 5),
    @('dlhsi', 'Skuska dlhsia', '', 5), @('kratsi', 'Skuska kratsia', '', 5), @('chyba', 'Skuska 404', '', 5),
    @('preruseny', 'Skuska prerusena', '', 5), @('umrznuty', 'Skuska umrznuta', '', 5), @('velky', 'Skuska velka', '/CAKAJ=12 ', 5)
) | ForEach-Object {
    [ordered]@{
        id = "program.$($_[0])"; name = $_[1]; section = 'Skúška'; publisher = "Vydavateľ $($_[0])"; license = 'Apache-2.0'
        website = 'https://localhost/'; description = 'Iba na skúšku.'; side_effect = 'Žiadny.'; version = '1.0'
        verified = [DateTime]::UtcNow.ToString('yyyy-MM-dd'); url = "https://localhost/$($_[0])"; size = $velkost; disk = 2; sha256 = $odtlacok
        kind = 'nullsoft'; parameters = "/S $($_[2])/D={target}"; uninstall = '/S'; folder = $_[1]
        installed = [ordered]@{ key = $_[1]; name = $_[1] }; updates_itself = $false; minutes = $_[3]; signer = $null
    }
}
$programy[-1].size = (Get-Item $velky).Length; $programy[-1].sha256 = (Get-FileHash $velky).Hash.ToLower()
function Kopia { $nova = [ordered]@{}; foreach ($pole in $programy[0].Keys) { $nova[$pole] = $programy[0][$pole] }; $nova }
$msi = Kopia
$msi.id = 'program.balik'; $msi.name = $msi.folder = 'Skuska balika'; $msi.publisher = 'Vydavateľ balika'
$msi.kind = 'msi'; $msi.parameters = 'INSTALLDIR="{target}"'; $msi.uninstall = $null; $msi.url = 'https://localhost/balik'
$msi.installed = [ordered]@{ key = $kodBalika; upgrade_code = '{5A2D3F60-7C1B-4E52-9A44-0C6D1E2F3A43}'; name = 'Skuska balika' }
$msi.size = (Get-Item $balik).Length; $msi.sha256 = (Get-FileHash $balik).Hash.ToLower()
$programy += $msi
$subor = "$koren\catalog\programy.json"
$povodny = [IO.File]::ReadAllText($subor)
# Celý pravý zoznam s vlastným inštalátorom: rovnaké názvy, verzie aj vydavatelia.
$vsetky = @(foreach ($pravy in ($povodny | ConvertFrom-Json).programs) {
    $jeden = Kopia
    $jeden.id = $pravy.id -replace '^program\.', 'program.ako-'
    $jeden.name = "$($pravy.name) $($pravy.version)"; $jeden.publisher = $pravy.publisher; $jeden.folder = "Skuska $($pravy.id -replace '^program\.')"
    $jeden.parameters = '/S /D={target}'; $jeden.installed = [ordered]@{ key = $jeden.folder; name = $jeden.folder }
    $jeden
})
$programy += $vsetky
# Chrome je v zozname presne ako naozaj. Iba smie mať aj malý súbor, aby skúšobné balíky odmietol podpis,
# nie dĺžka. Pravé súbory od Google skúša zoznam.ps1.
$chrome = @(($povodny | ConvertFrom-Json).programs | Where-Object id -EQ 'program.chrome')[0]
$chrome.latest.sizes = @(1, 500000000)
$programy += $chrome
try {
    [IO.File]::WriteAllText($subor, ([ordered]@{ format = 1; number = 1; programs = $programy } | ConvertTo-Json -Depth 5))
    cargo build -p zora-cli --locked
    Over ($LASTEXITCODE -eq 0) 'zora-cli so skúšobným zoznamom sa nezostavila'
    Copy-Item "$koren\target\debug\zora-cli.exe" $program
    Copy-Item "$koren\app\zora.manifest" "$program\zora-cli.exe.manifest"
} finally { [IO.File]::WriteAllText($subor, $povodny) }

# Premenné počítača, ktoré si konto prepíše samo. Čisté prostredie skrytej časti k službe Windows
# Installer neprejde.
$podvrhnute = @{ ProgramData = "$praca\cudzie\data"; PUBLIC = "$praca\cudzie\verejne" }
function MsiPriamo([string] $co) {
    $beh = Start-Process "$env:SystemRoot\System32\msiexec.exe" "$co /qn /norestart ALLUSERS=1" -PassThru -Wait
    Over ($beh.ExitCode -eq 0) "msiexec $co skončil s chybou $($beh.ExitCode)"
}
function SpolocneMsi { (Get-ItemProperty HKLM:\SOFTWARE\ZoraSkuskaMsi).Spolocne }

function Prichystaj([string[]] $mena) { foreach ($meno in $mena) { Copy-Item "$praca\instalator.exe" "$vedla\$meno-1.0.exe" -Force } }

# ---- stav ----

function Chranene { @(Get-ChildItem $pf -Directory | Where-Object Name -Match '^Zora-[0-9a-f]{32}$') }
function Procesy([string] $vzor) { @(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -like $vzor }) }
function SkryteCasti { @(Get-CimInstance Win32_Process -Filter "Name='zora-cli.exe'" | Where-Object { $_.CommandLine -like '*--skryta-cast*' }) }
function JeV([string] $priecinok) { (Test-Path "$zoznam\$priecinok") -and (Test-Path "$pf\$priecinok\program.exe") }
function Zaznam([string] $meno) { (Get-ItemProperty "$zaznamy\program.$meno" -ErrorAction SilentlyContinue).Zaznam }
function Cisto {
    Over (-not (Chranene)) "ostal chránený priečinok: $((Chranene).Name -join ', ')"
    Over (-not (Test-Path "$pf\Zora.lock")) 'ostal zámok'
    Over (-not (Procesy "$pf\Zora-*")) 'beží niečo z chráneného priečinka'
    Over (-not (Test-Path "$env:LOCALAPPDATA\Zora\programy")) 'ostali stiahnuté súbory'
}

# Čo má skrytá časť počas okienka načítané. Smie to byť iba zo systému.
function Kniznice([int] $id) {
    $kniznice = (Get-Process -Id $id).Modules.FileName
    $cudzie = $kniznice | Where-Object { $_ -notlike "$env:SystemRoot\System32\*" -and $_ -notlike "$env:SystemRoot\WinSxS\*" -and $_ -ne "$program\zora-cli.exe" }
    Over ($kniznice.Count -gt 5 -and -not $cudzie) "pri okienku je načítané: $($cudzie -join ', ')"
    $kniznice
}

# Premenné bežiaceho programu prečítané z jeho pamäte. Miesta v nej platia pre 64-bitový Windows.
Add-Type -Namespace Zora -Name Premenne -UsingNamespace System.Text -MemberDefinition @'
    [DllImport("ntdll.dll")] static extern int NtQueryInformationProcess(IntPtr proces, int druh, [Out] IntPtr[] udaje, int dlzka, IntPtr treba);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool ReadProcessMemory(IntPtr proces, IntPtr odkial, byte[] kam, IntPtr kolko, IntPtr precitane);
    static byte[] Citaj(IntPtr proces, long odkial, int kolko) {
        var kam = new byte[kolko];
        if (!ReadProcessMemory(proces, (IntPtr) odkial, kam, (IntPtr) kolko, IntPtr.Zero)) throw new Exception("pamäť sa nedá prečítať: " + Marshal.GetLastWin32Error());
        return kam;
    }
    public static string[] Vsetky(IntPtr proces) {
        var udaje = new IntPtr[6];
        NtQueryInformationProcess(proces, 0, udaje, 48, IntPtr.Zero);
        long parametre = BitConverter.ToInt64(Citaj(proces, (long) udaje[1] + 0x20, 8), 0);
        long premenne = BitConverter.ToInt64(Citaj(proces, parametre + 0x80, 8), 0);
        int dlzka = BitConverter.ToInt32(Citaj(proces, parametre + 0x3F0, 8), 0);
        return Encoding.Unicode.GetString(Citaj(proces, premenne, dlzka)).Split('\0', StringSplitOptions.RemoveEmptyEntries);
    }
'@

# Skúška, ktorá zlyhala uprostred, nesmie pokaziť ďalšiu: zavrie okienko a ukončí, čo po nej beží.
function Pokus([string] $nazov, [scriptblock] $telo) {
    $zlych = $chyby.Count
    Skuska $nazov $telo
    if ($chyby.Count -eq $zlych) { return }
    if ((NajdiOkienko) -ne [IntPtr]::Zero) { try { Klikni (NajdiOkienko) 7 } catch { } }
    Get-Process zora-cli -ErrorAction SilentlyContinue | Stop-Process -Force
    Procesy "$pf\Zora-*" | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
}

$dobryObsah = [IO.File]::ReadAllBytes("$praca\instalator.exe")
$bezny = NoveHeslo zora-skuska3 -nove
$null = Prihlaseny

# ---- celá cesta ----

Pokus 'inštalátor sa bez ZORY dá oklamať (kontrola skúšky)' {
    $env:ZORA_NACITANE = $praca
    rustc --edition 2024 -A unexpected_cfgs --crate-type cdylib -C target-feature=+crt-static -o "$odlozene\pomoc.dll" "$koren\crates\zora-win\src\tests\podstrcena.rs"
    New-Item -Force HKCU:\Software\ZoraSkuska | Out-Null
    Set-ItemProperty HKCU:\Software\ZoraSkuska Path "$praca\inde\Oklamany"
    New-Item -ItemType Directory "$praca\temp" | Out-Null
    Copy-Item "$odlozene\pomoc.dll" "$praca\temp\zora-skuska-pomoc.dll"
    $predtym = $env:TEMP, $env:TMP
    try {
        $env:TEMP = $env:TMP = "$praca\temp"
        & "$praca\instalator.exe" /S
    } finally { $env:TEMP, $env:TMP = $predtym }
    $sprava = Get-Content "$praca\inde\Oklamany\sprava.txt" -Raw
    Obsahuje $sprava 'kniznica=true'
    Remove-Item "$zoznam\Oklamany" -Recurse
}
Pokus 'celá cesta: potvrdenie, vlastné prostredie, nič nebeží a nič neostane' {
    Prichystaj dobry
    $utok = @{
        TEMP = "$praca\temp"; TMP = "$praca\temp"; ProgramFiles = "$praca\inde"; ProgramW6432 = "$praca\inde"
        windir = "$praca\inde"; SystemDrive = "$praca\inde"; PATH = "$praca\temp"
    }
    # Kto do TEMP konta zapisuje, povie denník zabezpečenia Windows.
    auditpol /set /subcategory:'{0CCE921D-69AE-11D9-BED3-505054503030}' /success:enable | Out-Null
    $dohlad = [Security.AccessControl.DirectorySecurity]::new("$praca\temp", 'Audit')
    $dohlad.AddAuditRule([Security.AccessControl.FileSystemAuditRule]::new([Security.Principal.SecurityIdentifier] 'S-1-1-0', 'CreateFiles', 'ContainerInherit, ObjectInherit', 'None', 'Success'))
    [IO.FileSystemAclExtensions]::SetAccessControl([IO.DirectoryInfo] "$praca\temp", $dohlad)
    $od = Get-Date
    $vystup = SPremennymi $utok { param($nastav) Beh 'nastav program.dobry' 6 $nastav }
    Obsahuje $vystup 'nainštalovaný a overený'
    Obsahuje $vystup 'kod 0'
    foreach ($cast in 'Skuska dobra 1.0', 'Vydavateľ dobry') { Obsahuje $script:text $cast }
    Over (JeV 'Skuska dobra') 'program v Program Files alebo v zozname nie je'
    $sprava = Get-Content "$pf\Skuska dobra\sprava.txt" -Raw
    $chranene = [regex]::Match($sprava, '(?m)^priecinok=(.*?)\r?$').Groups[1].Value
    Over ($chranene -match '^C:\\Program Files\\Zora-[0-9a-f]{32}$') "pracovný priečinok: $sprava"
    foreach ($riadok in "subor=$chranene\dobry-1.0.exe", 'vedla=dobry-1.0.exe', 'kniznica=false', 'plocha=Zora-', "env TEMP=$chranene", "env TMP=$chranene",
        "env USERPROFILE=$chranene", "env ProgramFiles=$pf", "env SystemRoot=$env:SystemRoot", "riadok=/S /POTOMOK /D=$pf\Skuska dobra") { Obsahuje $sprava $riadok }
    Over (-not $sprava.Contains($praca) -and -not $sprava.Contains($env:USERNAME)) "do prostredia sa dostalo konto: $sprava"
    Over (-not (Test-Path "$praca\inde\Skuska dobra") ) 'program je na podvrhnutom mieste'
    # Okno tam píše so svojimi právami; čo zapíše program s právami správcu, patrí skupine Administrators.
    $navyse = @(Get-ChildItem "$praca\temp" -Force | Where-Object { $_.Name -ne 'zora-skuska-pomoc.dll' -and (Get-Acl $_.FullName).Owner -ne "$env:COMPUTERNAME\$env:USERNAME" })
    $zapisy = Get-WinEvent -FilterHashtable @{ LogName = 'Security'; Id = 4663; StartTime = $od } -ErrorAction SilentlyContinue
    Over ([bool] ($zapisy | Where-Object { $_.Properties[6].Value -like "$praca\temp\*" }) -or -not $navyse) 'zápisy do TEMP konta denník nezachytil'
    # Služby Windows tam pod správcom občas zapisujú aj bez ZORY, tá ani jej inštalátor nesmú.
    $kto = foreach ($co in $navyse) { "$($co.Name) ← $((($zapisy | Where-Object { $_.Properties[6].Value -eq $co.FullName }).ForEach({ $_.Properties[11].Value }) | Sort-Object -Unique) -join ', ')" }
    $nase = $kto | Where-Object { $_ -notmatch ' ← [A-Z]:\\Windows\\System32\\svchost\.exe$' }
    Over (-not $nase) "s právami správcu vzniklo v TEMP konta: $($nase -join '; ')"
    Over (-not (Procesy "$pf\Skuska dobra\*")) 'potomok inštalátora beží ďalej'
    $zaznam = Zaznam dobry | ConvertFrom-Json
    Over ($zaznam.version -eq '1.0' -and $zaznam.entry.key -eq 'Skuska dobra' -and -not $zaznam.entry.wow64) "záznam: $(Zaznam dobry)"
    Cisto
    "$(([regex]::Matches($sprava, '(?m)^env ')).Count) premenných, okienko: $(($script:text -replace '\s+', ' ').Trim())$(if ($kto) { "; do TEMP konta písala služba Windows: $($kto -join '; ')" })"
}
Pokus 'druhý raz sa neinštaluje ani nepýta' {
    $vystup = AkoKonto (Prihlaseny) "& $program\zora-cli.exe nastav program.dobry --naozaj; 'kod ' + `$LASTEXITCODE"
    Obsahuje $vystup 'v počítači je verzia 1.0'
    Obsahuje $vystup 'kod 0'
}
Pokus 'okienko: program bez práv správcu naň neklikne, Nie neurobí nič' {
    Prichystaj dlhy
    $proces = SpustiAkoKonto (Prihlaseny) "& $program\zora-cli.exe nastav program.dlhy --naozaj" 'beh'
    $okienko = CakajNaOkienko $proces
    $klik = AkoKonto (Prihlaseny) @"
        Add-Type -Namespace Zora -Name Klik -MemberDefinition '[DllImport("user32.dll", SetLastError = true)] public static extern bool PostMessageW(IntPtr okno, uint sprava, IntPtr a, IntPtr b);'
        whoami /groups | Select-String 'S-1-16-\d+' | ForEach-Object { `$_.Matches.Value }
        'klik ' + [Zora.Klik]::PostMessageW([IntPtr] $okienko, 0x111, [IntPtr] 6, [IntPtr]::Zero) + ' chyba ' + [Runtime.InteropServices.Marshal]::GetLastWin32Error()
        # Klávesa pre Áno a to isté cez rozhranie pre čítačky obrazovky.
        Add-Type -AssemblyName System.Windows.Forms, UIAutomationClient, UIAutomationTypes
        try { [Windows.Forms.SendKeys]::SendWait('y'); 'klavesa odoslana' } catch { 'klavesa odmietnuta' }
        try {
            `$uia = [Windows.Automation.AutomationElement]
            `$ano = `$uia::FromHandle([IntPtr] $okienko).FindFirst('Descendants', [Windows.Automation.PropertyCondition]::new(`$uia::AutomationIdProperty, '6'))
            `$ano.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke(); 'citacka klikla'
        } catch { 'citacka odmietnuta' }
        Start-Sleep 1
"@
    Obsahuje $klik 'S-1-16-8192'
    Over ((NajdiOkienko) -eq $okienko) "okienko po pokusoch bez práv zmizlo: $klik"
    Over ($klik -match 'klik False chyba 5' -and $klik -notmatch 'citacka klikla') "pokusy: $klik"
    $kniznice = Kniznice (SkryteCasti)[0].ProcessId
    Klikni $okienko 7
    $vystup = Dokonci $proces 'beh'
    Obsahuje $vystup 'nikto nepotvrdil'
    Over (-not (JeV 'Skuska dlha') -and -not (Zaznam dlhy)) 'nainštalovalo sa aj bez súhlasu'
    Cisto
    "$(($klik.Trim() -split '\r?\n') -join ', '); knižníc $($kniznice.Count), z WinSxS: $(($kniznice -like '*\WinSxS\*' | Split-Path -Leaf) -join ', ')"
}

Pokus 'skrytá časť zahodí všetky premenné konta, okienko načíta iba systémové knižnice' {
    Prichystaj dlhy
    $podvrh = "$praca\podvrh"
    $docasne = 'HKCU:\Volatile Environment'
    $mena = 'SystemRoot', 'windir', 'TEMP', 'ZORA_PODVRH'
    New-Item -ItemType Directory $podvrh -Force | Out-Null
    try {
        foreach ($meno in $mena) { Set-ItemProperty $docasne $meno $podvrh }
        # Kontrola skúšky: iný program s právami správcu podvrhnuté premenné naozaj dostane.
        $null = AkoKonto (Prihlaseny) "Start-Process $env:SystemRoot\System32\cmd.exe -Verb RunAs -WindowStyle Hidden -Wait -ArgumentList '/d /c set > $praca\premenne.txt'"
        $iny = Get-Content "$praca\premenne.txt"
        Over ($iny -contains "ZORA_PODVRH=$podvrh") "podvrh nefunguje, skúška nič neskúša: $($iny -join '; ')"
        $proces = SpustiAkoKonto (Prihlaseny) "& $program\zora-cli.exe nastav program.dlhy --naozaj" 'beh'
        $okienko = CakajNaOkienko $proces
        $skryta = (SkryteCasti)[0].ProcessId
        $premenne = [Zora.Premenne]::Vsetky((Get-Process -Id $skryta).Handle)
        $kniznice = Kniznice $skryta
        Klikni $okienko 7
        Obsahuje (Dokonci $proces 'beh') 'nikto nepotvrdil'
    } finally { Remove-ItemProperty $docasne $mena -ErrorAction SilentlyContinue }
    Over ($premenne.Count -eq 23 -and $premenne -contains "SystemRoot=$env:SystemRoot" -and $premenne -contains "TEMP=$env:SystemRoot\System32") "premenné skrytej časti: $($premenne -join '; ')"
    Over (-not ($premenne -match 'podvrh|ZORA_|USERNAME')) "do skrytej časti sa dostalo konto: $($premenne -join '; ')"
    Cisto
    "iný program správcu z podvrhnutých dostal: $((($iny -match 'podvrh$') -replace '=.*') -join ', '); knižnice skrytej časti: $(($kniznice | Split-Path -Leaf | Sort-Object) -join ' ')"
}

# ---- útoky cez kanál ----

Pokus 'iný obsah v správnej dĺžke sa nespustí, ani keď sa zmení až uprostred' {
    foreach ($kde in 0, [int] ($velkost / 2), ($velkost - 1)) {
        $podvrh = [byte[]] $dobryObsah.Clone()
        $podvrh[$kde] = $podvrh[$kde] -bxor 1
        $odpoved = Utok dlhy { $podvrh }
        Over ($odpoved.Text -match '"failed":"[^"]*nie je ten') $odpoved.Text
        Over ($odpoved.Kod -eq 0 -and -not (JeV 'Skuska dlha') -and -not (Zaznam dlhy)) "miesto ${kde}: $($odpoved.Text)"
        Cisto
    }
}
Pokus 'kratší obsah a odpojenie nespustia nič a po sebe upracú' {
    foreach ($kolko in 0, 100000) {
        $script:kolko = $kolko
        $odpoved = Utok dlhy { if ($script:kolko) { $cast = $dobryObsah[0..($script:kolko - 1)]; $kanal.WriteAsync([byte[]] $cast, 0, $cast.Length).Wait(30000) | Out-Null }; $null }
        Over ($odpoved.Kod -eq 1 -and -not (JeV 'Skuska dlha') -and -not (Zaznam dlhy)) $odpoved.Text
        Cisto
    }
}
Pokus 'do chráneného priečinka sa počas prenosu nedostane nikto iný' {
    $odpoved = Utok presmerovany {
        $polovica = [int] ($velkost / 2)
        $kanal.WriteAsync($dobryObsah, 0, $polovica).Wait(30000) | Out-Null
        Start-Sleep 1
        $priecinok = (Chranene).FullName
        $script:prava = (Get-Acl $priecinok).Sddl
        $pokusy = "foreach (`$pokus in { Get-ChildItem '$priecinok' -ErrorAction Stop }, { Set-Content '$priecinok\version.dll' x -ErrorAction Stop }, { [IO.File]::OpenWrite('$priecinok\presmerovany-1.0.exe') }, " +
            "{ Rename-Item '$priecinok' Zora-x -ErrorAction Stop }, { Remove-Item '$priecinok' -Recurse -Force -ErrorAction Stop }, { New-Item -ItemType Directory '$pf\Zora-00000000000000000000000000000000' -ErrorAction Stop }, " +
            "{ [IO.File]::Open('$pf\Zora.lock', 'Open') }) { try { `$null = & `$pokus; `"PRESLO `$pokus`" } catch { 'odmietnute' } }"
        $script:pokusy = (AkoKonto $bezny $pokusy) + (AkoKonto (Prihlaseny) $pokusy)
        , [byte[]] $dobryObsah[$polovica..($velkost - 1)]
    }
    Over ([regex]::Matches($script:pokusy, 'odmietnute').Count -eq 14 -and $script:pokusy -notmatch 'PRESLO') $script:pokusy
    Over ($script:prava -match '^O:BA' -and $script:prava -match 'D:P(AI)?\(A;OICI;FA;;;SY\)\(A;OICI;FA;;;BA\)$') "práva: $script:prava"
    Over ($odpoved.Text -match '"installed"' -and (JeV 'Skuska presmerovana')) $odpoved.Text
    Cisto
    '14 pokusov'
}

# ---- nehody ----

Pokus 'zabité okno: rozbehnutý program sa dokončí a zapíše, ďalší sa nezačne' {
    Prichystaj dlhy, iny
    $proces = Zacni 'nastav program.dlhy program.iny'
    Vyprsi 'inštalátor beží' 60 { Procesy "$pf\Zora-*\dlhy-1.0.exe" }
    $okna = @(Get-CimInstance Win32_Process -Filter "Name='zora-cli.exe'" | Where-Object { $_.CommandLine -notlike '*--skryta-cast*' })
    Over ($okna.Count -eq 1) "okien: $($okna.Count)"
    Stop-Process -Id $okna[0].ProcessId -Force
    Vyprsi 'skrytá časť skončí' 60 { -not (Get-Process zora-cli -ErrorAction SilentlyContinue) }
    $null = $proces.WaitForExit(30000)
    Over ((JeV 'Skuska dlha') -and (Zaznam dlhy | ConvertFrom-Json).entry.key -eq 'Skuska dlha') "záznam: $(Zaznam dlhy)"
    Over (-not (JeV 'Skuska ina') -and -not (Zaznam iny)) 'začal sa ďalší program'
    # Stiahnuté súbory po zabitom okne uprace až jeho ďalšie spustenie, chránený priečinok sa uprace hneď.
    Over (-not (Chranene)) 'ostal chránený priečinok'
}
Pokus 'odinštalovanie: iba programy od ZORY a iba ich vlastným odinštalátorom' {
    New-Item "$zoznam\Cudzi program" | Out-Null
    Set-ItemProperty "$zoznam\Cudzi program" DisplayName 'Cudzi program 1.0'
    Set-ItemProperty "$zoznam\Cudzi program" UninstallString "$praca\instalator.exe"
    $pravy = (Get-ItemProperty "$zoznam\Skuska dobra").UninstallString
    # Priečinok sedí, odinštalátor je inde.
    Set-ItemProperty "$zoznam\Skuska dobra" UninstallString "$praca\instalator.exe"
    Set-ItemProperty "$zoznam\Skuska dobra" InstallLocation "$pf\Skuska dobra"
    $vystup = Beh 'odinstaluj'
    foreach ($cast in 'Skuska dobra', 'Skuska dlha', 'Skuska presmerovana') { Obsahuje $script:text $cast }
    Over (-not $script:text.Contains('Cudzi')) "okienko: $script:text"
    Obsahuje $vystup 'odinštalátor nie je v priečinku programu'
    Over ((JeV 'Skuska dobra') -and [bool] (Zaznam dobry)) 'program s podvrhnutým odinštalátorom zmizol'
    foreach ($priecinok in 'Skuska dlha', 'Skuska presmerovana') { Over (-not (Test-Path "$zoznam\$priecinok") -and -not (Test-Path "$pf\$priecinok")) "ostal $priecinok" }
    # Program toho istého mena, ktorý je inde a pod iným kľúčom, si nainštaloval človek.
    Rename-Item "$zoznam\Skuska dobra" 'Skuska dobra inde'
    Set-ItemProperty "$zoznam\Skuska dobra inde" InstallLocation "$praca\inde"
    $vystup = Beh 'odinstaluj'
    Obsahuje $vystup 'ZORA program nenašla'
    Over ((Test-Path "$zoznam\Skuska dobra inde") -and (Test-Path "$pf\Skuska dobra\program.exe") -and [bool] (Zaznam dobry)) 'odinštaloval sa program človeka alebo zmizol záznam'
    Rename-Item "$zoznam\Skuska dobra inde" 'Skuska dobra'
    Remove-ItemProperty "$zoznam\Skuska dobra" InstallLocation
    Set-ItemProperty "$zoznam\Skuska dobra" UninstallString $pravy
    $vystup = Beh 'odinstaluj'
    Obsahuje $vystup 'kod 0'
    Over (-not (Test-Path "$pf\Skuska dobra") -and -not (Test-Path $zaznamy)) "ostalo: $vystup"
    Over (Test-Path "$zoznam\Cudzi program") 'zmizol cudzí program'
    Cisto
}
Pokus 'stará ZORA po novšej nič nenainštaluje' {
    Prichystaj dobry
    $hlavny = 'HKLM:\SOFTWARE\Zora'
    Over ((Get-ItemProperty $hlavny).ZoznamProgramov -eq 1) 'skrytá časť si číslo zoznamu nezapamätala'
    try {
        Set-ItemProperty $hlavny ZoznamProgramov 2 -Type DWord
        # Bez okienka: keby sa ukázalo, beh by naň čakal.
        Obsahuje (AkoKonto (Prihlaseny) "& $program\zora-cli.exe nastav program.dobry --naozaj") 'novšia ZORA'
    } finally { Set-ItemProperty $hlavny ZoznamProgramov 1 -Type DWord }
    Over (-not (JeV 'Skuska dobra') -and -not (Zaznam dobry)) 'nainštalovala'
    Cisto
}
Pokus 'dva behy naraz: druhý sa odmietne; po páde skrytej časti ďalší beh uprace' {
    Prichystaj dlhy, dobry
    $proces = Zacni 'nastav program.dlhy'
    Vyprsi 'inštalátor beží' 60 { Procesy "$pf\Zora-*\dlhy-1.0.exe" }
    # Iné konto má vlastné okno, zámok okien ho preto nezastaví.
    $odpoved = Utok dobry { throw 'obsah sa nemal pýtať' }
    Over ($odpoved.Text -match 'iná ZORA' -and $odpoved.Text -notmatch 'confirming') $odpoved.Text
    $skryte = SkryteCasti
    Over ($skryte.Count -eq 1) "skrytých častí: $($skryte.Count)"
    Stop-Process -Id $skryte[0].ProcessId -Force
    $vystup = Dokonci $proces 'beh'
    Obsahuje $vystup 'pri ďalšom spustení'
    Over ((Chranene).Count -eq 1) 'po páde mal ostať chránený priečinok, skúška nič neskúša'
    Over ((Zaznam dlhy | ConvertFrom-Json).entry -eq $null -and [bool] (Zaznam dlhy)) "záznam: $(Zaznam dlhy)"
    # Inštalátor sa pádom ZORY neukončí.
    Vyprsi 'inštalátor skončí' 60 { -not (Procesy "$pf\Zora-*") }
    Over (JeV 'Skuska dlha') 'inštalátor sa nedokončil'
    $vystup = Beh 'nastav program.dobry'
    Obsahuje $vystup 'nainštalovaný a overený'
    Cisto
    $vystup = Beh 'odinstaluj'
    Over (-not (Test-Path "$pf\Skuska dlha") -and -not (Test-Path $zaznamy)) "program zo začatej inštalácie ostal: $vystup"
}
Pokus 'chyba inštalátora a limit: povie sa to, násilím sa nekončí, ďalší sa nezačne' {
    Prichystaj chybny, zaseknuty, dobry
    $vystup = Beh 'nastav program.chybny program.zaseknuty program.dobry'
    Obsahuje $vystup 'skončil s chybou 5'
    Obsahuje $vystup 'neskončil načas'
    Obsahuje $vystup 'predošlá inštalácia ešte neskončila'
    Over ([bool] (Procesy "$pf\Zora-*\zaseknuty-1.0.exe")) 'inštalátor sa ukončil násilím'
    Over (-not (JeV 'Skuska dobra')) 'ďalší program sa začal'
    # Kým beží, ďalší beh nezačne nič, povie prečo a jeho dočasné súbory nechá tak.
    Obsahuje (AkoKonto (Prihlaseny) "& $program\zora-cli.exe nastav program.dobry --naozaj") 'ešte neskončil'
    Over ((Chranene).Count -eq 1 -and [bool] (Procesy "$pf\Zora-*\zaseknuty-1.0.exe")) 'priečinok bežiaceho inštalátora zmizol alebo už nebežal'
    Over (-not (JeV 'Skuska dobra')) 'popri bežiacom inštalátore sa začal ďalší'
    Vyprsi 'inštalátor skončí' 90 { -not (Procesy "$pf\Zora-*") }
    $vystup = Beh 'odinstaluj'
    Over (-not (Test-Path "$pf\Skuska zaseknuta")) 'ostal program'
    # Po chybnom inštalátore ostali súbory bez programu v zozname. ZORA to povie a záznam nezahodí, kým
    # tam sú.
    Obsahuje $vystup 'ZORA program nenašla'
    Over ([bool] (Zaznam chybny)) 'záznam o zvyšných súboroch zmizol'
    Remove-Item "$pf\Skuska chybna" -Recurse
    Obsahuje (Beh 'odinstaluj') 'už nebol'
    Over (-not (Test-Path $zaznamy)) 'záznam ostal'
}

Pokus 'balík MSI: nainštaluje ho Windows Installer do určeného priečinka a odinštaluje podľa kódu' {
    Copy-Item $balik "$vedla\balik-1.0.msi"
    $vystup = Beh 'nastav program.balik'
    Obsahuje $vystup 'nainštalovaný a overený'
    $kde = (Get-ItemProperty HKLM:\SOFTWARE\ZoraSkuskaMsi).Kde
    Over ($kde -eq "$pf\Skuska balika\" -and (Test-Path $kde)) "cieľ balíka: $kde"
    Over ((Zaznam balik | ConvertFrom-Json).entry.key -eq $kodBalika) "záznam: $(Zaznam balik)"
    Cisto
    $vystup = Beh 'odinstaluj'
    Obsahuje $vystup 'odinštalovaný'
    $ostalo = @("$zoznam\$kodBalika", $kde, "$zaznamy\program.balik" | Where-Object { Test-Path $_ })
    Over (-not $ostalo) "ostalo: $($ostalo -join ', ')"
    Cisto
}
Pokus 'balík MSI a premenné konta: odmietne sa pred súhlasom, po ňom aj pri odinštalovaní' {
    Prichystaj dobry
    Copy-Item $balik "$vedla\balik-1.0.msi" -Force
    $jeBalik = { (Test-Path "$zoznam\$kodBalika") -and [bool] (Zaznam balik) }
    MsiPriamo "/i `"$balik`""
    $bez = SpolocneMsi
    MsiPriamo "/x $kodBalika"
    # Kontrola skúšky: služba Windows Installer si podvrhnuté premenné konta naozaj vezme.
    New-Item -ItemType Directory $podvrhnute.ProgramData, $podvrhnute.PUBLIC -Force | Out-Null
    $s = SPremennymi $podvrhnute { MsiPriamo "/i `"$balik`""; SpolocneMsi; MsiPriamo "/x $kodBalika" }
    Over ($s.Contains($podvrhnute.ProgramData) -and -not $bez.Contains($praca)) "podvrh nefunguje, skúška nič neskúša: <$s>, bez neho <$bez>"
    # To isté cez dočasné premenné prihlásenia.
    $docasne = 'HKCU:\Volatile Environment'
    try {
        foreach ($meno in $podvrhnute.Keys) { Set-ItemProperty $docasne $meno $podvrhnute[$meno] }
        MsiPriamo "/i `"$balik`""
        $dalsie = SpolocneMsi
        MsiPriamo "/x $kodBalika"
        $odmietnuteDocasne = AkoKonto (Prihlaseny) "& $program\zora-cli.exe nastav program.balik --naozaj"
    } finally { Remove-ItemProperty $docasne @($podvrhnute.Keys) -ErrorAction SilentlyContinue }
    Obsahuje $odmietnuteDocasne 'prepísanú systémovú premennú'
    Get-ChildItem $podvrhnute.ProgramData, $podvrhnute.PUBLIC -Force | Remove-Item -Recurse -Force

    # Odmietne sa iba balík, program s vlastným inštalátorom nie.
    $vystup = SPremennymi $podvrhnute { Beh 'nastav program.dobry program.balik' }
    foreach ($cast in 'nainštalovaný a overený', 'prepísanú systémovú premennú', 'ProgramData', 'PUBLIC', 'premenné prostredia') { Obsahuje $vystup $cast }
    Over (-not $script:text.Contains('Skuska balika') -and -not (& $jeBalik)) "balík s podvrhom: $script:text"
    # Premenné sa zmenia, až keď človek číta okienko.
    $proces = SpustiAkoKonto (Prihlaseny) "& $program\zora-cli.exe nastav program.balik --naozaj" 'beh'
    $okienko = CakajNaOkienko $proces
    $vystup = SPremennymi $podvrhnute { Klikni $okienko 6; Dokonci $proces 'beh' }
    Obsahuje $vystup 'prepísanú systémovú premennú'
    Over (-not (& $jeBalik)) 'balík sa nainštaloval aj s podvrhom'

    Obsahuje (Beh 'nastav program.balik') 'nainštalovaný a overený'
    Over ((SpolocneMsi) -eq $bez) "spoločné priečinky: $(SpolocneMsi)"
    $vystup = SPremennymi $podvrhnute { Beh 'odinstaluj' }
    foreach ($cast in 'odinštalovaný', 'prepísanú systémovú premennú') { Obsahuje $vystup $cast }
    Over (& $jeBalik) 'balík sa odinštaloval aj s podvrhom'
    Obsahuje (Beh 'odinstaluj') 'odinštalovaný'
    Over (-not (Test-Path "$zoznam\$kodBalika") -and -not (Test-Path $zaznamy)) 'balík ostal'
    Over (-not (Get-ChildItem $podvrhnute.ProgramData, $podvrhnute.PUBLIC -Force)) 'na podvrhnutom mieste niečo vzniklo'
    Cisto
    "Windows Installer: $bez; s premennými konta: $s; s dočasnými: $dalsie"
}
Pokus 'novšia verzia balíka MSI pod iným názvom je už v počítači' {
    MsiPriamo "/i `"$novsi`""
    try {
        foreach ($prikaz in 'ukaz', 'nastav --naozaj') {
            $casti = $prikaz -split ' '
            Obsahuje (AkoKonto (Prihlaseny) "& $program\zora-cli.exe $($casti[0]) program.balik $($casti[1])") 'novšia verzia 2.0.0'
        }
        Over (-not (Test-Path "$zoznam\$kodBalika") -and -not (Zaznam balik)) 'nainštalovala sa staršia verzia'
    } finally { MsiPriamo "/x $kodNovsieho" }
}
Pokus 'cudzí zápis o balíku v konte: balík sa nenainštaluje ani neodinštaluje' {
    Copy-Item $balik "$vedla\balik-1.0.msi" -Force
    # Kód v registri služby Windows Installer má časti zapísané odzadu.
    $cislice = $kodBalika -replace '[{}-]'
    $odzadu = { param($od, $kolko) $znaky = $cislice.Substring($od, $kolko).ToCharArray(); [Array]::Reverse($znaky); -join $znaky }
    $zabaleny = (& $odzadu 0 8) + (& $odzadu 8 4) + (& $odzadu 12 4) + -join (0..7 | ForEach-Object { & $odzadu (16 + 2 * $_) 2 })
    $zapis = "HKCU:\Software\Microsoft\Installer\Products\$zabaleny"
    $podvrhni = {
        New-Item $zapis -Force | Out-Null
        New-Item "HKCU:\Software\Microsoft\Installer\Features\$zabaleny" -Force | Out-Null
        foreach ($udaj in @('ProductName', 'Skuska balika', 'String'), @('PackageCode', ('0' * 32), 'String'), @('Language', 1033, 'DWord'), @('Version', 16777216, 'DWord'), @('Assignment', 0, 'DWord'),
            @('AdvertiseFlags', 388, 'DWord'), @('InstanceType', 0, 'DWord'), @('AuthorizedLUAApp', 0, 'DWord'), @('Transforms', "$praca\podvrh.mst", 'String')) { Set-ItemProperty $zapis $udaj[0] $udaj[1] -Type $udaj[2] }
    }
    $zrus = { Remove-Item $zapis, "HKCU:\Software\Microsoft\Installer\Features\$zabaleny" -Recurse -Force -ErrorAction SilentlyContinue }
    try {
        # Kontrola skúšky: Windows Installer pri inštalácii pre celý počítač podľa zápisu konta naozaj otvára
        # cudziu úpravu balíka.
        & $podvrhni
        $null = Start-Process "$env:SystemRoot\System32\msiexec.exe" "/i `"$balik`" /qn /norestart ALLUSERS=1 /l*v $praca\podvrh.txt" -PassThru -Wait
        Over ((Get-Content "$praca\podvrh.txt" -Raw).Contains("$praca\podvrh.mst")) 'podvrh nefunguje, skúška nič neskúša'
        Obsahuje (AkoKonto (Prihlaseny) "& $program\zora-cli.exe nastav program.balik --naozaj") 'vlastný zápis Windows Installera'
        # Zápis vznikne, až keď človek číta okienko.
        & $zrus
        $proces = SpustiAkoKonto (Prihlaseny) "& $program\zora-cli.exe nastav program.balik --naozaj" 'beh'
        $okienko = CakajNaOkienko $proces
        & $podvrhni
        Klikni $okienko 6
        Obsahuje (Dokonci $proces 'beh') 'vlastný zápis Windows Installera'
        Over (-not (Test-Path "$zoznam\$kodBalika") -and -not (Zaznam balik)) 'balík sa nainštaloval aj s podvrhom'
        & $zrus
        Obsahuje (Beh 'nastav program.balik') 'nainštalovaný a overený'
        & $podvrhni
        Obsahuje (Beh 'odinstaluj') 'vlastný zápis Windows Installera'
        Over ((Test-Path "$zoznam\$kodBalika") -and [bool] (Zaznam balik)) 'balík sa odinštaloval aj s podvrhom'
    } finally { & $zrus }
    Obsahuje (Beh 'odinstaluj') 'odinštalovaný'
    Over (-not (Test-Path "$zoznam\$kodBalika") -and -not (Test-Path $zaznamy)) 'balík ostal'
    Cisto
}

# ---- program bez pevného odtlačku ----

# Na strojoch GitHubu Chrome už býva a nainštalovaný by ZORA nechala tak.
Get-ChildItem $zoznam | Where-Object { $_.GetValue('DisplayName') -eq 'Google Chrome' } | ForEach-Object { MsiPriamo "/x $($_.PSChildName)" }

Pokus 'podpis namiesto odtlačku: nestačí meno Google ani podpis, ktorému Windows verí' {
    # Balík sa vo všetkom vydáva za Chrome a podpísaný je menom Google, iba vlastným certifikátom. Tomu
    # počítač verí, tak ako keby si dôveru pridal program konta.
    $podvrh = "$praca\chrome-podvrh.msi"
    $rodina = $chrome.installed.upgrade_code
    & (Get-Command pwsh).Source -NoProfile -NonInteractive -File "$PSScriptRoot\balik.ps1" $podvrh '{5A2D3F60-7C1B-4E52-9A44-0C6D1E2F3A61}' 'Google Chrome' '999.0.1.1' $rodina 'Google LLC'
    Over ($LASTEXITCODE -eq 0) 'balík MSI sa nevyrobil'
    $nepodpisany = [IO.File]::ReadAllBytes($podvrh)
    $odmietni = { param([byte[]] $obsah, [string] $preco)
        $script:obsah = $obsah
        $odpoved = Utok chrome { $script:obsah }
        Over ($odpoved.Text -match "`"failed`":`"[^`"]*$preco" -and $odpoved.Text -notmatch 'confirming') "čakal som <$preco>: $($odpoved.Text)"
        Over ($odpoved.Kod -eq 0 -and -not (Zaznam chrome)) $odpoved.Text
        Cisto
    }
    & $odmietni $nepodpisany 'nie je podpísaný'
    & $odmietni ([byte[]]::new(5000)) 'súbor'
    $meno = 'CN=Google LLC, O=Google LLC, L=Mountain View, S=California, C=US'
    $certifikat = New-SelfSignedCertificate -Type CodeSigningCert -Subject $meno -CertStoreLocation Cert:\LocalMachine\My
    $dovera = [Security.Cryptography.X509Certificates.X509Store]::new('Root', 'LocalMachine')
    $dovera.Open('ReadWrite'); $dovera.Add([Security.Cryptography.X509Certificates.X509Certificate2]::new($certifikat.RawData))
    try {
        $podpis = Set-AuthenticodeSignature $podvrh $certifikat -HashAlgorithm SHA256
        Over ($podpis.Status -eq 'Valid') "podpis podvrhu nie je platný, skúška nič neskúša: $($podpis.Status) $($podpis.StatusMessage)"
        $podpisany = [IO.File]::ReadAllBytes($podvrh)
        & $odmietni $podpisany 'certifikačná autorita'
        $zmeneny = [byte[]] $podpisany.Clone()
        $kde = [Text.Encoding]::Latin1.GetString($zmeneny).IndexOf('SourceDir')
        Over ($kde -gt 0) 'v balíku nie je čo zmeniť'
        $zmeneny[$kde] = $zmeneny[$kde] -bxor 1
        & $odmietni $zmeneny 'po podpísaní zmenil'
    } finally {
        $dovera.Remove($certifikat); $dovera.Dispose()
        Remove-Item "Cert:\LocalMachine\My\$($certifikat.Thumbprint)"
    }
}
Pokus 'program bez pevného odtlačku nemôže mať hocijakú dĺžku' {
    # Dĺžka sa posiela pred obsahom; na zlú skrytá časť neodpovie a skončí.
    $odpoved = Utok chrome { Posli ([BitConverter]::GetBytes([long] 500000001)); $null }
    Over ($odpoved.Kod -eq 1 -and $odpoved.Text -notmatch 'confirming' -and -not (Zaznam chrome)) $odpoved.Text
    Cisto
}
Pokus 'povolenie od iného konta správcu: okienko, oddelená plocha aj odinštalovanie' {
    net localgroup Administrators zora-skuska3 /add | Out-Null
    Prichystaj dobry
    # Start-Process necháva novému kontu cudzí profil v premenných, prihlásenie by ich nastavilo samo.
    $svoje = '$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User; ' +
        '$env:USERPROFILE = (Get-ItemProperty "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$sid").ProfileImagePath; ' +
        '$env:LOCALAPPDATA = "$env:USERPROFILE\AppData\Local"; whoami'
    foreach ($krok in @('nastav program.dobry', 'nainštalovaný a overený'), @('odinstaluj', 'odinštalovaný')) {
        $proces = SpustiAkoKonto $bezny "$svoje; & $program\zora-cli.exe $($krok[0]) --naozaj" 'beh'
        Klikni (CakajNaOkienko $proces) 6
        $vystup = Dokonci $proces 'beh'
        Obsahuje $vystup 'zora-skuska3'
        Obsahuje $vystup $krok[1]
        if ($krok[0] -ne 'odinstaluj') { Obsahuje (Get-Content "$pf\Skuska dobra\sprava.txt" -Raw) 'plocha=Zora-' }
    }
    Over (-not (Test-Path "$pf\Skuska dobra") -and -not (Test-Path $zaznamy)) 'program ostal'
    Cisto
}

# ---- viac programov naraz ----

Pokus 'celý zoznam naraz: jedno povolenie, jedno čitateľné okienko, poradie zoznamu, súhrn po každom' {
    Remove-Item "$vedla\*" -ErrorAction SilentlyContinue
    Prichystaj ($vsetky.id -replace '^program\.')
    $proces = SpustiAkoKonto (Prihlaseny) "& $program\zora-cli.exe nastav $($vsetky.id -join ' ') --naozaj; 'kod ' + `$LASTEXITCODE" 'beh'
    $okienko = CakajNaOkienko $proces
    $miesto = MiestoOkienka $okienko
    # Okno 911 × 472 je to, čo z malej obrazovky 1366 × 768 ostane pri zväčšení na 150 %.
    Over ($miesto.CelyText -and $miesto.Sirka -le 911 -and $miesto.Vyska -le 472) "okienko: $($miesto | ConvertTo-Json -Compress)"
    $predtym = -1
    foreach ($jeden in $vsetky) {
        $kde = $script:text.IndexOf("$($jeden.name) 1.0 – $($jeden.publisher)")
        Over ($kde -gt $predtym) "$($jeden.name) v okienku chýba alebo nie je v poradí: $script:text"
        $predtym = $kde
    }
    Klikni $okienko 6
    $vystup = Dokonci $proces 'beh' 10
    Obsahuje $vystup 'kod 0'
    Over ([regex]::Matches($vystup, 'nainštalovaný a overený').Count -eq $vsetky.Count) $vystup
    $casy = $vsetky | ForEach-Object { (Get-Item "$pf\$($_.folder)\sprava.txt").LastWriteTimeUtc.Ticks }
    Over (-not (Compare-Object $casy ($casy | Sort-Object) -SyncWindow 0)) 'inštalovalo sa v inom poradí, než je zoznam'
    Cisto
    $proces = SpustiAkoKonto (Prihlaseny) "& $program\zora-cli.exe odinstaluj --naozaj" 'beh'
    $okienko = CakajNaOkienko $proces
    $druhe = MiestoOkienka $okienko
    Klikni $okienko 6
    $vystup = Dokonci $proces 'beh' 10
    Over (-not (Test-Path $zaznamy) -and -not (Test-Path "$pf\Skuska *")) "ostalo: $vystup"
    "programov $($vsetky.Count), okienko $($miesto.Sirka) × $($miesto.Vyska), pri odinštalovaní $($druhe.Sirka) × $($druhe.Vyska), obrazovka $($miesto.Obrazovka)"
}

# ---- sťahovanie ----

Remove-Item "$vedla\*" -ErrorAction SilentlyContinue
Pokus 'sťahovanie: iba dôveryhodné https, presná dĺžka a obsah' {
    $certifikat = New-SelfSignedCertificate -DnsName localhost -CertStoreLocation Cert:\LocalMachine\My
    # Beží aj pre ďalšiu skúšku.
    $script:server = Start-Process (Get-Command pwsh).Source -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-NonInteractive', '-File', "$PSScriptRoot\server.ps1", $certifikat.Thumbprint, "$praca\instalator.exe", $praca
    Vyprsi 'server' 30 { Test-Path "$praca\server.txt" }
    $prikaz = "& $program\zora-cli.exe nastav program.dobry --naozaj; 'kod ' + `$LASTEXITCODE"
    $vystup = AkoKonto (Prihlaseny) $prikaz
    Obsahuje $vystup 'nepreukázal dôveryhodným certifikátom'
    $dovera = [Security.Cryptography.X509Certificates.X509Store]::new('Root', 'LocalMachine')
    $dovera.Open('ReadWrite'); $dovera.Add([Security.Cryptography.X509Certificates.X509Certificate2]::new($certifikat.RawData)); $dovera.Close()
    # Súbor v priečinku vedľa programu je podvrh, stiahne sa pravý.
    Set-Content "$vedla\dobry-1.0.exe" podvrh
    $vystup = Beh 'nastav program.preruseny program.umrznuty program.dobry program.presmerovany program.http program.iny program.dlhsi program.kratsi program.chyba'
    $cakane = [ordered]@{
        dobry = 'nainštalovaný'; presmerovany = 'nainštalovaný'; http = 'presmeroval inam'; iny = 'nie je ten'; dlhsi = 'inej dĺžky'
        kratsi = 'skôr, než prišiel celý'; chyba = 'odpoveď 404'; preruseny = 'spojenie'; umrznuty = 'server neodpovedá'
    }
    foreach ($meno in $cakane.Keys) {
        $cast = [regex]::Match($vystup, "\[program\.$meno\]\r?\n(.*)").Groups[1].Value
        Over $cast.Contains($cakane[$meno]) "${meno}: <$cast>; server: $(Get-Content "$praca\chyby-servera.txt" -Raw -ErrorAction SilentlyContinue)"
    }
    Over (-not (Test-Path "$praca\http.txt")) 'ZORA išla na nezabezpečenú adresu'
    foreach ($cast in 'Skuska http', 'Skuska ina') { Over (-not $script:text.Contains($cast)) "okienko sa pýta na nestiahnuté: $script:text" }
    $ziadosti = Get-Content "$praca\ziadosti.txt" -Raw
    Over ($ziadosti -match 'User-Agent: ZORA' -and $ziadosti -notmatch 'Authorization|Cookie' -and -not $ziadosti.Contains($env:USERNAME)) $ziadosti
    Cisto
    $null = Beh 'odinstaluj'
    ($vystup -split "`n" | Where-Object { $_ -match 'nepodarilo' } | ForEach-Object Trim) -join ' | '
}
Pokus 'veľký súbor: ani okno, ani skrytá časť ho nemá celý v pamäti' {
    try {
        $hodiny = [Diagnostics.Stopwatch]::StartNew()
        $proces = SpustiAkoKonto (Prihlaseny) "& $program\zora-cli.exe nastav program.velky --naozaj; 'kod ' + `$LASTEXITCODE" 'beh'
        $okienko = CakajNaOkienko $proces 5
        $stiahnute = $hodiny.Elapsed.TotalSeconds
        # Najväčšia pamäť od spustenia: okno už súbor stiahlo a overilo.
        $pamat = { param($id) $p = Get-Process -Id $id; '{0:n0}/{1:n0}' -f ($p.PeakPagedMemorySize64 / 1MB), ($p.PeakWorkingSet64 / 1MB); Over ($p.PeakPagedMemorySize64 -lt 40MB -and $p.PeakWorkingSet64 -lt 80MB) "pamäť $($p.PeakPagedMemorySize64) a $($p.PeakWorkingSet64) bajtov" }
        $okno = @(Get-CimInstance Win32_Process -Filter "Name='zora-cli.exe'" | Where-Object { $_.CommandLine -notlike '*--skryta-cast*' })[0].ProcessId
        $skryta = (SkryteCasti)[0].ProcessId
        $oknoPred = & $pamat $okno
        $hodiny.Restart()
        Klikni $okienko 6
        Vyprsi 'inštalátor beží' 120 { Procesy "$pf\Zora-*\velky-1.0.exe" }
        $prenesene = $hodiny.Elapsed.TotalSeconds
        $oknoPo = & $pamat $okno
        $skrytaPo = & $pamat $skryta
        $vystup = Dokonci $proces 'beh'
        Obsahuje $vystup 'nainštalovaný a overený'
        Obsahuje $vystup 'kod 0'
        Cisto
        $null = Beh 'odinstaluj'
        "$((Get-Item $velky).Length / 1MB) MB; stiahnuté a overené za $([Math]::Round($stiahnute)) s, prenesené a znova overené za $([Math]::Round($prenesene)) s; pamäť v MB (vlastná/celá, najviac): okno po stiahnutí $oknoPred, po prenose $oknoPo, skrytá časť $skrytaPo"
    } finally { if ($script:server) { Stop-Process -Id $script:server.Id -Force -ErrorAction SilentlyContinue } }
}

net user zora-skuska3 /delete | Out-Null
if ($dobre.Count) { Sprava notice "Programy: prešlo $($dobre.Count)" $dobre }
if ($chyby.Count) {
    Sprava error "Programy: neprešlo $($chyby.Count)" $chyby
    exit 1
}
exit 0

# Čo o voľbách ukazujú samy okná Windows: Nastavenie ikon na pracovnej ploche, Zvuk, plocha
# a Nastavenia.
# Načíta sa bodkou. Tieto okná sú staršie a z PowerShellu im čítačka obrazovky nerozumie, preto sa
# ovládajú správami; prvky majú pevné čísla.
Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class OknaWindows {
    delegate bool Kazde(IntPtr okno, IntPtr nic);
    [DllImport("user32.dll")] static extern bool EnumWindows(Kazde kazde, IntPtr nic);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr okno, Kazde kazde, IntPtr nic);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr okno, out int proces);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr okno);
    [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr okno);
    [DllImport("user32.dll")] public static extern IntPtr GetParent(IntPtr okno);
    [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr okno);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr okno);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr okno, StringBuilder text, int dlzka);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern bool PostMessageW(IntPtr okno, uint sprava, IntPtr a, IntPtr b);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageW(IntPtr okno, uint sprava, IntPtr a, IntPtr b);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageW(IntPtr okno, uint sprava, IntPtr a, StringBuilder text);
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint prava, bool dedit, int proces);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr co);
    [DllImport("kernel32.dll")] static extern IntPtr VirtualAllocEx(IntPtr proces, IntPtr kde, IntPtr dlzka, uint druh, uint prava);
    [DllImport("kernel32.dll")] static extern bool VirtualFreeEx(IntPtr proces, IntPtr kde, IntPtr dlzka, uint druh);
    [DllImport("kernel32.dll")] static extern bool WriteProcessMemory(IntPtr proces, IntPtr kde, byte[] co, IntPtr dlzka, IntPtr nic);
    [DllImport("kernel32.dll")] static extern bool ReadProcessMemory(IntPtr proces, IntPtr kde, byte[] kam, IntPtr dlzka, IntPtr nic);

    static string Druh(IntPtr okno) { var text = new StringBuilder(256); GetClassNameW(okno, text, 256); return text.ToString(); }
    static IntPtr Najdi(Func<Kazde, bool> vsetky, Func<IntPtr, bool> ktore) {
        var najdene = IntPtr.Zero;
        vsetky((okno, nic) => { if (!ktore(okno)) return true; najdene = okno; return false; });
        return najdene;
    }
    public static IntPtr Dialog(int proces) {
        return Najdi(k => EnumWindows(k, IntPtr.Zero), okno => { int p; GetWindowThreadProcessId(okno, out p); return p == proces && IsWindowVisible(okno) && Druh(okno) == "#32770"; });
    }
    public static IntPtr Prvok(IntPtr okno, int cislo) { return Najdi(k => EnumChildWindows(okno, k, IntPtr.Zero), dieta => GetDlgCtrlID(dieta) == cislo); }
    public static int Sprava(IntPtr okno, uint sprava, int a) { return (int)SendMessageW(okno, sprava, (IntPtr)a, IntPtr.Zero); }
    public static string Polozka(IntPtr zoznam, int ktora) { var text = new StringBuilder(1024); SendMessageW(zoznam, 0x148, (IntPtr)ktora, text); return text.ToString(); }

    // Názvy ikon, ktoré je na ploche naozaj vidno. Zoznam patrí Prieskumníku, aj text preto číta jeho pamäť.
    public static string[] Plocha() {
        var zoznam = IntPtr.Zero;
        Najdi(k => EnumWindows(k, IntPtr.Zero), okno => {
            if (Druh(okno) != "Progman" && Druh(okno) != "WorkerW") return false;
            zoznam = Najdi(k => EnumChildWindows(okno, k, IntPtr.Zero), dieta => Druh(dieta) == "SysListView32");
            return zoznam != IntPtr.Zero;
        });
        int cislo; GetWindowThreadProcessId(zoznam, out cislo);
        var proces = OpenProcess(0x38, false, cislo);
        var pamat = VirtualAllocEx(proces, IntPtr.Zero, (IntPtr)4096, 0x3000, 4);
        var nazvy = new string[Sprava(zoznam, 0x1004, 0)];
        for (int i = 0; i < nazvy.Length; i++) {
            var polozka = new byte[80]; var text = new byte[1024];
            BitConverter.GetBytes((long)pamat + 1024).CopyTo(polozka, 24); BitConverter.GetBytes(500).CopyTo(polozka, 32);
            WriteProcessMemory(proces, pamat, polozka, (IntPtr)polozka.Length, IntPtr.Zero);
            SendMessageW(zoznam, 0x1073, (IntPtr)i, pamat);
            ReadProcessMemory(proces, pamat + 1024, text, (IntPtr)text.Length, IntPtr.Zero);
            nazvy[i] = Encoding.Unicode.GetString(text).Split('\0')[0];
        }
        VirtualFreeEx(proces, pamat, IntPtr.Zero, 0x8000); CloseHandle(proces);
        return nazvy;
    }
}
'@

# Otvorí okno Ovládacieho panela, urobí v ňom $praca a zavrie ho.
function VOkne([string] $ktore, [scriptblock] $praca) {
    $panel = Start-Process "$env:windir\System32\rundll32.exe" "shell32.dll,Control_RunDLL $ktore" -PassThru
    try {
        $dialog = Pockaj "okno $ktore" { $o = [OknaWindows]::Dialog($panel.Id); if ($o -ne [IntPtr]::Zero) { $o } } 30
        Start-Sleep 2
        $null = [OknaWindows]::SetForegroundWindow($dialog)
        & $praca $dialog
    } finally { Stop-Process -Id $panel.Id -Force; Start-Sleep 1 }
}

function JeOznacene($dialog, [int] $cislo) {
    $prvok = [OknaWindows]::Prvok($dialog, $cislo)
    Over ($prvok -ne [IntPtr]::Zero) "v okne Windows chýba prvok $cislo"
    [OknaWindows]::Sprava($prvok, 0xF0, 0)
}

# Políčka Počítač, Súbory používateľa, Sieť, Kôš a Ovládací panel: 1 je zaškrtnuté.
function OknoIkon { VOkne 'desk.cpl,,0' { param($dialog) (30078, 30077, 30080, 30082, 30083 | ForEach-Object { JeOznacene $dialog $_ }) -join ' ' } }

# Vybraná schéma a políčko zvuku pri spustení. S $schema ju najprv vyberie a použije.
function OknoZvuku([string] $schema) {
    VOkne 'mmsys.cpl,,2' {
        param($dialog)
        $zoznam = [OknaWindows]::Prvok($dialog, 1100)
        if ($schema) {
            $ktora = 0..([OknaWindows]::Sprava($zoznam, 0x146, 0) - 1) | Where-Object { [OknaWindows]::Polozka($zoznam, $_) -eq $schema }
            Over ($null -ne $ktora) "okno Zvuk nemá schému $schema"
            $null = [OknaWindows]::Sprava($zoznam, 0x14E, $ktora)
            # Okno sa o výbere dozvie tak, ako keď zoznam zatvorí človek: potvrdenie a zmena výberu.
            foreach ($sprava in 9, 1) { $null = [OknaWindows]::PostMessageW([OknaWindows]::GetParent($zoznam), 0x111, [IntPtr] (($sprava -shl 16) -bor 1100), $zoznam) }
            Start-Sleep 2
            $pouzit = [OknaWindows]::Prvok($dialog, 12321)
            Over ([OknaWindows]::IsWindowEnabled($pouzit)) "okno Zvuk výber schémy $schema neprijalo"
            $null = [OknaWindows]::PostMessageW($pouzit, 0xF5, [IntPtr]::Zero, [IntPtr]::Zero)
            Start-Sleep 2
            # Neaktívne okno kliknutie neprijme; stlačenie tlačidla mu potom prikáže správa pre také okná.
            if ([OknaWindows]::IsWindowEnabled($pouzit)) { $null = [OknaWindows]::Sprava($dialog, 0x471, 4); Start-Sleep 2 }
            Over (-not [OknaWindows]::IsWindowEnabled($pouzit)) "okno Zvuk schému $schema nepoužilo"
        }
        "$([OknaWindows]::Polozka($zoznam, [OknaWindows]::Sprava($zoznam, 0x147, 0))), pri spustení $(JeOznacene $dialog 1108)"
    }
}

# Prepínače v Nastaveniach, ktoré menia voľby konta: strana a pevné označenia prvkov.
$prepinace = [ordered]@{
    'privacy-general'       = 'SystemSettings_Privacy_EnableSuggestionsInSettings_ToggleSwitch', 'SystemSettings_Privacy_TailoredExperiences2_ToggleSwitch', 'SystemSettings_Privacy_AdvertisingIdEnabled_ToggleSwitch'
    'notifications'         = 'SystemSettings_Notifications_ScoobeEnabled_CheckBox', 'SystemSettings_Notifications_WindowsTipEnabled_CheckBox'
    'personalization-start' = 'SystemSettings_Start_IrisRecommendations_ToggleSwitch', 'SystemSettings_Start_AccountNotifications_ToggleSwitch'
    'colors'                = , 'SystemSettings_Personalize_Color_EnableTransparency_ToggleSwitch'
    'taskbar'               = , 'SystemSettings_DesktopTaskbar_TaskView_ToggleSwitch'
}

# Stav týchto prepínačov, tak ako ich ukazuje okno Nastavenia. Nič neprepína.
function OknoNastaveni {
    $vetva = [Windows.Automation.TreeScope]::Descendants
    $rozbalenie = [Windows.Automation.ExpandCollapsePattern]::Pattern
    try {
        $stavy = foreach ($strana in $prepinace.Keys) {
            Start-Process "ms-settings:$strana"
            foreach ($cislo in $prepinace[$strana]) {
                $prvok = Pockaj "prepínač $cislo v Nastaveniach" {
                    $nastavenia = $uia::RootElement.FindAll($dieta, (Podmienka $uia::ClassNameProperty 'ApplicationFrameWindow')) | Where-Object { $_.Current.Name -eq 'Settings' } | Select-Object -First 1
                    $najdene = $nastavenia.FindFirst($vetva, (Podmienka $uia::AutomationIdProperty $cislo))
                    if ($najdene) { return $najdene }
                    # Časť prepínačov je v zbalenej časti strany.
                    foreach ($cast in $nastavenia.FindAll($vetva, (Podmienka $uia::IsExpandCollapsePatternAvailableProperty $true))) {
                        if ($cast.Current.ControlType -eq $druhy::ComboBox) { continue }
                        $cast = $cast.GetCurrentPattern($rozbalenie)
                        if ($cast.Current.ExpandCollapseState -eq 'Collapsed') { $cast.Expand() }
                    }
                    Start-Sleep 1
                } 40
                Start-Sleep -Milliseconds 500
                "$($prvok.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Current.ToggleState)"
            }
        }
        $stavy -join ' '
    } finally { Stop-Process -Name SystemSettings -Force -ErrorAction SilentlyContinue }
}

# Prepínače programov s týmto názvom na strane Nastavenia > Aplikácie > Spustenie. Nič neprepína.
function OknoSpustenia([string] $program) {
    try {
        Start-Process 'ms-settings:startupapps'
        $najdene = Pockaj "$program v Nastaveniach" {
            $nastavenia = $uia::RootElement.FindAll($dieta, (Podmienka $uia::ClassNameProperty 'ApplicationFrameWindow')) | Where-Object { $_.Current.Name -eq 'Settings' } | Select-Object -First 1
            $vsetky = $nastavenia.FindAll([Windows.Automation.TreeScope]::Descendants, (Podmienka $uia::IsTogglePatternAvailableProperty $true))
            $moje = @($vsetky | Where-Object { $_.Current.Name -match "^$([regex]::Escape($program))" })
            if ($moje) { Start-Sleep 3; , $moje }
        } 40
        $najdene | ForEach-Object { "$($_.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Current.ToggleState)" }
    } finally { Stop-Process -Name SystemSettings -Force -ErrorAction SilentlyContinue; Start-Sleep 1 }
}

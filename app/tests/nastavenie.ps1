# Celá cesta človeka v hotovom Zora.exe na Windows 11: Spustiť vybrané, potvrdiť, súhrn, druhý beh,
# Vrátiť zmeny; potom odmietnuté povolenie, zavretie okna počas práce, dve okná a pád. Okno beží bez
# práv správcu ako po obyčajnom dvojkliku. Výsledok kontrolujú nástroje Windows, nie ZORA.
#
# Mení Windows a heslo konta, preto patrí iba na jednorazový stroj.
param([Parameter(Mandatory)] [string] $Zora)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') {
    Write-Output '::error::táto skúška mení Windows, spúšťaj ju iba na jednorazovom stroji'
    exit 1
}
. $PSScriptRoot/spolocne.ps1
. $PSScriptRoot/okna-windows.ps1
Add-Type -Namespace Zora -Name Popredie -MemberDefinition @'
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr okno, uint vztah);
    [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr okno);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr okno, uint sprava, IntPtr a, IntPtr b);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr okno, out int proces);
'@

$praca = "$env:SystemDrive\zora-okno"
$vedla = "$praca\program"
$profil = "$env:LOCALAPPDATA\Zora"
$skupina = (Get-CimInstance Win32_ComputerSystem).Workgroup
$pocitac = [Net.Dns]::GetHostName()
$dobre = [Collections.Generic.List[string]]::new()

function Zaznamy { Get-ChildItem HKLM:\SOFTWARE\Zora -ErrorAction SilentlyContinue }
function ZaznamyKonta { Get-ChildItem "$profil\*.json" -ErrorAction SilentlyContinue }
function NajnovsiLog { Get-ChildItem "$profil\logy\log-*" | Sort-Object CreationTimeUtc, Name | Select-Object -Last 1 }

# Overí posledný záznam pre človeka v oboch kópiách a vráti jeho text.
function Log([string] $koniec) {
    $subor = NajnovsiLog
    Over ($subor.Name -match "^log-$env:COMPUTERNAME-\d{4}-\d\d-\d\d-\d{6}(-\d+)?\.txt$") "názov záznamu: $($subor.Name)"
    $text = [Text.UTF8Encoding]::new($false, $true).GetString([IO.File]::ReadAllBytes($subor.FullName))
    foreach ($nazov in 'PC-01', 'SKUPINA', 'WIN11', $skupina) { Over (-not $text.Contains($nazov)) "v zázname je názov počítača alebo skupiny: $text" }
    foreach ($tajne in $env:USERNAME, $env:COMPUTERNAME, '\\', $env:USERPROFILE) { Over (-not $text.Contains($tajne, 'OrdinalIgnoreCase')) 'v zázname je meno konta, počítača alebo cesta v sieti' }
    if ($koniec) {
        Over ($text.Contains("`n$koniec`r`n") -and $text.EndsWith("Koniec záznamu.`r`n")) "záznam nekončí <$koniec>: $text"
        Over ((Get-Content "$vedla\logy\$($subor.Name)" -Raw) -eq $text) 'kópia vedľa programu je iná'
    }
    $text
}

function Rozdiel([string] $a, [string] $b) {
    (Compare-Object ($a -split "`r?`n") ($b -split "`r?`n") | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }) -join '; '
}

# Čo voľby konta samy o sebe zmenia; zvyšok stavu je počítač.
function IbaPocitac([string] $stav) { ($stav -split "`r?`n" | Where-Object { $_ -notmatch '^(pripony|obsah|minimalizacia|maska|efekty|ikony|zvuky|lepkave|pozadie|katalog HKCU)' }) -join "`n" }

# Čo udalosti hrajú a ktorá schéma je vybraná; ostatné je iba pamäť okna Zvuk.
function Hra([string] $stav) { ($stav -split "`r?`n" | Where-Object { $_ -match '^zvuky\\Schemes( \[\]|\\Apps\\.*\\\.Current \[\]) = ' }) -join "`n" }

# Viditeľné ikony z tých, ktoré ZORA ukazuje. Prieskumník ich po oznámení kreslí s oneskorením.
$ikony = 'This PC', $env:USERNAME, 'Network', 'Control Panel', 'Recycle Bin'
function NaPloche { $vidno = [OknaWindows]::Plocha(); ($ikony | Where-Object { $_ -in $vidno }) -join ', ' }

# Odteraz sa Windows naozaj pýta a čaká na človeka.
function PytajSa([bool] $ano) {
    Set-ItemProperty $uac ConsentPromptBehaviorAdmin $(if ($ano) { 2 } else { $politika.ConsentPromptBehaviorAdmin })
    Set-ItemProperty $uac PromptOnSecureDesktop $(if ($ano) { 0 } else { $politika.PromptOnSecureDesktop })
}
function CakajNaOtazku { $null = Pockaj 'otázka Windows' { Get-Process consent -ErrorAction SilentlyContinue } 40; Start-Sleep 1 }
function ZavriOtazku { taskkill /f /im consent.exe 2>&1 | Out-Null }

function Obsahy { Get-ChildItem $env:LOCALAPPDATA, $env:APPDATA, $env:TEMP, $env:USERPROFILE, $env:ProgramData -Force -ErrorAction SilentlyContinue | ForEach-Object FullName }

try {
    $politika = Get-ItemProperty $uac
    if (Test-Path $profil) { Remove-Item $profil -Recurse -Force }
    New-Item -ItemType Directory $vedla | Out-Null
    Copy-Item $Zora "$vedla\Zora.exe"
    tzutil /s 'Pacific Standard Time'
    # Ikony ako na čistom konte. Medzi zvukmi je jeden vlastný, zapísaný iným typom než ostatné.
    Remove-Item HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons -Recurse -Force -ErrorAction SilentlyContinue
    Set-Item HKCU:\AppEvents\Schemes .Default
    Set-Item HKCU:\AppEvents\Schemes\Apps\.Default\SystemHand\.Current '%SystemRoot%\media\Alarm01.wav' -Type ExpandString
    # Čo zapíše samo okno Zvuk, keď v ňom človek vyberie „No Sounds“. Vetva sa potom celá vráti.
    $zvuky = "$praca\zvuky.reg"
    function ObnovZvuky { reg delete HKCU\AppEvents /f 2>&1 | Out-Null; reg import $zvuky 2>&1 | Out-Null; Over ($LASTEXITCODE -eq 0) 'zvuky sa nevrátili' }
    reg export HKCU\AppEvents $zvuky /y | Out-Null
    $predOknom = StavPocitaca
    $oknoPred = (OknoIkon), (OknoZvuku)
    $plochaPred = NaPloche
    $nastaveniaPred = OknoNastaveni
    $disk = (Get-Volume $env:SystemDrive[0]).FileSystemLabel
    $null = OknoZvuku 'No Sounds'
    $hraWindows = Hra (StavPocitaca)
    Over ($hraWindows -ne (Hra $predOknom) -and $hraWindows.Contains('zvuky\Schemes [] = String .None')) "okno Zvuk schému nevybralo: $(Rozdiel (Hra $predOknom) $hraWindows)"
    ObnovZvuky
    # Tlačidlo Použiť zapíše aj zvuk pri spustení; pôvodný stav je až tento.
    PripravKonto
    $predtym = Obsahy
    Restart-Service RemoteRegistry # po desiatich minútach nečinnosti sa zastaví sama
    $pred = StavPocitaca
    Over $pred.EndsWith('kód 0') "stav počítača sa nedá odčítať: $pred"

    # ---- nastavenie ----
    Spusti
    Over (-not (MaText 'Voľby konta sa nezmenia')) 'okno nebeží ako obyčajne prihlásené konto'
    Stlac (Tlacidlo '^Sieť')
    Napis 'Nový názov skupiny' 'SKUPINA'
    Napis 'Nový názov počítača' 'PC 01'
    $null = Pockaj 'dôvod pri zlom názve' { MaText '^Medzera v názve byť nemôže' } 10
    $null = Pockaj 'skupina sa zaškrtne sama' { JeZaskrtnute 'Pracovná skupina' } 10
    Over (-not (JeZaskrtnute 'Názov počítača') -and -not (Tlacidlo '^Spustiť vybrané$').Current.IsEnabled) 'zlý názov pustí ďalej'
    Napis 'Nový názov počítača' 'PC-01'
    $null = Pockaj 'názov sa zaškrtne sám' { JeZaskrtnute 'Názov počítača' } 10
    # Aj voľby, ktoré vopred zaškrtnuté nie sú, a názov disku s diakritikou by prešiel, s dvojbodkou nie.
    foreach ($volba in ('^Súkromie', 'Diagnostické údaje na minimum'), ('^Plocha', 'Bez priehľadnosti'), ('^Prehliadače', 'Chrome bez ponúk a behu na pozadí')) {
        Stlac (Tlacidlo $volba[0])
        $policko = Pockaj $volba[1] { Policko $volba[1] } 10
        $policko.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
        $null = Pockaj "zaškrtnuté $($volba[1])" { JeZaskrtnute $volba[1] } 10
    }
    # Odkazy riadok po riadku; adrese bez začiatku ho okno doplní.
    Napis 'Názov odkazu 1' 'Example'
    $null = Pockaj 'dôvod pri chýbajúcej adrese' { MaText '^Odkaz č\. 1: chýba adresa' } 10
    Napis 'Adresa odkazu 1' 'example.com/'
    $null = Pockaj 'odkazy sa zaškrtnú samy' { JeZaskrtnute 'Vlastné odkazy' } 10
    Napis 'Adresa domovskej stránky' 'https://www.google.sk'
    $null = Pockaj 'stránka sa zaškrtne sama' { JeZaskrtnute 'Domovská stránka' } 10
    # Predvolený prehliadač: ZORA iba otvorí správne miesto.
    Stlac (Tlacidlo '^Chrome ako predvolený prehliadač')
    $null = Pockaj 'Nastavenia prehliadača Chrome' {
        $uia::RootElement.FindAll($dieta, (Podmienka $uia::NameProperty 'Settings')) | Where-Object { $_.FindFirst($vsade, (Podmienka $uia::NameProperty 'Make Google Chrome your default browser')) }
    } 40
    Get-Process SystemSettings -ErrorAction SilentlyContinue | Stop-Process -Force
    Stlac (Tlacidlo '^Počítač')
    $null = Pockaj 'dnešný názov disku' { (Texty) -contains "Dnes: $disk" } 10
    Napis 'Nový názov disku' 'C:'
    $null = Pockaj 'dôvod pri zlom názve disku' { MaText '^Znak „:“ v názve byť nemôže' } 10
    Napis 'Nový názov disku' 'WIN11'
    $null = Pockaj 'názov disku sa zaškrtne sám' { JeZaskrtnute 'Názov disku s Windows' } 10
    Potvrdenie '^Spustiť vybrané$' 'Naozaj to nastaviť?'
    foreach ($text in $skupina, 'SKUPINA', $pocitac, 'PC-01', $disk, 'WIN11') { Over ((Texty) -contains $text) "v potvrdení chýba $text" }
    $sucet = MaText '^Zmen(í|ia) sa \d+'
    Over ($sucet -match '^Zmen(?:í|ia) sa (\d+) \w+: (\d+) v počítači, (\d+) v konte\.$' -and [int] $Matches[1] -eq [int] $Matches[2] + [int] $Matches[3] -and [int] $Matches[2] -ge 5) "počty: $sucet"
    Over ([bool] (MaText 'Windows sa pri tom opýta na povolenie')) 'chýba veta o povolení'
    Over ((StavPocitaca) -eq $pred) 'počítač sa zmenil ešte pred potvrdením'
    $hodiny = [Diagnostics.Stopwatch]::StartNew()
    Stlac (Tlacidlo '^Nastaviť \d+')
    Nadpis 'Hotovo'
    $nastavenie = $hodiny.Elapsed.TotalSeconds
    $suhrn = (Texty | Where-Object { $_ -match '^(Počet volieb|Až po|Keď budeš|Záznam:|Kópia:)' }) -replace [regex]::Escape($env:LOCALAPPDATA), '%LOCALAPPDATA%' -replace [regex]::Escape($env:COMPUTERNAME), '<PC>' -join ' '
    foreach ($cast in 'zmenené: \d', 'Až po reštarte počítača', 'Záznam: ', 'Kópia: ') { Over ($suhrn -match $cast) "v súhrne chýba ${cast}: $suhrn" }
    $po = StavPocitaca
    foreach ($riadok in 'pasmo = Central Europe Standard Time', 'sluzba = Disabled Stopped', 'edge pozadie = DWord 0', 'edge start = DWord 0', 'pomoc = DWord 0', 'prehravanie = DWord 255', 'pripony skryte = DWord 0', 'efekty = 0 0 0', 'siet 3c0bc021 \S+ = 900', 'siet 29f6c1db \S+ = 0', 'skupina = SKUPINA', 'nazov novy netbios = String PC-01', 'zvuk pri spusteni = DWord 1', 'zvuk pri spusteni v okne = DWord 1', 'nazov novy dns = String PC-01', "nazov teraz dns = String $pocitac") {
        Over ($po -match "(?m)^$riadok") "po nastavení neplatí <$riadok>: $(IbaPocitac $po)"
    }
    foreach ($riadok in 'disk = WIN11', 'lepkave = String 506') { Over ($po -match "(?m)^$riadok\r?$") "po nastavení neplatí <$riadok>: $(IbaPocitac $po)" }
    # Všetko, čo sľubuje katalóg; služba, ktorú tento Windows nemá, sa vynechá.
    $riadky = $po -split "`r?`n"
    $ciel = & pwsh -NoProfile -File "$PSScriptRoot/../../crates/zora-win/src/tests/stav.ps1" -Ciel | Where-Object { $_ -match '^katalog ' }
    $chyba = $ciel | Where-Object { $_ -notin $riadky -and $_.Replace('Disabled Stopped', 'nie je') -notin $riadky }
    Over ($ciel.Count -gt 40 -and -not $chyba) "z katalógu neplatí: $($chyba -join '; ')"
    Over ((Hra $po) -eq $hraWindows) "zvuky sú iné, než aké po No Sounds nastaví Windows: $(Rozdiel $hraWindows (Hra $po))"
    try { $null = Pockaj 'ikony na ploche' { (NaPloche) -eq ($ikony -join ', ') } 15 } catch { throw "$_; vidno: $(NaPloche)" }
    $oknoPo = (OknoIkon), (OknoZvuku)
    Over (($oknoPo -join '; ') -eq '1 1 1 1 1; No Sounds, pri spustení 0') "okná Windows ukazujú: $($oknoPo -join '; ')"
    $nastaveniaPo = OknoNastaveni
    Over ($nastaveniaPo -match '^Off( Off)*$') "Nastavenia po zmene ukazujú $nastaveniaPo, predtým $nastaveniaPred"
    Over ((StavPocitaca) -eq $po) "pohľad do okien Windows niečo zmenil, skúška je chybná: $(Rozdiel $po (StavPocitaca))"
    $textNastavenia = Log 'Hotovo'
    foreach ($cast in '(?m)^Windows: 11 ', '(?m)^Procesor: ', '(?m)^(Slabší|Bežný|Výkonný) počítač: ') { Over ($textNastavenia -match $cast) "v zázname chýba prehľad počítača: $textNastavenia" }
    foreach ($tajne in 'example', 'google', 'Moje odkazy') { Over (-not $textNastavenia.Contains($tajne, 'OrdinalIgnoreCase')) "v zázname je $tajne" }
    # Iba či sa ponúka. Stlačiť ho skúška nesmie, reštart by ju ukončil.
    $null = Tlacidlo '^Reštartovať teraz$'
    Over (@(Zaznamy).Count -eq 1 -and @(ZaznamyKonta).Count -eq 1) 'má byť jeden záznam na vrátenie pre počítač a jeden pre konto'
    $dobre.Add("nastavenie: $sucet $suhrn")
    $dobre.Add("overených hodnôt a služieb katalógu: $($ciel.Count); prepínače v Nastaveniach: $nastaveniaPred → $nastaveniaPo")

    # ---- priečinok so záznamom ----
    Stlac (Tlacidlo '^Otvoriť priečinok so záznamom$')
    Start-Sleep 5
    $chyba = MaText 'Priečinok sa nepodarilo otvoriť'
    $okna = $uia::RootElement.FindAll($dieta, (Podmienka $uia::ClassNameProperty 'CabinetWClass')) | ForEach-Object { $_.Current.Name }
    $dobre.Add("otvorenie priečinka: $(if ($chyba) { $chyba } else { 'bez chyby' }); okná Prieskumníka: $($okna -join ', '); Prieskumník beží: $([bool] (Get-Process explorer -ErrorAction SilentlyContinue))")

    # ---- druhý beh nič nemení ----
    Stlac (Tlacidlo '^Späť na výber$')
    $null = Pockaj 'návrat na výber' { Tlacidlo '^Spustiť vybrané$' } 10
    Start-Sleep 2
    Stlac (Tlacidlo '^Spustiť vybrané$')
    Nadpis 'Netreba zmeniť nič' 30
    Over ([bool] (MaText '^Čaká na reštart')) 'okno nehovorí, že názov čaká na reštart'
    Over (-not (Prvky $druhy::Button | Where-Object { $_.Current.Name -match '^Nastaviť|^Skúsiť|^Spustiť|^Reštartovať' })) 'druhý beh ponúka zmenu'
    Over ((StavPocitaca) -eq $po) 'druhý beh niečo zmenil'

    # ---- vrátenie ----
    Stlac (Tlacidlo '^Späť na výber$')
    $null = Pockaj 'návrat na výber' { Tlacidlo '^Vrátiť zmeny$' } 10
    Potvrdenie '^Vrátiť zmeny$' 'Naozaj vrátiť posledné zmeny?'
    $plan = (Texty | Where-Object { $_ -match '^(Vracia sa|Vrátia? sa \d|Windows sa)' }) -join ' '
    Over ((StavPocitaca) -eq $po) 'počítač sa zmenil ešte pred potvrdením vrátenia'
    $hodiny.Restart()
    Stlac (Tlacidlo '^Vrátiť zmeny$')
    Nadpis 'Hotovo'
    $vratenie = $hodiny.Elapsed.TotalSeconds
    $restart = MaText '^Až po reštarte'
    Over ($restart -and $restart -notmatch 'Názov počítača') "pôvodný názov počítača už platí, reštart kvôli nemu netreba: $restart"
    $teraz = StavPocitaca
    Over ($teraz -eq $pred) "pôvodný stav nie je presný: $(Rozdiel $pred $teraz)"
    Over (-not (Zaznamy) -and -not (ZaznamyKonta)) 'záznam na vrátenie ostal'
    $null = Log 'Hotovo'
    Stlac (Tlacidlo '^Vrátiť zmeny$')
    $null = Pockaj 'niet čo vrátiť' { MaText '^Niet čo vrátiť\.$' } 10
    $oknoVratene = (OknoIkon), (OknoZvuku)
    Over (($oknoVratene -join '; ') -eq ($oknoPred -join '; ')) "okná Windows po vrátení ukazujú: $($oknoVratene -join '; ')"
    $null = Pockaj 'pôvodné ikony na ploche' { (NaPloche) -eq $plochaPred } 15
    $dobre.Add("vrátenie: $plan Stav je presne pôvodný, porovnaných riadkov $(($pred -split "`n").Count).")
    $dobre.Add("okná Windows (ikony; schéma): pred $($oknoPred -join '; ') → po nastavení $($oknoPo -join '; ') → po vrátení ako pred; na ploche $plochaPred → $($ikony[0]), <konto>, $($ikony[2..4] -join ', ')")
    Zatvor

    # ---- človek povolenie odmietne; medzitým zavretie okna a druhé okno ----
    PytajSa $true
    Spusti
    Potvrdenie '^Spustiť vybrané$' 'Naozaj to nastaviť?'
    Stlac (Tlacidlo '^Nastaviť \d+')
    CakajNaOtazku
    Over ([bool] (MaText 'Windows sa pýta na povolenie')) 'okno nehovorí, že sa Windows pýta'
    $hlavne = (Get-Process -Id $proces.Id).MainWindowHandle
    $popredie = [Zora.Popredie]::GetForegroundWindow()
    $majitel = 0
    $null = [Zora.Popredie]::GetWindowThreadProcessId($popredie, [ref] $majitel)
    $okienko = (Get-Process consent | Select-Object -First 1).MainWindowHandle
    $otazka = "v popredí je $((Get-Process -Id $majitel -ErrorAction SilentlyContinue).ProcessName), okno otázky $okienko má za vlastníka okno ZORY: $([Zora.Popredie]::GetWindow($okienko, 4) -eq $hlavne); na okno ZORY sa dá medzitým klikať: $([Zora.Popredie]::IsWindowEnabled($hlavne))"
    # Windows okno počas otázky vypne, krížik preto nefunguje. Zavrieť ho môže skúsiť iný program.
    $null = [Zora.Popredie]::PostMessageW($hlavne, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
    $zavretie = Pockaj 'vysvetlenie, prečo sa okno nedá zavrieť' { MaText '^Okno sa teraz nedá zavrieť' } 15
    Over (-not $proces.HasExited) 'okno sa počas práce zavrelo'
    $prve = $proces, $okno
    Spusti
    Potvrdenie '^Spustiť vybrané$' 'Naozaj to nastaviť?'
    Stlac (Tlacidlo '^Nastaviť \d+')
    Nadpis 'Práca sa nezačala' 30
    Over ([bool] (MaText 'iné okno ZORY')) 'druhé okno nepovedalo, že pracuje prvé'
    Zatvor
    $proces, $okno = $prve
    # Na otázku nikto neodpovie. Windows ju po dvoch minútach zavrie sám, rovnako ako po „Nie“.
    try { Nadpis 'Hotovo iba čiastočne' 200 } catch { ZavriOtazku; $otazka += '; otázku musela zavrieť skúška' }
    Nadpis 'Hotovo iba čiastočne'
    $odmietnute = (NajnovsiLog | Get-Content | Where-Object { $_ -match 'Vynechané' } | Select-Object -First 1).Trim()
    Over ([bool] (Tlacidlo '^Skúsiť znova$')) 'chýba Skúsiť znova'
    $teraz = StavPocitaca
    Over ((IbaPocitac $teraz) -eq (IbaPocitac $pred)) "bez povolenia sa zmenil počítač: $(Rozdiel $pred $teraz)"
    Over ($teraz -match '(?m)^pripony skryte = DWord 0' -and $teraz -match '(?m)^efekty = 0 0 0' -and $teraz -match '(?m)^lepkave = String 506') 'voľby konta sa bez povolenia nenastavili'
    Over (-not (Zaznamy) -and @(ZaznamyKonta).Count -eq 1) 'záznamy na vrátenie nesedia'
    $textOdmietnutia = Log 'Hotovo iba čiastočne'
    Over ($textOdmietnutia -match 'Povolenie na zmenu počítača: nie') $textOdmietnutia

    # Vrátiť treba iba konto, na to sa Windows nepýta.
    Potvrdenie '^Vrátiť zmeny$' 'Naozaj vrátiť posledné zmeny?'
    Over (-not (MaText 'opýta na povolenie')) 'vrátenie konta nemá pýtať povolenie'
    Stlac (Tlacidlo '^Vrátiť zmeny$')
    Nadpis 'Hotovo'
    $teraz = StavPocitaca
    Over ($teraz -eq $pred) "pôvodný stav nie je presný: $(Rozdiel $pred $teraz)"
    $dobre.Add("odmietnuté povolenie: $odmietnute; $otazka; zavretie počas práce: $zavretie")

    # ---- program niekto násilne ukončí uprostred ----
    Stlac (Tlacidlo '^Späť na výber$')
    $null = Pockaj 'návrat na výber' { Tlacidlo '^Spustiť vybrané$' } 10
    Start-Sleep 2
    Potvrdenie '^Spustiť vybrané$' 'Naozaj to nastaviť?'
    Stlac (Tlacidlo '^Nastaviť \d+')
    CakajNaOtazku
    Stop-Process -Id $proces.Id -Force
    ZavriOtazku
    Start-Sleep 2
    Over ((Log '') -match '^ZORA .*nastavenie') 'po páde neostal začatý záznam'
    PytajSa $false
    Spusti
    Stlac (Tlacidlo '^Vrátiť zmeny$')
    $null = Pockaj 'niet čo vrátiť' { MaText '^Niet čo vrátiť\.$' } 10
    Zatvor
    Over ((StavPocitaca) -eq $pred) 'po páde ostala zmena'
    $dobre.Add('násilné ukončenie: záznam ostal, ďalšie spustenie je v poriadku')

    # ---- beh, z ktorého sa niečo vrátiť nedá, uzavrie človek ----
    $sluzba = '"{0}":{{"service":{{"start":"{1}","running":null}}}}'
    $zmena = '{"place":{"service":"Zrusena"},' + ($sluzba -f 'original', 'manual') + ',' + ($sluzba -f 'applied', 'disabled') + '}'
    New-ItemProperty (New-Item HKLM:\SOFTWARE\Zora\1 -Force).PSPath Zaznam -Value "{`"format`":1,`"entries`":[{`"setting`":`"pocitac.zrusena`",`"changes`":[$zmena]}]}" | Out-Null
    Spusti
    Potvrdenie '^Vrátiť zmeny$' 'Naozaj vrátiť posledné zmeny?'
    Stlac (Tlacidlo '^Vrátiť zmeny$')
    Nadpis 'Nepodarilo sa'
    Over (@(Zaznamy).Count -eq 1) 'neúspešné vrátenie záznam zmazalo'
    Potvrdenie '^Uzavrieť beh$' 'Naozaj uzavrieť beh?'
    Over ([bool] (MaText 'pôvodný stav bol „ručne“')) 'okno nehovorí, čo ostane zmenené'
    Stlac (Tlacidlo '^Uzavrieť beh$')
    Nadpis 'Beh je uzavretý'
    Over (-not (Zaznamy)) 'uzavretý beh ostal v zázname'
    Zatvor
    $dobre.Add('neznáma voľba v zázname: vrátenie zlyhalo, človek beh uzavrel')

    # ---- schému Bez zvukov, ktorú nastavila ZORA, zmení človek sám v okne Windows ----
    $hraPred = Hra (StavPocitaca)
    Spusti
    PytajSa $true
    Potvrdenie '^Spustiť vybrané$' 'Naozaj to nastaviť?'
    Stlac (Tlacidlo '^Nastaviť \d+')
    CakajNaOtazku
    ZavriOtazku
    Nadpis 'Hotovo iba čiastočne'
    PytajSa $false
    Over ((Hra (StavPocitaca)) -eq $hraWindows) 'zvuky konta sa nenastavili'
    $vybral = OknoZvuku 'Windows Default'
    $hraju = { param($hra) @($hra -split "`n" -match '\.wav$').Count }
    $hraju = (& $hraju (Hra (StavPocitaca))) - (& $hraju $hraWindows)
    Over ($vybral -match '^Windows Default' -and $hraju -ge 20) "po výbere v okne Windows hrá iba $hraju udalostí: $vybral"
    Potvrdenie '^Vrátiť zmeny$' 'Naozaj vrátiť posledné zmeny?'
    Over ([bool] (MaText 'zvuky Windows: medzitým to niekto zmenil na „schéma Windows“')) 'okno nehovorí, že schému zmenil človek'
    $rucne = Hra (StavPocitaca)
    Stlac (Tlacidlo '^Vrátiť zmeny$')
    Nadpis 'Hotovo'
    Over ((Hra (StavPocitaca)) -eq $rucne) 'vrátenie prepísalo schému, ktorú si človek vybral'
    Zatvor
    ObnovZvuky
    Over ((Hra (StavPocitaca)) -eq $hraPred) 'zvuky po skúške nie sú pôvodné'
    $dobre.Add("po Bez zvukov vráti okno Windows predvolenú schému, hrá $hraju udalostí; ZORA ju potom neprepíše")

    # ---- návrh pre tento počítač: výber, nastavenie, nezávislé overenie a vrátenie ----
    $sablony = Get-Content "$PSScriptRoot/../../catalog/sablony.json" -Raw | ConvertFrom-Json
    $volby = 'pocitac', 'konto' | ForEach-Object { (Get-Content "$PSScriptRoot/../../catalog/$_.json" -Raw | ConvertFrom-Json).settings }
    $sablona = $sablony.templates | Where-Object computer -EQ 'strong'
    $netykaSa = @(NetykaSa)
    $patria = @(@($sablony.base.ids) + @($sablona.add.ids) | Where-Object { $_ -notin $netykaSa })
    Restart-Service RemoteRegistry
    $predNavrhom = StavPocitaca
    # Dosť programov po štarte na to, aby na ne návrh upozornil; jeden je v Správcovi úloh vypnutý.
    $poStarte = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
    $vypnute = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
    $vypnuteBolo = Test-Path $vypnute
    if (-not $vypnuteBolo) { New-Item $vypnute -Force | Out-Null }
    1..12 | ForEach-Object { Set-ItemProperty $poStarte "0-skuska-$_" 'vymyslene.exe' }
    Set-ItemProperty $vypnute '0-skuska-2' ([byte[]] (3, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1)) -Type Binary
    Spusti
    $zaver, $navrhZa = OtvorNavrh
    $programy = Pockaj 'rada k programom po štarte' { MaText '^Prejdi si programy po štarte, lebo sa ich samo spúšťa veľa' } 10
    Over ($programy -match '0-skuska-1,' -and -not $programy.Contains('0-skuska-2,')) "programy po štarte: $programy"
    Stop-Process -Name SystemSettings -Force -ErrorAction SilentlyContinue
    # Rada vedie do zoznamu v okne, odtiaľ sa dá ísť aj do Nastavení.
    Stlac (Tlacidlo '^Ukázať programy po štarte$')
    $null = Pockaj 'programy po štarte v okne' { Policko '0-skuska-1' } 10
    $null = Pockaj 'vysvetlenie k programom po štarte' { MaText '^Zaškrtnuté sa už samo nespustí' } 10
    Over (-not (JeZaskrtnute '0-skuska-1')) 'program po štarte je vopred zaškrtnutý'
    Stlac (Tlacidlo '^Po štarte: počítač')
    $null = Pockaj 'Zabezpečenie Windows v zozname' { Policko 'Zabezpečenie Windows' } 10
    Over (-not (Policko 'Zabezpečenie Windows').Current.IsEnabled) 'Zabezpečenie Windows sa dá zaškrtnúť'
    Stlac (Tlacidlo '^Otvoriť Nastavenia$')
    $null = Pockaj 'Nastavenia Windows' {
        $uia::RootElement.FindAll($dieta, (Podmienka $uia::ClassNameProperty 'ApplicationFrameWindow')) | Where-Object { $_.Current.Name -eq 'Settings' }
    } 40
    Start-Sleep 2
    Over (-not (MaText '^Nastavenia sa neotvorili')) 'okno hlási, že Nastavenia neotvorilo'
    Stop-Process -Name SystemSettings -Force -ErrorAction SilentlyContinue
    # Návrh sa po strate zamerania mohol zavrieť.
    if (-not (Prvky $druhy::ComboBox | Where-Object { $_.Current.Name -eq 'Šablóna' })) { $null = OtvorNavrh }
    VyberSablonu $sablona 2 $zaver
    Stlac (Tlacidlo '^Použiť návrh$')
    $null = Pockaj 'výber podľa návrhu' { (Texty) -contains ('Výber je podľa šablóny „' + $sablona.name + '“.') } 10
    Over ((StavPocitaca) -eq $predNavrhom) 'návrh niečo zmenil ešte pred spustením'
    Potvrdenie '^Spustiť vybrané$' 'Naozaj to nastaviť?'
    $vPotvrdeni = Texty
    $chyba = $volby | Where-Object { $_.id -in $patria -and $_.name -notin $vPotvrdeni } | ForEach-Object id
    $navyse = $volby | Where-Object { $_.id -notin $patria -and $_.id -notin $sablona.by_computer -and $_.name -in $vPotvrdeni } | ForEach-Object id
    Over (-not $chyba -and -not $navyse) "v potvrdení chýba: $($chyba -join ', '); navyše: $($navyse -join ', ')"
    Stlac (Tlacidlo '^Nastaviť \d+')
    Nadpis 'Hotovo'
    $poNavrhu = StavPocitaca
    $riadky = $poNavrhu -split "`r?`n"
    # Vo všetkých plánoch: obrazovka 15 minút, spánok hodina, po prebudení bez obsluhy dve minúty.
    foreach ($napajanie in ('3c0bc021', 900), ('29f6c1db', 3600), ('7bc4a2f9', 120)) {
        $plany = @($riadky -match "^siet $($napajanie[0]) ")
        Over ($plany -and -not ($plany -notmatch "= $($napajanie[1])$")) "po návrhu je napájanie $($plany -join '; ')"
    }
    Over ('pripony skryte = DWord 0' -in $riadky) 'po návrhu nevidno prípony'
    # Hodnoty a služby volieb zo šablóny platia, ostatné sa nepohli.
    $operacie = { param($ktore) $volby | Where-Object { ($_.id -in $patria) -eq $ktore } | ForEach-Object operations }
    foreach ($o in & $operacie $true) {
        foreach ($r in @($o.registry; $o.policy) -ne $null) {
            $riadok = "katalog $($r.hive)\$($r.key)\$($r.value) = $(if ($null -ne $r.data.string) { "String $($r.data.string)" } else { "DWord $($r.data.dword)" })"
            Over ($riadok -in $riadky) "zo šablóny neplatí $riadok"
        }
        if ($o.service) { Over ("katalog sluzba $($o.service.name) = Disabled Stopped" -in $riadky -or "katalog sluzba $($o.service.name) = nie je" -in $riadky) "zo šablóny neplatí služba $($o.service.name)" }
    }
    $predRiadky = $predNavrhom -split "`r?`n"
    foreach ($o in & $operacie $false) {
        foreach ($r in @($o.registry; $o.policy) -ne $null) { $riadok = $predRiadky -like "katalog $($r.hive)\$($r.key)\$($r.value) = *"; Over (-not ($riadok | Where-Object { $_ -notin $riadky })) "mimo šablóny sa zmenilo $riadok" }
    }
    foreach ($riadok in 'pasmo', 'skupina', 'disk', 'efekty', 'lepkave') { Over (($predRiadky -match "^$riadok = ")[0] -in $riadky) "mimo šablóny sa zmenilo $riadok" }
    $textNavrhu = Log 'Hotovo'
    Over ($textNavrhu -match '(?m)^Programy po štarte: \d+' -and -not $textNavrhu.Contains('0-skuska')) "v zázname sú názvy programov po štarte: $textNavrhu"
    Stlac (Tlacidlo '^Späť na výber$')
    $null = Pockaj 'návrat na výber' { Tlacidlo '^Vrátiť zmeny$' } 10
    Start-Sleep 2
    # Po nastavení už návrh nemá čo navrhnúť.
    $null = OtvorNavrh
    VyberSablonu $sablona 2 $zaver
    $plati = MaText '^Zo šablóny už platí: \d+\.$'
    Over ($plati -and -not (MaText '^Navrhujem nastaviť$')) "po nastavení návrh ešte navrhuje: $plati"
    (Tlacidlo '^Návrh').GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern).Collapse()
    Potvrdenie '^Vrátiť zmeny$' 'Naozaj vrátiť posledné zmeny?'
    Stlac (Tlacidlo '^Vrátiť zmeny$')
    Nadpis 'Hotovo'
    Over ((StavPocitaca) -eq $predNavrhom) "po vrátení návrhu stav nie je pôvodný: $(Rozdiel $predNavrhom (StavPocitaca))"
    Zatvor
    1..12 | ForEach-Object { Remove-ItemProperty $poStarte "0-skuska-$_" }
    if ($vypnuteBolo) { Remove-ItemProperty $vypnute '0-skuska-2' } else { Remove-Item $vypnute }
    $dobre.Add("návrh vidno za $navrhZa ms: $zaver Šablóna $($sablona.name) použitá, nastavená, overená a vrátená ($($patria.Count) volieb, v sieti spí po 60 min); potom $plati Nastavenia sa otvorili bez práv správcu.")

    # ---- programy po štarte a aplikácia na pozadí: výber v okne, tri nezávislé pohľady, vrátenie ----
    $programy = { @(& pwsh -NoProfile -File "$PSScriptRoot/../../crates/zora-win/src/tests/programy.ps1" @args) }
    & $programy '-Vytvor' | Out-Null
    try {
        $pozadie = { @(& pwsh -NoProfile -File "$PSScriptRoot/../../crates/zora-win/src/tests/stav.ps1") -match '^pozadie ' }
        $predStartom = & $programy
        $predPozadim = & $pozadie
        $vNastaveniach = @(OknoSpustenia 'Registry Editor')
        Spusti
        # Všetkých päť skúšobných položiek spúšťa ten istý program Windows, majú teda aj rovnaký názov.
        $pocty = foreach ($miesto in 'konto', 'počítač') {
            Stlac (Tlacidlo "^Po štarte: $miesto")
            $moje = @(Pockaj "položky $miesto" { Policko 'Registry Editor' } 10)
            $moje | ForEach-Object { $_.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle() }
            $moje.Count
        }
        Over ("$pocty" -eq '2 3') "položiek v konte a v počítači: $pocty"
        Stlac (Tlacidlo '^Aplikácie na pozadí')
        $aplikacia = 'Počasie nebeží na pozadí'
        (Pockaj $aplikacia { Policko $aplikacia } 10).GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
        # Ostatné voľby treba z výberu odobrať, ide iba o tieto.
        foreach ($pokus in 0..30) {
            $skupiny = @(Prvky $druhy::Button | Where-Object { $_.Current.Name -match 'vybrané [1-9]\d* z \d+' -and $_.Current.Name -notmatch '^(Po štarte|Aplikácie na pozadí)' })
            if (-not $skupiny) { break }
            Stlac $skupiny[0]
            Start-Sleep -Milliseconds 300
            Stlac (Pockaj 'tlačidlo celej skupiny' { Tlacidlo '^(Zrušiť|Označiť) celú skupinu$' } 10)
            Start-Sleep -Milliseconds 300
        }
        Potvrdenie '^Spustiť vybrané$' 'Naozaj to nastaviť?'
        Over ([bool] (MaText '^Zmení sa 6 volieb: 3 v počítači, 3 v konte\.$')) "potvrdenie: $(MaText '^Zmen(í|ia) sa')"
        Stlac (Tlacidlo '^Nastaviť 6 volieb$')
        Nadpis 'Hotovo'
        Over ([bool] (MaText '^Programy po štarte sa zmenia až pri ďalšom prihlásení\.$')) 'súhrn nehovorí, kedy sa zmena prejaví'
        $nove = @(& $programy | Where-Object { $_ -notin $predStartom })
        Over ($nove.Count -eq 5 -and -not ($nove -notmatch 'StartupApproved.*\[ZoraSkuska.*\] = Binary 3 0 0 0 ')) "v registri: $($nove -join '; ')"
        $poNastaveni = @(OknoSpustenia 'Registry Editor')
        Over ($poNastaveni.Count -eq $vNastaveniach.Count -and $vNastaveniach.Count -ge 1 -and "$($vNastaveniach | Select-Object -Unique)" -eq 'On' -and "$($poNastaveni | Select-Object -Unique)" -eq 'Off') "Nastavenia ukazujú: $vNastaveniach → $poNastaveni"
        $zmenene = @(& $pozadie | Where-Object { $_ -notin $predPozadim })
        Over ("$zmenene" -eq 'pozadie Microsoft.BingWeather_8wekyb3d8bbwe = 1 1 1 0 0') "aplikácie na pozadí: $zmenene"
        $textStartu = Log 'Hotovo'
        # Pred a po: skúška vypla presne päť programov, viac ani menej sa ukázať nesmie.
        $porovnanie = "$profil\pred-a-po"
        Over ((Texty) -contains 'Pred a po' -and (MaText '^o 5 menej ')) 'v súhrne nie je, že programov po štarte je o päť menej'
        Over ($textStartu -match '(?m)^Programy po štarte: \d+ → \d+ \(o 5 menej\)' -and $textStartu -match '(?m)^Voľné miesto na disku s Windows: [\d,]+ GB → ') "porovnanie v zázname: $textStartu"
        $cisla = Get-Content $porovnanie -Raw
        foreach ($nazov in $env:USERNAME, $env:COMPUTERNAME, 'Skuska', 'Registry') { Over (-not $cisla.Contains($nazov)) "v porovnaní je názov: $cisla" }
        Over ((Get-Item $porovnanie).Length -lt 2000) 'porovnanie je priveľké'
        $riadkyPorovnania = ($textStartu -split "`r?`n" | Where-Object { $_ -match ' GB → |^Programy po štarte: \d+ → ' }) -join ' | '
        Over ($textStartu.Contains('Registry Editor [konto.run:ZoraSkuska\konto žltá]') -and $textStartu.Contains('spustenie po prihlásení: zapnuté → vypnuté') -and -not $textStartu.Contains('regedit')) "záznam: $textStartu"
        # Správca úloh poznámky prepíše už otvorením; vrátiť sa musí všetko aj tak.
        Start-Process taskmgr.exe '/7 /startup'
        Start-Sleep 12
        Stop-Process -Name Taskmgr -Force -ErrorAction SilentlyContinue
        $spravca = @(& $programy | Where-Object { $_ -match 'StartupApproved' -and $_ -notin $nove -and $_ -notin $predStartom }).Count
        Potvrdenie '^Vrátiť zmeny$' 'Naozaj vrátiť posledné zmeny?'
        Stlac (Tlacidlo '^Vrátiť zmeny$')
        Nadpis 'Hotovo'
        $mojePo = @(& $programy) -match 'ZoraSkuska'
        $rozdiel = Compare-Object (@($predStartom) -match 'ZoraSkuska') $mojePo | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }
        Over (-not $rozdiel) "po vrátení: $($rozdiel -join '; ')"
        Over (-not (Compare-Object $predPozadim (& $pozadie))) 'aplikácia na pozadí sa nevrátila presne'
        $poVrateni = @(OknoSpustenia 'Registry Editor')
        Over ("$poVrateni" -eq "$vNastaveniach") "Nastavenia po vrátení: $poVrateni"
        $textVratenia = Log 'Hotovo'
        Over ($textVratenia -match '(?m)^Programy po štarte: \d+ → \d+ \(bez zmeny\)' -and $textVratenia.Contains('„Po“ je stav po vrátení')) "porovnanie po vrátení: $textVratenia"
        Zatvor
        # Reštart, ktorý sa tu urobiť nedá: v súbore je, že Windows vtedy bežal dlhšie než dnes.
        $stav = Get-Content $porovnanie -Raw | ConvertFrom-Json
        $stav.last.changed.uptime = $stav.last.after.at.uptime = 400L * 86400000
        $stav | ConvertTo-Json -Depth 9 | Set-Content $porovnanie
        Spusti
        $null = Pockaj 'oznámenie po reštarte' { MaText '^Počítač sa po nastavení reštartoval' } 20
        Stlac (Tlacidlo '^Ukázať porovnanie$')
        $null = Pockaj 'služby po reštarte' { MaText '^Spustené služby$' } 20
        $sluzby = (Get-Content $porovnanie -Raw | ConvertFrom-Json).last
        $podlaWindows = @(Get-Service | Where-Object Status -NE Stopped).Count
        Over ([Math]::Abs($sluzby.after.services - $podlaWindows) -le 10) "služieb je podľa ZORY $($sluzby.after.services), podľa Windows $podlaWindows"
        Zatvor
        Spusti
        Start-Sleep 3
        Over (-not (MaText '^Počítač sa po nastavení reštartoval')) 'oznámenie sa opakuje'
        Zatvor
    } finally { & $programy '-Zmaz' | Out-Null }
    $dobre.Add("programy po štarte: päť miest v okne vypnutých a presne vrátených; Nastavenia ukázali $vNastaveniach → $poNastaveni → $poVrateni; Správca úloh medzitým prepísal poznámok: $spravca; pred a po: $riadkyPorovnania, služieb $($sluzby.before.services) → $($sluzby.after.services), podľa Windows $podlaWindows; Počasie na pozadí nikdy a späť")

    # ---- čo po ZORE ostane ----
    $nove = Obsahy | Where-Object { $_ -notin $predtym } | ForEach-Object { $_ -replace [regex]::Escape($env:USERPROFILE), '~' }
    $webview = Get-ChildItem "$profil\WebView2" -Recurse -Force -File | Measure-Object Length -Sum
    $moje = (Get-ChildItem $profil -Force -Name) -join ', '
    $priProgrameJe = (Get-ChildItem $vedla -Force -Name | Sort-Object) -join ', '
    Over ($priProgrameJe -eq 'logy, Zora.exe') "vedľa programu je: $priProgrameJe"
    Over (-not (Test-Path "$env:LOCALAPPDATA\io.github.tarzanislav.zora")) 'WebView2 má súbory aj inde'
    $kluc = Test-Path HKLM:\SOFTWARE\Zora
    $dobre.Add("po deviatich spusteniach ostalo: v profile Zora ($moje), z toho WebView2 $($webview.Count) súborov, $([Math]::Round($webview.Sum / 1MB, 1)) MB; vedľa programu $priProgrameJe; prázdny kľúč HKLM\SOFTWARE\Zora: $kluc; nové položky v profile, TEMP a ProgramData: $($nove -join ', ')")
} catch {
    $vidno = try { (Texty | ForEach-Object { $_.Substring(0, [Math]::Min(60, $_.Length)) }) -join ' | ' } catch { 'nič' }
    $vidno = $vidno -replace [regex]::Escape($env:LOCALAPPDATA), '%LOCALAPPDATA%'
    Oznam error "Okno nastavuje: riadok $($_.InvocationInfo.ScriptLineNumber)" "$_`nv okne vidno: $vidno`nprešlo:`n$($dobre -join "`n")"
    ZavriOtazku
    if ($proces) { Stop-Process -Id $proces.Id -Force -ErrorAction SilentlyContinue }
    exit 1
} finally {
    if ($politika) { PytajSa $false }
    # Keby skúška skončila uprostred, stroj nesmie ostať premenovaný.
    if ((StavPocitaca) -match '(?m)= (String PC-01|SKUPINA)\r?$') {
        Rename-Computer $pocitac -Force -WarningAction SilentlyContinue
        $null = Get-CimInstance Win32_ComputerSystem | Invoke-CimMethod -MethodName JoinDomainOrWorkgroup -Arguments @{ Name = $skupina; FJoinOptions = [uint32] 0 }
    }
}
Oznam notice 'Okno nastavuje a vracia' ("celé nastavenie {0:n1} s, vrátenie {1:n1} s`n" -f $nastavenie, $vratenie + ($dobre -join "`n"))
Oznam notice 'Záznam pre človeka' $textNastavenia
exit 0

# Profil a beh bez otázok v hotovom Zora.exe na Windows 11: okno uloží výber, nové okno ho načíta,
# beh bez otázok ho vykoná pod prihláseným kontom, s právami správcu aj pod kontom SYSTEM. Výsledok
# kontrolujú nástroje Windows a po každom behu sa počítač vráti do pôvodného stavu.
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

$praca = "$env:SystemDrive\zora-profil"
$vedla = "$praca\program"
$profil = "$env:LOCALAPPDATA\Zora"
$katalog = (Get-Content "$PSScriptRoot/../../catalog/pocitac.json" -Raw | ConvertFrom-Json)
$dobre = [Collections.Generic.List[string]]::new()

# ---- beh bez okna ----

# Vykoná príkazy pod prihláseným kontom bez práv správcu a vráti, čo vypísali. `$medzitym` beží súčasne.
function AkoKonto([string] $prikazy, [scriptblock] $medzitym) {
    Set-Content "$praca\konto.ps1" "[Console]::OutputEncoding = [Text.Encoding]::UTF8`n& { $prikazy } *> '$praca\konto.txt'"
    Remove-Item "$praca\konto.txt", "$praca\konto-chyba.txt" -ErrorAction SilentlyContinue
    $hodiny = [Diagnostics.Stopwatch]::StartNew()
    $beh = Start-Process (Get-Command pwsh).Source -Credential $konto -WorkingDirectory $praca -PassThru -LoadUserProfile -RedirectStandardError "$praca\konto-chyba.txt" -ArgumentList '-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', "$praca\konto.ps1"
    # Bez toho by .NET po konci procesu jeho kód už nezistil.
    $null = $beh.Handle
    if ($medzitym) { & $medzitym }
    Over $beh.WaitForExit(240000) 'beh pod kontom neskončil'
    # Raz sa stalo, že pwsh skončil bez súboru. Príčina známa nie je, preto skúška povie všetko, čo vie.
    if (-not (Test-Path "$praca\konto.txt")) {
        $chyba = Get-Content "$praca\konto-chyba.txt" -Raw -ErrorAction SilentlyContinue
        $udalosti = Get-WinEvent -FilterHashtable @{ LogName = 'Application'; Level = 1, 2; StartTime = (Get-Date).AddMilliseconds(-$hodiny.ElapsedMilliseconds - 1000) } -MaxEvents 3 -ErrorAction SilentlyContinue
        throw "pwsh pod kontom nič nezapísal: kód $('0x{0:x8}' -f $beh.ExitCode) po $($hodiny.ElapsedMilliseconds) ms; chyba: $("$chyba".Trim()); Windows: $(($udalosti | ForEach-Object { "$($_.ProviderName) $($_.Id): $(($_.Message -split "`r?`n")[0])" }) -join ' | ')"
    }
    (Get-Content "$praca\konto.txt" -Raw).Trim()
}

function Spustenie([string] $program, [string] $parametre) { "(Start-Process '$program' -ArgumentList '$parametre' -Wait -PassThru).ExitCode" }

function BezOtazok([string] $parametre, [scriptblock] $medzitym, [string] $program = "$vedla\Zora.exe") { AkoKonto (Spustenie $program $parametre) $medzitym }

function AkoSpravca([string] $parametre) {
    $beh = Start-Process "$vedla\Zora.exe" -ArgumentList $parametre -PassThru
    Over $beh.WaitForExit(240000) 'beh správcu neskončil'
    $beh.ExitCode
}

# Naplánovaná úloha v relácii 0, kde nikto nie je pri obrazovke. Vráti kód a koľko sekúnd trvala.
function AkoUloha([hashtable] $kto, [string] $parametre) {
    $uloha = New-ScheduledTaskAction -Execute "$vedla\Zora.exe" -Argument $parametre
    Register-ScheduledTask zora-skuska -Action $uloha @kto -Force | Out-Null
    $hodiny = [Diagnostics.Stopwatch]::StartNew()
    Start-ScheduledTask zora-skuska
    # 267009 beží, 267011 ešte nebežala
    $kod = Pockaj 'koniec úlohy' { $stav = (Get-ScheduledTaskInfo zora-skuska).LastTaskResult; if ($stav -notin 267009, 267011) { "$stav" } } 240
    Unregister-ScheduledTask zora-skuska -Confirm:$false
    $kod, [int] $hodiny.Elapsed.TotalSeconds
}

function BezMien([string] $text) {
    foreach ($tajne in $env:USERNAME, $env:COMPUTERNAME, '\\', 'tajne-7') { Over (-not $text.Contains($tajne, 'OrdinalIgnoreCase')) "v zázname je, čo tam nepatrí: $($text.Replace($tajne, '<TU>', 'OrdinalIgnoreCase'))" }
    Over (-not $text.Contains('SKUPINA')) "v zázname je názov skupiny: $text"
    $text
}

function Zaznam([string] $priecinok) {
    $text = BezMien (Get-ChildItem "$priecinok\logy\log-*" | Sort-Object LastWriteTimeUtc | Select-Object -Last 1 | Get-Content -Raw)
    Over $text.EndsWith("Koniec záznamu.`r`n") "záznam nie je celý: $text"
    $text
}

# S právami správcu ostane iba krátky výsledok v registri.
function Vysledok { BezMien (Get-ItemProperty HKLM:\SOFTWARE\Zora).PoslednyBeh }
function Behy { @(Get-ChildItem HKLM:\SOFTWARE\Zora -ErrorAction SilentlyContinue).Count }

# Všetko, čo je v priečinku programu a v profile konta. S právami správcu sa tam nesmie pohnúť nič.
# Čas sa číta z každého súboru zvlášť, výpis priečinka ho vo Windows ukazuje s oneskorením.
function Subory {
    $script:odcitane = [DateTime]::UtcNow
    (Get-ChildItem $vedla, $profil -Recurse -Force | ForEach-Object { "$($_.FullName) $([IO.File]::GetLastWriteTimeUtc($_.FullName).ToString('HH:mm:ss.fff')) $($_.Length)" }) -join "`n"
}
function BezZapisu([string] $kto) { $pred = $odcitane; Rovnake $subory (Subory) "$kto zapísal do profilu konta alebo vedľa programu (beh od $($pred.ToString('HH:mm:ss.fff')))" }

# ---- stav ----

$konta = '^(pripony|obsah|minimalizacia|maska|efekty|ikony|zvuky|lepkave|pozadie|katalog HKCU)'
function Cast([string] $stav, [bool] $konto) { ($stav -split "`r?`n" | Where-Object { ($_ -match $konta) -eq $konto }) -join "`n" }
function Rozdiel([string] $a, [string] $b) { (Compare-Object ($a -split "`r?`n") ($b -split "`r?`n") | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }) -join '; ' }
function Rovnake([string] $caka, [string] $je, [string] $naco) { Over ($caka -eq $je) "${naco}: $(Rozdiel $caka $je)" }

function VratOknom {
    Spusti
    Potvrdenie '^Vrátiť zmeny$' 'Naozaj vrátiť posledné zmeny?'
    Stlac (Tlacidlo '^Vrátiť zmeny$')
    Nadpis 'Hotovo'
    Zatvor
    Rovnake $pred (StavPocitaca) 'pôvodný stav po vrátení nie je presný'
    # WebView2 svoje súbory chvíľu dopisuje aj po zatvorení okna.
    Start-Sleep 5
}

# Či Windows chráni disk a aké body má.
function Ochrana {
    $zapnuta = Get-ItemPropertyValue 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore' RPSessionInterval
    "${zapnuta}: $((Get-CimInstance -Namespace root/default SystemRestore).Description -join ', ')"
}

# Tlačidlo, ktoré otvára ponuku, sa čítačke hlási ako rozbaľovacie.
function Ponuka { (Tlacidlo '^Profil(:.*)?$').GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern).Expand(); $null = Pockaj 'ponuka Profil' { Tlacidlo '^Uložiť$' } 10 }
function Ulozene([string] $nazov) { $null = Pockaj "uložený $nazov" { MaText "^Profil „$nazov“ je uložený" } 15 }

# Odteraz sa Windows naozaj pýta a čaká na človeka.
function PytajSa([bool] $ano) {
    Set-ItemProperty $uac ConsentPromptBehaviorAdmin $(if ($ano) { 2 } else { $politika.ConsentPromptBehaviorAdmin })
    Set-ItemProperty $uac PromptOnSecureDesktop $(if ($ano) { 0 } else { $politika.PromptOnSecureDesktop })
}

try {
    $politika = Get-ItemProperty $uac
    if (Test-Path $profil) { Remove-Item $profil -Recurse -Force }
    New-Item -ItemType Directory $vedla | Out-Null
    Copy-Item $Zora "$vedla\Zora.exe"
    tzutil /s 'Pacific Standard Time'
    PripravKonto
    # Na čistom stroji je vypnutá; ZORA ju má mať čo zakázať. Po desiatich minútach nečinnosti sa zastaví sama.
    Set-Service RemoteRegistry -StartupType Automatic
    Restart-Service RemoteRegistry
    $pred = StavPocitaca
    Over $pred.EndsWith('kód 0') "stav počítača sa nedá odčítať: $pred"

    # ---- okno uloží výber ----
    $bez = $katalog.settings | Where-Object id -eq 'pocitac.automaticke-prehravanie'
    $skupinaBez = ($katalog.groups | Where-Object id -eq $bez.group).name
    Spusti
    Stlac (Tlacidlo "^$skupinaBez")
    (Pockaj $bez.name { Policko $bez.name } 10).GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
    Stlac (Tlacidlo '^Sieť')
    Napis 'Nový názov skupiny' 'SKUPINA'
    Napis 'Nový názov počítača' 'PC-01'
    $null = Pockaj 'názov sa zaškrtne sám' { JeZaskrtnute 'Názov počítača' } 10
    Stlac (Tlacidlo '^Nočný režim$')
    Ponuka
    Stlac (Tlacidlo '^Uložiť$')
    Ulozene 'Zora'
    Over ([bool] (MaText 'Názov počítača sa neuložil')) 'okno nepovedalo, že názov počítača neuložilo'
    $text = Get-Content "$vedla\Zora.json" -Raw
    $obsah = $text | ConvertFrom-Json
    Over ($obsah.format -eq 1 -and $obsah.rezim -eq 'noc' -and $obsah.vzhlad -eq 'horizon' -and ($obsah.volby | Where-Object id -eq 'pocitac.skupina').text -eq 'SKUPINA') "profil: $text"
    Over ($obsah.volby.id -notcontains $bez.id -and -not $text.Contains('PC-01') -and $text -notmatch 'hesl') "v profile je, čo tam nepatrí: $text"
    Stlac (Tlacidlo '^Uložiť$')
    $null = Pockaj 'otázka na prepísanie' { MaText '^Profil „Zora“ už je\. Prepísať ho\?' } 10
    Stlac (Tlacidlo '^Zrušiť$')
    Stlac (Tlacidlo '^Uložiť ako…$')
    Napis 'Názov profilu' 'Dielňa 2'
    Stlac (Tlacidlo '^Uložiť profil$')
    Ulozene 'Dielňa 2'
    Zatvor
    Over (((Get-ChildItem $vedla -Name | Sort-Object) -join ', ') -eq 'Dielňa 2.json, logy, Zora.exe, Zora.json') "vedľa programu je: $((Get-ChildItem $vedla -Name) -join ', ')"

    # ---- nové okno ho načíta samo ----
    Spusti
    $null = Pockaj 'načítaný profil' { Tlacidlo '^Profil: Zora$' } 15
    $null = Tlacidlo '^Denný režim$'
    Stlac (Tlacidlo "^$skupinaBez")
    Over (-not (Pockaj 'voľby' { if (Policko $bez.name) { @{ ano = JeZaskrtnute $bez.name } } } 10).ano) 'voľba, ktorá v profile nie je, ostala zaškrtnutá'
    Stlac (Tlacidlo '^Sieť')
    $null = Pockaj 'skupina z profilu' { JeZaskrtnute 'Pracovná skupina' } 10
    Over (-not (JeZaskrtnute 'Názov počítača')) 'názov počítača sa vzal odnikiaľ'

    # ---- priečinok iba na čítanie ----
    icacls $vedla /deny "${env:USERNAME}:(OI)(CI)(WD,AD)" | Out-Null
    Ponuka
    Stlac (Tlacidlo '^Uložiť ako…$')
    Napis 'Názov profilu' 'Inde'
    Stlac (Tlacidlo '^Uložiť profil$')
    $ponuka = Pockaj 'ponuka iného miesta' { MaText '^Vedľa programu sa zapisovať nedá' } 10
    Stlac (Tlacidlo '^Uložiť do konta$')
    Ulozene 'Inde'
    Over ((Test-Path "$profil\profily\Inde.json") -and -not (Test-Path "$vedla\Inde.json")) 'profil nie je v konte'
    Zatvor
    $kod = BezOtazok '--iba-ukaz Zora'
    Over ($kod -eq '2') "iba ukáž z priečinka na čítanie: $kod"
    icacls $vedla /remove:d $env:USERNAME | Out-Null
    Rovnake $pred (StavPocitaca) 'ukladanie, načítanie alebo ukážka niečo zmenili'
    $dobre.Add("okno profil uložilo, nové okno načítalo; iba na čítanie: $ponuka")

    # ---- bez otázok pod prihláseným kontom ----
    Remove-Item "$profil\WebView2" -Recurse -Force
    $hodiny = [Diagnostics.Stopwatch]::StartNew()
    $kod = BezOtazok '--bez-otazok Zora'
    $sekund = [int] $hodiny.Elapsed.TotalSeconds
    $text = Zaznam $profil
    $plne = StavPocitaca
    Over ($kod -eq '0') "beh bez otázok skončil s kódom ${kod}: $text"
    Over ($text -match 'reštartuj počítač\. ZORA to bez otázok neurobí\.' -and $text -match '(?m)^Procesor: ') "v zázname chýba reštart alebo prehľad počítača: $text"
    foreach ($riadok in 'skupina = SKUPINA', 'pasmo = Central Europe Standard Time', 'pomoc = DWord 0', 'pripony skryte = DWord 0', 'efekty = 0 0 0') { Over ($plne -match "(?m)^$riadok") "po behu neplatí ${riadok}: $(Rozdiel $pred $plne)" }
    foreach ($stav in $pred, $plne) { $null = $stav -match '(?m)^prehravanie = .*$'; if ($prehravanie) { Rovnake $prehravanie $Matches[0] 'zmenila sa voľba, ktorá v profile nie je' }; $prehravanie = $Matches[0] }
    Over ((Zaznam $vedla) -eq $text -and $text.Contains('Bez otázok podľa profilu „Zora“')) "kópia záznamu vedľa programu: $text"
    Over (-not (Test-Path "$profil\WebView2")) 'beh bez otázok spustil WebView2'
    # Bod obnovenia podľa Windows: na čistom stroji je ochrana vypnutá a zapne sa až s ním.
    $bod = Ochrana
    Over ($bod -eq "1: ZORA: pred zmenami") "bod obnovenia po behu: $bod; $text"
    PytajSa $true
    $znova = BezOtazok '--bez-otazok "Dielňa 2"'
    $ukazka = BezOtazok '--iba-ukaz Zora'
    PytajSa $false
    $logov = @(Get-ChildItem "$profil\logy\log-*", "$vedla\logy\log-*" -Name)
    Over ($logov.Count -eq 4 -and @($logov -like '*-bez-zmeny.txt').Count -eq 2 -and (Behy) -eq 1) "opakované behy hromadia záznamy: $($logov -join ', '); v registri $(Behy)"
    Over ("$znova $ukazka" -eq '0 0') "druhý beh a ukážka, keď niet čo meniť: $znova $ukazka"
    Rovnake $plne (StavPocitaca) 'druhý beh niečo zmenil'
    VratOknom
    $bod = Ochrana
    Over ($bod -eq "0: ZORA: pred zmenami") "po vrátení má byť ochrana vypnutá a bod má ostať: $bod"
    $dobre.Add("pod kontom: kód 0 za $sekund s, druhý beh bez otázky Windows, vrátené presne, bod obnovenia ostal")

    # ---- povolenie nikto nepotvrdí ----
    PytajSa $true
    $kod = BezOtazok '--bez-otazok Zora' {
        $null = Pockaj 'otázka Windows' { Get-Process consent -ErrorAction SilentlyContinue } 60
        Start-Sleep 1
        taskkill /f /im consent.exe 2>&1 | Out-Null
    }
    PytajSa $false
    Over ($kod -eq '5') "bez povolenia: kód $kod, $(Zaznam $profil)"
    Rovnake (Cast $pred $false) (Cast (StavPocitaca) $false) 'bez povolenia sa zmenil počítač'
    VratOknom
    $dobre.Add('odmietnuté povolenie: kód 5, konto nastavené, počítač nedotknutý')

    # ---- s právami správcu ----
    $subory = Subory
    $kod = AkoSpravca '--bez-otazok Zora'
    $text = Vysledok
    $teraz = StavPocitaca
    Over ($kod -eq 6 -and $text -match 'kód 6' -and $text -match 'ZORA to bez otázok neurobí' -and $text -match 'Vynechané – ZORA beží s právami správcu.*konto\.pripony-suborov') "správca: kód $kod, $text"
    Over ($text -match '(?m)^Pred a po – Voľné miesto na disku s Windows: [\d,]+ GB → ' -and -not $text.Contains('Programy po štarte:')) "správca má porovnať iba miesto: $text"
    Rovnake (Cast $plne $false) (Cast $teraz $false) 'správca nenastavil počítač rovnako ako beh pod kontom'
    Rovnake (Cast $pred $true) (Cast $teraz $true) 'správca zmenil konto'
    $kod = AkoSpravca '--bez-otazok Zora'
    Over ($kod -eq 6 -and (Behy) -eq 1) "druhý beh správcu: kód $kod, behov v registri $(Behy)"
    BezZapisu 'správca'
    VratOknom

    # ---- pod kontom SYSTEM v relácii 0 ----
    $subory = Subory
    $kod, $sekund = AkoUloha @{ User = 'SYSTEM' } '--bez-otazok Zora'
    $text = Vysledok
    $teraz = StavPocitaca
    Over ($kod -eq '6' -and $text -match 'kód 6') "SYSTEM: kód $kod, $text"
    Rovnake (Cast $plne $false) (Cast $teraz $false) 'SYSTEM nenastavil počítač rovnako ako beh pod kontom'
    Rovnake (Cast $pred $true) (Cast $teraz $true) 'SYSTEM zmenil konto'
    BezZapisu 'SYSTEM'
    Over (-not (Test-Path "$env:SystemRoot\System32\config\systemprofile\AppData\Local\Zora")) 'v profile konta SYSTEM ostal priečinok'
    $dobre.Add("správca aj SYSTEM: kód 6, počítač rovnaký ako po behu pod kontom, konto ani súbory nedotknuté; SYSTEM za $sekund s; výsledok v registri ($($text.Length) znakov): $text")
    $zapis = AkoKonto "try { Set-ItemProperty HKLM:\SOFTWARE\Zora PoslednyBeh x -ErrorAction Stop; 'zapísal' } catch { 'odmietnuté' }"
    Over ($zapis -eq 'odmietnuté') "výsledok správcu vie konto prepísať: $zapis"
    VratOknom

    # ---- názov počítača iba z profilu s rovnakým menom ----
    foreach ($nazov in 'PC-01', 'Spolocny') { Set-Content "$vedla\$nazov.json" '{ "format": 1, "volby": [{ "id": "pocitac.nazov", "text": "PC-01" }, { "id": "pocitac.edge-na-pozadi" }] }' }
    $kod = AkoSpravca '--iba-ukaz Spolocny'
    $text = Vysledok
    Over ($kod -eq 2 -and $text -match 'Názov počítača sa nenastaví') "spoločný profil s názvom: kód $kod, $text"
    $kod = AkoSpravca '--bez-otazok PC-01'
    Over ($kod -eq 0 -and (StavPocitaca) -match '(?m)^nazov novy dns = String PC-01') "profil jedného počítača: kód $kod, $(Vysledok)"
    VratOknom
    $dobre.Add('názov počítača: zo spoločného profilu vynechaný (kód 2), z PC-01.json nastavený a vrátený')

    # ---- konto, pri ktorom nikto nesedí ----
    Set-Content "$vedla\Pomoc.json" '{ "format": 1, "volby": [{ "id": "pocitac.pomoc-na-dialku" }] }'
    # Konto správcu by úloha dostala rovno s jeho právami, preto bežné. Spúšťať úlohy smie táto skupina.
    $tajne = "$([guid]::NewGuid())A1"
    New-LocalUser zora-uloha -Password (ConvertTo-SecureString $tajne -AsPlainText -Force) | Out-Null
    Add-LocalGroupMember -SID S-1-5-32-559 -Member zora-uloha
    $kod, $sekund = AkoUloha @{ User = "$env:COMPUTERNAME\zora-uloha"; Password = $tajne } '--bez-otazok Pomoc'
    $text = Zaznam $vedla
    Over ($kod -eq '5' -and $text -match 'nikto nie je pri obrazovke') "úloha konta na pozadí: kód $kod za $sekund s, $text"
    Rovnake $pred (StavPocitaca) 'úloha konta na pozadí niečo zmenila'
    $dobre.Add("úloha konta na pozadí sa Windows nepýta: kód 5 za $sekund s")

    # ---- sieťový disk sa bez otázok nepripája ----
    Set-Content "$vedla\Disk.json" '{ "format": 1, "volby": [{ "id": "konto.sietovy-disk", "pismeno": "S", "cesta": "\\\\server\\adresar", "meno": "meno-konta" }, { "id": "pocitac.pomoc-na-dialku" }] }'
    $kod = BezOtazok '--iba-ukaz Disk'
    $text = Zaznam $profil
    Over ($kod -eq '2' -and $text -match 'Sieťový disk sa bez otázok nepripája' -and $text -notmatch 'meno-konta|adresar') "profil so sieťovým diskom: kód $kod, $text"
    $dobre.Add('sieťový disk v profile: vynechaný s vysvetlením, cesta ani meno v zázname nie sú')

    # ---- programy po štarte: použijú sa iba tie, ktoré tu sú ----
    $programy = { @(& pwsh -NoProfile -File "$PSScriptRoot/../../crates/zora-win/src/tests/programy.ps1" @args) }
    & $programy '-Vytvor' | Out-Null
    try {
        $predStartom = & $programy
        Set-Content "$vedla\Start.json" '{ "format": 1, "volby": [{ "id": "konto.run:ZoraSkuska\\konto žltá" }, { "id": "pocitac.run32:ZoraSkuska 32" }, { "id": "konto.run:Iný počítač" }, { "id": "pocitac.run:SecurityHealth" }] }'
        $kod = BezOtazok '--bez-otazok Start'
        $text = Zaznam $profil
        $nove = @(& $programy | Where-Object { $_ -notin $predStartom })
        Over ($kod -eq '0' -and $nove.Count -eq 2 -and -not ($nove -notmatch '= Binary 3 0 0 0 ')) "programy z profilu: kód $kod, $($nove -join '; '), $text"
        Over ($text -match 'chráni počítač' -and $text -match 'taký program nespúšťa') "záznam nehovorí, čo sa vynechalo: $text"
        VratOknom
        Over (-not (Compare-Object $predStartom (& $programy))) 'programy po štarte sa nevrátili presne'
        $kod = AkoSpravca '--bez-otazok Start'
        $nove = @(& $programy | Where-Object { $_ -notin $predStartom })
        Over ($kod -eq 6 -and "$nove" -match '^HKLM.*Run32 \[ZoraSkuska 32\] = Binary 3 0 0 0 [\d ]+$') "programy z profilu ako správca: kód $kod, $($nove -join '; '), $(Vysledok)"
        VratOknom
        Over (-not (Compare-Object $predStartom (& $programy))) 'programy po štarte sa po behu správcu nevrátili presne'
    } finally { & $programy '-Zmaz' | Out-Null; Remove-Item "$vedla\Start.json" -ErrorAction SilentlyContinue }
    $dobre.Add('programy po štarte z profilu: vypnuté iba tie, ktoré tu sú, ochrana nedotknutá, kód 0; ako správca iba počítač, kód 6')

    # ---- zlý profil a zlé zadanie ----
    Set-Content "$vedla\Heslo.json" '{ "format": 1, "heslo": "<tajne-7>", "volby": [] }'
    Copy-Item "$vedla\Pomoc.json" "$praca\cudzie.json"
    New-Item -ItemType SymbolicLink "$vedla\Odkaz.json" -Target "$praca\cudzie.json" | Out-Null
    foreach ($zle in ('--bez-otazok Heslo', 'pole na heslo'), ('--bez-otazok Odkaz', 'obyčajný súbor'), ('--bez-otazok ..\cudzie', 'V názve profilu'), ('--bez-otazok', 'Nerozumiem'), ('Zora', 'Nerozumiem'), ('--bez-otazok Inde', 'vedľa programu nie je')) {
        $kod = AkoSpravca $zle[0]
        $text = Vysledok
        Over ($kod -eq 4 -and $text.Contains($zle[1])) "$($zle[0]): kód $kod, $text"
    }
    Rovnake $pred (StavPocitaca) 'zlý profil niečo zmenil'
    $dobre.Add('heslo v profile, odkaz, cesta, preklep a profil uložený v konte: kód 4')

    # ---- zo zdieľaného priečinka iba na čítanie ----
    try {
        New-SmbShare zora-skuska -Path $vedla -ReadAccess "$env:COMPUTERNAME\$env:USERNAME" | Out-Null
        $kod = BezOtazok '--iba-ukaz Zora' $null (('\' * 2) + 'localhost\zora-skuska\Zora.exe')
        $text = Zaznam $profil
        $dobre.Add("zo siete iba na čítanie: --iba-ukaz kód $kod, $(($text -split "`r`n" | Where-Object { $_ -match '^Počet' }) -join ' ')")
        Over ($kod -eq '2') "zo siete: kód $kod, $text"
    } finally { Remove-SmbShare zora-skuska -Force -ErrorAction SilentlyContinue }
} catch {
    $vidno = try { (Texty | ForEach-Object { $_.Substring(0, [Math]::Min(60, $_.Length)) }) -join ' | ' } catch { 'nič' }
    $vidno = $vidno -replace [regex]::Escape($env:LOCALAPPDATA), '%LOCALAPPDATA%'
    Oznam error "Profil: riadok $(([regex]::Matches($_.ScriptStackTrace, 'profil\.ps1: \w+ (\d+)') | ForEach-Object { $_.Groups[1].Value }) -join ' < ')" "$_`nv okne vidno: $vidno`nprešlo:`n$($dobre -join "`n")"
    if ($proces) { Stop-Process -Id $proces.Id -Force -ErrorAction SilentlyContinue }
    exit 1
} finally {
    if ($politika) { PytajSa $false }
    Remove-LocalUser zora-uloha -ErrorAction SilentlyContinue
}
Oznam notice 'Profil a beh bez otázok' ($dobre -join "`n")
exit 0

# Podrobný denník a správa pre vývojára v hotovom Zora.exe na Windows 11: bežný beh, násilné ukončenie
# okna aj skrytej časti, naschvál spôsobené pády, správa z okna aj bez okna a vypnutý denník.
#
# Mení Windows a heslo konta, preto patrí iba na jednorazový stroj.
param(
    [Parameter(Mandatory)] [string] $Zora,
    # Ten istý program zostavený s voľbou skusobny-pad.
    [Parameter(Mandatory)] [string] $Pad,
    # Kam uložiť skutočnú správu na prezretie.
    [string] $Priklad
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') {
    Write-Output '::error::táto skúška mení Windows, spúšťaj ju iba na jednorazovom stroji'
    exit 1
}
. $PSScriptRoot/spolocne.ps1
Add-Type -Namespace Zora -Name Hlasenie -MemberDefinition @'
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string druh, string nazov);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr okno, IntPtr za, string druh, string nazov);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int InternalGetWindowText(IntPtr okno, System.Text.StringBuilder text, int dlzka);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr okno, uint sprava, IntPtr a, IntPtr b);
'@

$praca = "$env:SystemDrive\zora-dennik"
$vedla = "$praca\program"
$profil = "$env:LOCALAPPDATA\Zora"
$dobre = [Collections.Generic.List[string]]::new()

# Súbor môže byť ešte otvorený, preto sa číta tak, že jeho pisateľovi neprekáža.
function Precitaj([string] $cesta) {
    $prud = [IO.File]::Open($cesta, 'Open', 'Read', 'ReadWrite,Delete')
    try { [IO.StreamReader]::new($prud, [Text.UTF8Encoding]::new($false, $true)).ReadToEnd() } finally { $prud.Dispose() }
}

function BezMien([string] $text, [string] $kde) {
    foreach ($tajne in $env:USERNAME, $env:COMPUTERNAME, ('\' * 2), 'TAJNA-SKUP') {
        if ($text.Contains($tajne, 'OrdinalIgnoreCase')) {
            $riadky = $text -split "`r`n" | Where-Object { $_.Contains($tajne, 'OrdinalIgnoreCase') } | Select-Object -First 3
            throw "v súbore $kde je, čo tam nepatrí: $(($riadky -join ' | ').Replace($tajne, '<TU>', 'OrdinalIgnoreCase'))"
        }
    }
    $text
}

function Denniky([string] $priecinok = $profil) { @(Get-ChildItem "$priecinok\logy\dennik-*" -ErrorAction SilentlyContinue | Sort-Object LastWriteTimeUtc, Name) }

# Posledný denník; `$cely` hovorí, či sa má končiť normálne.
function Dennik([bool] $cely = $true) {
    $subor = (Denniky)[-1]
    $text = BezMien (Precitaj $subor.FullName) $subor.Name
    Over ($text.TrimEnd().EndsWith('  Koniec denníka.') -eq $cely) "denník $($subor.Name) má byť celý: ${cely}: $text"
    $text
}

function Obsahuje([string] $text, [string[]] $vzory) { foreach ($vzor in $vzory) { Over ($text -match "(?m)$vzor") "chýba <$vzor>: $text" } }

function SpustiIne([string] $subor) {
    $script:proces = Start-Process $subor -Credential $konto -WorkingDirectory $praca -PassThru -LoadUserProfile
    CakajNaOkno
}

# Systémové okienko „ZORA“: vráti jeho text a zavrie ho.
function Hlasenie($proces) {
    $okienko = Pockaj 'okienko ZORA' { $najdene = [Zora.Hlasenie]::FindWindowW('#32770', 'ZORA'); if ($najdene -ne [IntPtr]::Zero) { $najdene } } 60
    Start-Sleep -Milliseconds 500
    $riadky = @()
    $cast = [IntPtr]::Zero
    while (($cast = [Zora.Hlasenie]::FindWindowExW($okienko, $cast, 'Static', [NullString]::Value)) -ne [IntPtr]::Zero) {
        $text = [Text.StringBuilder]::new(4096)
        $null = [Zora.Hlasenie]::InternalGetWindowText($cast, $text, 4096)
        $riadky += $text.ToString()
    }
    $null = [Zora.Hlasenie]::PostMessageW($okienko, 0x111, [IntPtr] 1, [IntPtr]::Zero)
    $null = [Zora.Hlasenie]::PostMessageW($okienko, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
    if (-not $proces.WaitForExit(15000)) {
        # Okienko kreslí systém a zavrieť sa skúške nemusí dať.
        Stop-Process -Id $proces.Id -Force
        $null = $proces.WaitForExit(5000)
        $script:nezavrete++
    }
    ($riadky -join ' ').Trim()
}

function Ponuka {
    (Tlacidlo '^Nastavenia$').GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
    $null = Pockaj 'ponuka Nastavenia' { Tlacidlo '^Vytvoriť správu$' } 10
}

function Prepni([string] $nazov) { (Policko $nazov).GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle() }

function Nastav {
    Potvrdenie '^Spustiť vybrané$' 'Naozaj to nastaviť?'
    Stlac (Tlacidlo '^Nastaviť \d+')
}

function Vrat {
    Potvrdenie '^Vrátiť zmeny$' 'Naozaj vrátiť posledné zmeny?'
    Stlac (Tlacidlo '^Vrátiť zmeny$')
}

function BezOtazok([string] $parametre) {
    $beh = Start-Process "$vedla\Zora.exe" -ArgumentList $parametre -Credential $konto -WorkingDirectory $praca -PassThru -LoadUserProfile
    Over $beh.WaitForExit(240000) 'beh bez otázok neskončil'
    $beh.ExitCode
}

try {
    if (Test-Path $profil) { Remove-Item $profil -Recurse -Force }
    if (Test-Path HKLM:\SOFTWARE\Zora) { Remove-Item HKLM:\SOFTWARE\Zora -Recurse -Force }
    New-Item -ItemType Directory $vedla | Out-Null
    Copy-Item $Zora "$vedla\Zora.exe"
    foreach ($kde in 'okno', 'prikaz', 'skryta-cast') { Copy-Item $Pad "$vedla\pad-$kde.exe" }
    tzutil /s 'Pacific Standard Time'
    PripravKonto
    $pred = StavPocitaca

    # ---- bežný beh ----
    $casy = 1..3 | ForEach-Object {
        Spusti
        Zatvor
        $text = Dennik
        [int] [regex]::Match($text, '(?m)^ *(\d+)  program je pripravený').Groups[1].Value
    }
    Obsahuje $text '^ZORA \d+\.\d+\.\d+, commit \w+ – denník, okno\r?$', '^Windows: 11 .*zostava \d+', '^Práva: bežné, prihlásené konto', '^Program beží z: miestny disk', '^WebView2: \d+\.\d+', '  okno: vytvorené', '  stránka: načítaná', '  overview: ', '  inspect: v poriadku, \d+ ms', '  okno: obrazovka choice', '^ +\d+      Treba zmeniť \(\d+\): '
    Over ($text -notmatch 'CHYBA|PÁD') "v bežnom behu je chyba: $text"
    $kopia = (Denniky $vedla)[-1]
    Over ((Precitaj $kopia.FullName) -eq $text -and $kopia.Name -match "^dennik-$env:COMPUTERNAME-\d{4}-\d\d-\d\d-\d{6}(-\d+)?\.txt$") "kópia vedľa programu je iná: $($kopia.Name)"
    $start = ($text -split "`r`n" | Where-Object { $_ -match 'pripravený|vytvorené|načítaná|overview|inspect: v' } | Select-Object -First 5 | ForEach-Object { $_.Trim() }) -join '; '
    $dobre.Add("štart podľa denníka: $start; čas do pripraveného programu aj s denníkom: $($casy -join ', ') ms")

    Spusti
    Stlac (Tlacidlo '^Sieť')
    Napis 'Nový názov skupiny' 'TAJNA-SKUP'
    $null = Pockaj 'skupina sa zaškrtne sama' { JeZaskrtnute 'Pracovná skupina' } 10
    Napis 'Nový názov skupiny' ''
    Nastav
    Nadpis 'Hotovo'
    Vrat
    Nadpis 'Hotovo'
    Zatvor
    Over ((StavPocitaca) -eq $pred) 'po vrátení nie je pôvodný stav'
    $bezny = Dennik
    Obsahuje $bezny '  človek: stlačil „Sieť“', '  človek: stlačil „Spustiť vybrané“ \[run\]', '  okno: obrazovka confirm\r?$', '  apply: začiatok', '  zápis CurrentUser\\Software\\.* prijatý, overuje sa', '  beh: začína sa pocitac\.', '  beh: \d+/\d+ konto\.pripony-suborov: Zmenené', '  skrytá časť: spustená, ', '  skrytá časť: skončila, kód 0', '  beh: Hotovo', '  beh: podrobnosti sú v zázname log-<počítač>-', '  undo: v poriadku'
    $dobre.Add("nastavenie a vrátenie: $(($bezny -split "`n").Count) riadkov, $($bezny.Length) znakov")

    # ---- okno niekto násilne ukončí ----
    Spusti
    Stop-Process -Id $proces.Id -Force
    Start-Sleep 2
    $null = Dennik $false
    Spusti
    Over ([bool] (MaText '^Minulé spustenie ZORY sa neskončilo normálne')) 'okno nepovedalo, že minulé spustenie sa neskončilo'
    # Druhé okno popri bežiacom prvom nie je pád.
    $prve = $proces, $okno
    Spusti
    $medzi = [bool] (MaText '^Minulé spustenie')
    Zatvor
    $proces, $okno = $prve
    Over (-not $medzi) 'bežiace okno sa pokladá za spadnuté'

    # ---- správa z okna ----
    Ponuka
    Napis 'Čo sa stalo? Písať nemusíš. Heslá sem nepatria.' "Okno zmizlo. Konto $env:USERNAME."
    Stlac (Tlacidlo '^Prezrieť obsah$')
    $null = Pockaj 'obsah správy' { MaText 'Toto sa uloží\.' } 60
    Over (-not (Get-ChildItem "$vedla\logy\sprava-*" -ErrorAction SilentlyContinue)) 'prezretie správu uložilo'
    Stlac (Tlacidlo '^Vytvoriť správu$')
    $null = Pockaj 'uložená správa' { MaText '^Správa je uložená: ' } 60
    $sprava = @(Get-ChildItem "$vedla\logy\sprava-*")
    Over ($sprava.Count -eq 1 -and $sprava[0].Name -match "^sprava-$env:COMPUTERNAME-\d{4}-\d\d-\d\d-\d{6}\.txt$") "správy: $($sprava.Name -join ', ')"
    $text = BezMien (Precitaj $sprava[0].FullName) $sprava[0].Name
    Obsahuje $text 'správa pre vývojára', 'Okno zmizlo\. Konto <konto>\.', '^===== Voľby, programy a aplikácie =====', '^pocitac\.casove-pasmo – Treba zmeniť', '^odobraté aplikácie: žiadne', '^Procesor: ', '^Rýchle spustenie: .*HiberbootEnabled: \d', '^===== Záznam log-<počítač>-', '^===== Denník dennik-<počítač>-', 'koniec v ňom chýba'
    Over (([regex]::Matches($text, '(?m)^===== Denník ')).Count -eq 2) 'v správe nie sú dva denníky'
    if ($Priklad) { Copy-Item $sprava[0].FullName $Priklad }
    Stlac (Tlacidlo '^Ukázať súbor$')
    Start-Sleep 3
    Over (-not (MaText 'Priečinok sa nepodarilo otvoriť')) 'priečinok so správou sa neotvoril'
    Zatvor
    $dobre.Add("ukončené okno: ďalší štart to povedal; správa $([Math]::Round($text.Length / 1KB)) KB")

    # ---- skrytú časť niekto násilne ukončí ----
    Spusti
    Nastav
    $skryta = Pockaj 'skrytá časť' { Get-Process Zora -ErrorAction SilentlyContinue | Where-Object Id -NE $proces.Id | Select-Object -First 1 } 30
    # Skôr, než okno vie, že beží, by sa skúšal iba neúspešný štart.
    $null = Pockaj 'spustená skrytá časť v denníku' { (Dennik $false).Contains('skrytá časť: spustená') } 30
    Stop-Process -Id $skryta.Id -Force -ErrorAction SilentlyContinue
    $null = Pockaj 'súhrn' { MaText '^(Hotovo iba čiastočne|Nepodarilo sa|Hotovo)$' } 120
    Start-Sleep 1
    $zabita = Dennik $false
    Obsahuje $zabita '  skrytá časť: skončila, kód '
    $kod = [regex]::Match($zabita, 'skrytá časť: skončila, kód (\d+)').Groups[1].Value
    Over ($kod -ne '0') "skrytá časť skončila skôr, než ju skúška ukončila: $zabita"
    # Keď ju skúška ukončí skôr, než sa pustila do prvej voľby, voľby počítača sa iba vynechajú.
    if (MaText 'voľba mohla ostať zmenená') { $null = Tlacidlo '^Nepodarilo sa niečo\?' }
    while (-not (MaText '^Niet čo vrátiť')) {
        if (MaText '^(Hotovo|Hotovo iba čiastočne|Nepodarilo sa|Nevrátilo sa nič)$') { Stlac (Tlacidlo '^Späť na výber$'); $null = Pockaj 'výber' { Tlacidlo '^Spustiť vybrané$' } 10; Start-Sleep 2 }
        Stlac (Tlacidlo '^Vrátiť zmeny$')
        $null = Pockaj 'plán vrátenia' { MaText '^(Niet čo vrátiť|Naozaj vrátiť posledné zmeny\?)' } 30
        if (MaText '^Naozaj vrátiť') { Start-Sleep 1; Stlac (Tlacidlo '^(Vrátiť zmeny|Uzavrieť beh)$'); $null = Pockaj 'súhrn' { MaText '^(Hotovo|Hotovo iba čiastočne|Nepodarilo sa|Nevrátilo sa nič)$' } 120 }
    }
    Zatvor
    Over ((StavPocitaca) -eq $pred) 'po ukončení skrytej časti sa všetko nevrátilo'
    $dobre.Add("ukončená skrytá časť: v denníku kód $kod, všetko sa vrátilo")

    # ---- pád skrytej časti ----
    SpustiIne "$vedla\pad-skryta-cast.exe"
    Nastav
    $null = Pockaj 'súhrn' { MaText '^(Hotovo iba čiastočne|Nepodarilo sa)$' } 120
    Start-Sleep 1
    $text = Dennik $false
    Obsahuje $text '  skrytá časť: skončila, kód 101', '  CHYBA skrytej časti: zora-helper/src/windows\.rs:\d+: naschvál, skryta-cast\r?$'
    $vRegistri = BezMien (Get-ItemProperty HKLM:\SOFTWARE\Zora).PoslednaChyba 'registra'
    Stlac (Tlacidlo '^Späť na výber$')
    $null = Pockaj 'výber' { Tlacidlo '^Vrátiť zmeny$' } 10
    Start-Sleep 2
    Vrat
    Nadpis 'Hotovo'
    Zatvor
    Over ((StavPocitaca) -eq $pred) 'po páde skrytej časti sa konto nevrátilo'
    $dobre.Add("pád skrytej časti: $vRegistri")

    # ---- pád príkazu: okno žije ďalej a povie to ----
    SpustiIne "$vedla\pad-prikaz.exe"
    (Tlacidlo '^Návrh').GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
    $null = Pockaj 'vlastná chyba' { MaText 'ZORA pri tom urobila vlastnú chybu' } 20
    Zatvor
    Obsahuje (Dennik) '  PÁD app/src/main\.rs:\d+: naschvál|  PÁD zora-helper/src/windows\.rs:\d+: naschvál, prikaz', '  CHYBA audit po \d+ ms: ZORA pri tom'

    # ---- pád okna: okienko povie, kde je denník, a ďalší štart ponúkne správu ----
    $nezavrete = 0
    SpustiIne "$vedla\pad-okno.exe"
    $null = (Get-Process -Id $proces.Id).CloseMainWindow()
    $hlasenie = Hlasenie $proces
    Over ($hlasenie -match 'ZORA sa nečakane ukončila' -and $hlasenie -match 'logy\\dennik-') "okienko po páde: $hlasenie"
    $text = Dennik $false
    Obsahuje $text '  PÁD zora-helper/src/windows\.rs:\d+: naschvál, okno'
    Spusti
    Over ([bool] (MaText '^Minulé spustenie ZORY sa neskončilo normálne')) 'po páde okno nič neponúklo'

    # ---- vypnutý denník ----
    Ponuka
    Prepni 'Podrobný denník'
    $null = Pockaj 'vypnutý denník' { MaText '^Podrobný denník je vypnutý\.$' } 10
    $pocet = (Denniky).Count
    Zatvor
    Obsahuje (Dennik) '  Podrobný denník sa vypol\.'
    Spusti
    Ponuka
    Over (-not (JeZaskrtnute 'Podrobný denník')) 'vypnutie si ZORA nezapamätala'
    Zatvor
    $null = BezOtazok '--iba-ukaz nie-je'
    Over ((Denniky).Count -eq $pocet) 'vypnutý denník založil súbor'
    SpustiIne "$vedla\pad-okno.exe"
    $null = (Get-Process -Id $proces.Id).CloseMainWindow()
    $null = Hlasenie $proces
    Obsahuje (Dennik $false) 'Podrobný denník je vypnutý, toto je iba údaj o chybe\.', '  PÁD '
    Over ((Denniky).Count -eq [Math]::Min(10, $pocet + 1)) 'pád pri vypnutom denníku nezaložil práve jeden súbor'
    Spusti
    Over ([bool] (MaText '^Minulé spustenie ZORY')) 'po páde s vypnutým denníkom okno nič neponúklo'
    # Voľba ide do profilu a platí aj tam, kde ju konto nemá.
    (Tlacidlo '^Profil(:.*)?$').GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
    Stlac (Pockaj 'uloženie' { Tlacidlo '^Uložiť$' } 10)
    $null = Pockaj 'uložený profil' { MaText '^Profil „Zora“ je uložený' } 15
    Ponuka
    Prepni 'Podrobný denník'
    $null = Pockaj 'zapnutý denník' { MaText '^Podrobný denník je zapnutý\.$' } 10
    Zatvor
    $ulozene = Get-Content "$vedla\Zora.json" -Raw | ConvertFrom-Json
    Over ($ulozene.format -eq 2 -and $ulozene.dennik -eq $false) 'v profile nie je vypnutý denník'
    Over (-not (Test-Path "$profil\dennik-vypnuty")) 'zapnutie denníka si konto nezapamätalo'
    Get-ChildItem "$profil\logy\dennik-*", "$vedla\logy\dennik-*" | Remove-Item
    $kod = BezOtazok '--iba-ukaz Zora'
    Over ($kod -eq 2 -and -not (Denniky)) "beh podľa profilu s vypnutým denníkom: kód $kod, $((Denniky).Name -join ', ')"
    Set-Content "$vedla\Zora.json" '{ "format": 1, "volby": [{ "id": "pocitac.pomoc-na-dialku" }] }'
    $kod = BezOtazok '--iba-ukaz Zora'
    Obsahuje (Dennik) 'denník, beh bez otázok', '  beh: Iba ukážka', "  návratový kód $kod"
    Remove-Item "$vedla\Zora.json"
    $dobre.Add('vypnutý denník: žiadny súbor, pád áno; voľba platí z konta, z profilu aj bez otázok')

    # ---- zmazanie denníkov ----
    Spusti
    Ponuka
    Stlac (Tlacidlo '^Zmazať denníky$')
    Stlac (Pockaj 'otázka' { Tlacidlo '^Zmazať$' } 10)
    $null = Pockaj 'zmazané denníky' { MaText '^Denníky sú zmazané\.$' } 15
    Over ((Denniky).Count -eq 1 -and @(Get-ChildItem "$vedla\logy\sprava-*").Count -eq 1) "po zmazaní ostalo: $((Denniky).Name -join ', ')"
    Zatvor

    # ---- správa bez okna, aj keď okno práve visí ----
    Spusti
    $visi = $proces
    Start-Process (Get-Command pwsh).Source -Credential $konto -WorkingDirectory $praca -LoadUserProfile -ArgumentList '-NoProfile', '-NonInteractive', '-Command', "Start-Process '$vedla\Zora.exe' '--sprava' -Verb RunAs"
    $spravca = Pockaj 'program s právami správcu' { Get-Process Zora -ErrorAction SilentlyContinue | Where-Object Id -NE $visi.Id | Select-Object -First 1 } 60
    $odmietnutie = Hlasenie $spravca
    Over ($odmietnutie -match 'nevytvorí' -and @(Get-ChildItem "$vedla\logy\sprava-*").Count -eq 1) "s právami správcu: $odmietnutie"
    # Taký záznam o páde, aký do prehliadača udalostí píše Windows.
    $udalost = [Diagnostics.EventInstance]::new(1000, 100, 'Error')
    [Diagnostics.EventLog]::WriteEvent('Application Error', $udalost, [object[]] ('Zora.exe', '0.0.1', '6789abcd', 'ntdll.dll', '26200.1', '12345678', 'c0000005', '0000abcd', "$env:USERPROFILE\Zora.exe"))
    $prehliadace = @(Get-Process msedgewebview2 -ErrorAction SilentlyContinue).Count
    $hodiny = [Diagnostics.Stopwatch]::StartNew()
    $bez = Start-Process "$vedla\Zora.exe" '--sprava' -Credential $konto -WorkingDirectory $praca -PassThru -LoadUserProfile
    $null = Pockaj 'správa bez okna' { @(Get-ChildItem "$vedla\logy\sprava-*").Count -eq 2 } 90
    $trvanie = $hodiny.ElapsedMilliseconds
    Over (@(Get-Process msedgewebview2 -ErrorAction SilentlyContinue).Count -eq $prehliadace) 'správa bez okna spustila WebView2'
    $hlasenie = Hlasenie $bez
    Over ($hlasenie -match 'Správa pre vývojára je v súbore' -and $hlasenie -match 'sprava-') "okienko: $hlasenie"
    $nudzova = Get-ChildItem "$vedla\logy\sprava-*" | Sort-Object LastWriteTimeUtc | Select-Object -Last 1
    $text = BezMien (Precitaj $nudzova.FullName) $nudzova.Name
    Obsahuje $text '^===== Denník ', '  overview: ', '^pocitac\.casove-pasmo – '
    $windowsPady = [regex]::Match($text, '(?s)===== Čo si o páde Zora\.exe zapísal Windows =====\r\n(.*?)\r\n\r\n').Groups[1].Value -replace '\s+', ' '
    Over ($windowsPady -match '\(svetový čas\) Zora\.exe .*c0000005 .*%USERPROFILE%\\Zora\.exe$') "pád z prehliadača udalostí: $windowsPady"
    $proces = $visi
    Zatvor
    Over ((BezOtazok '--sprava x') -eq 4) 'nadbytočný parameter prešiel'
    $dobre.Add("--sprava: $trvanie ms, bez WebView2; ako správca: $odmietnutie; pády podľa Windows: $windowsPady; nezavretých okienok: $nezavrete")

    # ---- v žiadnom súbore nie sú mená ----
    $vsetky = Get-ChildItem "$profil\logy", "$vedla\logy" -File
    foreach ($subor in $vsetky) { $null = BezMien (Precitaj $subor.FullName) $subor.Name }
    Over ((StavPocitaca) -eq $pred) 'skúška niečo zmenila'
    $dobre.Add("bez mien a ciest v sieti: $($vsetky.Count) súborov")
} catch {
    $vidno = try { (Texty | ForEach-Object { $_.Substring(0, [Math]::Min(60, $_.Length)) }) -join ' | ' } catch { 'nič' }
    $vidno = $vidno -replace [regex]::Escape($env:LOCALAPPDATA), '%LOCALAPPDATA%'
    Oznam error "Denník: riadok $(([regex]::Matches($_.ScriptStackTrace, 'dennik\.ps1: \w+ (\d+)') | ForEach-Object { $_.Groups[1].Value }) -join ' < ')" "$_`nv okne vidno: $vidno`nprešlo:`n$($dobre -join "`n")"
    exit 1
} finally {
    Get-Process Zora, pad-* -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
}
Oznam notice 'Denník a správa pre vývojára' ($dobre -join "`n")
exit 0

# Spoločné časti skúšok okna: ovládanie cez UI Automation, tak ako čítačka obrazovky. Načíta sa
# bodkou, prvky hľadá v okne $okno procesu $proces.
[Console]::OutputEncoding = [Text.Encoding]::UTF8
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes

$stavyProgramov = 'Nie je v počítači', 'Už v počítači', 'Staršia verzia', 'Novšia verzia'
$stavyAplikacii = 'Je v konte', 'Nie je v konte'
$stavy = @('Treba zmeniť', 'Už nastavené', 'Netýka sa', 'Nedá sa zistiť', 'Nezadané') + $stavyProgramov + $stavyAplikacii

$uia = [Windows.Automation.AutomationElement]
$druhy = [Windows.Automation.ControlType]
$vsade = [Windows.Automation.TreeScope]::Descendants
$dieta = [Windows.Automation.TreeScope]::Children

function Over([bool] $plati, [string] $inak) { if (-not $plati) { throw $inak } }
function Podmienka($vlastnost, $hodnota) { [Windows.Automation.PropertyCondition]::new($vlastnost, $hodnota) }

function Prvky($druh) { $script:okno.FindAll($vsade, (Podmienka $uia::ControlTypeProperty $druh)) }

# Všetko, čo okno čítačke povie, v poradí na stránke: druh prvku a jeho názov.
function Obsah {
    $script:okno.FindAll($vsade, [Windows.Automation.Condition]::TrueCondition) | ForEach-Object {
        $udaje = $_.Current
        # prvok, ktorý medzitým zmizol, nemá ani názov
        if ("$($udaje.Name)".Trim()) {
            [pscustomobject]@{ Druh = $udaje.ControlType.ProgrammaticName -replace '^ControlType\.'; Nazov = $udaje.Name.Trim(); Prvok = $_ }
        }
    }
}

function Texty { (Obsah).Nazov }

function Tlacidlo([string] $vzor) {
    $najdene = Prvky $druhy::Button | Where-Object { $_.Current.Name -match $vzor } | Select-Object -First 1
    Over ($null -ne $najdene) "chýba tlačidlo $vzor"
    $najdene
}

function Policko([string] $nazov) { Prvky $druhy::CheckBox | Where-Object { $_.Current.Name -eq $nazov } }
function JeZaskrtnute([string] $nazov) { (Policko $nazov).GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Current.ToggleState -eq 'On' }

# Napíše text do poľa tak, ako to vie čítačka obrazovky.
function Napis([string] $pole, [string] $text) {
    $prvok = Pockaj "pole $pole" { Prvky $druhy::Edit | Where-Object { $_.Current.Name -eq $pole } } 10
    $prvok.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($text)
}

function Stlac($tlacidlo) { $tlacidlo.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() }

# Vyberie možnosť v prepínači a počká, kým ju prepínač ukazuje. Zatvorený prepínač svoje možnosti
# čítačke neukáže, preto ho najprv otvorí. Kde to nejde, stlačí klávesy ako človek. Vráti, ako to šlo.
Add-Type -AssemblyName System.Windows.Forms
function Vyber([string] $prepinac, [string] $nazov, [int] $poradie) {
    $prvok = Prvky $druhy::ComboBox | Where-Object { $_.Current.Name -eq $prepinac }
    Over ($null -ne $prvok) "chýba prepínač $prepinac"
    $vybrany = { $prvok.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value -eq $nazov }
    $sposoby = [ordered]@{
        'z ponuky'  = {
            $prvok.GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
            $moznost = Pockaj 'možnosť v ponuke' {
                $uia::RootElement.FindAll($vsade, (Podmienka $uia::NameProperty $nazov)) | Where-Object { $_.Current.ControlType -eq $druhy::ListItem } | Select-Object -First 1
            } 5
            $moznost.GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Select()
        }
        'klávesmi' = {
            $prvok.SetFocus()
            [Windows.Forms.SendKeys]::SendWait('{HOME}' + '{DOWN}' * $poradie + '{ENTER}')
        }
    }
    $preco = @()
    foreach ($sposob in $sposoby.Keys) {
        try {
            & $sposoby[$sposob]
            $null = Pockaj 'prepnutie' $vybrany 5
            return $sposob
        } catch { $preco += "${sposob}: $_" }
    }
    throw "$nazov sa v prepínači $prepinac nedá vybrať – $($preco -join '; ')"
}

# Otvorí návrh pre tento počítač a počká naň. Vráti záver a po koľkých milisekundách ho vidno.
function OtvorNavrh {
    $hodiny = [Diagnostics.Stopwatch]::StartNew()
    (Tlacidlo '^Návrh').GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
    $zaver = Pockaj 'návrh pre tento počítač' { MaText '^(Slabší|Bežný|Výkonný) počítač: .+ (Hodí sa naň šablóna „|.*šablónu si preto vyber sám)' } 15
    $null = Pockaj 'výber šablóny' { Prvky $druhy::ComboBox | Where-Object { $_.Current.Name -eq 'Šablóna' } } 5
    $zaver, $hodiny.ElapsedMilliseconds
}

# Vyberie v otvorenom návrhu šablónu; $poradie je od nuly. Odporúčaná má pri názve poznámku, bez
# odporúčania je na začiatku ponuky ešte výzva.
function VyberSablonu($sablona, [int] $poradie, [string] $zaver) {
    # Slovenské úvodzovky by reťazec v dvojitých ukončili.
    if ($zaver.Contains('„' + $sablona.name + '“')) { $null = Vyber 'Šablóna' "$($sablona.name) – odporúčaná" $poradie }
    else { $null = Vyber 'Šablóna' $sablona.name ($poradie + $zaver.EndsWith('vyber sám.')) }
    $null = Pockaj 'opis šablóny' { (Texty) -contains $sablona.description } 10
}

# Okno sa počas čítania prekresľuje, zmiznutý prvok preto nie je chyba.
function Pockaj([string] $naco, [scriptblock] $kym, [int] $sekund = 60) {
    $dokedy = [DateTime]::UtcNow.AddSeconds($sekund)
    while ([DateTime]::UtcNow -lt $dokedy) {
        try { $vysledok = & $kym } catch { $vysledok = $null }
        if ($vysledok) { return $vysledok }
        Start-Sleep -Milliseconds 50
    }
    throw "nedočkal som sa: $naco"
}

# Počká na okno procesu $proces a na stav volieb v ňom.
function CakajNaOkno {
    # Názov okna rozhoduje: program má pri štarte na chvíľu aj pomocné okná.
    $moje = [Windows.Automation.AndCondition]::new((Podmienka $uia::ProcessIdProperty $proces.Id), (Podmienka $uia::NameProperty 'ZORA – nastavenie PC'))
    $stav = [Windows.Automation.OrCondition]::new([Windows.Automation.Condition[]]@(
            $stavy | ForEach-Object { Podmienka $uia::NameProperty $_ }))
    try {
        $null = Pockaj 'stav volieb' {
            $script:okno = $uia::RootElement.FindFirst($dieta, $moje)
            $okno.FindFirst($vsade, $stav)
        }
    } catch {
        $okna = $uia::RootElement.FindAll($dieta, [Windows.Automation.Condition]::TrueCondition) | ForEach-Object { "$($_.Current.Name) [$($_.Current.ProcessId)]" }
        $bezia = Get-Process Zora, msedgewebview2 -ErrorAction SilentlyContinue | ForEach-Object { "$($_.Name) $($_.Id)" }
        throw "$_; ZORA $($proces.Id) skončila: $($proces.HasExited) $($proces.ExitCode); okná: $($okna -join ', '); beží: $($bezia -join ', ')"
    }
}

# Program, jeho WebView2 a Dohľad. Podľa názvu a prepínača, lebo číslo rodiča mohol kedysi mať aj cudzí
# proces.
function Rodina([int] $id) {
    $vsetky = Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe' OR CommandLine LIKE '%--dohlad $id'"
    $moje = @($id)
    do { $pocet = $moje.Count; $moje = @($id) + @($vsetky | Where-Object { $_.ParentProcessId -in $moje -and $_.ProcessId -ne $id } | ForEach-Object ProcessId) } while ($moje.Count -ne $pocet)
    $moje
}

# Proces ZORY spustený s týmto prepínačom: skrytá časť, Dohľad alebo správa bez okna.
function CastZory([string] $prepinac) {
    Get-CimInstance Win32_Process -Filter "Name='Zora.exe'" | Where-Object { $_.CommandLine -like "*$prepinac*" } | ForEach-Object { Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue } | Select-Object -First 1
}

function Zatvor {
    $rodina = Rodina $proces.Id
    $null = (Get-Process -Id $proces.Id).CloseMainWindow()
    Over $proces.WaitForExit(20000) 'okno sa nezatvorilo'
    $zije = { Get-Process Zora, msedgewebview2 -ErrorAction SilentlyContinue | Where-Object Id -In $rodina }
    try { $null = Pockaj 'koniec procesov okna' { -not (& $zije) } 40 } catch {
        throw "$_; ostalo: $((& $zije | ForEach-Object { "$($_.Name) $($_.Id) od $($_.StartTime)" }) -join ', '); ZORA bola $($proces.Id)"
    }
}

function StavPocitaca { (& pwsh -NoProfile -File "$PSScriptRoot/../../crates/zora-win/src/tests/stav.ps1" | Out-String) + "kód $LASTEXITCODE" }

# Voľby, ktoré sa podľa nástrojov Windows tohto stroja netýkajú: Wi-Fi bez karty (71 je Wi-Fi) a bod
# obnovenia, keď sa ochrana systému už používala a je vypnutá, napríklad po skúškach častí bez okna.
function NetykaSa {
    if (-not (Get-NetAdapter -IncludeHidden | Where-Object InterfaceType -EQ 71)) { 'pocitac.wifi-naplno' }
    $ochrana = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore' -ErrorAction SilentlyContinue
    if ($ochrana.SRInitDone -eq 1 -and $ochrana.RPSessionInterval -eq 0) { 'pocitac.bod-obnovenia' }
}

function Oznam([string] $druh, [string] $nazov, [string] $text) {
    $text = $text.Trim().Replace('%', '%25').Replace("`r", '').Replace("`n", '%0A')
    Write-Output "::$druh title=${nazov}::$text"
}

# ---- okno pod obyčajne prihláseným kontom, ako po dvojkliku ----

$uac = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System'

# Prihlásené konto bez práv správcu, teda obyčajný dvojklik. Vstavaného správcu UAC inak
# neobmedzuje. Náhodné heslo sa nikdy nevypíše a so strojom zanikne.
#
# Windows žiada zložitosť a heslo bez mena konta, preto je v ňom z každej skupiny aspoň jeden znak.
# Dĺžka je presne 14: pri dlhšom hesle sa `net user` pýta na potvrdenie a bez odpovede zlyhá. Rovnaké
# pravidlo má NoveHeslo v crates/zora-cli/tests/spolocne.ps1.
function PripravKonto {
    Set-ItemProperty $uac FilterAdministratorToken 1
    $skupiny = [char[]](65..90), [char[]](97..122), [char[]](48..57), [char[]] '!@#%^*_-+='
    $vyber = { param($znaky) $znaky[[Security.Cryptography.RandomNumberGenerator]::GetInt32($znaky.Count)] }
    do {
        $tajne = -join (@($skupiny | ForEach-Object { & $vyber $_ }) + @(1..10 | ForEach-Object { & $vyber ($skupiny | ForEach-Object { $_ }) }))
    } while ($tajne.Contains($env:USERNAME, 'OrdinalIgnoreCase'))
    net user $env:USERNAME $tajne | Out-Null
    Over ($LASTEXITCODE -eq 0) 'konto sa nepodarilo pripraviť'
    $script:konto = [pscredential]::new("$env:COMPUTERNAME\$env:USERNAME", (ConvertTo-SecureString $tajne -AsPlainText -Force))
}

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
    # Z prázdneho súboru je $null: príkaz bez výstupu nie je chyba.
    "$(Get-Content "$praca\konto.txt" -Raw)".Trim()
}

function Spusti {
    $script:proces = Start-Process "$vedla\Zora.exe" -Credential $konto -WorkingDirectory $praca -PassThru -LoadUserProfile
    CakajNaOkno
}

function MaText([string] $vzor) { Texty | Where-Object { $_ -match $vzor } | Select-Object -First 1 }

# Stlačí tlačidlo a počká na potvrdenie. Hneď po ukázaní potvrdenie schválne neplatí.
function Potvrdenie([string] $tlacidlo, [string] $nadpis) {
    Stlac (Tlacidlo $tlacidlo)
    $null = Pockaj $nadpis { (Texty) -contains $nadpis }
    Start-Sleep 1
}

function Nadpis([string] $ktory, [int] $sekund = 180) {
    $null = Pockaj $ktory { (Texty) -contains $ktory } $sekund
}

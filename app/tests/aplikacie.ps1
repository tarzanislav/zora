# Upratovanie Windows v hotovom Zora.exe na Windows 11: odobratie dvoch aplikácií prihlásenému kontu,
# druhý beh, vrátenie bez internetu, bežiaca aplikácia a balík, ktorý medzitým niekto odstránil. Okno beží
# bez práv správcu ako po obyčajnom dvojkliku. Čo konto má, hovorí Windows (baliky.ps1), nie ZORA.
#
# Mení aplikácie konta, zakladá ďalšie konto a na chvíľu odpojí sieť, preto patrí iba na jednorazový stroj.
param([Parameter(Mandatory)] [string] $Zora)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') {
    Write-Output '::error::táto skúška mení Windows, spúšťaj ju iba na jednorazovom stroji'
    exit 1
}
. $PSScriptRoot/spolocne.ps1
Add-Type -Namespace Zora -Name Odozva -MemberDefinition @'
    [DllImport("user32.dll")] public static extern IntPtr SendMessageTimeoutW(IntPtr okno, uint sprava, IntPtr a, IntPtr b, uint ako, uint cas, out IntPtr vysledok);
'@

$praca = "$env:SystemDrive\zora-aplikacie"
$vedla = "$praca\program"
$profil = "$env:LOCALAPPDATA\Zora"
$zaznam = "$profil\aplikacie.json"
$zoznam = (Get-Content "$PSScriptRoot/../../catalog/aplikacie.json" -Raw | ConvertFrom-Json).apps
$hra, $pocasie = $zoznam | Where-Object { $_.id -in 'aplikacia.solitaire', 'aplikacia.pocasie' }
$dobre = [Collections.Generic.List[string]]::new()

function Ps5([string] $prikaz) { (& powershell.exe -NoProfile -NonInteractive -Command "`$ProgressPreference = 'SilentlyContinue'; $prikaz" 2>&1 | Out-String).Trim() }
function Baliky {
    $text = & powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PSScriptRoot/baliky.ps1" | Out-String
    Over ($LASTEXITCODE -eq 0) "balíky sa nedajú odčítať: $text"
    $text | ConvertFrom-Json
}
function Jedna($stav, $aplikacia) { $stav.aplikacie | Where-Object id -EQ $aplikacia.id }
function Ostatne($stav) { ($stav.rodiny | Where-Object { $_ -notin $hra.family, $pocasie.family }) -join ' ' }
function RozdielOstatnych($pred, $po) { (Compare-Object ((Ostatne $pred) -split ' ') ((Ostatne $po) -split ' ') | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }) -join ', ' }
function Opis($stav) { ($stav.aplikacie | ForEach-Object { "$($_.id): $(if ($_.konto) { $_.konto } else { 'nie je v konte' }); iné kontá $(@($_.ine -split ' ' | Where-Object { $_ }).Count), nové $($_.nove), súbory $($_.priecinok), údaje $($_.udaje)" }) -join "`n" }

# Vykoná príkazy pod iným kontom, vždy bez práv správcu.
function AkoIny([pscredential] $kto, [string] $prikazy) {
    Set-Content "$praca\iny.ps1" "`$ProgressPreference = 'SilentlyContinue'; & { $prikazy } *> '$praca\iny.txt'"
    Remove-Item "$praca\iny.txt" -ErrorAction SilentlyContinue
    $beh = Start-Process powershell.exe -Credential $kto -WorkingDirectory $praca -PassThru -LoadUserProfile -ArgumentList '-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', "$praca\iny.ps1"
    Over $beh.WaitForExit(240000) 'príkazy iného konta neskončili'
    "$(Get-Content "$praca\iny.txt" -Raw)".Trim()
}

function OtvorUpratovanie { Stlac (Tlacidlo '^Upratovanie Windows'); $null = Pockaj 'skupina Upratovanie' { Policko $hra.name } 10 }
function Prepni([string] $nazov) { (Policko $nazov).GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle() }

# Nechá zaškrtnuté iba zadané aplikácie.
function IbaAplikacie([string[]] $mena) {
    foreach ($skupina in @(Prvky $druhy::Button | Where-Object { $_.Current.Name -match 'vybrané [1-9]\d* z \d+' } | ForEach-Object { $_.Current.Name -replace ' ?vybrané.*' })) {
        Stlac (Tlacidlo "^$([regex]::Escape($skupina))")
        Start-Sleep -Milliseconds 300
        foreach ($volba in Prvky $druhy::CheckBox) {
            $prepinac = $volba.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
            if ($prepinac.Current.ToggleState -eq 'On') { $prepinac.Toggle() }
        }
    }
    OtvorUpratovanie
    foreach ($meno in $mena) { Prepni $meno }
    $null = Pockaj 'výber aplikácií' { MaText "^$($mena.Count) vybran" } 10
}

# Stlačí tlačidlo a kým práca neskončí, skúša, či okno odpovedá. Vráti čas práce a najdlhšiu odpoveď.
function Pracuj([string] $tlacidlo, [string] $koniec) {
    $hlavne = (Get-Process -Id $proces.Id).MainWindowHandle
    $hodiny = [Diagnostics.Stopwatch]::StartNew()
    $najdlhsia = 0
    Stlac (Tlacidlo $tlacidlo)
    do {
        $otazka = [Diagnostics.Stopwatch]::StartNew()
        $odpoved = [IntPtr]::Zero
        $null = [Zora.Odozva]::SendMessageTimeoutW($hlavne, 0, [IntPtr]::Zero, [IntPtr]::Zero, 0, 10000, [ref] $odpoved)
        $najdlhsia = [Math]::Max($najdlhsia, $otazka.ElapsedMilliseconds)
        $hotovo = try { MaText '^(Hotovo|Hotovo iba čiastočne|Nepodarilo sa|Nevrátilo sa nič|Netrebalo zmeniť nič|Práca sa nezačala)$' } catch { $null }
        Over ($hodiny.Elapsed.TotalSeconds -lt 360) 'práca neskončila'
    } until ($hotovo)
    $trvalo = $hodiny.Elapsed.TotalSeconds
    Over ($hotovo -eq $koniec) "má byť $koniec, je ${hotovo}: $((Texty) -join ' | ')"
    Over ($najdlhsia -lt 1000) "okno počas práce $najdlhsia ms neodpovedalo"
    '{0:N1} s, okno odpovedalo do {1} ms' -f $trvalo, $najdlhsia
}
function NaVyber { Stlac (Tlacidlo '^Späť na výber$'); $null = Pockaj 'návrat na výber' { Tlacidlo '^Spustiť vybrané$' } 10; Start-Sleep 2; OtvorUpratovanie }

# Zakáže celú odchádzajúcu sieť. Zákaz má prednosť pred každým povolením; runner krátky výpadok znesie.
function Siet([bool] $ano) {
    if ($ano) { Remove-NetFirewallRule -Name zora-bez-siete -ErrorAction SilentlyContinue }
    else {
        Set-NetFirewallProfile -All -Enabled True
        $null = New-NetFirewallRule -Name zora-bez-siete -DisplayName zora-bez-siete -Direction Outbound -Action Block
    }
}
function MaSiet { try { $null = Invoke-WebRequest 'http://www.msftconnecttest.com/connecttest.txt' -TimeoutSec 8 -NoProxy; $true } catch { $false } }

try {
    if (Test-Path $profil) { Remove-Item $profil -Recurse -Force }
    New-Item -ItemType Directory $vedla | Out-Null
    Copy-Item $Zora "$vedla\Zora.exe"
    # Obchod na čistom stroji sám aktualizuje a dopĺňa aplikácie. Porovnávať sa má iba to, čo robí ZORA.
    New-Item HKLM:\SOFTWARE\Policies\Microsoft\WindowsStore -Force | Out-Null
    Set-ItemProperty HKLM:\SOFTWARE\Policies\Microsoft\WindowsStore AutoDownload 2 -Type DWord
    Stop-Service InstallService -Force -ErrorAction SilentlyContinue
    $zaciatok = Baliky
    foreach ($a in $hra, $pocasie) { Over ([bool] (Jedna $zaciatok $a).konto) "$($a.name) v konte nie je, niet čo skúšať:`n$(Opis $zaciatok)" }

    # ---- ďalšie konto s tými istými aplikáciami; nemá sa ho dotknúť nič ----
    PripravKonto
    $moje = $konto
    $tajne = 'Aa1' + [guid]::NewGuid().ToString('N').Substring(0, 11)
    net user zora-druhy $tajne /add | Out-Null
    Over ($LASTEXITCODE -eq 0) 'ďalšie konto nevzniklo'
    $druhe = [pscredential]::new("$env:COMPUTERNAME\zora-druhy", (ConvertTo-SecureString $tajne -AsPlainText -Force))
    $sidDruheho = (Get-LocalUser zora-druhy).SID.Value
    $registracia = AkoIny $druhe "'$($hra.family)', '$($pocasie.family)' | ForEach-Object { try { Add-AppxPackage -RegisterByFamilyName -MainPackage `$_ -ErrorAction Stop; 'ma' } catch { `$_.Exception.Message } }"
    $pred = Baliky
    $maDruhy = (Jedna $pred $hra).ine.Contains($sidDruheho) -and (Jedna $pred $pocasie).ine.Contains($sidDruheho)
    $dobre.Add("pred:`n$(Opis $pred)`nďalšie konto aplikácie $(if ($maDruhy) { 'má' } else { "nemá" })")
    Over $maDruhy "ďalšie konto aplikácie nedostalo: $registracia"
    # Údaje aplikácie v konte, o ktoré má človek podľa ZORY prísť.
    $udaje = "$env:LOCALAPPDATA\Packages\$($hra.family)\LocalState"
    New-Item -ItemType Directory $udaje -Force | Out-Null
    Set-Content "$udaje\zora-skuska.txt" 'rozohraná hra'
    # Na čistom stroji priečinok s údajmi ešte nebol, porovnáva sa až so stavom po jeho založení.
    $pred = Baliky

    # ---- výber: nič samo, každá aplikácia povie, čo človek stratí ----
    Spusti
    Over (-not (MaText 'Voľby konta sa nezmenia')) 'okno nebeží ako obyčajne prihlásené konto'
    OtvorUpratovanie
    Over ([bool] (MaText '^Úroveň Lite\. .*Rýchlejší počítač nebude')) 'chýba úvod skupiny'
    foreach ($a in $zoznam) {
        Over (-not (JeZaskrtnute $a.name)) "$($a.name) je vopred zaškrtnutá"
        (Policko $a.name).SetFocus()
        $null = Pockaj "čo človek stratí: $($a.name)" { (Texty) -contains $a.loses } 10
        $cakam = if ((Jedna $pred $a).konto) { 'Je v konte' } else { 'Nie je v konte' }
        Over ([bool] (MaText "^$cakam")) "$($a.name) má byť $cakam"
        $poznamka = MaText '^(Jej súbory ostanú|Pozor, iné konto|Či sa dá vrátiť)'
        $ostane = (Jedna $pred $a).nove -or (Jedna $pred $a).ine
        if ((Jedna $pred $a).konto -and $ostane) { Over ($poznamka -match '^Jej súbory ostanú') "$($a.name), o návrate: $poznamka" }
    }

    # ---- odobratie ----
    IbaAplikacie $hra.name, $pocasie.name
    Potvrdenie '^Spustiť vybrané$' 'Naozaj odobrať aplikácie?'
    $pozor = MaText '^Pozor! Odoberú sa 2 aplikácie aj s údajmi, ktoré majú v tvojom konte: '
    Over ($pozor -and $pozor.Contains("$($hra.name), $($pocasie.name). Údaje sa už vrátiť nedajú.")) "upozornenie: $pozor"
    $teraz = Opis (Baliky)
    Over ($teraz -eq (Opis $pred)) "aplikácie sa zmenili ešte pred potvrdením:`n$teraz"
    $cas = Pracuj '^Odobrať 2 aplikácie$' 'Hotovo'
    $suhrn = (Texty | Where-Object { $_ -match '^(Počet|Odobraté|Miesto)' }) -join ' '
    Over ($suhrn -match 'Odobraté aplikácie: 2\..*Miesto na disku sa tým neuvoľnilo') "súhrn: $suhrn"
    $po = Baliky
    foreach ($a in $hra, $pocasie) {
        $bolo, $je = (Jedna $pred $a), (Jedna $po $a)
        Over (-not $je.konto) "$($a.name) v konte ostala: $($je.konto)"
        Over ($je.ine -eq $bolo.ine -and $je.nove -eq $bolo.nove -and $je.priecinok) "$($a.name) sa zmenila aj inde:`n$(Opis $po)"
    }
    Over ((Ostatne $po) -eq (Ostatne $pred)) "zmenili sa aj iné balíky: $(RozdielOstatnych $pred $po)"
    Over (-not (Test-Path "$udaje\zora-skuska.txt")) 'údaje aplikácie ostali, ZORA však hovorí, že sa zmažú'
    Over (((Get-Content $zaznam -Raw | ConvertFrom-Json).removed.family -join ' ') -eq "$($hra.family) $($pocasie.family)") 'záznam o odobratých nesedí'
    Over (-not (Get-ChildItem "$profil\*.json" -Exclude aplikacie.json) -and -not (Get-ChildItem HKLM:\SOFTWARE\Zora -ErrorAction SilentlyContinue)) 'vznikol aj záznam o nastaveniach'
    $log = Get-ChildItem "$profil\logy" | Sort-Object CreationTimeUtc | Select-Object -Last 1 | Get-Content -Raw
    Over ($log.Contains('aplikácia: v konte → odobratá') -and -not $log.Contains('Povolenie na zmenu') -and -not $log.Contains($env:USERNAME, 'OrdinalIgnoreCase')) "záznam: $log"
    $dobre.Add("odobratie: $cas. $suhrn`n$(Opis $po)")

    # ---- druhý beh nemá čo robiť a „Vrátiť zmeny“ o aplikáciách nevie ----
    NaVyber
    Over ([bool] (MaText '^Nie je v konte')) 'okno nevidí, že aplikácie v konte nie sú'
    Stlac (Tlacidlo '^Spustiť vybrané$')
    Nadpis 'Netreba zmeniť nič' 30
    NaVyber
    Stlac (Tlacidlo '^Vrátiť zmeny$')
    $null = Pockaj 'niet čo vrátiť' { MaText '^Niet čo vrátiť\.$' } 10

    # ---- vrátenie bez internetu ----
    Over (MaSiet) 'sieť nejde ani pred skúškou, vypnutie by nič nedokázalo'
    Siet $false
    Over (-not (MaSiet)) 'sieť sa nevypla'
    Potvrdenie '^Vrátiť aplikácie$' 'Naozaj vrátiť aplikácie?'
    $cas = Pracuj '^Vrátiť aplikácie$' 'Hotovo'
    Over (-not (MaSiet)) 'sieť sa počas vrátenia zapla'
    Siet $true
    $vratene = Baliky
    foreach ($a in $hra, $pocasie) { Over ((Jedna $vratene $a).konto -eq (Jedna $pred $a).konto -and (Jedna $vratene $a).ine -eq (Jedna $pred $a).ine) "$($a.name) nie je ako predtým:`n$(Opis $vratene)" }
    Over ((Ostatne $vratene) -eq (Ostatne $pred)) "vrátenie zmenilo iné balíky: $(RozdielOstatnych $pred $vratene)"
    # S aplikáciou Windows kontu vráti aj spoločné knižnice, ktoré potrebuje. Ubudnúť nesmie žiadna.
    $ubudlo = $pred.kniznice | Where-Object { $_ -notin $vratene.kniznice }
    $pribudlo = $vratene.kniznice | Where-Object { $_ -notin $pred.kniznice }
    Over (-not $ubudlo) "po vrátení chýbajú knižnice: $($ubudlo -join ', ')"
    Over (-not (Test-Path $zaznam)) 'záznam po vrátení ostal'
    NaVyber
    Stlac (Tlacidlo '^Vrátiť aplikácie$')
    $null = Pockaj 'niet čo vrátiť' { MaText 'zatiaľ žiadnu aplikáciu neodobrala' } 10
    $dobre.Add("vrátenie bez siete: $cas; aplikácie sú znova v konte v tej istej verzii; knižnice, ktoré Windows pridal s nimi: $($pribudlo -join ', ')")

    # ---- bežiacu aplikáciu ZORA nezatvorí ----
    $appId = Ps5 "(Get-AppxPackageManifest (Get-AppxPackage $($hra.family.Split('_')[0]))).Package.Applications.Application.Id | Select-Object -First 1"
    $koren = (Ps5 "(Get-AppxPackage $($hra.family.Split('_')[0])).InstallLocation")
    $bezi = { @(Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($koren, 'OrdinalIgnoreCase') }) }
    $spustenie = AkoIny $moje "Start-Process 'shell:AppsFolder\$($hra.family)!$appId'"
    try { $null = Pockaj 'spustená aplikácia' $bezi 60 } catch { throw "$($hra.name) sa nespustila: $spustenie; $appId; $koren" }
    IbaAplikacie @($hra.name)
    Potvrdenie '^Spustiť vybrané$' 'Naozaj odobrať aplikácie?'
    $null = Pracuj '^Odobrať 1 aplikáciu$' 'Nepodarilo sa'
    $preco = MaText '^práve beží'
    Over ($preco -and (& $bezi) -and (Jedna (Baliky) $hra).konto) "bežiaca aplikácia: $preco, beží $(@(& $bezi).Count)"
    $dobre.Add("bežiaca aplikácia ($(@(& $bezi).ProcessName -join ', ')) ostala: $preco")
    & $bezi | Stop-Process -Force
    $null = Pockaj 'koniec aplikácie' { -not (& $bezi) } 20
    NaVyber

    # ---- aplikácia sa odoberá a zároveň nemá bežať na pozadí: zákaz sa jej už netýka ----
    IbaAplikacie @($pocasie.name)
    Stlac (Tlacidlo '^Aplikácie na pozadí')
    $null = Pockaj 'zákaz behu na pozadí' { Policko 'Počasie nebeží na pozadí' } 10
    Prepni 'Počasie nebeží na pozadí'
    Potvrdenie '^Spustiť vybrané$' 'Naozaj odobrať aplikácie?'
    Over ([bool] (MaText '^aplikáciu práve odoberieš')) "náhľad zákazu: $((Texty) -join ' | ')"
    $null = Pracuj '^Odobrať 1 aplikáciu$' 'Hotovo'
    Over ([bool] (MaText '^aplikácia v tomto konte nie je')) "výsledok zákazu: $((Texty) -join ' | ')"
    NaVyber
    Potvrdenie '^Vrátiť aplikácie$' 'Naozaj vrátiť aplikácie?'
    $null = Pracuj '^Vrátiť aplikácie$' 'Hotovo'
    NaVyber
    $dobre.Add('odobratie a zákaz behu na pozadí naraz: hotovo, zákaz sa odobratej aplikácie netýka')

    # ---- balík nečaká na nové kontá a má ho už iba iné konto: ZORA si istá nie je, vráti ho však ----
    function OdoberObe {
        IbaAplikacie $hra.name, $pocasie.name
        Potvrdenie '^Spustiť vybrané$' 'Naozaj odobrať aplikácie?'
        $null = Pracuj '^Odobrať 2 aplikácie$' 'Hotovo'
    }
    $meno = $hra.family.Split('_')[0]
    $odstranenie = Ps5 "Get-AppxProvisionedPackage -Online | Where-Object DisplayName -EQ $meno | Remove-AppxProvisionedPackage -Online | Out-Null"
    Stlac (Tlacidlo '^Zistiť znova$')
    (Policko $hra.name).SetFocus()
    $null = Pockaj 'upozornenie, že návrat nie je istý' { MaText '^Nie je isté, či jej súbory v počítači ostanú' } 15
    OdoberObe
    NaVyber
    Potvrdenie '^Vrátiť aplikácie$' 'Naozaj vrátiť aplikácie?'
    $null = Pracuj '^Vrátiť aplikácie$' 'Hotovo'
    $lenIne = Jedna (Baliky) $hra
    Over ($lenIne.konto -and -not $lenIne.nove) "aplikácia, ktorú malo iba iné konto, sa nevrátila: $odstranenie $(Opis (Baliky))"
    NaVyber
    $dobre.Add('balík, ktorý má iba iné konto: ZORA vopred povie, že návrat nie je istý, a vráti ho')

    # ---- balík medzitým niekto odstránil všetkým; druhá aplikácia sa vráti aj tak ----
    OdoberObe
    $odstranenie = Ps5 "Get-AppxPackage -AllUsers $meno | Remove-AppxPackage -AllUsers"
    $bez = Jedna (Baliky) $hra
    Over (-not $bez.ine -and -not $bez.nove) "balík sa nepodarilo odstrániť všetkým: $odstranenie $(Opis (Baliky))"
    NaVyber
    Potvrdenie '^Vrátiť aplikácie$' 'Naozaj vrátiť aplikácie?'
    Over ([bool] (MaText '^Nedá sa vrátiť$')) "okno vopred nehovorí, že sa hra vrátiť nedá: $((Texty) -join ' | ')"
    $null = Pracuj '^Vrátiť aplikácie$' 'Hotovo iba čiastočne'
    Over ([bool] (MaText '^jej súbory medzitým niekto z počítača odstránil')) "okno nehovorí, prečo sa nevrátila: $((Texty) -join ' | ')"
    $koniec = Baliky
    Over ((Jedna $koniec $pocasie).konto -and -not (Jedna $koniec $hra).konto) "nevrátila sa druhá aplikácia:`n$(Opis $koniec)"
    Over (-not (Test-Path $zaznam)) 'zaniknutá aplikácia ostala v zázname'
    Zatvor
    $dobre.Add('balík odstránený všetkým: ZORA to povie vopred, druhá aplikácia sa vrátila a záznam je prázdny')
    Oznam notice 'Upratovanie Windows' ($dobre -join "`n")
} catch {
    Oznam error 'Upratovanie Windows' "$_ [riadok $($_.InvocationInfo.ScriptLineNumber)]`ndovtedy: $($dobre -join "`n")`nv okne: $(try { (Texty) -join ' | ' } catch { 'nič' })"
    exit 1
} finally {
    Siet $true
    Get-Process Zora -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
}
exit 0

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

# Kde všade o hre hovorí register Windows a či je jej balík v počítači, očami obyčajného konta.
function Stopy([string] $kedy) {
    $kde = AkoIny $moje "Get-ChildItem HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Appx\AppxAllUserStore -Recurse | Where-Object Name -Match 'SolitaireCollection' | ForEach-Object { `$_.Name -replace '.*AppxAllUserStore\\' }; Add-Type -Namespace Z -Name P -MemberDefinition '[DllImport(`"kernel32.dll`", CharSet = CharSet.Unicode)] public static extern int GetStagedPackagePathByFullName(string meno, ref int dlzka, System.Text.StringBuilder cesta);'; `$d = 400; `$c = New-Object Text.StringBuilder 400; 'cesta: ' + [Z.P]::GetStagedPackagePathByFullName('$((Jedna $pred $hra).konto)', [ref] `$d, `$c) + ' ' + `$c"
    $dobre.Add("stopy ${kedy}: $kde")
}

try {
    if (Test-Path $profil) { Remove-Item $profil -Recurse -Force }
    New-Item -ItemType Directory $vedla | Out-Null
    Copy-Item $Zora "$vedla\Zora.exe"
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
    $dobre.Add("pred:`n$(Opis $pred)`nďalšie konto aplikácie $(if ($maDruhy) { 'má' } else { "nemá: $registracia" })")
    if (-not $maDruhy) { Oznam warning 'Upratovanie Windows' "ďalšie konto aplikácie nedostalo: $registracia" }
    # Údaje aplikácie v konte, o ktoré má človek podľa ZORY prísť.
    $udaje = "$env:LOCALAPPDATA\Packages\$($hra.family)\LocalState"
    New-Item -ItemType Directory $udaje -Force | Out-Null
    Set-Content "$udaje\zora-skuska.txt" 'rozohraná hra'

    Stopy 'na začiatku'
    # Čo z toho vidí obyčajné konto; podľa toho ZORA vopred hovorí, či sa aplikácia bude dať vrátiť.
    $vidi = AkoIny $moje "`$k = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Appx\AppxAllUserStore'; (Get-ChildItem `$k).PSChildName -join ', '; 'pripravenych ' + @(Get-ChildItem `$k\Applications).Count; try { `$null = [Windows.Management.Deployment.PackageManager, Windows.Management.Deployment, ContentType = WindowsRuntime]; 'FindProvisionedPackages ' + @([Windows.Management.Deployment.PackageManager]::new().FindProvisionedPackages()).Count } catch { 'FindProvisionedPackages: ' + `$_.Exception.Message }"
    $dobre.Add("obyčajné konto vidí: $vidi")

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
    Over ((Opis (Baliky)) -eq (Opis $pred)) 'aplikácie sa zmenili ešte pred potvrdením'
    $cas = Pracuj '^Odobrať 2 aplikácie$' 'Hotovo'
    $suhrn = (Texty | Where-Object { $_ -match '^(Počet|Odobraté|Miesto)' }) -join ' '
    Over ($suhrn -match 'Odobraté aplikácie: 2\..*Miesto na disku sa tým neuvoľnilo') "súhrn: $suhrn"
    $po = Baliky
    foreach ($a in $hra, $pocasie) {
        $bolo, $je = (Jedna $pred $a), (Jedna $po $a)
        Over (-not $je.konto) "$($a.name) v konte ostala: $($je.konto)"
        Over ($je.ine -eq $bolo.ine -and $je.nove -eq $bolo.nove -and $je.priecinok) "$($a.name) sa zmenila aj inde:`n$(Opis $po)"
    }
    Over ((Ostatne $po) -eq (Ostatne $pred)) "zmenili sa aj iné balíky: $(Ostatne $pred) → $(Ostatne $po)"
    Over (-not (Test-Path "$udaje\zora-skuska.txt")) 'údaje aplikácie ostali, ZORA však hovorí, že sa zmažú'
    Over (((Get-Content $zaznam -Raw | ConvertFrom-Json).removed -join ' ') -eq "$($hra.family) $($pocasie.family)") 'záznam o odobratých nesedí'
    Over (-not (Get-ChildItem "$profil\*.json" -Exclude aplikacie.json) -and -not (Get-ChildItem HKLM:\SOFTWARE\Zora -ErrorAction SilentlyContinue)) 'vznikol aj záznam o nastaveniach'
    $log = Get-ChildItem "$profil\logy" | Sort-Object CreationTimeUtc | Select-Object -Last 1 | Get-Content -Raw
    Over ($log.Contains('aplikácia: v konte → odobratá') -and -not $log.Contains('Povolenie na zmenu') -and -not $log.Contains($env:USERNAME, 'OrdinalIgnoreCase')) "záznam: $log"
    $dobre.Add("odobratie: $cas. $suhrn`n$(Opis $po)")

    Stopy 'po odobratí'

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
    Over ((Ostatne $vratene) -eq (Ostatne $pred)) 'vrátenie zmenilo iné balíky'
    Over (-not (Test-Path $zaznam)) 'záznam po vrátení ostal'
    NaVyber
    Stlac (Tlacidlo '^Vrátiť aplikácie$')
    $null = Pockaj 'niet čo vrátiť' { MaText 'zatiaľ žiadnu aplikáciu neodobrala' } 10
    $dobre.Add("vrátenie bez siete: $cas; aplikácie sú znova v konte v tej istej verzii")

    # ---- bežiacu aplikáciu ZORA nezatvorí ----
    $appId = Ps5 "(Get-AppxPackageManifest (Get-AppxPackage $($hra.family.Split('_')[0]))).Package.Applications.Application.Id | Select-Object -First 1"
    $koren = (Ps5 "(Get-AppxPackage $($hra.family.Split('_')[0])).InstallLocation")
    $bezi = { @(Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($koren, 'OrdinalIgnoreCase') }) }
    $spustenie = AkoIny $moje "Start-Process 'shell:AppsFolder\$($hra.family)!$appId'"
    $spustena = try { Pockaj 'spustená aplikácia' $bezi 45 } catch { $null }
    if ($spustena) {
        IbaAplikacie @($hra.name)
        Potvrdenie '^Spustiť vybrané$' 'Naozaj odobrať aplikácie?'
        $cas = Pracuj '^Odobrať 1 aplikáciu$' 'Nepodarilo sa'
        $preco = MaText '^práve beží'
        Over ($preco -and (& $bezi) -and (Jedna (Baliky) $hra).konto) "bežiaca aplikácia: $preco, beží $(@(& $bezi).Count)"
        $dobre.Add("bežiaca aplikácia ($(@(& $bezi).ProcessName -join ', ')) ostala: $preco")
        $procesy = { (tasklist /apps /fo csv | Select-String SolitaireCollection) -join '; ' }
        $dobre.Add("procesy aplikácie: $(& $procesy)")
        & $bezi | Stop-Process -Force
        $null = Pockaj 'koniec aplikácie' { -not (& $bezi) } 20
        $dobre.Add("procesy po zatvorení: $(& $procesy)")
        NaVyber
    } else { Oznam warning 'Upratovanie Windows' "$($hra.name) sa na tomto stroji nespustila, bežiaca aplikácia sa v okne neskúšala: $spustenie; $appId; $koren" }

    # ---- balík medzitým niekto odstránil všetkým; druhá aplikácia sa vráti aj tak ----
    $meno = $hra.family.Split('_')[0]
    $odstranenie = Ps5 "Get-AppxProvisionedPackage -Online | Where-Object DisplayName -EQ $meno | Remove-AppxProvisionedPackage -Online | Out-Null"
    Stopy 'nečaká na nové kontá'
    Stlac (Tlacidlo '^Zistiť znova$')
    Start-Sleep 2
    (Policko $hra.name).SetFocus()
    Start-Sleep 1
    $dobre.Add("keď ju má už iba iné konto, okno hovorí: $(MaText '^(Jej súbory ostanú|Pozor, iné konto|Či sa dá vrátiť)')")
    IbaAplikacie $hra.name, $pocasie.name
    Potvrdenie '^Spustiť vybrané$' 'Naozaj odobrať aplikácie?'
    $null = Pracuj '^Odobrať 2 aplikácie$' 'Hotovo'
    Stopy 'má ju iba iné konto'
    $odstranenie += Ps5 "Get-AppxPackage -AllUsers $meno | Remove-AppxPackage -AllUsers"
    Stopy 'nemá ju nikto'
    $bez = Jedna (Baliky) $hra
    Over (-not $bez.ine -and -not $bez.nove) "balík sa nepodarilo odstrániť všetkým: $odstranenie $(Opis (Baliky))"
    NaVyber
    Potvrdenie '^Vrátiť aplikácie$' 'Naozaj vrátiť aplikácie?'
    $dopredu = MaText '^(Nedá sa vrátiť|jej súbory medzitým)'
    $null = Pracuj '^Vrátiť aplikácie$' 'Hotovo iba čiastočne'
    Over ([bool] (MaText '^jej súbory medzitým niekto z počítača odstránil')) "okno nehovorí, prečo sa nevrátila: $((Texty) -join ' | ')"
    $koniec = Baliky
    Over ((Jedna $koniec $pocasie).konto -and -not (Jedna $koniec $hra).konto) "nevrátila sa druhá aplikácia:`n$(Opis $koniec)"
    Over (-not (Test-Path $zaznam)) 'zaniknutá aplikácia ostala v zázname'
    Zatvor
    $dobre.Add("balík odstránený všetkým: vopred $(if ($dopredu) { $dopredu } else { 'nič' }); druhá aplikácia sa vrátila, záznam je prázdny")
    Oznam notice 'Upratovanie Windows' ($dobre -join "`n")
} catch {
    Oznam error 'Upratovanie Windows' "$_ [riadok $($_.InvocationInfo.ScriptLineNumber)]`ndovtedy: $($dobre -join "`n")`nv okne: $(try { (Texty) -join ' | ' } catch { 'nič' })"
    exit 1
} finally {
    Siet $true
    Get-Process Zora -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
}
exit 0

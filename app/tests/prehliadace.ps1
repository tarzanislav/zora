# Odkazy a domovská stránka v skutočných prehliadačoch na Windows 11: hotový Zora.exe ich nastaví
# z profilu, Chrome, Edge aj Firefox ich potom naozaj ukážu a po vrátení nie. Čo v prehliadači určil niekto
# iný, ostáva.
#
# Mení Windows, preto patrí iba na jednorazový stroj.
param([Parameter(Mandatory)] [string] $Zora, [Parameter(Mandatory)] [string] $Cli)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') {
    Write-Output '::error::táto skúška mení Windows, spúšťaj ju iba na jednorazovom stroji'
    exit 1
}
. $PSScriptRoot/spolocne.ps1

$praca = "$env:SystemDrive\zora-prehliadace"
$dobre = [Collections.Generic.List[string]]::new()
$priecinok = 'Skúšobné odkazy'
$domov = 'https://example.com/domov'
# Názov tej stránky je v názve okna. Adresu Chrome čítačke nepovie vždy.
$nadpis = 'Example Domain'
$prehliadace = [ordered]@{
    Chrome  = "$env:ProgramFiles\Google\Chrome\Application\chrome.exe"
    Edge    = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"
    Firefox = "$env:ProgramFiles\Mozilla Firefox\firefox.exe"
}

function Nastav([string] $profil) {
    $beh = Start-Process "$praca\Zora.exe" -ArgumentList "--bez-otazok $profil" -PassThru
    Over $beh.WaitForExit(240000) 'beh neskončil'
    $beh.ExitCode, (Get-ItemProperty HKLM:\SOFTWARE\Zora).PoslednyBeh
}

function Vrat {
    $text = & "$praca\zora-cli.exe" vrat --naozaj 2>&1 | Out-String
    $teraz = StavPocitaca
    $rozdiel = Compare-Object ($pred -split "`r?`n") ($teraz -split "`r?`n") | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }
    Over (-not $rozdiel) "po vrátení: $($rozdiel -join '; '): $text"
}

$navyse = @{}

# Prvé otvorenie prehliadača v novom profile bez adresy. Vráti, či v okne vidno priečinok odkazov, a názov
# okna, teda stránky, na ktorej sa otvoril.
function Otvor([string] $nazov, [string] $subor) {
    $udaje = "$praca\$nazov-$([guid]::NewGuid())"
    New-Item -ItemType Directory $udaje | Out-Null
    if ($nazov -eq 'Firefox') {
        # Podmienky používania by lištu zakryli, čistý profil by na ne čakal.
        Set-Content "$udaje\user.js" 'user_pref("browser.preonboarding.enabled", false); user_pref("termsofuse.bypassNotification", true); user_pref("datareporting.policy.dataSubmissionPolicyBypassNotification", true);'
        Start-Process $subor '-no-remote', '-profile', "`"$udaje`""
    } else { Start-Process $subor "--user-data-dir=`"$udaje`" $($navyse[$nazov])" }
    $meno = [IO.Path]::GetFileNameWithoutExtension($subor)
    try {
        $lista = [Windows.Automation.OrCondition]::new((Podmienka $uia::ControlTypeProperty $druhy::Edit), (Podmienka $uia::ControlTypeProperty $druhy::ComboBox))
        # Prvé z okien, ktoré má pole na adresu; pri prvom otvorení býva aj okno s ponukou prihlásenia.
        $citaj = {
            $id = (Get-Process $meno).Id
            $script:okno = $uia::RootElement.FindAll($dieta, [Windows.Automation.Condition]::TrueCondition) | Where-Object { $_.Current.ProcessId -in $id -and $_.FindFirst($vsade, $lista) } | Select-Object -First 1
            $okno.Current.Name
        }
        $null = Pockaj "okno $nazov" $citaj
        # Lišta aj stránka sa môžu ukázať o chvíľu neskôr než okno.
        $vidno = try { [bool] (Pockaj 'priečinok' { Prvky $druhy::Button | Where-Object { $_.Current.Name -eq $priecinok -and -not $_.Current.IsOffscreen } } 15) } catch { $false }
        $stranka = try { Pockaj 'domovská stránka' { & $citaj | Where-Object { $_.Contains($nadpis) } } 20 } catch { "$(& $citaj): $(((Obsah).Nazov | Select-Object -First 40) -join ' | ')" }
        $vidno, $stranka
    } finally {
        Get-Process $meno -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
        $null = Pockaj "koniec $nazov" { -not (Get-Process $meno -ErrorAction SilentlyContinue) } 30
    }
}

# Otvorí každý prehliadač a overí, čo ukázal. Chyba jedného nezastaví ostatné.
function VoVsetkych([scriptblock] $over) {
    $zle = foreach ($nazov in $prehliadace.Keys) {
        try {
            $vidno, $stranka = Otvor $nazov $prehliadace[$nazov]
            & $over
        } catch { "${nazov}: $_" }
    }
    Over (-not $zle) ($zle -join "`n")
}

try {
    foreach ($nazov in $prehliadace.Keys) { Over (Test-Path $prehliadace[$nazov]) "na stroji chýba $nazov" }
    New-Item -ItemType Directory $praca | Out-Null
    Copy-Item $Zora "$praca\Zora.exe"
    Copy-Item $Cli "$praca\zora-cli.exe"
    # Sprievodca Edge by pri prvom otvorení zakryl celé okno; vypína ho iná voľba ZORY.
    $politika = 'HKLM:\SOFTWARE\Policies\Microsoft\Edge'
    if (-not (Test-Path $politika)) { New-Item -Force $politika | Out-Null }
    Set-ItemProperty $politika HideFirstRunExperience 1 -Type DWord
    $pred = StavPocitaca
    Over $pred.EndsWith('kód 0') "stav počítača sa nedá odčítať: $pred"

    # Najviac odkazov, aké ZORA prijme, a s nimi zoznam takmer najdlhší.
    $odkazy = 1..60 | ForEach-Object { [ordered]@{ nazov = "Odkaz č. $_"; adresa = "https://example.com/$('a' * 170)/$_`?b=1&c=`"$_`"" } }
    $volby = @(
        [ordered]@{ id = 'pocitac.odkazy'; odkazy = [ordered]@{ priecinok = $priecinok; zoznam = $odkazy } }
        [ordered]@{ id = 'pocitac.domovska-stranka'; text = $domov }
        [ordered]@{ id = 'pocitac.firefox-bez-otazok' }
        [ordered]@{ id = 'pocitac.chrome-bez-ponuk' }
    )
    [ordered]@{ format = 1; volby = $volby } | ConvertTo-Json -Depth 9 | Set-Content "$praca\Odkazy.json"

    # ---- odkazy niekoho iného ostanú ----
    $cudzie = '[{"toplevel_name":"Cudzie"},{"name":"A","url":"https://example.org/"}]'
    Set-ItemProperty $politika ManagedFavorites $cudzie
    $predCudzim, $pred = $pred, (StavPocitaca)
    $kod, $text = Nastav 'Odkazy'
    Over ($kod -eq 0) "beh s cudzími odkazmi: kód $kod, $text"
    Over ((Get-ItemPropertyValue $politika ManagedFavorites) -eq $cudzie) 'ZORA prepísala odkazy niekoho iného'
    Over ((Get-ItemPropertyValue HKLM:\SOFTWARE\Policies\Google\Chrome ManagedBookmarks) -match 'Odkaz č\. 60') 'odkazy v Chrome chýbajú'
    Vrat
    Over ((Get-ItemPropertyValue $politika ManagedFavorites) -eq $cudzie) 'vrátenie zmazalo odkazy niekoho iného'
    Remove-ItemProperty $politika ManagedFavorites
    $pred = $predCudzim
    $dobre.Add('odkazy, ktoré v Edge určil niekto iný, ostali pri nastavení aj vrátení')

    # ---- skutočné prehliadače ----
    $kod, $text = Nastav 'Odkazy'
    Over ($kod -eq 0) "beh: kód $kod, $text"
    foreach ($tajne in 'example', 'Odkaz č', $priecinok) { Over (-not $text.Contains($tajne)) "vo výsledku behu je $tajne" }
    $po = StavPocitaca
    $subory = @($po -split "`r?`n" -match "initial_preferences = $domov ")
    Over ($subory.Count -eq 2) "súbor pre prvé otvorenie nemá Chrome aj Edge: $(($po -split "`r?`n" -match 'initial_preferences') -join '; ')"
    VoVsetkych {
        Over $vidno "priečinok s odkazmi neukázal; $stranka"
        Over $stranka.Contains($nadpis) "neotvoril sa na domovskej stránke; $stranka"
        $dobre.Add("$nazov $((Get-Item $prehliadace[$nazov]).VersionInfo.ProductVersion): priečinok na lište vidno, prvé otvorenie na domovskej stránke")
    }
    $kod, $text = Nastav 'Odkazy'
    Over ($kod -eq 0 -and (StavPocitaca) -eq $po) "druhý beh niečo zmenil: kód $kod, $text"

    # ---- iný zoznam nahradí ten, ktorý zapísala ZORA ----
    $volby[0].odkazy.zoznam = @($odkazy | Select-Object -First 1)
    [ordered]@{ format = 1; volby = $volby } | ConvertTo-Json -Depth 9 | Set-Content "$praca\Kratke.json"
    $kod, $text = Nastav 'Kratke'
    $teraz = Get-ItemPropertyValue HKLM:\SOFTWARE\Policies\Mozilla\Firefox ManagedBookmarks
    Over ($kod -eq 0 -and $teraz -match 'Odkaz č\. 1"' -and $teraz -notmatch 'Odkaz č\. 2"') "vlastné odkazy sa nedali zmeniť: kód $kod, $text"
    & "$praca\zora-cli.exe" vrat --naozaj | Out-Null
    Over ((StavPocitaca) -eq $po) 'vrátenie druhého zoznamu neobnovilo prvý'
    Vrat
    # Bez politík Chrome najprv ponúka prihlásenie v okne bez lišty. Že je súbor pôvodný, overilo Vrat.
    $navyse.Chrome = '--no-first-run'
    VoVsetkych { Over (-not $vidno -and -not $stranka.Contains($nadpis)) "po vrátení ešte ukazuje odkazy alebo stránku; $stranka" }
    $dobre.Add('druhý beh nič nezmenil, nový zoznam nahradil starý, po vrátení prehliadače neukazujú ani odkazy, ani stránku')
} catch {
    Oznam error 'Prehliadače' "$_`nprešlo:`n$($dobre -join "`n")`n$($_.ScriptStackTrace)"
    exit 1
}
Oznam notice 'Odkazy a domovská stránka v prehliadačoch' ($dobre -join "`n")
exit 0

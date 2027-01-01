# Nová verzia v hotovom Zora.exe na Windows 11: vydanie podpíšu skripty vlastníka, overí ho xtask a okno ho
# oznámi, stiahne a overí. Stránku s vydaniami zastupuje server na tom istom stroji; hľadať ju tam vie iba
# program zostavený s voľbou skusobny-server a verify-exe taký odmietne.
#
# Mení Windows, heslo konta a dôveru vlastnému certifikátu, preto patrí iba na jednorazový stroj.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') {
    Write-Output '::error::táto skúška mení Windows, spúšťaj ju iba na jednorazovom stroji'
    exit 1
}
. $PSScriptRoot/spolocne.ps1

$koren = (Resolve-Path "$PSScriptRoot/../..").Path
$praca = "$env:SystemDrive\zora-novinka"
$vedla = "$praca\program"
$stranka = "$praca\stranka"
$profil = "$env:LOCALAPPDATA\Zora"
$pamat = "$profil\nova-verzia.json"
$moje = "$env:USERPROFILE\ZORA-podpis"
$stiahnute = "$env:USERPROFILE\Downloads"
$suborKlucov = "$koren\nastroje\verejne-kluce.txt"
$povodneKluce = [IO.File]::ReadAllText($suborKlucov)
$latin = [Text.Encoding]::GetEncoding(28591)
$dobre = [Collections.Generic.List[string]]::new()
$verzia = [regex]::Match((Get-Content "$koren\Cargo.toml" -Raw), '(?m)^version = "(.+)"').Groups[1].Value
$nova = '9.0.0'

# ---- vydanie ----

function Skript([string] $meno, [string[]] $parametre, [string[]] $odpoved) {
    $vypis = $odpoved | & (Get-Command pwsh).Source -NoProfile -ExecutionPolicy Bypass -File "$moje\nastroje\$meno" @parametre 2>&1 | Out-String
    Over ($LASTEXITCODE -eq 0) "${meno}: $vypis"
    $vypis
}

# Z hotového programu urobí vydanie: vymení mu pečiatku, ostatné bajty ostanú.
function Vydanie([string] $ktora) {
    $text = $latin.GetString([IO.File]::ReadAllBytes("$praca\Zora.exe"))
    $od = $text.IndexOf("ZORA-PECIATKA`n", [StringComparison]::Ordinal)
    $do = $text.IndexOf("ZORA-PECIATKA-KONIEC`n", [StringComparison]::Ordinal) + 21
    Over ($od -gt 0 -and $do -gt $od) 'v programe nie je pečiatka'
    $stara = $text.Substring($od, $do - $od)
    $peciatka = $stara.Replace("verzia: $verzia`n", "verzia: $ktora`n").Replace("vydanie: `n", "vydanie: v$ktora`n").Replace('https://localhost/', 'https://github.com/tarzanislav/')
    Over ($peciatka.Contains("adresa: https://github.com/tarzanislav/zora/releases`n")) "pečiatka: $stara"
    New-Item -ItemType Directory "$moje\vydanie" -Force | Out-Null
    Get-ChildItem "$moje\vydanie" | Remove-Item
    [IO.File]::WriteAllBytes("$moje\vydanie\Zora.exe", $latin.GetBytes($text.Remove($od, $do - $od).Insert($od, "`0" * ($do - $od)) + $peciatka))
    $null = Skript 'podpis-vydanie.ps1' ('-Ktory', 'hlavny') $ktora
    $vypis = Skript 'over-vydanie.ps1' @('-Prve') ''
    Over ($vypis.Contains('V PORIADKU')) $vypis
}

function Zverejni([string] $ktora) {
    New-Item -ItemType Directory "$stranka\latest\download", "$stranka\download\v$ktora" -Force | Out-Null
    Copy-Item "$moje\vydanie\zora-vydanie.*" "$stranka\latest\download"
    Copy-Item "$moje\vydanie\Zora.exe" "$stranka\download\v$ktora"
}

# ---- okno ----

# Čo si ZORA vypýtala od poslednej otázky.
function Ziadosti {
    if (-not (Test-Path "$praca\ziadosti.txt")) { return }
    Get-Content "$praca\ziadosti.txt"
    Remove-Item "$praca\ziadosti.txt"
}
function Pocet { @(Ziadosti | Where-Object { $_ -match '^GET ' }).Count }

# Zmení pamäť konta; včera znamená, že sa dnes ešte nezisťovalo.
function Pamat { Get-Content $pamat -Raw | ConvertFrom-Json }
function Vcera { $obsah = Pamat; $obsah.pokus--; [IO.File]::WriteAllText($pamat, ($obsah | ConvertTo-Json)) }

function Dennik {
    $dennik = Get-ChildItem "$profil\logy\dennik-*" | Sort-Object Name | Select-Object -Last 1
    $prud = [IO.File]::Open($dennik.FullName, 'Open', 'Read', 'ReadWrite,Delete')
    try { [IO.StreamReader]::new($prud).ReadToEnd() } finally { $prud.Dispose() }
}

# Okno je otvorené a zisťovanie, ktoré robí po stave volieb, má za sebou.
function Otvor {
    Spusti
    $null = Pockaj 'zisťovanie v denníku' { (Dennik) -match 'check_version: v poriadku' } 60
    Start-Sleep 1
}

$oznam = "^Je nová verzia $([regex]::Escape($nova))\.$"
function JeRiadok { [bool] (Prvky $druhy::Button | Where-Object { $_.Current.Name -eq 'Teraz nie' }) }
function Ponuka {
    (Tlacidlo '^Nastavenia$').GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
    $null = Pockaj 'ponuka Nastavenia' { Tlacidlo '^Zistiť teraz$' } 10
}
function Zisti([string] $odpoved) {
    if (-not (Prvky $druhy::Button | Where-Object { $_.Current.Name -eq 'Zistiť teraz' })) { Ponuka }
    Stlac (Tlacidlo '^Zistiť teraz$')
    $null = Pockaj "odpoveď $odpoved" { MaText $odpoved } 60
}
function Prepni([string] $nazov) { (Policko $nazov).GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle() }
function Stiahni([string] $odpoved) {
    Stlac (Tlacidlo '^Stiahnuť a overiť$')
    Pockaj "odpoveď $odpoved" { MaText $odpoved } 90
}
function Nove([string] $priecinok = $vedla) { @(Get-ChildItem $priecinok -Filter 'Zora-*').Name -join ', ' }

try {
    foreach ($priecinok in $profil, $moje) { if (Test-Path $priecinok) { Remove-Item $priecinok -Recurse -Force } }
    New-Item -ItemType Directory $vedla, $stranka, "$moje\nastroje" | Out-Null

    # Kľúče vytvoria skripty a nástroj vlastníka; hardvérový kľúč zastúpi kľúč, ktorý má Windows na disku.
    cargo build --release --locked --manifest-path "$koren\Cargo.toml" -p zora-signer
    Over ($LASTEXITCODE -eq 0) 'nástroj vlastníka sa nezostavil'
    Copy-Item "$koren\target\release\Zora-podpis.exe" "$moje\nastroje"
    $nastroj = (Get-FileHash "$moje\nastroje\Zora-podpis.exe").Hash
    foreach ($skript in Get-ChildItem "$koren\nastroje\*.ps1") {
        $obsah = [IO.File]::ReadAllText($skript.FullName).Replace('Microsoft Smart Card Key Storage Provider', 'Microsoft Software Key Storage Provider')
        [IO.File]::WriteAllText("$moje\nastroje\$($skript.Name)", $obsah, [Text.UTF8Encoding]::new($true))
    }
    $null = New-SelfSignedCertificate -Subject 'CN=ZORA-zalozny' -CertStoreLocation Cert:\CurrentUser\My -KeyAlgorithm ECDSA_nistP384 -CurveExport CurveName -Type Custom -KeyUsage DigitalSignature -KeyExportPolicy NonExportable
    $null = Skript 'vytvor-kluc.ps1' ('-Ktory', 'hlavny') ($nastroj, '')
    $null = Skript 'vytvor-kluc.ps1' ('-Ktory', 'zalozny', '-Kde', 'certifikat') ''
    [IO.File]::WriteAllText($suborKlucov, [IO.File]::ReadAllText("$moje\moje-kluce.txt").Replace("`r", ''))

    $env:ZORA_COMMIT = git -C $koren rev-parse HEAD
    Push-Location $koren
    cargo build --release --locked -p zora-app --features skusobny-server
    Over ($LASTEXITCODE -eq 0) 'skúšobná ZORA sa nezostavila'
    Copy-Item target\release\Zora.exe $praca
    Copy-Item target\release\Zora.exe $vedla

    # ---- skúšobnú zostavu kontrola programu nepustí, vydanie z tých istých kľúčov prijme xtask ----
    $vypis = cargo xtask verify-exe "$praca\Zora.exe" | Out-String
    Over ($LASTEXITCODE -ne 0 -and $vypis -match 'adresu vydaní https://localhost/zora/releases, čakám https://github\.com/') "verify-exe: $vypis"
    Vydanie $verzia
    git tag "v$verzia"
    $vypis = cargo xtask signed "$moje\vydanie" | Out-String
    Over ($LASTEXITCODE -eq 0) "xtask signed: $vypis"
    # Predošlé vydanie, ktoré tieto kľúče nepozná.
    git tag v0.0.0
    $vypis = cargo xtask signed "$moje\vydanie" | Out-String
    Over ($LASTEXITCODE -ne 0 -and $vypis -match 'ZORA 0\.0\.0 by toto vydanie neprijala') "xtask signed s cudzím predošlým: $vypis"
    git tag -d v0.0.0 "v$verzia" | Out-Null
    Pop-Location
    $dobre.Add('verify-exe odmietne skúšobnú zostavu; xtask signed prijme vydanie podpísané skriptmi a odmietne to, ktoré by neprijala predošlá verzia')

    Vydanie $nova
    Zverejni $nova
    $dobryProgram = [IO.File]::ReadAllBytes("$stranka\download\v$nova\Zora.exe")

    $certifikat = New-SelfSignedCertificate -DnsName localhost -CertStoreLocation Cert:\LocalMachine\My
    $dovera = [Security.Cryptography.X509Certificates.X509Store]::new('Root', 'LocalMachine')
    $dovera.Open('ReadWrite'); $dovera.Add([Security.Cryptography.X509Certificates.X509Certificate2]::new($certifikat.RawData)); $dovera.Close()
    $server = Start-Process (Get-Command pwsh).Source -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-NonInteractive', '-File', "$PSScriptRoot\server-vydani.ps1", $certifikat.Thumbprint, $stranka, $praca
    $null = Pockaj 'server' { Test-Path "$praca\server.txt" } 30
    PripravKonto

    # ---- oznámenie, raz za deň ----
    Otvor
    Over ([bool] (MaText $oznam) -and (JeRiadok)) 'okno novú verziu neoznámilo'
    $ziadosti = @(Ziadosti)
    $adresy = ($ziadosti -match '^GET ') -replace '^GET (\S+) .*', '$1'
    $cakane = 'json', 'podpis' | ForEach-Object { "/zora/releases/latest/download/zora-vydanie.$_"; "/ulozisko/latest/download/zora-vydanie.$_" }
    Over (($adresy -join ' ') -eq ($cakane -join ' ')) "ZORA si vypýtala: $($adresy -join ' ')"
    $navyse = $ziadosti | Where-Object { $_ -and $_ -notmatch "^(GET \S+ HTTP/1\.1|Host: localhost|Connection: Keep-Alive|User-Agent: ZORA/$([regex]::Escape($verzia)))$" }
    Over (-not $navyse) "server sa dozvedel aj: $($navyse -join ' | ')"
    Ponuka
    $dnes = [DateTime]::UtcNow
    Over ([bool] (MaText "Naposledy overené $($dnes.Day)\.\s*$($dnes.Month)\.\s*$($dnes.Year)")) "v Nastaveniach nie je dnešný deň: $((Texty | Where-Object { $_ -match 'overen' }) -join ' | ')"
    Zatvor
    Otvor
    Over ((JeRiadok) -and (Pocet) -eq 0) 'druhé otvorenie v ten istý deň'
    $dobre.Add("oznámenie: $($adresy.Count) požiadavky aj s presmerovaním, hlavičky iba GET, Host, Connection a User-Agent; druhýkrát v ten istý deň bez siete")

    # ---- Teraz nie ----
    Stlac (Tlacidlo '^Teraz nie$')
    $null = Pockaj 'riadok zmizne' { -not (JeRiadok) } 10
    Start-Sleep 1
    Zatvor
    Over ((Pamat).odlozena -eq $nova) 'odloženie sa nezapamätalo'
    Vcera
    Otvor
    Over ((Pocet) -eq 4 -and -not (JeRiadok)) 'odložená verzia sa pripomína'
    Zisti $oznam
    Over ((Pocet) -eq 4 -and (JeRiadok)) 'na žiadosť sa odložená verzia neukázala'
    $dobre.Add('Teraz nie: ďalší deň sa zistí, ale nepripomenie; Zistiť teraz ju ukáže')

    # ---- čo sa neoverí, to sa zmaže ----
    $subor = "$stranka\download\v$nova\Zora.exe"
    $zmeneny = [byte[]] $dobryProgram.Clone()
    $zmeneny[-1] = $zmeneny[-1] -bxor 1
    [IO.File]::WriteAllBytes($subor, $zmeneny)
    $prve = Stiahni 'neoverila sa, preto ju ZORA zmazala'
    Over (-not (Nove)) "ostal $(Nove)"
    [IO.File]::WriteAllBytes($subor, $dobryProgram[0..1000])
    $druhe = Stiahni 'inej dĺžky'
    Over (-not (Nove)) "ostal $(Nove)"
    [IO.File]::WriteAllBytes($subor, $dobryProgram)
    $zoznam = "$stranka\latest\download\zora-vydanie.json"
    $dobryZoznam = [IO.File]::ReadAllText($zoznam)
    [IO.File]::WriteAllText($zoznam, $dobryZoznam.Replace($nova, '9.0.1'))
    $tretie = Stiahni 'podpis nie je platný'
    [IO.File]::WriteAllText($zoznam, $dobryZoznam)
    $dobre.Add("podvrh: $prve | $druhe | $tretie")

    # ---- stiahnutie vedľa programu ----
    $bezi = (Get-FileHash "$vedla\Zora.exe").Hash
    $vysledok = Stiahni '^Nová ZORA je stiahnutá a overená: '
    Over ((Nove) -eq "Zora-$nova.exe" -and $vysledok.Contains("$vedla\Zora-$nova.exe")) "$vysledok; v priečinku: $(Nove)"
    Over ([Linq.Enumerable]::SequenceEqual([byte[]] [IO.File]::ReadAllBytes("$vedla\Zora-$nova.exe"), [byte[]] $dobryProgram)) 'stiahnutý súbor je iný'
    Over ((Get-FileHash "$vedla\Zora.exe").Hash -eq $bezi) 'bežiaci program sa zmenil'
    Zatvor
    Over ((Dennik) -match 'fetch_version: v poriadku' -and (Dennik) -notmatch 'CHYBA priečinka s novou verziou') "denník: $(Dennik)"
    $dobre.Add($vysledok)

    # ---- kam sa nedá zapisovať, tam nie: Stiahnuté ----
    Remove-Item "$vedla\Zora-$nova.exe"
    icacls $vedla /deny "${env:USERNAME}:(OI)(CI)(WD,AD)" | Out-Null
    Otvor
    Zisti $oznam
    $vysledok = Stiahni '^Nová ZORA je stiahnutá a overená: '
    Over (-not (Nove) -and (Nove $stiahnute) -eq "Zora-$nova.exe") "$vysledok; vedľa: $(Nove); v Stiahnutých: $(Nove $stiahnute)"
    Zatvor
    Remove-Item "$stiahnute\Zora-$nova.exe"
    icacls $vedla /remove:d $env:USERNAME | Out-Null
    $dobre.Add('priečinok iba na čítanie: stiahlo sa do Stiahnutých')

    # ---- vypnuté v konte a v profile ----
    $obsah = Pamat; $obsah.odlozena = $null; [IO.File]::WriteAllText($pamat, ($obsah | ConvertTo-Json))
    Vcera
    Otvor
    Ponuka
    Prepni 'Zisťovať novú verziu'
    $null = Pockaj 'vypnutie' { MaText '^ZORA novú verziu zisťovať nebude\.$' } 10
    (Tlacidlo '^Profil(:.*)?$').GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
    Stlac (Pockaj 'uloženie' { Tlacidlo '^Uložiť$' } 10)
    $null = Pockaj 'uložený profil' { MaText '^Profil „Zora“ je uložený' } 15
    Zatvor
    $ulozene = Get-Content "$vedla\Zora.json" -Raw | ConvertFrom-Json
    Over ($ulozene.format -eq 3 -and $ulozene.nova_verzia -eq $false) 'v profile nie je vypnuté zisťovanie'
    Remove-Item "$vedla\Zora.json"
    $null = Pocet
    Vcera
    Otvor
    Over ((Pocet) -eq 0 -and -not (JeRiadok)) 'vypnuté zisťovanie sa pripojilo'
    Ponuka
    Over (-not (JeZaskrtnute 'Zisťovať novú verziu')) 'vypnutie si ZORA nezapamätala'
    Prepni 'Zisťovať novú verziu'
    $null = Pockaj 'zapnutie' { MaText '^ZORA bude novú verziu zisťovať\.$' } 10
    Zatvor
    Set-Content "$vedla\Zora.json" '{ "format": 3, "nova_verzia": false, "volby": [] }'
    Otvor
    Over ((Pocet) -eq 0 -and -not (JeRiadok)) 'profil zisťovanie nevypol'
    Ponuka
    Over (-not (JeZaskrtnute 'Zisťovať novú verziu') -and (Pamat).zistovat) 'vypnutie z profilu nevidno alebo sa zapísalo do konta'
    Zatvor
    Remove-Item "$vedla\Zora.json"
    $dobre.Add('vypnuté v konte aj iba v profile: žiadna požiadavka')

    # ---- čakanie na reštart ----
    $null = New-Item "$profil\caka-na-restart"
    Otvor
    Over ((Pocet) -eq 0) 'pri čakaní na reštart sa ZORA pripojila'
    Zisti 'čaká na reštart\. Skús to potom'
    Over ((Pocet) -eq 0) 'pri čakaní na reštart sa ZORA na žiadosť pripojila'
    Zatvor
    (Get-Item "$profil\caka-na-restart").LastWriteTimeUtc = [DateTime]::UtcNow.AddDays(-400)
    Otvor
    Over ((Pocet) -eq 4 -and (JeRiadok) -and -not (Test-Path "$profil\caka-na-restart")) 'po reštarte sa zisťovanie neobnovilo'
    $dobre.Add('čakanie na reštart: žiadna požiadavka, po ňom zas')

    # ---- zablokovaná sieť ----
    Stop-Process -Id $server.Id -Force
    Zisti '^Nová verzia sa nezistila: '
    $dobre.Add((MaText '^Nová verzia sa nezistila: '))
    Zatvor
    Vcera
    Otvor
    Over (-not (MaText 'nezistila')) 'výpadok siete vyrušil človeka'
    Over ((Dennik) -match 'nová verzia sa nezistila: ' -and (Dennik) -notmatch 'CHYBA check_version') "denník: $(Dennik)"
    Zatvor
} catch {
    $vidno = try { (Texty | ForEach-Object { $_.Substring(0, [Math]::Min(80, $_.Length)) }) -join ' | ' } catch { 'nič' }
    $vidno = $vidno.Replace($env:USERPROFILE, '%USERPROFILE%')
    $chyby = Get-Content "$praca\chyby-servera.txt" -Raw -ErrorAction SilentlyContinue
    Oznam error "Nová verzia: riadok $(([regex]::Matches($_.ScriptStackTrace, 'novinka\.ps1: \w+ (\d+)') | ForEach-Object { $_.Groups[1].Value }) -join ' < ')" "$_`nv okne vidno: $vidno`nserver: $chyby`nprešlo:`n$($dobre -join "`n")"
    exit 1
} finally {
    Get-Process Zora -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    if ($server) { Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue }
    [IO.File]::WriteAllText($suborKlucov, $povodneKluce)
}
Oznam notice 'Nová verzia' ($dobre -join "`n")
exit 0

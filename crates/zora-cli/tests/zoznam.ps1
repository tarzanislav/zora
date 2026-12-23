# Pravé programy zo zoznamu catalog/programy.json na skutočnom Windows: čo dá server vydavateľa, kto
# to podpísal, či sa program naozaj nainštaluje do svojho priečinka a odinštaluje a čo okrem seba
# v počítači zmení. Púšťa ju .github/workflows/programy.yml: celý zoznam raz týždenne a na požiadanie,
# s -Predtym iba to, čo sa oproti staršiemu zoznamu zmenilo, a s -Iba vymenované označenia. Každý súbor
# sa stiahne raz a stiahne ho sama ZORA, aby sa servery vydavateľov nezaťažovali.
#
# Mení Windows, preto patrí iba na jednorazový stroj.
param([Parameter(Mandatory)] [string] $Cli, [string] $Predtym, [string] $Iba)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') {
    Write-Output '::error::táto skúška mení Windows, spúšťaj ju iba na jednorazovom stroji'
    exit 1
}
$praca = "$env:SystemDrive\zora-zoznam"
$program = "$praca\program"
$pf = $env:ProgramFiles
. $PSScriptRoot/spolocne.ps1
New-Item -ItemType Directory $praca, $program | Out-Null
Copy-Item $Cli "$program\zora-cli.exe"
Copy-Item "$PSScriptRoot/../../../app/zora.manifest" "$program\zora-cli.exe.manifest"
function Zoznam([string] $subor) { @((Get-Content $subor -Raw | ConvertFrom-Json).programs) }
$programy = Zoznam "$PSScriptRoot/../../../catalog/programy.json"
# Najmenší program ide vždy, inak by zmena samotnej skúšky neskúsila nič; skúša sa potom aj v okne.
$najmensi = ($programy | Sort-Object size)[0].id
if ($Iba) { $programy = @($programy | Where-Object id -In ($Iba.Split(' ') + $najmensi)) }
elseif ($Predtym) {
    $stare = Zoznam $Predtym | ForEach-Object { $_ | ConvertTo-Json -Depth 5 -Compress }
    $programy = @($programy | Where-Object { $_.id -eq $najmensi -or $stare -notcontains ($_ | ConvertTo-Json -Depth 5 -Compress) })
}
$zoznamy = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall', 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall'

function Nainstalovane { Get-ItemProperty ($zoznamy | ForEach-Object { "$_\*" }) -ErrorAction SilentlyContinue }

# ---- stav počítača ----

# Register číta .NET priamo, cez PowerShell by konto trvalo minúty.
Add-Type -Namespace Zora -Name Register -UsingNamespace Microsoft.Win32, System.Collections.Generic -MemberDefinition @'
    // Všetky kľúče a názvy hodnôt pod kľúčom, bez údajov.
    public static void Konto(RegistryKey kluc, string cesta, List<string> kam) {
        foreach (var meno in kluc.GetValueNames()) kam.Add("konto " + cesta + " [" + meno + "]");
        foreach (var meno in kluc.GetSubKeyNames()) {
            // Kľúč môže byť zavretý pre všetkých alebo medzitým zmiznúť.
            try {
                using (var pod = kluc.OpenSubKey(meno)) {
                    if (pod == null) continue;
                    kam.Add("konto " + cesta + "\\" + meno);
                    Konto(pod, cesta + "\\" + meno, kam);
                }
            } catch (System.Security.SecurityException) { } catch (System.IO.IOException) { }
        }
    }
    // Čo sa otvorí po dvojkliku na súbor s príponou.
    public static void Pripony(List<string> kam) {
        using (var druhy = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Classes"))
            foreach (var meno in druhy.GetSubKeyNames())
                if (meno.StartsWith(".")) using (var pod = druhy.OpenSubKey(meno)) kam.Add("prípona " + meno + " = " + (pod == null ? "" : pod.GetValue("")));
    }
'@
# Čo si v konte zapisuje sám Windows, kým skúška beží.
$sum = '\\(CloudStore|ContentDeliveryManager|Search|SearchSettings|PushNotifications|Notifications|Diagnostics|AppHost|Authentication|WindowsUpdate|UFH|SessionInfo|FeatureUsage|UserAssist|FileExts|StartPage|TypedPaths|RecentDocs|SystemCertificates|Input|InputPersonalization|IdentityCRL|OneDrive|EdgeUpdate|CTF|Bags|BagMRU|DWM|Local Settings|MuiCache|BackgroundAccessApplications|CapabilityAccessManager|Volatile Environment)(\\| |$)'

# Miesta, kam by program mohol pridať niečo, čo sa samo spúšťa alebo o čom človek nevie.
function Stav {
    $stav = [Collections.Generic.List[string]]::new()
    # Služby s príponou vznikajú pre každé prihlásenie znova.
    Get-CimInstance Win32_Service | Where-Object Name -NotMatch '_[0-9a-f]{4,8}$' | ForEach-Object { $stav.Add("služba $($_.Name)") }
    # Ovládače s takým názvom si vymieňa sám Defender.
    Get-CimInstance Win32_SystemDriver | Where-Object Name -NotMatch '^(MpKsl|Ksl)' | ForEach-Object { $stav.Add("ovládač $($_.Name)") }
    Get-ScheduledTask | ForEach-Object { $stav.Add("úloha $($_.TaskPath)$($_.TaskName)") }
    foreach ($kde in 'HKLM:\SOFTWARE', 'HKLM:\SOFTWARE\WOW6432Node', 'HKCU:\Software') {
        foreach ($druh in 'Run', 'RunOnce') {
            $kluc = Get-Item "$kde\Microsoft\Windows\CurrentVersion\$druh" -ErrorAction SilentlyContinue
            if ($kluc) { $kluc.GetValueNames() | ForEach-Object { $stav.Add("$(if ($druh -eq 'Run') { 'po štarte' } else { 'raz po prihlásení' }) $kde $_ = $($kluc.GetValue($_))") } }
        }
    }
    $kluc = Get-Item 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
    $kluc.GetValueNames() | ForEach-Object { $stav.Add("premenná $_ = $($kluc.GetValue($_, '', 'DoNotExpandEnvironmentNames'))") }
    $kluc = Get-Item 'HKLM:\SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules'
    foreach ($meno in $kluc.GetValueNames()) { if ($kluc.GetValue($meno) -match '\|App=([^|]+)') { $stav.Add("brána $($Matches[1])") } }
    Nainstalovane | Where-Object DisplayName | ForEach-Object { $stav.Add("program $($_.DisplayName) $($_.DisplayVersion)") }
    Get-ChildItem $pf, ${env:ProgramFiles(x86)}, $env:ProgramData, "$env:ProgramData\Microsoft\Windows\Start Menu\Programs", "$env:PUBLIC\Desktop" -Force -ErrorAction SilentlyContinue | ForEach-Object { $stav.Add("priečinok $($_.FullName)") }
    [Zora.Register]::Pripony($stav)
    $konto = [Collections.Generic.List[string]]::new()
    [Zora.Register]::Konto([Microsoft.Win32.Registry]::CurrentUser, 'HKCU', $konto)
    foreach ($co in $konto) { if ($co -notmatch $sum) { $stav.Add($co) } }
    , [Collections.Generic.HashSet[string]]::new($stav)
}
function Rozdiel($pred, $po) {
    @($po | Where-Object { -not $pred.Contains($_) } | ForEach-Object { "+$_" }) + @($pred | Where-Object { -not $po.Contains($_) } | ForEach-Object { "-$_" })
}
# Zápisy v konte sa vypíšu po skupinách, býva ich veľa.
function Skratene($rozdiel) {
    $konto, $ine = @($rozdiel).Where({ $_ -match '^.konto' }, 'Split')
    $skupiny = $konto | ForEach-Object { ($_ -replace ' \[.*$').Split('\')[0..3] -join '\' } | Group-Object | ForEach-Object { "$($_.Name) ($($_.Count))" }
    @($ine) + @($skupiny) | Where-Object { $_ }
}
# Kto okrem správcov a systému smie prepísať alebo zmazať, čo sem dal program. Pridať si vlastný súbor
# smie v ProgramData každý, to sa dedí od Windows.
function CudziePrava([string] $priecinok, [int] $hlbka) {
    foreach ($co in @(Get-Item -LiteralPath $priecinok -Force) + @(Get-ChildItem -LiteralPath $priecinok -Recurse -Depth $hlbka -Force -ErrorAction SilentlyContinue)) {
        $zle = [Security.AccessControl.FileSystemRights] $(if ($co.PSIsContainer) { 'Delete, DeleteSubdirectoriesAndFiles, ChangePermissions, TakeOwnership' } else { 'WriteData, AppendData, Delete, ChangePermissions, TakeOwnership' })
        foreach ($pravo in (Get-Acl -LiteralPath $co.FullName).Access) {
            if ($pravo.AccessControlType -eq 'Allow' -and ($pravo.FileSystemRights -band $zle) -and -not ($pravo.PropagationFlags -band [Security.AccessControl.PropagationFlags]::InheritOnly) -and
                $pravo.IdentityReference.Translate([Security.Principal.SecurityIdentifier]).Value -notmatch '^S-1-5-(18|32-544|80-956008885-3418522649-1831038044-1853292631-2271478464)$|^S-1-3-') { "$($co.FullName): $($pravo.IdentityReference) $($pravo.FileSystemRights)" }
        }
    }
}
function VlastnostBalika([string] $balik, [string] $meno) {
    function Volaj($co, [string] $ako, [string] $co2, $udaje) { $co.GetType().InvokeMember($co2, $ako, $null, $co, $udaje) }
    $databaza = Volaj (New-Object -ComObject WindowsInstaller.Installer) InvokeMethod OpenDatabase @($balik, 0)
    $pohlad = Volaj $databaza InvokeMethod OpenView @("SELECT ``Value`` FROM ``Property`` WHERE ``Property``='$meno'")
    $null = Volaj $pohlad InvokeMethod Execute $null
    Volaj (Volaj $pohlad InvokeMethod Fetch $null) GetProperty StringData @(1)
}

# ---- programy ----

foreach ($jeden in $programy) {
    Skuska "$($jeden.name) $($jeden.version)" {
        # Na stroji GitHubu býva program už nainštalovaný.
        $uz = Nainstalovane | Where-Object { $_.PSChildName -eq $jeden.installed.key -or $_.DisplayName -like "$($jeden.installed.name) *" } | Select-Object -First 1
        if ($uz) {
            if ($uz.WindowsInstaller -eq 1) { Start-Process msiexec.exe "/x $($uz.PSChildName) /qn /norestart" -Wait }
            else { Start-Process ([regex]::Match($uz.UninstallString, '^"?(.+?\.exe)"?').Groups[1].Value) $jeden.uninstall -Wait }
            Vyprsi 'odinštalovanie pôvodného programu' 60 { -not (Test-Path $uz.PSPath) }
            Vyprsi 'zmazanie pôvodného programu' 60 { Remove-Item "$pf\$($jeden.folder)" -Recurse -Force -ErrorAction SilentlyContinue; -not (Test-Path "$pf\$($jeden.folder)") }
            # Zoznam a priečinok zmiznú skôr než to, čo k programu patrilo inde.
            Start-Sleep 10
        }
        $ciel = "$pf\$($jeden.folder)"
        $meno = "$($jeden.id -replace '^program\.')-$($jeden.version).$(if ($jeden.kind -eq 'msi') { 'msi' } else { 'exe' })"
        $subor = "$praca\$meno"
        $pred = Stav

        # Sťahuje ZORA. Kým čaká na odpoveď v okienku, dá sa jej overený súbor prečítať.
        $hodiny = [Diagnostics.Stopwatch]::StartNew()
        $proces = SpustiAkoKonto (Prihlaseny) "& $program\zora-cli.exe nastav $($jeden.id) --naozaj; 'kod ' + `$LASTEXITCODE" 'beh'
        try { $okienko = CakajNaOkienko $proces 15 } catch {
            $preco = "$_"
            # Správcovi zoznamu pomôže vedieť, aký súbor je na serveri teraz.
            if ($preco -match 'nie je ten|inej dĺžky') { Invoke-WebRequest $jeden.url -OutFile $subor; $preco += " Na serveri je $((Get-Item $subor).Length) bajtov, $((Get-FileHash $subor).Hash.ToLower())" }
            throw $preco
        }
        $stiahnute = [Math]::Round($hodiny.Elapsed.TotalSeconds)
        Copy-Item "$env:LOCALAPPDATA\Zora\programy\$meno" $subor
        $hodiny.Restart()
        Klikni $okienko 6
        $vystup = Dokonci $proces 'beh' 40
        $trvalo = [Math]::Round($hodiny.Elapsed.TotalSeconds)
        Obsahuje $vystup 'nainštalovaný a overený'
        Obsahuje $script:text "$($jeden.name) $($jeden.version) – $($jeden.publisher)"

        $hash = (Get-FileHash $subor).Hash.ToLower()
        Over ((Get-Item $subor).Length -eq $jeden.size -and $hash -eq $jeden.sha256) "ZORA prijala iný súbor: $((Get-Item $subor).Length) bajtov, $hash"
        $podpis = Get-AuthenticodeSignature $subor
        $kto = if ($podpis.SignerCertificate) { $podpis.SignerCertificate.GetNameInfo('SimpleName', $false) }
        Over ($kto -eq $jeden.signer -and $podpis.Status -eq $(if ($jeden.signer) { 'Valid' } else { 'NotSigned' })) "podpis: $($podpis.Status) <$kto>, v zozname <$($jeden.signer)>"
        if ($jeden.kind -eq 'msi') {
            $kody = 'ProductCode', 'UpgradeCode' | ForEach-Object { VlastnostBalika $subor $_ }
            Over ($kody[0] -eq $jeden.installed.key -and $kody[1] -eq $jeden.installed.upgrade_code) "kódy balíka: $($kody -join ' '), v zozname $($jeden.installed.key) $($jeden.installed.upgrade_code)"
        }

        Over ([bool] (Get-ChildItem $ciel -Recurse -Filter *.exe | Select-Object -First 1)) 'v cieľovom priečinku nie je program'
        $miesto = [Math]::Round((Get-ChildItem $ciel -Recurse -File -Force | Measure-Object Length -Sum).Sum / 1MB)
        Over ([Math]::Abs($miesto - $jeden.disk) -le 3 + $jeden.disk / 10) "na disku zaberá $miesto MB, v zozname je $($jeden.disk)"
        $trezor = @(Get-ChildItem $pf -Directory | Where-Object Name -Match '^Zora-[0-9a-f]{32}$')
        if ($trezor) {
            $obsah = Get-ChildItem -LiteralPath $trezor[0].FullName -Recurse -Force -ErrorAction SilentlyContinue | Select-Object -First 25 | ForEach-Object {
                $drzi = if (-not $_.PSIsContainer) { try { [IO.File]::Open($_.FullName, 'Open', 'ReadWrite', 'None').Dispose(); 'voľný' } catch { "$($_.Exception.InnerException.HResult.ToString('x')) $($_.Exception.InnerException.Message)" } }
                "$($_.FullName.Substring($trezor[0].FullName.Length)) [$($_.Attributes)] $($_.Length) $drzi"
            }
            $mazanie = try { [IO.Directory]::Delete($trezor[0].FullName, $true); 'dal sa zmazať' } catch { "$($_.Exception.InnerException.HResult.ToString('x')) $($_.Exception.InnerException.Message)" }
            throw "ostal chránený priečinok $((Get-Acl -LiteralPath $trezor[0].FullName).Sddl); $mazanie; v ňom: $($obsah -join ' | ')"
        }
        $pribudlo = @(Rozdiel $pred (Stav))
        $zmeny = Skratene $pribudlo
        # Čo program pridá navyše, musí stáť v jeho opise. Na zmenu toho, čo už v počítači bolo, výhovorka
        # nie je.
        foreach ($pravidlo in @('^\+služba', 'služb'), @('^\+úloha \\(?!Microsoft\\)', 'úloh'), @('^\+brána', 'brán'), @('^\+raz po prihlásení', 'prihlásení'), @('^.ovládač|^.po štarte|^.premenná|^-prípona \S+ = \S', $null)) {
            $zle = @($pribudlo -match $pravidlo[0])
            Over (-not $zle.Count -or ($pravidlo[1] -and $jeden.side_effect -match $pravidlo[1])) "opis nehovorí o: $($zle -join '; ')"
        }
        # Ponuka pravého tlačidla iba pre konto, ktoré dalo povolenie, by ostatným chýbala.
        $zle = @($pribudlo -match '^\+konto HKCU\\Software\\Classes\\(\*|AllFilesystemObjects|Directory|Drive|Folder|SystemFileAssociations)\\')
        Over (-not $zle.Count) "ponuku má iba jedno konto: $($zle[0..4] -join '; ')"
        $prava = @(CudziePrava $ciel 0) + @($pribudlo -match '^\+priečinok .:\\ProgramData\\[^\\]+$' | ForEach-Object { CudziePrava ($_ -replace '^\+priečinok ') 20 })
        Over (-not $prava.Count) "súbory programu smie zmeniť hocikto: $($prava[0..4] -join '; ')"

        $hodiny.Restart()
        $vystup = Beh 'odinstaluj'
        $odinstalovane = [Math]::Round($hodiny.Elapsed.TotalSeconds)
        Obsahuje $vystup 'odinštalovaný'
        $ostalo = @(Rozdiel $pred (Stav))
        Over (-not ($ostalo -match '^\+(program|služba|ovládač|úloha \\(?!Microsoft\\)|po štarte|raz po prihlásení|premenná|brána)|^-(prípona|premenná|služba)')) "po odinštalovaní ostalo: $((Skratene $ostalo) -join '; ')"
        $kratko = { param($co) $text = $co -join '; '; if ($text.Length -gt 900) { $text.Substring(0, 900) + '…' } else { $text } }
        "$hash, podpis $(if ($kto) { $kto } else { 'nemá' }); stiahnutie $stiahnute s, inštalácia $trvalo s, odinštalovanie $odinstalovane s, na disku $miesto MB; zmenil: $(& $kratko $zmeny); po odinštalovaní: $(if ($ostalo) { & $kratko (Skratene $ostalo) } else { 'ako predtým' })"
    }
}

if ($dobre.Count) { Sprava notice "Programy zo zoznamu: prešlo $($dobre.Count)" $dobre }
if ($chyby.Count) {
    Sprava error "Programy zo zoznamu: neprešlo $($chyby.Count)" $chyby
    exit 1
}
exit 0

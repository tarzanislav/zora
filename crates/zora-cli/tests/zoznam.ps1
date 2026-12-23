# Pravé programy zo zoznamu catalog/programy.json na skutočnom Windows: čo dá server vydavateľa, kto
# to podpísal, či sa program naozaj nainštaluje do svojho priečinka a odinštaluje a čo okrem seba
# v počítači zmení. Púšťa ju .github/workflows/programy.yml iba pri zmene zoznamu a raz týždenne, aby
# sa servery vydavateľov nezaťažovali.
#
# Mení Windows, preto patrí iba na jednorazový stroj.
param([Parameter(Mandatory)] [string] $Cli)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') {
    Write-Output '::error::táto skúška mení Windows, spúšťaj ju iba na jednorazovom stroji'
    exit 1
}
$praca = "$env:SystemDrive\zora-zoznam"
$program = "$praca\program"
. $PSScriptRoot/spolocne.ps1
New-Item -ItemType Directory $praca, $program | Out-Null
Copy-Item $Cli "$program\zora-cli.exe"
Copy-Item "$PSScriptRoot/../../../app/zora.manifest" "$program\zora-cli.exe.manifest"
$programy = @((Get-Content "$PSScriptRoot/../../../catalog/programy.json" -Raw | ConvertFrom-Json).programs)
$zoznamy = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall', 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall'

function Nainstalovane { Get-ItemProperty ($zoznamy | ForEach-Object { "$_\*" }) -ErrorAction SilentlyContinue }

# Miesta, kam by program mohol pridať niečo, čo sa samo spúšťa alebo o čom človek nevie.
function Stav {
    Get-CimInstance Win32_Service | ForEach-Object { "služba $($_.Name)" }
    Get-CimInstance Win32_SystemDriver | ForEach-Object { "ovládač $($_.Name)" }
    Get-ScheduledTask | ForEach-Object { "úloha $($_.TaskPath)$($_.TaskName)" }
    foreach ($kluc in 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Run', 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run', 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run') {
        (Get-Item $kluc -ErrorAction SilentlyContinue).Property | ForEach-Object { "po štarte $kluc $_" }
    }
    Nainstalovane | Where-Object DisplayName | ForEach-Object { "program $($_.DisplayName) $($_.DisplayVersion)" }
    Get-ChildItem $env:ProgramFiles, ${env:ProgramFiles(x86)}, $env:ProgramData, "$env:ProgramData\Microsoft\Windows\Start Menu\Programs", $env:PUBLIC\Desktop -Force -ErrorAction SilentlyContinue | ForEach-Object { "priečinok $($_.FullName)" }
    foreach ($pripona in '.zip', '.7z', '.html', '.pdf', '.mp4', '.txt') { "dvojklik $pripona $((Get-Item "Registry::HKEY_CLASSES_ROOT\$pripona" -ErrorAction SilentlyContinue).GetValue(''))" }
}
function Rozdiel($pred, $po) {
    @(Compare-Object @($pred) @($po) | ForEach-Object { "$(if ($_.SideIndicator -eq '=>') { '+' } else { '-' })$($_.InputObject)" })
}

foreach ($jeden in $programy) {
    Skuska "$($jeden.name) $($jeden.version)" {
        # Na stroji GitHubu býva program už nainštalovaný.
        $uz = Nainstalovane | Where-Object { $_.PSChildName -eq $jeden.installed.key -or $_.DisplayName -like "$($jeden.installed.name) *" } | Select-Object -First 1
        if ($uz) {
            $odinstalator = [regex]::Match($uz.UninstallString, '^"?(.+?\.exe)"?').Groups[1].Value
            Start-Process $odinstalator $jeden.uninstall -Wait
            Vyprsi 'odinštalovanie pôvodného programu' 60 { -not (Test-Path $uz.PSPath) }
            Remove-Item "$env:ProgramFiles\$($jeden.folder)" -Recurse -Force -ErrorAction SilentlyContinue
        }
        $subor = "$praca\$([IO.Path]::GetFileName(([Uri] $jeden.url).LocalPath))"
        Invoke-WebRequest $jeden.url -OutFile $subor
        $hash = (Get-FileHash $subor).Hash.ToLower()
        Over ((Get-Item $subor).Length -eq $jeden.size -and $hash -eq $jeden.sha256) "server má iný súbor: $((Get-Item $subor).Length) bajtov, $hash"
        $podpis = Get-AuthenticodeSignature $subor
        $kto = if ($podpis.SignerCertificate) { $podpis.SignerCertificate.GetNameInfo('SimpleName', $false) }
        Over ($kto -eq $jeden.signer -and $podpis.Status -eq $(if ($jeden.signer) { 'Valid' } else { 'NotSigned' })) "podpis: $($podpis.Status) <$kto>, v zozname <$($jeden.signer)>"

        $pred = Stav
        $vystup = Beh "nastav $($jeden.id)"
        Obsahuje $vystup 'nainštalovaný a overený'
        Obsahuje $script:text "$($jeden.name) $($jeden.version)"
        Over ([bool] (Get-ChildItem "$env:ProgramFiles\$($jeden.folder)\*.exe")) 'v cieľovom priečinku nie je program'
        $pribudlo = Rozdiel $pred (Stav)
        Over (-not ($pribudlo -match '^.(ovládač|po štarte)')) "program pridal: $($pribudlo -join '; ')"
        $vystup = Beh 'odinstaluj'
        Obsahuje $vystup 'odinštalovaný'
        $ostalo = Rozdiel $pred (Stav)
        Over (-not ($ostalo -match '^\+(program|služba|úloha)')) "po odinštalovaní ostalo: $($ostalo -join '; ')"
        "$hash, podpis $(if ($kto) { $kto } else { 'nemá' }); zmenil: $($pribudlo -join '; '); po odinštalovaní: $(if ($ostalo) { $ostalo -join '; ' } else { 'ako predtým' })"
    }
}

if ($dobre.Count) { Sprava notice "Programy zo zoznamu: prešlo $($dobre.Count)" $dobre }
if ($chyby.Count) {
    Sprava error "Programy zo zoznamu: neprešlo $($chyby.Count)" $chyby
    exit 1
}
exit 0

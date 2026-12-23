# Programy po štarte nástrojmi Windows, bez ZORY. Bez prepínača iba vypíše všetky položky a poznámky,
# či sa spúšťajú; riadok je „miesto [názov] = druh údaj“.
param(
    [switch] $Vytvor, # neškodné skúšobné položky na všetkých piatich miestach
    [switch] $Zmaz # tie isté položky aj s poznámkami preč
)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$okna = 'Software\Microsoft\Windows\CurrentVersion'
$editor = "$env:windir\regedit.exe"
# Miesto, kde je poznámka, názov a príkaz. V názve môže byť aj lomka a diakritika.
$polozky = @(
    , @("HKCU:\$okna\Run", "HKCU:\$okna\Explorer\StartupApproved\Run", 'ZoraSkuska\konto žltá', '%windir%\regedit.exe /x')
    , @("HKLM:\$okna\Run", "HKLM:\$okna\Explorer\StartupApproved\Run", 'ZoraSkuska\..\počítač', "`"$editor`" -x")
    , @('HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run', "HKLM:\$okna\Explorer\StartupApproved\Run32", 'ZoraSkuska 32', $editor)
    , @('Startup', "HKCU:\$okna\Explorer\StartupApproved\StartupFolder", 'ZoraSkuska konto.lnk')
    , @('CommonStartup', "HKLM:\$okna\Explorer\StartupApproved\StartupFolder", 'ZoraSkuska výber.lnk')
)
function Kluc([string] $cesta, [bool] $zapis) {
    $koren = if ($cesta.StartsWith('HKCU')) { [Microsoft.Win32.Registry]::CurrentUser } else { [Microsoft.Win32.Registry]::LocalMachine }
    $koren.OpenSubKey($cesta.Substring(6), $zapis)
}
if ($Vytvor -or $Zmaz) {
    foreach ($polozka in $polozky) {
        $kde, $poznamka, $nazov, $prikaz = $polozka
        if ($prikaz -and $Vytvor) { (Kluc $kde $true).SetValue($nazov, $prikaz, $(if ($prikaz.Contains('%')) { 'ExpandString' } else { 'String' })) }
        elseif ($prikaz) { (Kluc $kde $true).DeleteValue($nazov, $false) }
        else {
            $subor = Join-Path ([Environment]::GetFolderPath($kde)) $nazov
            if ($Zmaz) { Remove-Item -LiteralPath $subor -ErrorAction SilentlyContinue } else {
                $odkaz = (New-Object -ComObject WScript.Shell).CreateShortcut($subor)
                $odkaz.TargetPath = $editor
                $odkaz.Save()
            }
        }
        if ($Zmaz) { (Kluc $poznamka $true)?.DeleteValue($nazov, $false) }
    }
    exit 0
}
$kluce = foreach ($koren in 'HKCU', 'HKLM') { foreach ($k in 'Run', 'Explorer\StartupApproved\Run', 'Explorer\StartupApproved\Run32', 'Explorer\StartupApproved\StartupFolder') { "${koren}:\$okna\$k" } }
foreach ($k in @($kluce) + 'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run') {
    $kluc = Kluc $k $false
    if (-not $kluc) { continue }
    foreach ($n in $kluc.GetValueNames() | Sort-Object) { "$k [$n] = $($kluc.GetValueKind($n)) $($kluc.GetValue($n, $null, 'DoNotExpandEnvironmentNames') -join ' ')" }
}
foreach ($p in 'Startup', 'CommonStartup') { Get-ChildItem ([Environment]::GetFolderPath($p)) -Force | ForEach-Object { "$p [$($_.Name)] = subor $($_.Length)" } }
exit 0

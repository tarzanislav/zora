# Spoločné časti dočasnej skúšky údajov o programoch. Iba na jednorazový stroj.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') { Write-Output '::error::táto skúška mení Windows'; exit 1 }
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$praca = 'C:\skuska'
$sklad = 'C:\sklad'
$vypis = "$praca\vypis.txt"
New-Item -ItemType Directory $praca, $sklad -Force | Out-Null
$ja = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value

function Ocisti([string] $text) {
    $text = $text.Replace($env:USERPROFILE, '%PROFIL%').Replace($ja, '<konto>')
    $text = $text -replace [regex]::Escape("$env:COMPUTERNAME\$env:USERNAME"), '<konto>' -replace [regex]::Escape($env:COMPUTERNAME), '<pc>'
    $text -replace 'S-1-5-21-[\d-]+', '<iné konto>' -replace 'Zora-[0-9a-f]{32}', 'TREZOR'
}
function Pis([string] $text) { Add-Content $vypis (Ocisti $text) -Encoding utf8 }
function Kratko([string] $text, [int] $dlzka = 220) { if ($text.Length -gt $dlzka) { $text.Substring(0, $dlzka) + '…' } else { $text } }
function PisNajviac([string] $nadpis, $riadky, [int] $najviac = 40, [int] $dlzka = 220) {
    $riadky = @($riadky | Where-Object { $_ })
    if (-not $riadky.Count) { return }
    Pis "## $nadpis ($($riadky.Count))"
    $riadky | Select-Object -First $najviac | ForEach-Object { Pis (Kratko $_ $dlzka) }
    if ($riadky.Count -gt $najviac) { Pis "… a ďalších $($riadky.Count - $najviac)" }
}
$programy = Get-Content "$PSScriptRoot/../catalog/udaje-skuska.json" -Raw | ConvertFrom-Json
foreach ($p in $programy) {
    if ($p.verzia) { $p.url = $p.url.Replace('{v}', $p.verzia) }
    $p | Add-Member subor "$sklad\$($p.id).$(if ($p.druh -eq 'msi') { 'msi' } else { 'exe' })"
}

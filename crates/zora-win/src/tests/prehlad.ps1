# Prehľad počítača z CIM a nástrojov Windows, nezávisle od ZORY. Riadok je „názov = hodnota“, otáznik
# znamená, že to nevie ani tento zdroj. Iba číta.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
function Riadok([string] $nazov, $hodnota) { "$nazov = $(if ("$hodnota" -eq '') { '?' } else { $hodnota })" }
function Upratane([string] $text) { ($text -replace '\s+', ' ').Trim() }

$pc = Get-CimInstance Win32_ComputerSystem
$procesory = @(Get-CimInstance Win32_Processor)
$pismeno = $env:SystemDrive[0]
$disk = Get-CimInstance Win32_LogicalDisk -Filter "DeviceID='${pismeno}:'"
Riadok 'zostava' ([regex]::Match((cmd /c ver | Out-String), '\d+\.\d+\.(\d+\.\d+)').Groups[1].Value)
Riadok 'vydanie' (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').DisplayVersion
Riadok 'vyrobca' (Upratane $pc.Manufacturer)
Riadok 'model' (Upratane $pc.Model)
# 1 stolný, 2 prenosný, 3 pracovná stanica; server nie je ani jedno
Riadok 'prenosny' $(switch ($pc.PCSystemType) { 1 { 'nie' } 2 { 'áno' } 3 { 'nie' } default { '?' } })
Riadok 'bateria' $(if (Get-CimInstance Win32_Battery) { 'áno' } else { 'nie' })
Riadok 'procesor' (Upratane $procesory[0].Name)
Riadok 'jadra' ($procesory | Measure-Object NumberOfCores -Sum).Sum
Riadok 'vlakna' ($procesory | Measure-Object NumberOfLogicalProcessors -Sum).Sum
$osadena = (Get-CimInstance Win32_PhysicalMemory | Measure-Object Capacity -Sum).Sum
Riadok 'pamat' ([Math]::Ceiling($(if ($osadena) { $osadena } else { $pc.TotalPhysicalMemory }) / 1GB))
Riadok 'disk' ([Math]::Floor($disk.Size / 1GB))
$druh = try { (Get-Partition -DriveLetter $pismeno | Get-Disk | Get-PhysicalDisk).MediaType } catch { '?' }
Riadok 'ssd' $(switch ("$druh") { 'SSD' { 'áno' } 'HDD' { 'nie' } default { '?' } })
# powercfg najprv vypíše režimy, ktoré počítač má, a po prázdnom riadku tie, ktoré nemá
$rezimy = ((powercfg /a | Out-String).Trim() -split "\r?\n\r?\n")[0]
Riadok 'standby' $(if ($rezimy -match 'S0' -and $rezimy -notmatch 'not available') { 'áno' } else { 'nie' })
$zariadenia = @(Get-CimInstance Win32_PnPEntity)
$chybne = $zariadenia | Where-Object { $_.ConfigManagerErrorCode -notin 0, 22, 29, 45, 47 }
Riadok 'zariadenia' ((@($chybne | ForEach-Object { "$(Upratane $_.Description):$($_.ConfigManagerErrorCode)" }) | Sort-Object -CaseSensitive) -join ' | ')
$cakaju = 'Component Based Servicing\RebootPending', 'WindowsUpdate\Auto Update\RebootRequired' | Where-Object { Test-Path "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\$_" }
Riadok 'restart' $(if ($cakaju) { 'áno' } else { 'nie' })
$zapnuty = (Get-CimInstance Win32_OperatingSystem).LastBootUpTime
Riadok 'dni' ([Math]::Floor(((Get-Date) - $zapnuty).TotalDays))
# 71 je Wi-Fi
Riadok 'wifi' $(if (Get-NetAdapter -IncludeHidden | Where-Object InterfaceType -EQ 71) { 'áno' } else { 'nie' })
$obraz = @($zariadenia | Where-Object PNPClass -EQ 'Display' | ForEach-Object Service)
Riadok 'grafika' $(if ($obraz) { if ($obraz -ne 'BasicDisplay') { 'nie' } else { 'áno' } })
$meno = "$env:COMPUTERNAME\$env:USERNAME"
$programy = Get-CimInstance Win32_StartupCommand | Where-Object { $_.User -in 'Public', $meno -and $_.Name -ne 'SecurityHealth' }
Riadok 'po starte' ((@($programy | ForEach-Object { Upratane $_.Name }) | Sort-Object -CaseSensitive) -join ' | ')
Riadok 'zariadeni spolu' $zariadenia.Count
exit 0

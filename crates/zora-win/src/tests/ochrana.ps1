# Ochrana systému a súčasť SMB 1 podľa nástrojov Windows, bez ZORY. Iba číta. Výstup je bez diakritiky.
$ErrorActionPreference = 'Stop'
$windows = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
$klienti = (Get-ItemProperty "$windows\SPP\Clients" -ErrorAction SilentlyContinue).'{09F7EDC5-294E-4180-AF6A-FB0E6A0E9513}'
"interval = $((Get-ItemProperty "$windows\SystemRestore" -ErrorAction SilentlyContinue).RPSessionInterval)"
"pouzita = $((Get-ItemProperty "$windows\SystemRestore" -ErrorAction SilentlyContinue).SRInitDone)"
"zvazky = $(@($klienti | Where-Object { $_ }) -join ' ')"
$body = try { @(Get-CimInstance -Namespace root/default SystemRestore) } catch { "body nejdu precitat: $_" }
"body = $(($body | ForEach-Object { if ($_ -is [string]) { $_ } else { "$($_.SequenceNumber) '$($_.Description)' $($_.CreationTime) typ $($_.RestorePointType)" } }) -join '; ')"
"tienove kopie = $(@(Get-CimInstance Win32_ShadowCopy).Count)"
"vssadmin = $(@(vssadmin list shadows | Select-String 'Shadow Copy ID').Count)"
"limit = $((Get-ItemProperty "$windows\SystemRestore" -ErrorAction SilentlyContinue).SystemRestorePointCreationFrequency)"

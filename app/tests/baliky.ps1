# Aplikacie zo zoznamu upratovania ocami Windows, bez ZORY. Iba cita. Spusta sa v powershell.exe 5.1 s pravami
# spravcu, lebo novsi PowerShell balicky ukazat nevie; preto je bez diakritiky.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$ja = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$pripravene = @(Get-AppxProvisionedPackage -Online).DisplayName
$moje = @(Get-AppxPackage)
$aplikacie = foreach ($a in (Get-Content "$PSScriptRoot\..\..\catalog\aplikacie.json" -Raw -Encoding UTF8 | ConvertFrom-Json).apps) {
    $nazov = $a.family.Split('_')[0]
    $vsade = @(Get-AppxPackage -AllUsers $nazov)
    [pscustomobject]@{
        id = $a.id
        family = $a.family
        # Cele meno, ak ju toto konto ma.
        konto = "$(($moje | Where-Object PackageFamilyName -EQ $a.family).PackageFullName)"
        # Ine konta, ktore ju maju.
        ine = (@($vsade.PackageUserInformation | Where-Object { "$($_.InstallState)" -eq 'Installed' } | ForEach-Object { $_.UserSecurityId.Sid } | Where-Object { $_ -ne $ja } | Sort-Object -Unique) -join ' ')
        nove = $pripravene -contains $nazov
        priecinok = [bool] ($vsade | Where-Object { $_.InstallLocation -and (Test-Path -LiteralPath $_.InstallLocation) })
        udaje = Test-Path -LiteralPath "$env:LOCALAPPDATA\Packages\$($a.family)"
    }
}
[pscustomobject]@{ aplikacie = @($aplikacie); rodiny = @(($moje | Where-Object { -not $_.IsFramework }).PackageFamilyName | Sort-Object -Unique)
    # Spolocne kniznice, ktore Windows kontu prida s aplikaciou.
    kniznice = @(($moje | Where-Object IsFramework).PackageFamilyName | Sort-Object -Unique) } | ConvertTo-Json -Depth 4
exit 0

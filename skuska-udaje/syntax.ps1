# Najprv skladba skriptov, aby sa pri preklepe nič nesťahovalo.
$zle = 0
foreach ($f in Get-ChildItem $PSScriptRoot -Filter *.ps1) {
    $e = $null; $t = $null
    $null = [Management.Automation.Language.Parser]::ParseFile($f.FullName, [ref] $t, [ref] $e)
    foreach ($x in $e) { $zle++; Write-Output "::error title=$($f.Name):$($x.Extent.StartLineNumber)::$($x.Message)" }
}
try { Add-Type -Path $PSScriptRoot/pomocnik.cs -IgnoreWarnings } catch { $zle++; Write-Output "::error::$(("$_" -replace '\s+', ' '))" }
exit $zle

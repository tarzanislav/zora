# Pošle jednu časť výpisu ako anotácie: najviac 10 v kroku, každá do 4000 bajtov.
param([int] $Cast)
[Console]::OutputEncoding = [Text.Encoding]::UTF8
if (-not (Test-Path C:\skuska\vypis.txt)) { exit 0 }
$kusy = [Collections.Generic.List[string]]::new()
$kus = [Text.StringBuilder]::new(); $dlzka = 0
foreach ($riadok in Get-Content C:\skuska\vypis.txt -Encoding utf8) {
    $n = [Text.Encoding]::UTF8.GetByteCount($riadok) + 1
    if ($dlzka + $n -gt 3900 -and $dlzka) { $kusy.Add($kus.ToString()); $null = $kus.Clear(); $dlzka = 0 }
    $null = $kus.Append($riadok).Append("`n"); $dlzka += $n
}
if ($dlzka) { $kusy.Add($kus.ToString()) }
$od = $Cast * 10
for ($i = $od; $i -lt [Math]::Min($od + 10, $kusy.Count); $i++) {
    $text = $kusy[$i].TrimEnd("`n").Replace('%', '%25').Replace("`r", '').Replace("`n", '%0A')
    Write-Output "::notice title=$('{0:d3}' -f $i)/$($kusy.Count)::$text"
}
exit 0

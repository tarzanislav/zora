# Pokus: v akom kódovaní je súbor, ktorý nechal inštalátor Chrome.
$s = "$env:ProgramFiles\Google\Chrome\Application\initial_preferences"
$b = [IO.File]::ReadAllBytes($s)
"::notice title=Pokus::Chrome, $($b.Length) bajtov, začiatok $(($b | Select-Object -First 6 | ForEach-Object { $_.ToString('x2') }) -join ' '), koniec $(($b | Select-Object -Last 4 | ForEach-Object { $_.ToString('x2') }) -join ' ')"
"::notice title=Pokus::Edge, súbor: $(Test-Path "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\initial_preferences")"

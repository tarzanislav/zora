# Server vydavateľa pre programy.ps1: https na porte 443, obsah určuje posledná časť adresy; veľký
# súbor posiela z disku. Kto príde na nezabezpečený port 80, po tom ostane súbor http.txt. Do ZORY
# nepatrí.
param(
    [Parameter(Mandatory)] [string] $Odtlacok,
    [Parameter(Mandatory)] [string] $Subor,
    [Parameter(Mandatory)] [string] $Praca
)
$ErrorActionPreference = 'Stop'
$certifikat = Get-Item "Cert:\LocalMachine\My\$Odtlacok"
$dobry = [IO.File]::ReadAllBytes($Subor)
$bezpecny = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 443)
$otvoreny = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 80)
$bezpecny.Start(); $otvoreny.Start()
Set-Content "$Praca\server.txt" 'bezi'
$protokoly = [Security.Authentication.SslProtocols]::Tls12
# Spojenia, po ktorých už nikdy nič nepríde, ako keď uprostred vypadne sieť.
$umrznute = @()

while ($true) {
    if ($otvoreny.Pending()) {
        $otvoreny.AcceptTcpClient().Dispose()
        Add-Content "$Praca\http.txt" 'niekto prisiel'
    }
    if (-not $bezpecny.Pending()) { Start-Sleep -Milliseconds 20; continue }
    $klient = $bezpecny.AcceptTcpClient()
    try {
        $prud = [Net.Security.SslStream]::new($klient.GetStream())
        $prud.AuthenticateAsServer($certifikat, $false, $protokoly, $false)
        $text = ''
        while (-not $text.EndsWith("`r`n`r`n")) {
            $znak = $prud.ReadByte()
            if ($znak -lt 0) { break }
            $text += [char] $znak
        }
        Add-Content "$Praca\ziadosti.txt" $text.Trim()
        $co = [regex]::Match($text, '^GET /([\w.-]*)').Groups[1].Value
        $hlavicky = "HTTP/1.1 200 OK`r`nConnection: close`r`n"
        $obsah = $dobry
        $dlzka = $true
        switch -Wildcard ($co) {
            '*presmerovany' { $hlavicky = "HTTP/1.1 302 Found`r`nLocation: https://localhost/dobry`r`nConnection: close`r`n"; $obsah = [byte[]]::new(0) }
            '*http' { $hlavicky = "HTTP/1.1 302 Found`r`nLocation: http://localhost/dobry`r`nConnection: close`r`n"; $obsah = [byte[]]::new(0) }
            '*chyba' { $hlavicky = "HTTP/1.1 404 Not Found`r`nConnection: close`r`n"; $obsah = [byte[]]::new(10) }
            '*iny' { $obsah = [byte[]] $dobry.Clone(); $obsah[$obsah.Length - 1] = $obsah[-1] -bxor 1 }
            '*dlhsi' { $obsah = [byte[]]::new($dobry.Length + 1); $dobry.CopyTo($obsah, 0); $dlzka = $false }
            '*velky' { $obsah = $null; $velky = [IO.File]::OpenRead("$Praca\velky.exe"); $hlavicky += "Content-Length: $($velky.Length)`r`n"; $dlzka = $false }
            { $_ -match 'umrznuty|preruseny' } { $hlavicky += "Content-Length: $($dobry.Length)`r`n"; $dlzka = $false; $obsah = [byte[]] $dobry[0..([int] ($dobry.Length / 2))] }
            '*kratsi' { $obsah = [byte[]]::new($dobry.Length - 1); [Array]::Copy($dobry, $obsah, $obsah.Length); $dlzka = $false }
        }
        if ($dlzka) { $hlavicky += "Content-Length: $($obsah.Length)`r`n" }
        $data = [Text.Encoding]::ASCII.GetBytes("$hlavicky`r`n")
        $prud.Write($data, 0, $data.Length)
        if ($velky) { try { $velky.CopyTo($prud, 1MB) } finally { $velky.Dispose(); $velky = $null } } else { $prud.Write($obsah, 0, $obsah.Length) }
        $prud.Flush()
        if ($co -match 'umrznuty') { $umrznute += $klient; $klient = $null; continue }
        # Bez rozlúčky, ako keď spojenie zhodí niekto cestou.
        if ($co -match 'preruseny') { $klient.LingerState = [Net.Sockets.LingerOption]::new($true, 0); continue }
        $prud.ShutdownAsync().Wait(2000) | Out-Null
    } catch {
        Add-Content "$Praca\chyby-servera.txt" "$_"
    } finally { if ($klient) { $klient.Dispose() } }
}

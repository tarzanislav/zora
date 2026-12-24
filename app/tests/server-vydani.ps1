# Stránka s vydaniami pre novinka.ps1: https na porte 443, súbory z priečinka $Stranka. Ako GitHub každú
# adresu najprv presmeruje na úložisko. Do ZORY nepatrí.
param(
    [Parameter(Mandatory)] [string] $Odtlacok,
    [Parameter(Mandatory)] [string] $Stranka,
    [Parameter(Mandatory)] [string] $Praca
)
$ErrorActionPreference = 'Stop'
$certifikat = Get-Item "Cert:\LocalMachine\My\$Odtlacok"
$server = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 443)
$server.Start()
Set-Content "$Praca\server.txt" 'bezi'

while ($true) {
    $klient = $server.AcceptTcpClient()
    try {
        $prud = [Net.Security.SslStream]::new($klient.GetStream())
        $prud.AuthenticateAsServer($certifikat, $false, [Security.Authentication.SslProtocols]::Tls12, $false)
        $text = ''
        while (-not $text.EndsWith("`r`n`r`n")) {
            $znak = $prud.ReadByte()
            if ($znak -lt 0) { break }
            $text += [char] $znak
        }
        Add-Content "$Praca\ziadosti.txt" $text.Trim()
        $cesta = [regex]::Match($text, '^GET /([\w./-]*) ').Groups[1].Value
        $obsah = [byte[]]::new(0)
        if ($cesta -cmatch '^zora/releases/(.+)$') {
            $stav = "302 Found`r`nLocation: https://localhost/ulozisko/$($Matches[1])"
        } elseif ($cesta -cmatch '^ulozisko/(.+)$' -and (Test-Path "$Stranka\$($Matches[1])" -PathType Leaf)) {
            $stav = '200 OK'
            $obsah = [IO.File]::ReadAllBytes("$Stranka\$($Matches[1])")
        } else { $stav = '404 Not Found' }
        $data = [Text.Encoding]::ASCII.GetBytes("HTTP/1.1 $stav`r`nConnection: close`r`nContent-Length: $($obsah.Length)`r`n`r`n")
        $prud.Write($data, 0, $data.Length)
        $prud.Write($obsah, 0, $obsah.Length)
        $prud.Flush()
        $prud.ShutdownAsync().Wait(2000) | Out-Null
    } catch {
        Add-Content "$Praca\chyby-servera.txt" "$_"
    } finally { $klient.Dispose() }
}

param([Parameter(Mandatory)] [string] $Von)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
Add-Type -AssemblyName System.Drawing, System.Windows.Forms, UIAutomationClient, UIAutomationTypes
$null = New-Item -ItemType Directory -Force $Von
$uia = [Windows.Automation.AutomationElement]
$vsade = [Windows.Automation.TreeScope]::Descendants

function Cast([string] $nazov, [scriptblock] $co) {
    Write-Output "`n######## $nazov"
    try { & $co } catch { Write-Output "CHYBA: $_ $($_.ScriptStackTrace -replace "`n", ' | ')" }
}
function Snimka([string] $nazov) {
    $b = [Windows.Forms.SystemInformation]::VirtualScreen
    $o = [Drawing.Bitmap]::new($b.Width, $b.Height)
    $g = [Drawing.Graphics]::FromImage($o)
    $g.CopyFromScreen($b.Location, [Drawing.Point]::Empty, $b.Size)
    $o.Save("$Von/$nazov.png")
    $g.Dispose(); $o.Dispose()
}
# ---- ladiaci protokol prehliadačov Chromium
function Karta([int] $port, [string] $adresa) {
    $dokedy = [DateTime]::UtcNow.AddSeconds(40)
    while ($true) {
        try { $k = Invoke-RestMethod -Method Put "http://127.0.0.1:$port/json/new?$adresa" -TimeoutSec 5; break } catch {
            if ([DateTime]::UtcNow -gt $dokedy) { throw "port $port neodpovedá: $_" }
            Start-Sleep -Milliseconds 500
        }
    }
    $ws = [Net.WebSockets.ClientWebSocket]::new()
    $ws.ConnectAsync([uri] $k.webSocketDebuggerUrl, [Threading.CancellationToken]::None).Wait()
    $ws
}
$script:cislo = 0
function Prikaz($ws, [string] $metoda, $udaje) {
    $script:cislo++
    $text = @{ id = $script:cislo; method = $metoda; params = $udaje } | ConvertTo-Json -Compress -Depth 9
    $nic = [Threading.CancellationToken]::None
    $ws.SendAsync([ArraySegment[byte]] [Text.Encoding]::UTF8.GetBytes($text), 'Text', $true, $nic).Wait()
    $blok = [byte[]]::new(65536)
    while ($true) {
        $vsetko = [IO.MemoryStream]::new()
        do {
            $u = $ws.ReceiveAsync([ArraySegment[byte]] $blok, $nic)
            if (-not $u.Wait(20000)) { throw 'bez odpovede' }
            $vsetko.Write($blok, 0, $u.Result.Count)
        } until ($u.Result.EndOfMessage)
        $odpoved = [Text.Encoding]::UTF8.GetString($vsetko.ToArray()) | ConvertFrom-Json -Depth 50
        if ($odpoved.id -eq $script:cislo) { return $odpoved }
    }
}
function Zisti($ws, [string] $kod) {
    $o = Prikaz $ws 'Runtime.evaluate' @{ expression = $kod; awaitPromise = $true; returnByValue = $true }
    if ($o.result.exceptionDetails) { return "VÝNIMKA $($o.result.exceptionDetails.exception.description)" }
    if ($o.error) { return "CHYBA $($o.error.message)" }
    $o.result.result.value
}
$hlboko = '(()=>{const o=[];const w=n=>{for(const c of n.childNodes){if(c.nodeType===3){const t=c.data.trim();if(t)o.push(t)}else if(c.nodeType===1&&!["STYLE","SCRIPT","TEMPLATE"].includes(c.tagName)){if(c.shadowRoot)w(c.shadowRoot);w(c)}}};w(document.body);return o.join(" | ")})()'
$volby = '(async()=>{const get=k=>new Promise(r=>chrome.settingsPrivate.getPref(k,p=>r(k+" = "+JSON.stringify(p??chrome.runtime.lastError?.message))));const o=[];for(const k of ["homepage","homepage_is_newtabpage","browser.show_home_button","bookmark_bar.show_on_all_tabs","session.restore_on_startup","session.startup_urls"])o.push(await get(k));return o.join("\n")})()'
$zalozky = '(async()=>JSON.stringify(await new Promise(r=>chrome.bookmarks.getTree(r)),null,1))()'

# ---- čo z okna vidí čítačka
function Okna([string] $proces) {
    $id = (Get-Process $proces -ErrorAction SilentlyContinue).Id
    $uia::RootElement.FindAll([Windows.Automation.TreeScope]::Children, [Windows.Automation.Condition]::TrueCondition) | Where-Object { $_.Current.ProcessId -in $id }
}
function Prvky([string] $proces, [string] $popis) {
    foreach ($o in Okna $proces) {
        Write-Output "[$popis] okno: $($o.Current.Name) / $($o.Current.ClassName)"
        $vsetky = $o.FindAll($vsade, [Windows.Automation.Condition]::TrueCondition)
        $riadky = foreach ($p in $vsetky) {
            try {
                $c = $p.Current
                if ("$($c.Name)".Trim() -and -not $c.IsOffscreen) { "$($c.ControlType.ProgrammaticName -replace '^ControlType\.'):$($c.Name)$(if ($c.IsOffscreen) { ' (mimo)' })" }
            } catch { }
        }
        Write-Output "[$popis] prvkov $($vsetky.Count): $(($riadky | Select-Object -First 120) -join ' ; ')"
    }
}
function Ukonci([string] $proces) {
    foreach ($o in Get-Process $proces -ErrorAction SilentlyContinue) { $null = $o.CloseMainWindow() }
    $dokedy = [DateTime]::UtcNow.AddSeconds(12)
    while ((Get-Process $proces -ErrorAction SilentlyContinue) -and [DateTime]::UtcNow -lt $dokedy) { Start-Sleep -Milliseconds 300 }
    $ostali = Get-Process $proces -ErrorAction SilentlyContinue
    if ($ostali) { Write-Output "$proces po zatvorení okna ešte beží: $($ostali.Count)"; $ostali | Stop-Process -Force -ErrorAction SilentlyContinue; Start-Sleep 1 }
}
function Zapis([string] $kluc, $hodnoty) {
    if (-not (Test-Path $kluc)) { $null = New-Item -Force $kluc }
    foreach ($h in $hodnoty.Keys) {
        $u = $hodnoty[$h]
        $druh = if ($u -is [int]) { 'DWord' } elseif ($u -is [array]) { 'MultiString' } else { 'String' }
        $null = New-ItemProperty $kluc $h -Value $u -PropertyType $druh -Force
    }
}

$chrome = "$env:ProgramFiles\Google\Chrome\Application\chrome.exe"
$edge = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"
$firefox = "$env:ProgramFiles\Mozilla Firefox\firefox.exe"
$odkazy = '[{"toplevel_name":"Skúšobné odkazy"},{"name":"Prvý odkaz","url":"https://example.com/prvy"},{"name":"Podpriečinok","children":[{"name":"Druhý odkaz","url":"http://example.org/?a=1&b=2"}]}]'


$politikyChrome = 'HKLM:\SOFTWARE\Policies\Google\Chrome'
$politikyEdge = 'HKLM:\SOFTWARE\Policies\Microsoft\Edge'
$politikyFirefox = 'HKLM:\SOFTWARE\Policies\Mozilla\Firefox'
$vlozka = 'user_pref("browser.preonboarding.enabled", false); user_pref("termsofuse.bypassNotification", true); user_pref("datareporting.policy.dataSubmissionPolicyBypassNotification", true); user_pref("remote.prefs.recommended", false);'

# Otvorí Firefox s vlastným profilom na danej stránke a prečíta, čo vidí čítačka.
function Ff([string] $co, [string] $profil, [string] $stranka, [string] $predvolby = '') {
    $null = New-Item -ItemType Directory -Force $profil
    Set-Content "$profil\user.js" ($vlozka + $predvolby)
    $argumenty = '-no-remote', '-profile', "`"$profil`""
    if ($stranka) { $argumenty += $stranka }
    Start-Process $firefox $argumenty
    Start-Sleep 14
    Prvky 'firefox' "Firefox $co"
    Ukonci 'firefox'
    $prefs = Get-Content "$profil\prefs.js" -ErrorAction SilentlyContinue | Where-Object { $_ -match 'homepage|toolbars.bookmarks|checkDefault' }
    "[$co] prefs: $($prefs -join ' ')"
}


$ffPolitiky = @{ DisplayBookmarksToolbar = 'always'; DontCheckDefaultBrowser = 1; DisableDefaultBrowserAgent = 1; OverrideFirstRunPage = '' }
Cast 'Firefox iba pokoj' {
    Remove-Item 'HKLM:\SOFTWARE\Policies\Mozilla' -Recurse -Force -ErrorAction SilentlyContinue
    Zapis $politikyFirefox @{ DontCheckDefaultBrowser = 1; DisableDefaultBrowserAgent = 1; OverrideFirstRunPage = '' }
    Ff 'pokoj, prvé otvorenie' "$env:TEMP\g0" ''
    Ff 'pokoj, nastavenia' "$env:TEMP\g0" 'about:preferences'
    Get-ScheduledTask -TaskPath '\Mozilla\' -ErrorAction SilentlyContinue | ForEach-Object { "úloha $($_.TaskName) $($_.State)" }
}
Cast 'Firefox všetko' {
    Zapis $politikyFirefox $ffPolitiky
    Zapis $politikyFirefox @{ ManagedBookmarks = $odkazy }
    Zapis "$politikyFirefox\Homepage" @{ URL = 'https://example.com/domov'; Locked = 0; StartPage = 'homepage' }
    "hodnoty: $((Get-Item $politikyFirefox).GetValueNames() -join ', ')"
    Ff 'všetko, prvé otvorenie' "$env:TEMP\g1" ''
    Ff 'všetko, druhé otvorenie' "$env:TEMP\g1" ''
    Ff 'všetko, nastavenia' "$env:TEMP\g1" 'about:preferences#home'
    $null = New-Item -ItemType Directory -Force "$env:TEMP\g2"
    Set-Content "$env:TEMP\g2\prefs.js" 'user_pref("browser.startup.homepage", "https://example.org/moja"); user_pref("browser.startup.homepage_override.mstone", "100.0");'
    Ff 'vlastná stránka spred politiky' "$env:TEMP\g2" ''
    Set-Content "$env:TEMP\g2\prefs.js" ((Get-Content "$env:TEMP\g2\prefs.js" -Raw) + "`nuser_pref(`"browser.startup.homepage`", `"https://example.org/neskor`");`nuser_pref(`"browser.toolbars.bookmarks.visibility`", `"never`");")
    Ff 'stránka zmenená po politike' "$env:TEMP\g2" ''
}
Cast 'Edge, ktorý už bežal' {
    "First Run: $(Test-Path "$env:LOCALAPPDATA\Microsoft\Edge\User Data\First Run"), beží: $(@(Get-Process msedge -ErrorAction SilentlyContinue).Count)"
    $s = Join-Path (Split-Path $edge) 'initial_preferences'
    [IO.File]::WriteAllText($s, '{"homepage":"https://example.com/domov","homepage_is_newtabpage":false,"browser":{"show_home_button":true},"session":{"restore_on_startup":4,"startup_urls":["https://example.com/domov"]}}')
    Start-Process $edge
    Start-Sleep 15
    Prvky 'msedge' 'Edge'
    Ukonci 'msedge'
    $t = Get-Content "$env:LOCALAPPDATA\Microsoft\Edge\User Data\Default\Secure Preferences" -Raw -ErrorAction SilentlyContinue | ConvertFrom-Json -Depth 50
    "domov: $($t.homepage), First Run: $(Test-Path "$env:LOCALAPPDATA\Microsoft\Edge\User Data\First Run")"
}

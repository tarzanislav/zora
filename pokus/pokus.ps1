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
                if ("$($c.Name)".Trim()) { "$($c.ControlType.ProgrammaticName -replace '^ControlType\.'):$($c.Name)$(if ($c.IsOffscreen) { ' (mimo)' })" }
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
    $null = New-Item -Force $kluc -ErrorAction SilentlyContinue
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

Cast 'Firefox bez politík' {
    Remove-Item 'HKLM:\SOFTWARE\Policies\Mozilla' -Recurse -Force -ErrorAction SilentlyContinue
    Ff 'bez politík' "$env:TEMP\f0" ''
    Ff 'bez politík, nastavenia' "$env:TEMP\f0" 'about:preferences'
}
$ffPolitiky = @{ DisplayBookmarksToolbar = 'always'; DontCheckDefaultBrowser = 1; DisableDefaultBrowserAgent = 1; OverrideFirstRunPage = '' }
Cast 'Firefox iba prázdne kľúče' {
    $null = New-Item -Force "$politikyFirefox\Homepage"
    Ff 'prázdny kľúč Homepage' "$env:TEMP\f0" 'about:policies'
    Remove-Item "$politikyFirefox\Homepage"
    Ff 'prázdny kľúč Firefox' "$env:TEMP\f0" 'about:policies'
}
Cast 'Firefox REG_MULTI_SZ' {
    Zapis $politikyFirefox $ffPolitiky
    Zapis $politikyFirefox @{ ManagedBookmarks = @($odkazy) }
    Zapis "$politikyFirefox\Homepage" @{ URL = 'https://example.com/domov'; Locked = 0; StartPage = 'homepage' }
    "druh: $((Get-Item $politikyFirefox).GetValueKind('ManagedBookmarks'))"
    Ff 'multi, politiky' "$env:TEMP\f1" 'about:policies'
    Ff 'multi, chyby' "$env:TEMP\f1" 'about:policies#errors'
}
Cast 'Firefox REG_SZ' {
    Remove-ItemProperty $politikyFirefox ManagedBookmarks
    Zapis $politikyFirefox @{ ManagedBookmarks = $odkazy }
    "druh: $((Get-Item $politikyFirefox).GetValueKind('ManagedBookmarks'))"
    Ff 'sz, politiky' "$env:TEMP\f2" 'about:policies'
    Ff 'sz, chyby' "$env:TEMP\f2" 'about:policies#errors'
    Ff 'sz, domov' "$env:TEMP\f3" ''
    Ff 'sz, nastavenia' "$env:TEMP\f3" 'about:preferences#home'
    # Človek má vlastnú stránku z času pred politikou a potom si ju zmení.
    $null = New-Item -ItemType Directory -Force "$env:TEMP\f4"
    Set-Content "$env:TEMP\f4\prefs.js" 'user_pref("browser.startup.homepage", "https://example.org/moja");'
    Ff 'sz, vlastná stránka' "$env:TEMP\f4" ''
    Set-Content "$env:TEMP\f4\prefs.js" ((Get-Content "$env:TEMP\f4\prefs.js" -Raw) + "`nuser_pref(`"browser.startup.homepage`", `"https://example.org/neskor`");`nuser_pref(`"browser.toolbars.bookmarks.visibility`", `"never`");")
    Ff 'sz, neskôr zmenená' "$env:TEMP\f4" ''
}
Cast 'Firefox REG_SZ, dlhý zoznam' {
    $vela = 1..60 | ForEach-Object { "{`"name`":`"Odkaz číslo $_ $('x' * 60)`",`"url`":`"https://example.com/$('a' * 180)/$_`"}" }
    $dlhe = "[{`"toplevel_name`":`"Dlhý zoznam`"},$($vela -join ',')]"
    "dĺžka $($dlhe.Length)"
    Zapis $politikyFirefox @{ ManagedBookmarks = $dlhe }
    Ff 'dlhý' "$env:TEMP\f5" 'about:blank'
}
Cast 'Edge, ponuka' {
    Zapis $politikyEdge @{ ManagedFavorites = $odkazy; HideFirstRunExperience = 1 }
    Zapis "$politikyEdge\Recommended" @{ FavoritesBarEnabled = 1 }
    Start-Process $edge "--user-data-dir=`"$env:TEMP\e9`"", 'about:blank'
    Start-Sleep 10
    $o = Okna 'msedge' | Select-Object -First 1
    $t = $o.FindAll($vsade, [Windows.Automation.Condition]::TrueCondition) | Where-Object { $_.Current.Name -match '^Settings and more' } | Select-Object -First 1
    try { $t.GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern).Expand() } catch { $t.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() }
    Start-Sleep 3
    foreach ($w in Okna 'msedge') { "okno $($w.Current.Name): " + (($w.FindAll($vsade, [Windows.Automation.Condition]::TrueCondition) | ForEach-Object { $_.Current.Name } | Where-Object { $_ }) -join ' ; ') }
    "First Run: $(Test-Path "$env:TEMP\e9\First Run")"
}
Ukonci 'msedge'
Cast 'Chrome, súbory' {
    "pred: $(Test-Path "$env:LOCALAPPDATA\Google\Chrome\User Data\First Run") $((Get-ChildItem "$env:LOCALAPPDATA\Google\Chrome\User Data" -ErrorAction SilentlyContinue).Name -join ',')"
    "Edge pred: $(Test-Path "$env:LOCALAPPDATA\Microsoft\Edge\User Data\First Run") $((Get-ChildItem "$env:LOCALAPPDATA\Microsoft\Edge\User Data" -ErrorAction SilentlyContinue).Name -join ',')"
    Start-Process $chrome 'about:blank'
    Start-Sleep 10
    Ukonci 'chrome'
    "po: $(Test-Path "$env:LOCALAPPDATA\Google\Chrome\User Data\First Run")"
}

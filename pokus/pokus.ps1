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

Cast 'Stroj' {
    $s = Get-CimInstance Win32_OperatingSystem
    "$($s.Caption) $($s.BuildNumber) $env:PROCESSOR_ARCHITECTURE, doména $((Get-CimInstance Win32_ComputerSystem).PartOfDomain)"
    (dsregcmd /status | Select-String 'AzureAdJoined|DomainJoined|MdmUrl|EnterpriseJoined').Line -join ' ; '
    foreach ($p in $chrome, $edge, $firefox) { "$p : $(if (Test-Path $p) { (Get-Item $p).VersionInfo.ProductVersion } else { 'nie je' })" }
    Get-ChildItem "$env:ProgramFiles\Google\Chrome\Application", "${env:ProgramFiles(x86)}\Microsoft\Edge\Application" -ErrorAction SilentlyContinue | ForEach-Object { "$($_.FullName) $($_.Length)" }
    Get-ChildItem "$env:ProgramFiles\Mozilla Firefox" -Recurse -Include '*.cfg', 'local-settings.js', 'policies.json' -ErrorAction SilentlyContinue | ForEach-Object { "$($_.FullName): $(Get-Content $_ -Raw)" }
    foreach ($k in 'Google', 'Mozilla', 'Microsoft\Edge', 'Microsoft\EdgeUpdate') { (reg query "HKLM\SOFTWARE\Policies\$k" /s 2>$null) -join "`n" }
    foreach ($d in "$env:LOCALAPPDATA\Google\Chrome\User Data", "$env:LOCALAPPDATA\Microsoft\Edge\User Data", "$env:APPDATA\Mozilla\Firefox") { "$d existuje: $(Test-Path $d)" }
    Get-ChildItem 'HKLM:\SOFTWARE\RegisteredApplications', 'HKLM:\SOFTWARE\Clients\StartMenuInternet' -ErrorAction SilentlyContinue | Out-String
    (Get-Item 'HKLM:\SOFTWARE\RegisteredApplications').GetValueNames() -join ', '
}

function SkusChromium([string] $meno, [string] $exe, [string] $proces, [string] $schema, [string] $co, [int] $port, [string] $profil) {
    Start-Process $exe "--remote-debugging-port=$port", "--user-data-dir=`"$profil`"", 'about:blank'
    $ws = Karta $port "${schema}://policy"
    Start-Sleep 5
    "[$meno $co] politiky: $(Zisti $ws $hlboko)"
    Snimka "$meno-$co-policy"
    $ws = Karta $port "${schema}://management"
    Start-Sleep 3
    "[$meno $co] správa: $(Zisti $ws $hlboko)"
    $ws = Karta $port "${schema}://settings"
    Start-Sleep 4
    "[$meno $co] nastavenia:`n$(Zisti $ws $volby)"
    $ws = Karta $port "${schema}://$(if ($schema -eq 'edge') { 'favorites' } else { 'bookmarks' })"
    Start-Sleep 3
    "[$meno $co] záložky: $(Zisti $ws $zalozky)"
    Snimka "$meno-$co-zalozky"
    $ws = Karta $port "${schema}://newtab"
    Start-Sleep 6
    $text = Zisti $ws $hlboko
    "[$meno $co] nová karta: $text"
    Snimka "$meno-$co-nova-karta"
    Prvky $proces "$meno $co"
}

$politikyChrome = 'HKLM:\SOFTWARE\Policies\Google\Chrome'
$politikyEdge = 'HKLM:\SOFTWARE\Policies\Microsoft\Edge'
$politikyFirefox = 'HKLM:\SOFTWARE\Policies\Mozilla\Firefox'

Cast 'Chrome bez politík' {
    Remove-Item $politikyChrome -Recurse -Force -ErrorAction SilentlyContinue
    Start-Process $chrome '--remote-debugging-port=9300', "--user-data-dir=`"$env:TEMP\ch0`"", 'about:blank'
    $ws = Karta 9300 'chrome://management'
    Start-Sleep 3
    "správa bez politík: $(Zisti $ws $hlboko)"
    $ws = Karta 9300 'chrome://newtab'
    Start-Sleep 6
    Snimka 'chrome-bez-politik'
    Prvky 'chrome' 'bez politík'
}
Ukonci 'chrome'

Cast 'Politiky' {
    Zapis $politikyChrome @{ ManagedBookmarks = $odkazy; HomepageLocation = 'https://example.com/domov'; HomepageIsNewTabPage = 0; RestoreOnStartup = 4; BackgroundModeEnabled = 0; PromotionsEnabled = 0; DefaultBrowserSettingEnabled = 0 }
    Zapis "$politikyChrome\Recommended" @{ BookmarkBarEnabled = 1; ShowHomeButton = 1 }
    Zapis $politikyEdge @{ ManagedFavorites = $odkazy; HomepageLocation = 'https://example.com/domov'; HomepageIsNewTabPage = 0; HideFirstRunExperience = 1 }
    Zapis "$politikyEdge\Recommended" @{ FavoritesBarEnabled = 1; ShowHomeButton = 1 }
}
Cast 'Chrome s politikami' { SkusChromium 'Chrome' $chrome 'chrome' 'chrome' 'politiky' 9301 "$env:TEMP\ch1" }
Cast 'Chrome, ponuka' {
    $o = Okna 'chrome' | Select-Object -First 1
    $t = $o.FindAll($vsade, [Windows.Automation.PropertyCondition]::new($uia::ControlTypeProperty, [Windows.Automation.ControlType]::Button)) + @() | Where-Object { $_.Current.Name -match '^(Chrome|Google Chrome|Customize)' }
    $t = $o.FindAll($vsade, [Windows.Automation.Condition]::TrueCondition) | Where-Object { $_.Current.Name -eq 'Chrome' -and $_.Current.ControlType.ProgrammaticName -match 'Button|MenuItem' } | Select-Object -First 1
    "tlačidlo ponuky: $($t.Current.Name) $($t.Current.ControlType.ProgrammaticName) $($t.GetSupportedPatterns().ProgrammaticName -join ',')"
    try { $t.GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern).Expand() } catch { $t.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() }
    Start-Sleep 2
    Snimka 'chrome-ponuka'
    Prvky 'chrome' 'ponuka'
}
Ukonci 'chrome'
Cast 'Edge s politikami' { SkusChromium 'Edge' $edge 'msedge' 'edge' 'politiky' 9302 "$env:TEMP\ed1" }
Ukonci 'msedge'

Cast 'initial_preferences' {
    foreach ($k in $politikyChrome, $politikyEdge) { foreach ($h in 'HomepageLocation', 'HomepageIsNewTabPage', 'RestoreOnStartup') { Remove-ItemProperty $k $h -ErrorAction SilentlyContinue }; Remove-ItemProperty "$k\Recommended" ShowHomeButton }
    $pociatok = '{"homepage":"https://example.com/domov","homepage_is_newtabpage":false,"browser":{"show_home_button":true},"session":{"restore_on_startup":4,"startup_urls":["https://example.com/domov"]}}'
    foreach ($e in $chrome, $edge) {
        $s = Join-Path (Split-Path $e) 'initial_preferences'
        "$s už je: $(Test-Path $s)$(if (Test-Path $s) { ' ' + (Get-Content $s -Raw) })"
        [IO.File]::WriteAllText($s, $pociatok)
    }
}
Cast 'Chrome, prvé otvorenie s portom' { SkusChromium 'Chrome' $chrome 'chrome' 'chrome' 'prvy' 9303 "$env:TEMP\ch2" }
Ukonci 'chrome'
Cast 'Chrome, druhé otvorenie' { SkusChromium 'Chrome' $chrome 'chrome' 'chrome' 'druhy' 9304 "$env:TEMP\ch2" }
Ukonci 'chrome'
Cast 'Chrome, profil spred súboru' { SkusChromium 'Chrome' $chrome 'chrome' 'chrome' 'stary' 9305 "$env:TEMP\ch1" }
Ukonci 'chrome'
Cast 'Edge, prvé otvorenie s portom' { SkusChromium 'Edge' $edge 'msedge' 'edge' 'prvy' 9306 "$env:TEMP\ed2" }
Ukonci 'msedge'
Cast 'Edge, druhé otvorenie' { SkusChromium 'Edge' $edge 'msedge' 'edge' 'druhy' 9307 "$env:TEMP\ed2" }
Ukonci 'msedge'

Cast 'Obyčajné prvé otvorenie v konte' {
    foreach ($x in @{ e = $chrome; p = 'chrome'; d = "$env:LOCALAPPDATA\Google\Chrome\User Data" }, @{ e = $edge; p = 'msedge'; d = "$env:LOCALAPPDATA\Microsoft\Edge\User Data" }) {
        "$($x.d) pred otvorením: $(Test-Path $x.d)"
        Start-Process $x.e
        Start-Sleep 20
        Snimka "$($x.p)-obycajne"
        Prvky $x.p "$($x.p) obyčajne"
        Ukonci $x.p
        foreach ($s in 'Preferences', 'Secure Preferences') {
            $t = Get-Content "$($x.d)\Default\$s" -Raw -ErrorAction SilentlyContinue | ConvertFrom-Json -Depth 50
            "$($x.p) ${s}: homepage=$($t.homepage) newtab=$($t.homepage_is_newtabpage) tlačidlo=$($t.browser.show_home_button) štart=$($t.session.restore_on_startup) $($t.session.startup_urls -join ',') lišta=$($t.bookmark_bar.show_on_all_tabs)"
        }
    }
}

# ---- Firefox cez Marionette
function Ff([string] $co, [string] $profil, [string] $kod) {
    $null = New-Item -ItemType Directory -Force $profil
    Set-Content "$profil\user.js" 'user_pref("remote.prefs.recommended", false);'
    Start-Process $firefox '-marionette', '-remote-allow-system-access', '-no-remote', '-profile', "`"$profil`""
    $c = $null
    foreach ($i in 1..60) { try { $c = [Net.Sockets.TcpClient]::new('127.0.0.1', 2828); break } catch { Start-Sleep -Milliseconds 500 } }
    if (-not $c) { throw 'Marionette neodpovedá' }
    $script:s = $c.GetStream(); $script:s.ReadTimeout = 40000
    $citaj = {
        $d = ''
        while (($b = $script:s.ReadByte()) -ne 58) { if ($b -lt 0) { throw 'koniec' }; $d += [char] $b }
        $n = [int] $d; $t = [byte[]]::new($n); $m = 0
        while ($m -lt $n) { $m += $script:s.Read($t, $m, $n - $m) }
        [Text.Encoding]::UTF8.GetString($t)
    }
    $posli = { param($id, $p, $u) $t = [Text.Encoding]::UTF8.GetBytes((ConvertTo-Json @(0, $id, $p, $u) -Compress -Depth 9)); $h = [Text.Encoding]::ASCII.GetBytes("$($t.Length):"); $script:s.Write($h, 0, $h.Length); $script:s.Write($t, 0, $t.Length); & $citaj }
    "[$co] pozdrav: $(& $citaj)"
    "[$co] relácia: $((& $posli 1 'WebDriver:NewSession' @{}).Substring(0, 200))"
    $null = & $posli 2 'Marionette:SetContext' @{ value = 'chrome' }
    Start-Sleep 5
    "[$co] $(& $posli 3 'WebDriver:ExecuteScript' @{ script = $kod; args = @() })"
    Snimka "firefox-$($co -replace ' ', '-')"
    Prvky 'firefox' "Firefox $co"
    $c.Close()
}
$ffKod = @'
const p = Services.policies, out = {status: p.status, active: p.getActivePolicies()};
const pref = n => { try { const t = Services.prefs.getPrefType(n); return [t === 32 ? Services.prefs.getStringPref(n) : t === 64 ? Services.prefs.getIntPref(n) : Services.prefs.getBoolPref(n), Services.prefs.prefIsLocked(n)] } catch (e) { return String(e) } };
for (const n of ["browser.startup.homepage", "browser.startup.page", "browser.toolbars.bookmarks.visibility", "browser.shell.checkDefaultBrowser", "startup.homepage_welcome_url", "default-browser-agent.enabled"]) out[n] = pref(n);
const w = Services.wm.getMostRecentWindow("navigator:browser"), b = w.document.getElementById("managed-bookmarks");
out.button = b && {label: b.label || b.getAttribute("label"), hidden: b.hidden, width: b.getBoundingClientRect().width, attr: b._placesView === undefined, outer: b.outerHTML.slice(0, 500)};
out.toolbar = w.document.getElementById("PersonalToolbar").collapsed;
out.url = w.gBrowser.currentURI.spec;
out.tabs = w.gBrowser.tabs.length;
return out;
'@
$ffPolitiky = @{ DisplayBookmarksToolbar = 'always'; DontCheckDefaultBrowser = 1; DisableDefaultBrowserAgent = 1; OverrideFirstRunPage = '' }
Cast 'Firefox bez politík' {
    Remove-Item $politikyFirefox -Recurse -Force -ErrorAction SilentlyContinue
    Ff 'bez politík' "$env:TEMP\ff0" $ffKod
}
Ukonci 'firefox'
Cast 'Firefox REG_MULTI_SZ' {
    Zapis $politikyFirefox $ffPolitiky
    Zapis $politikyFirefox @{ ManagedBookmarks = @($odkazy) }
    Zapis "$politikyFirefox\Homepage" @{ URL = 'https://example.com/domov'; Locked = 0; StartPage = 'homepage' }
    (Get-Item $politikyFirefox).GetValueKind('ManagedBookmarks')
    Ff 'multi' "$env:TEMP\ff1" $ffKod
}
Ukonci 'firefox'
Cast 'Firefox REG_SZ' {
    Remove-ItemProperty $politikyFirefox ManagedBookmarks
    Zapis $politikyFirefox @{ ManagedBookmarks = $odkazy }
    (Get-Item $politikyFirefox).GetValueKind('ManagedBookmarks')
    Ff 'sz' "$env:TEMP\ff2" $ffKod
}
Ukonci 'firefox'
Cast 'Firefox REG_SZ, dlhý zoznam' {
    $vela = 1..60 | ForEach-Object { "{`"name`":`"Odkaz číslo $_ $('x' * 60)`",`"url`":`"https://example.com/$('a' * 180)/$_`"}" }
    $dlhe = "[{`"toplevel_name`":`"Dlhý zoznam`"},$($vela -join ',')]"
    "dĺžka $($dlhe.Length)"
    Zapis $politikyFirefox @{ ManagedBookmarks = $dlhe }
    Ff 'dlhe' "$env:TEMP\ff3" 'const a = Services.policies.getActivePolicies(); return a.ManagedBookmarks ? [a.ManagedBookmarks.length, a.ManagedBookmarks.at(-1)] : "nič";'
}
Ukonci 'firefox'
Cast 'Firefox obyčajne' {
    Zapis $politikyFirefox @{ ManagedBookmarks = $odkazy }
    Start-Process $firefox
    Start-Sleep 20
    Snimka 'firefox-obycajne'
    Prvky 'firefox' 'Firefox obyčajne'
    Start-Process $firefox 'about:preferences#home'
    Start-Sleep 8
    Snimka 'firefox-nastavenia'
    Prvky 'firefox' 'Firefox nastavenia'
}
Ukonci 'firefox'

Cast 'Nastavenia predvoleného prehliadača' {
    foreach ($a in 'ms-settings:defaultapps', 'ms-settings:defaultapps?registeredAppMachine=Google%20Chrome', 'ms-settings:defaultapps?registeredAppMachine=Firefox-308046B0AF4A39CB', 'ms-settings:defaultapps?registeredAppMachine=Microsoft%20Edge') {
        Start-Process $a
        Start-Sleep 8
        $n = ($a -replace '[^a-zA-Z]', '-')
        Snimka "nastavenia-$n"
        foreach ($o in $uia::RootElement.FindAll([Windows.Automation.TreeScope]::Children, [Windows.Automation.Condition]::TrueCondition)) {
            if ($o.Current.Name -match 'Settings|Nastavenia') {
                $t = $o.FindAll($vsade, [Windows.Automation.Condition]::TrueCondition) | ForEach-Object { $_.Current.Name } | Where-Object { $_ } | Select-Object -Unique
                "$a → $(($t | Select-Object -First 60) -join ' ; ')"
            }
        }
        Get-Process SystemSettings -ErrorAction SilentlyContinue | Stop-Process -Force
        Start-Sleep 1
    }
}
Cast 'Prežije súbor opravu inštalácie' {
    $s = Join-Path (Split-Path $chrome) 'initial_preferences'
    $msi = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*' | Where-Object { $_.DisplayName -eq 'Google Chrome' }
    "$($msi.PSChildName) $($msi.DisplayVersion) $($msi.UninstallString)"
    $kod = @($msi | Where-Object { $_.PSChildName -match '^\{' })[0].PSChildName
    if ($kod) {
        $p = Start-Process msiexec '/fa', $kod, '/qn', '/norestart' -PassThru -Wait
        "oprava: $($p.ExitCode); súbor ostal: $(Test-Path $s) $(if (Test-Path $s) { Get-Content $s -Raw })"
    }
}

$ErrorActionPreference = 'Continue'; [Console]::OutputEncoding = [Text.Encoding]::UTF8
$edge = 'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'
"Edge $((Get-Item $edge).VersionInfo.ProductVersion)"
$k = 'HKLM:\SOFTWARE\Policies\Microsoft\Edge'
"dnes: $((Get-ItemProperty $k -ErrorAction SilentlyContinue | Select-Object * -ExcludeProperty PS* | ConvertTo-Json -Compress))"
if (-not (Test-Path $k)) { New-Item $k -Force | Out-Null }
$politiky = [ordered]@{ BackgroundModeEnabled = 0; StartupBoostEnabled = 0; HideFirstRunExperience = 1; HubsSidebarEnabled = 0; StandaloneHubsSidebarEnabled = 0; DefaultBrowserSettingsCampaignEnabled = 0; PersonalizationReportingEnabled = 0; EdgeShoppingAssistantEnabled = 0; ShowRecommendationsEnabled = 0; SpotlightExperiencesAndRecommendationsEnabled = 0; NewTabPageContentEnabled = 0; NewTabPageBingChatEnabled = 0; CopilotNewTabPageEnabled = 0; Microsoft365CopilotChatIconEnabled = 0; EdgeCopilotEnabled = 0; CopilotPageContext = 0; WebWidgetAllowed = 0; SearchbarAllowed = 0; ShowMicrosoftRewards = 0; ShowAcrobatSubscriptionButton = 0; PromotionalTabsEnabled = 0; ComposeInlineEnabled = 0; EdgeWalletCheckoutEnabled = 0; EdgeWalletEtreeEnabled = 0; NewTabPageHideDefaultTopSites = 1; NewTabPageQuickLinksEnabled = 0; NewTabPagePrerenderEnabled = 0; AutoImportAtFirstRun = 4; EdgeFollowEnabled = 0; PersonalizeTopSitesInCustomizeSidebarEnabled = 0; UserFeedbackAllowed = 0; EdgeAssetDeliveryServiceEnabled = 0; GenAILocalFoundationalModelSettings = 1; BuiltInAIAPIsEnabled = 0; DefaultBrowserSettingEnabled = 0; TypoCheckingEnabled = 0; AIGenThemesEnabled = 0; TabServicesEnabled = 0; ImplicitSignInEnabled = 0; ExperimentationAndConfigurationServiceControl = 1; ZoraNeexistuje = 1 }
foreach ($n in $politiky.Keys) { Set-ItemProperty $k $n $politiky[$n] -Type DWord }
$js = 'new Promise(r=>setTimeout(()=>{const v=[];const f=n=>{if(n.nodeType==3){const t=n.data.trim();if(t)v.push(t)}if(["STYLE","SCRIPT","TEMPLATE"].includes(n.nodeName))return;if(n.shadowRoot)f(n.shadowRoot);n.childNodes.forEach(f)};f(document.documentElement);r(v.join(" ¦ "))},5000))'
function Hodnotenie([string] $adresa) {
    $w = [Net.WebSockets.ClientWebSocket]::new(); $z = [Threading.CancellationTokenSource]::new(60000).Token
    $null = $w.ConnectAsync([uri] $adresa, $z).Wait(20000)
    $sprava = @{ id = 1; method = 'Runtime.evaluate'; params = @{ expression = $js; awaitPromise = $true; returnByValue = $true } } | ConvertTo-Json -Depth 5 -Compress
    $null = $w.SendAsync([ArraySegment[byte]] [Text.Encoding]::UTF8.GetBytes($sprava), 'Text', $true, $z).Wait(20000)
    $b = [byte[]]::new(1MB); $t = [IO.MemoryStream]::new()
    foreach ($i in 1..500) { $o = $w.ReceiveAsync([ArraySegment[byte]] $b, $z).Result; if (-not $o) { break }; $t.Write($b, 0, $o.Count); if ($o.EndOfMessage) { break } }
    ([Text.Encoding]::UTF8.GetString($t.ToArray()) | ConvertFrom-Json).result.result.value
}
foreach ($druh in '--headless=new', '') {
    "== $druh"
    try {
        Start-Process $edge "$druh --do-not-de-elevate --no-first-run --user-data-dir=C:\edge-$(Get-Random) --remote-debugging-port=9333 --remote-allow-origins=* about:blank"; Start-Sleep 15
        "prehliadac: $((Invoke-RestMethod http://127.0.0.1:9333/json/version -TimeoutSec 10).Browser)"
        $n = Invoke-RestMethod 'http://127.0.0.1:9333/json/new?edge://policy' -Method Put -TimeoutSec 15
        "nova: $($n | ConvertTo-Json -Compress)"; Start-Sleep 4
        $text = Hodnotenie $n.webSocketDebuggerUrl
        "dlzka $($text.Length)"; $text -split ' ¦ (?=[A-Z][A-Za-z0-9]{6,} ¦ )'
    } catch { "chyba: $_" }
    Stop-Process -Name msedge -Force -ErrorAction SilentlyContinue; Start-Sleep 4
    if ($text.Length -gt 500) { break }
}
"== dump-dom"; $q = Start-Process $edge '--headless=new --do-not-de-elevate --user-data-dir=C:\edge-dump --dump-dom edge://policy' -PassThru -RedirectStandardOutput C:\dump.txt; $null = $q.WaitForExit(40000); Stop-Process -Name msedge -Force -ErrorAction SilentlyContinue
$d = Get-Content C:\dump.txt -Raw; "dlzka $($d.Length), spomina politiku: $($d -match 'HideFirstRunExperience')"
exit 0

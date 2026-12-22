$ErrorActionPreference = 'Continue'; [Console]::OutputEncoding = [Text.Encoding]::UTF8
$edge = 'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'
"Edge $((Get-Item $edge).VersionInfo.ProductVersion)"
$k = 'HKLM:\SOFTWARE\Policies\Microsoft\Edge'
"dnes: $((Get-ItemProperty $k -ErrorAction SilentlyContinue | Select-Object * -ExcludeProperty PS* | ConvertTo-Json -Compress))"
if (-not (Test-Path $k)) { New-Item $k -Force | Out-Null }
$politiky = [ordered]@{ BackgroundModeEnabled = 0; StartupBoostEnabled = 0; HideFirstRunExperience = 1; HubsSidebarEnabled = 0; StandaloneHubsSidebarEnabled = 0; DefaultBrowserSettingsCampaignEnabled = 0; PersonalizationReportingEnabled = 0; EdgeShoppingAssistantEnabled = 0; ShowRecommendationsEnabled = 0; SpotlightExperiencesAndRecommendationsEnabled = 0; NewTabPageContentEnabled = 0; NewTabPageBingChatEnabled = 0; CopilotNewTabPageEnabled = 0; Microsoft365CopilotChatIconEnabled = 0; EdgeCopilotEnabled = 0; CopilotPageContext = 0; WebWidgetAllowed = 0; SearchbarAllowed = 0; ShowMicrosoftRewards = 0; ShowAcrobatSubscriptionButton = 0; PromotionalTabsEnabled = 0; ComposeInlineEnabled = 0; EdgeWalletCheckoutEnabled = 0; EdgeWalletEtreeEnabled = 0; NewTabPageHideDefaultTopSites = 1; NewTabPageQuickLinksEnabled = 0; NewTabPagePrerenderEnabled = 0; AutoImportAtFirstRun = 4; EdgeFollowEnabled = 0; PersonalizeTopSitesInCustomizeSidebarEnabled = 0; UserFeedbackAllowed = 0; EdgeAssetDeliveryServiceEnabled = 0; GenAILocalFoundationalModelSettings = 1; BuiltInAIAPIsEnabled = 0; DefaultBrowserSettingEnabled = 0; TypoCheckingEnabled = 0; AIGenThemesEnabled = 0; TabServicesEnabled = 0; ImplicitSignInEnabled = 0; ExperimentationAndConfigurationServiceControl = 1; ZoraNeexistuje = 1 }
foreach ($n in $politiky.Keys) { Set-ItemProperty $k $n $politiky[$n] -Type DWord }
$js = 'new Promise(r=>setTimeout(()=>{const v=[];const f=n=>{if(n.nodeType==3){const t=n.data.trim();if(t)v.push(t)}if(["STYLE","SCRIPT","TEMPLATE"].includes(n.nodeName))return;if(n.shadowRoot)f(n.shadowRoot);n.childNodes.forEach(f)};f(document.documentElement);r(v.join(" ¦ "))},5000))'
function Cez([string] $adresa, [string] $js, [string] $snimka) {
    $p = Start-Process $edge "--headless=new --no-first-run --user-data-dir=C:\edge-$(Get-Random) --remote-debugging-port=9333 --remote-allow-origins=* $adresa" -PassThru
    Start-Sleep 12
    $s = Invoke-RestMethod http://127.0.0.1:9333/json | Where-Object type -eq page
    "strany: $(($s | ForEach-Object { $_.url }) -join ', ')"
    $w = [Net.WebSockets.ClientWebSocket]::new(); $z = [Threading.CancellationToken]::None
    $w.ConnectAsync([uri] $s[0].webSocketDebuggerUrl, $z).Wait()
    $sprava = @{ id = 1; method = 'Runtime.evaluate'; params = @{ expression = $js; awaitPromise = $true; returnByValue = $true } } | ConvertTo-Json -Depth 5 -Compress
    $w.SendAsync([ArraySegment[byte]] [Text.Encoding]::UTF8.GetBytes($sprava), 'Text', $true, $z).Wait()
    $b = [byte[]]::new(1MB); $t = [IO.MemoryStream]::new()
    do { $o = $w.ReceiveAsync([ArraySegment[byte]] $b, $z).Result; $t.Write($b, 0, $o.Count) } until ($o.EndOfMessage)
    ([Text.Encoding]::UTF8.GetString($t.ToArray()) | ConvertFrom-Json).result.result.value
    Stop-Process -Name msedge -Force -ErrorAction SilentlyContinue; Start-Sleep 3
}
"== HKLM"; $text = Cez 'edge://policy' $js; $text -split ' ¦ (?=[A-Z][A-Za-z0-9]{6,} ¦ )'
"== dump-dom"; $d = & $edge --headless=new --user-data-dir=C:\edge-dump --dump-dom edge://policy 2>$null | Out-String; "dlzka $($d.Length), spomina politiku: $($d -match 'HideFirstRunExperience')"

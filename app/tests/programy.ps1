# Program zo zoznamu cez okno hotového Zora.exe: zaškrtnúť, potvrdiť, stiahnuť od vydavateľa, potvrdiť
# okienko skrytej časti, súhrn; potom ho tlačidlom pod zoznamom odinštalovať. Okno beží bez práv správcu
# ako po obyčajnom dvojkliku. Púšťa ju .github/workflows/programy.yml, lebo sťahuje pravý súbor.
#
# Mení Windows a heslo konta, preto patrí iba na jednorazový stroj. Program v počítači byť nesmie.
param([Parameter(Mandatory)] [string] $Zora)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:ZORA_ALLOW_SYSTEM_CHANGES -ne '1') {
    Write-Output '::error::táto skúška mení Windows, spúšťaj ju iba na jednorazovom stroji'
    exit 1
}
. $PSScriptRoot/spolocne.ps1
Add-Type -Namespace Zora -Name Okienko -MemberDefinition @'
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string druh, string nazov);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr okno, uint sprava, IntPtr a, IntPtr b);
'@

$praca = "$env:SystemDrive\zora-okno-programy"
$vedla = "$praca\program"
# Najmenší, aby sa zbytočne nesťahovalo. Kontrola zoznamu ho pred touto skúškou vždy odinštalovala.
$jeden = ((Get-Content "$PSScriptRoot/../../catalog/programy.json" -Raw | ConvertFrom-Json).programs | Sort-Object size)[0]
$ciel = "$env:ProgramFiles\$($jeden.folder)"

# Okienko skrytej časti nie je súčasťou okna ZORY. Áno má číslo 6.
function PotvrdOkienko {
    $okienko = Pockaj 'okienko so zoznamom programov' {
        $najdene = [Zora.Okienko]::FindWindowW('#32770', 'ZORA')
        if ($najdene -ne [IntPtr]::Zero) { $najdene }
    } 120
    $null = Pockaj 'výzva v okne' { MaText '^Skontroluj programy v okienku ZORY' } 10
    Over ([Zora.Okienko]::PostMessageW($okienko, 0x111, [IntPtr] 6, [IntPtr]::Zero)) 'na okienko sa nedá kliknúť'
}

try {
    Over (-not (Test-Path $ciel)) "$ciel už je, skúška by nič neskúšala"
    New-Item -ItemType Directory $vedla | Out-Null
    Copy-Item $Zora "$vedla\Zora.exe"
    PripravKonto
    Spusti
    Stlac (Tlacidlo '^Programy')
    $policko = Pockaj $jeden.name { Policko $jeden.name } 10
    Over (-not (JeZaskrtnute $jeden.name)) 'program je vopred zaškrtnutý'
    foreach ($text in $jeden.publisher, $jeden.license) { $null = Pockaj "údaj $text" { $policko.SetFocus(); (Texty) -contains $text } 10 }
    # Z ostatných skupín sa nemení nič, skúša sa iba program.
    foreach ($skupina in @(Prvky $druhy::Button | Where-Object { $_.Current.Name -match 'vybrané [1-9]\d* z \d+' } | ForEach-Object { $_.Current.Name -replace ' ?vybrané.*' })) {
        Stlac (Tlacidlo "^$([regex]::Escape($skupina))")
        Start-Sleep -Milliseconds 300
        foreach ($volba in Prvky $druhy::CheckBox) {
            $prepinac = $volba.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
            if ($prepinac.Current.ToggleState -eq 'On') { $prepinac.Toggle() }
        }
    }
    Stlac (Tlacidlo '^Programy')
    (Pockaj $jeden.name { Policko $jeden.name } 10).GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
    $null = Pockaj 'jediná vybraná voľba' { (Texty) -contains '1 vybraná voľba' } 10
    Potvrdenie '^Spustiť vybrané$' 'Naozaj to nastaviť?'
    foreach ($text in $jeden.version, 'nie je') { Over ((Texty) -contains $text) "v potvrdení chýba $text" }
    Over ([bool] (MaText '^Programy sa najprv stiahnu a overia')) 'chýba veta o sťahovaní'
    Stlac (Tlacidlo '^Nastaviť \d+')
    PotvrdOkienko
    Nadpis 'Hotovo' 300
    Over ([bool] (MaText '^Nainštalovaný') -and (Test-Path "$ciel\*.exe")) "program nie je nainštalovaný: $((Texty) -join ' | ')"
    $suhrn = Texty | Where-Object { $_ -match '^Počet volieb' }

    # ---- odinštalovanie ----
    Stlac (Tlacidlo '^Späť na výber$')
    $null = Pockaj 'nový stav programu' { (Texty) -contains 'Už v počítači' } 30
    Stlac (Tlacidlo '^Programy')
    Potvrdenie '^Odinštalovať programy, ktoré pridala ZORA$' 'Naozaj odinštalovať programy?'
    Stlac (Tlacidlo '^Odinštalovať programy$')
    PotvrdOkienko
    Nadpis 'Hotovo' 300
    Over (-not (Test-Path $ciel) -and -not (Test-Path HKLM:\SOFTWARE\Zora\Programy)) 'program alebo záznam ostal'
    Zatvor
    $zaznam = (Get-ChildItem "$env:LOCALAPPDATA\Zora\logy\log-*" | Sort-Object CreationTimeUtc | Select-Object -First 1 | Get-Content -Raw)
    Over ($zaznam.Contains("Sťahuje sa $($jeden.name) $($jeden.version)") -and -not $zaznam.Contains($env:USERNAME)) "záznam: $zaznam"
    Over (-not (Test-Path "$env:LOCALAPPDATA\Zora\programy")) 'ostal stiahnutý súbor'
    Oznam notice 'Program cez okno' "$($jeden.name) $($jeden.version): $suhrn`n$zaznam"
} catch {
    Oznam error 'Program cez okno' "$_ [riadok $($_.InvocationInfo.ScriptLineNumber)] v okne: $(try { (Texty) -join ' | ' } catch { 'nič' })"
    exit 1
} finally {
    Get-Process Zora -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
}
exit 0

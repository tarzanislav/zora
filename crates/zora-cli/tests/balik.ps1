# Vyrobí pre programy.ps1 balík MSI bez súborov: založí cieľový priečinok a do registra zapíše, kde je
# a kde podľa služby Windows Installer ležia spoločné priečinky. Skladá ho sám Windows. Beží ako
# samostatný proces, lebo súbor pustí až s jeho koncom.
param([Parameter(Mandatory)] [string] $Balik, [Parameter(Mandatory)] [string] $Kod, [string] $Nazov = 'Skuska balika', [string] $Verzia = '1.0.0',
    [string] $Rodina = '{5A2D3F60-7C1B-4E52-9A44-0C6D1E2F3A43}', [string] $Vyrobca = 'ZORA')
$ErrorActionPreference = 'Stop'
$msi = New-Object -ComObject WindowsInstaller.Installer
function Volaj($co, [string] $ako, [string] $meno, [object[]] $udaje) { $co.GetType().InvokeMember($meno, $ako, $null, $co, $udaje) }
$databaza = Volaj $msi InvokeMethod OpenDatabase @($Balik, 3)
$prikazy = @(
    'CREATE TABLE `Property` (`Property` CHAR(72) NOT NULL, `Value` CHAR(0) NOT NULL LOCALIZABLE PRIMARY KEY `Property`)'
    'CREATE TABLE `Directory` (`Directory` CHAR(72) NOT NULL, `Directory_Parent` CHAR(72), `DefaultDir` CHAR(255) NOT NULL LOCALIZABLE PRIMARY KEY `Directory`)'
    'CREATE TABLE `Component` (`Component` CHAR(72) NOT NULL, `ComponentId` CHAR(38), `Directory_` CHAR(72) NOT NULL, `Attributes` SHORT NOT NULL, `Condition` CHAR(255), `KeyPath` CHAR(72) PRIMARY KEY `Component`)'
    'CREATE TABLE `Feature` (`Feature` CHAR(38) NOT NULL, `Feature_Parent` CHAR(38), `Title` CHAR(64) LOCALIZABLE, `Description` CHAR(255) LOCALIZABLE, `Display` SHORT, `Level` SHORT NOT NULL, `Directory_` CHAR(72), `Attributes` SHORT NOT NULL PRIMARY KEY `Feature`)'
    'CREATE TABLE `FeatureComponents` (`Feature_` CHAR(38) NOT NULL, `Component_` CHAR(72) NOT NULL PRIMARY KEY `Feature_`, `Component_`)'
    'CREATE TABLE `File` (`File` CHAR(72) NOT NULL, `Component_` CHAR(72) NOT NULL, `FileName` CHAR(255) NOT NULL LOCALIZABLE, `FileSize` LONG NOT NULL, `Version` CHAR(72), `Language` CHAR(20), `Attributes` SHORT, `Sequence` SHORT NOT NULL PRIMARY KEY `File`)'
    'CREATE TABLE `Media` (`DiskId` SHORT NOT NULL, `LastSequence` SHORT NOT NULL, `DiskPrompt` CHAR(64) LOCALIZABLE, `Cabinet` CHAR(255), `VolumeLabel` CHAR(32), `Source` CHAR(72) PRIMARY KEY `DiskId`)'
    'CREATE TABLE `Registry` (`Registry` CHAR(72) NOT NULL, `Root` SHORT NOT NULL, `Key` CHAR(255) NOT NULL LOCALIZABLE, `Name` CHAR(255) LOCALIZABLE, `Value` CHAR(0) LOCALIZABLE, `Component_` CHAR(72) NOT NULL PRIMARY KEY `Registry`)'
    'CREATE TABLE `CreateFolder` (`Directory_` CHAR(72) NOT NULL, `Component_` CHAR(72) NOT NULL PRIMARY KEY `Directory_`, `Component_`)'
    'CREATE TABLE `InstallExecuteSequence` (`Action` CHAR(72) NOT NULL, `Condition` CHAR(255), `Sequence` SHORT PRIMARY KEY `Action`)'
    "INSERT INTO ``Directory`` (``Directory``, ``DefaultDir``) VALUES ('TARGETDIR', 'SourceDir')"
    "INSERT INTO ``Directory`` (``Directory``, ``Directory_Parent``, ``DefaultDir``) VALUES ('ProgramFiles64Folder', 'TARGETDIR', '.')"
    "INSERT INTO ``Directory`` (``Directory``, ``Directory_Parent``, ``DefaultDir``) VALUES ('INSTALLDIR', 'ProgramFiles64Folder', 'Inde')"
    # Súčasť bez KeyPath je sám priečinok. Iba tak Windows pri odinštalovaní vie, kam ho naozaj dal.
    "INSERT INTO ``Component`` (``Component``, ``ComponentId``, ``Directory_``, ``Attributes``) VALUES ('Jeden', '{5A2D3F60-7C1B-4E52-9A44-0C6D1E2F3A42}', 'INSTALLDIR', 256)"
    "INSERT INTO ``Feature`` (``Feature``, ``Display``, ``Level``, ``Attributes``) VALUES ('Vsetko', 1, 1, 0)"
    "INSERT INTO ``FeatureComponents`` (``Feature_``, ``Component_``) VALUES ('Vsetko', 'Jeden')"
    "INSERT INTO ``Media`` (``DiskId``, ``LastSequence``) VALUES (1, 0)"
    "INSERT INTO ``Registry`` (``Registry``, ``Root``, ``Key``, ``Name``, ``Value``, ``Component_``) VALUES ('Kde', 2, 'SOFTWARE\ZoraSkuskaMsi', 'Kde', '[INSTALLDIR]', 'Jeden')"
    "INSERT INTO ``Registry`` (``Registry``, ``Root``, ``Key``, ``Name``, ``Value``, ``Component_``) VALUES ('Spolocne', 2, 'SOFTWARE\ZoraSkuskaMsi', 'Spolocne', '[CommonAppDataFolder]|[ProgramMenuFolder]|[DesktopFolder]|[WindowsFolder]|[TempFolder]', 'Jeden')"
    "INSERT INTO ``CreateFolder`` (``Directory_``, ``Component_``) VALUES ('INSTALLDIR', 'Jeden')"
)
$vlastnosti = [ordered]@{ ProductCode = $Kod; UpgradeCode = $Rodina; ProductName = $Nazov; ProductVersion = $Verzia; ProductLanguage = '1033'; Manufacturer = $Vyrobca }
$prikazy += $vlastnosti.Keys | ForEach-Object { "INSERT INTO ``Property`` (``Property``, ``Value``) VALUES ('$_', '$($vlastnosti[$_])')" }
$kroky = [ordered]@{
    CostInitialize = 800; FileCost = 900; CostFinalize = 1000; InstallValidate = 1400; InstallInitialize = 1500; ProcessComponents = 1600; UnpublishFeatures = 1800
    RemoveRegistryValues = 2600; RemoveFolders = 3600; CreateFolders = 3700; WriteRegistryValues = 5000; RegisterUser = 6000; RegisterProduct = 6100
    PublishFeatures = 6300; PublishProduct = 6400; InstallFinalize = 6600
}
$prikazy += $kroky.Keys | ForEach-Object { "INSERT INTO ``InstallExecuteSequence`` (``Action``, ``Sequence``) VALUES ('$_', $($kroky[$_]))" }
foreach ($prikaz in $prikazy) {
    $pohlad = Volaj $databaza InvokeMethod OpenView @($prikaz)
    $null = Volaj $pohlad InvokeMethod Execute $null
    $null = Volaj $pohlad InvokeMethod Close $null
}
$suhrn = Volaj $databaza GetProperty SummaryInformation @(10)
# druh počítača a jazyk, označenie balíka, najnižšia verzia Windows Installer, bez súborov vedľa balíka
foreach ($udaj in @(2, 'Skuska balika'), @(7, 'x64;1033'), @(9, '{5A2D3F60-7C1B-4E52-9A44-0C6D1E2F3A44}'), @(14, 500), @(15, 2)) { $null = Volaj $suhrn SetProperty Property $udaj }
$null = Volaj $suhrn InvokeMethod Persist $null
$null = Volaj $databaza InvokeMethod Commit $null
